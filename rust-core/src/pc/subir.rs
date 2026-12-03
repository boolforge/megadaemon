//! FRENTE 6 — `subir.rs`: SUBIR BINARIOS AL MÓVIL, en nativo.
//!
//! PORT DE
//! --------
//! * `tools/subir_binario_movil.sh` (124 líneas).
//! * `tools/completar_subida_movil.sh` (159 líneas).
//! * `deploy/phone_push_arm64.sh` (101 líneas).
//! * `deploy/install_pending_arm64.sh` (77 líneas).
//!
//! RESTRICCIONES REALES (MEDIDAS el 2026-11-22 en el S21 Ultra)
//! -----------------------------------------------------------
//! * el móvil **NO** tiene `curl` ni `wget` (`toybox wget` -> rc=127);
//! * Linux/Android limita cada ARGUMENTO a **128 KB** (`MAX_ARG_STRLEN`) y el
//!   total a 2 MB (`ARG_MAX`) => ni el shell del sandbox ni el del móvil
//!   aceptan un argumento de 700 KB;
//! * `printf %s a b c` concatena sus argumentos => se pueden pasar ~1,4 MB
//!   de base64 repartidos en trozos de 90 KB;
//! * el cuerpo HTTP **no** tiene ese límite => `curl --data-binary @fichero`.
//!
//! QUÉ CAMBIA RESPECTO AL SHELL
//! -----------------------------
//! * El transporte MCP (canje de sesión + `tools/call` + desempaquetado del
//!   `stdout`) pasa a ser **nativo**: el shell lo hacía con `python3` en
//!   línea (3 heredocs).
//! * La comparación de trozos se sigue haciendo **DENTRO del móvil** (el
//!   `stdout` de `root_exec` viene truncado a ~4 KB ⇒ listar los 147 trozos
//!   desde fuera no cabe).
//! * El ensamblado usa una **lista explícita** de trozos: con un glob entran
//!   ficheros de subidas anteriores y el ensamblado sale más largo que el
//!   original (bug MEASURED del script original, ya corregido en el shell).
//! * `install_pending` usa `mv` y **nunca** `cp` sobre un binario en
//!   ejecución ("Text file busy").
//! * El secreto (la API key) se lee de un fichero **0600** y viaja en el
//!   CUERPO HTTP: nunca en `argv` (quedaría en `/proc/*/cmdline`).

#![warn(missing_docs)]

use crate::pc::{b64_encode, Canal, Movil, Salida};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Tamaño de un trozo (MEASURED: 80 KiB ⇒ ~107 KB de base64 ⇒ cabe en 128 KB).
pub const TAM_TROZO: usize = 80 * 1024;

/// Directorio de subida en el móvil (el del script original).
pub const DIR_SUBIDA: &str = "/data/local/tmp/megadaemon/.up";

/// Prefijo del móvil (el del script original).
pub const PREFIJO_MOVIL: &str = "/data/local/tmp/megadaemon";

/// Divide el binario en trozos de `tam` bytes (como `split -b 80K -d -a 3`).
pub fn trocear(datos: &[u8], tam: usize) -> Vec<Vec<u8>> {
    if tam == 0 {
        return vec![datos.to_vec()];
    }
    datos.chunks(tam).map(|c| c.to_vec()).collect()
}

/// Nombre de un trozo: `parte_000`, `parte_001`, … (3 dígitos decimales).
pub fn nombre_trozo(indice: usize) -> String {
    format!("parte_{indice:03}")
}

/// Comando que escribe un trozo en el móvil (base64 → `base64 -d`).
///
/// El base64 va **crudo** (sin comillas): su alfabeto `A-Za-z0-9+/=` está
/// entero en la lista de caracteres seguros del shell, y añadir comillas
/// rompería el `su -mm -c '...'` (un solo argumento).
pub fn comando_escribir_parte(dir: &str, indice: usize, datos: &[u8]) -> String {
    let b64 = b64_encode(datos);
    debug_assert!(b64
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '='));
    format!(
        "printf %s {b64} | base64 -d > {dir}/{}",
        nombre_trozo(indice)
    )
}

/// Comando que **compara dentro del móvil** el tamaño de cada trozo.
///
/// Réplica del script: se le pasan los tamaños esperados y el móvil devuelve
/// sólo los que NO cuadran (`MAL <fichero> <real> <esperado>`) y el total de
/// trozos remotos.
pub fn comando_comparar(dir: &str, tamanos: &[u64]) -> String {
    let lista = tamanos
        .iter()
        .map(|t| t.to_string())
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "cd {dir} && set -- {lista} && for f in $(ls parte_* 2>/dev/null | sort); do \
         s=$(stat -c %s \"$f\"); e=$1; shift; \
         [ \"$s\" = \"$e\" ] || echo \"MAL $f $s $e\"; done; \
         echo TOTALREMOTO $(ls parte_* 2>/dev/null | wc -l)"
    )
}

/// Comando que **ensambla** los trozos (con lista EXPLÍCITA) y verifica.
pub fn comando_ensamblar(dir: &str, dest: &str, nombres: &[String]) -> String {
    let lista = nombres.join(" ");
    format!(
        "cd {dir} && cat {lista} > {dest}.new && chmod 755 {dest}.new && \
         sha256sum {dest}.new && stat -c %s {dest}.new"
    )
}

/// Comando que limpia el directorio de subida.
pub fn comando_limpiar(dir: &str) -> String {
    format!("mkdir -p {dir} && rm -f {dir}/parte_*")
}

/// Un trozo con tamaño incorrecto en el móvil.
#[derive(Debug, Clone, PartialEq)]
pub struct TrozoMalo {
    /// Nombre del fichero (en el móvil).
    pub archivo: String,
    /// Tamaño real.
    pub real: u64,
    /// Tamaño esperado.
    pub esperado: u64,
}

/// Parsea las líneas `MAL <fichero> <real> <esperado>` de la salida.
pub fn parsear_malos(stdout: &str) -> Vec<TrozoMalo> {
    let mut out = Vec::new();
    for linea in stdout.lines() {
        let Some(rest) = linea.trim().strip_prefix("MAL ") else {
            continue;
        };
        let p: Vec<&str> = rest.split_whitespace().collect();
        if p.len() < 3 {
            continue;
        }
        let (Ok(real), Ok(esperado)) = (p[1].parse::<u64>(), p[2].parse::<u64>()) else {
            continue;
        };
        out.push(TrozoMalo {
            archivo: p[0].to_string(),
            real,
            esperado,
        });
    }
    out
}

/// Parsea el `TOTALREMOTO <n>` de la salida.
pub fn parsear_total_remoto(stdout: &str) -> Option<usize> {
    for linea in stdout.lines() {
        if let Some(rest) = linea.trim().strip_prefix("TOTALREMOTO ") {
            return rest.trim().parse().ok();
        }
    }
    None
}

/// Extrae el `stdout` de una respuesta MCP/root_exec.
///
/// El plugin MCP devuelve el resultado **serializado dentro de
/// `result.content[0].text`**, y según la versión también aparece en
/// `result.structuredContent`. Se aceptan todas las formas (MEASURED: el shell
/// tenía dos guiones distintos, uno para `root_exec` y otro para `md_mcp`).
pub fn unwrap_stdout(v: &Value) -> Option<String> {
    let r = v.get("result")?;
    // 1) structuredContent.result.stdout
    if let Some(sc) = r.get("structuredContent").and_then(|s| s.as_object()) {
        let sc_val = Value::Object(sc.clone());
        let inner: &Value = sc.get("result").unwrap_or(&sc_val);
        if let Some(s) = inner.get("stdout").and_then(|s| s.as_str()) {
            return Some(s.to_string());
        }
    }
    // 2) result.result.stdout
    if let Some(inner) = r.get("result").and_then(|i| i.as_object()) {
        if let Some(s) = inner.get("stdout").and_then(|s| s.as_str()) {
            return Some(s.to_string());
        }
    }
    // 3) result.stdout
    if let Some(s) = r.get("stdout").and_then(|s| s.as_str()) {
        return Some(s.to_string());
    }
    // 4) result.content[0].text (JSON serializado dentro)
    if let Some(cont) = r.get("content").and_then(|c| c.as_array()) {
        for c in cont {
            let Some(txt) = c.get("text").and_then(|t| t.as_str()) else {
                continue;
            };
            if let Ok(inner) = serde_json::from_str::<Value>(txt) {
                if let Some(s) = unwrap_stdout(&inner) {
                    return Some(s);
                }
                if let Some(s) = inner.get("stdout").and_then(|s| s.as_str()) {
                    return Some(s.to_string());
                }
            }
        }
    }
    None
}

/// Canjea la API key por un token de sesión.
///
/// El token se guarda en la respuesta como `auth_token` o `token` (el repo
/// usa las dos formas según el script).
///
/// **La key NO va en la URL ni en los logs**: viaja en el cuerpo JSON.
pub fn canjear_sesion(
    kanal: &mut dyn Canal,
    url_base: &str,
    api_key: &str,
) -> Result<String, String> {
    let url = format!("{}/api/session/exchange", url_base.trim_end_matches('/'));
    let cuerpo = json!({ "api_key": api_key }).to_string();
    let cabeceras = vec![("Content-Type".to_string(), "application/json".to_string())];
    let (status, cuerpo) = kanal.post(&url, &cabeceras, &cuerpo)?;
    if status != 200 {
        return Err(format!("el móvil no aceptó la credencial (HTTP {status})"));
    }
    let v: Value = serde_json::from_str(&cuerpo).map_err(|e| format!("respuesta no JSON: {e}"))?;
    let tok = v
        .get("auth_token")
        .or_else(|| v.get("token"))
        .and_then(|t| t.as_str())
        .unwrap_or("");
    if tok.is_empty() {
        return Err("el móvil no devolvió token de sesión".into());
    }
    Ok(tok.to_string())
}

/// Llama a la tool MCP `root_exec` y devuelve su `stdout`.
pub fn root_exec(
    kanal: &mut dyn Canal,
    url_base: &str,
    token: &str,
    api_key: Option<&str>,
    comando: &str,
) -> Result<String, String> {
    let url = format!("{}/mcp", url_base.trim_end_matches('/'));
    let rpc = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "root_exec", "arguments": { "command": comando } }
    })
    .to_string();
    let mut cabeceras = vec![
        ("Authorization".to_string(), format!("Bearer {token}")),
        ("Content-Type".to_string(), "application/json".to_string()),
    ];
    if let Some(k) = api_key {
        cabeceras.push(("X-API-Key".to_string(), k.to_string()));
        cabeceras.push(("X-Seere-Auth-Token".to_string(), token.to_string()));
    }
    let (status, cuerpo) = kanal.post(&url, &cabeceras, &rpc)?;
    if status != 200 {
        return Err(format!("root_exec devolvió HTTP {status}"));
    }
    let v: Value = serde_json::from_str(&cuerpo).map_err(|e| format!("respuesta no JSON: {e}"))?;
    unwrap_stdout(&v).ok_or_else(|| "root_exec no devolvió stdout".to_string())
}

/// Lee un secreto de un fichero y comprueba que NO es legible por otros.
///
/// Regla dura del frente: los secretos van en ficheros 0600.
pub fn leer_secreto(ruta: &Path) -> Result<String, String> {
    let meta = std::fs::metadata(ruta).map_err(|e| format!("{}: {e}", ruta.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let modo = meta.permissions().mode() & 0o777;
        if modo & 0o077 != 0 {
            return Err(format!(
                "{} tiene modo {modo:o}: un secreto debe ser 0600 (o más cerrado)",
                ruta.display()
            ));
        }
    }
    #[cfg(not(unix))]
    let _ = meta;
    let texto = std::fs::read_to_string(ruta).map_err(|e| format!("{}: {e}", ruta.display()))?;
    let t = texto.trim().to_string();
    if t.is_empty() {
        return Err(format!("{} está vacío", ruta.display()));
    }
    Ok(t)
}

/// Informe de una subida completa.
#[derive(Debug, Default)]
pub struct InformeSubida {
    /// Nº de trozos enviados.
    pub trozos: usize,
    /// SHA-256 del binario local.
    pub sha_local: String,
    /// SHA-256 leído en el móvil (si se pudo leer).
    pub sha_remoto: String,
    /// Tamaño final en el móvil.
    pub bytes_remoto: u64,
    /// Trozos que el móvil declareó con tamaño incorrecto (al completar).
    pub malos: Vec<TrozoMalo>,
    /// Trozos que faltaban (al completar).
    pub faltantes: Vec<String>,
    /// ¿Se verificó el SHA-256 en el móvil?
    pub verificado: bool,
}

/// Sube un binario al móvil por trozos (sin curl ni wget en el móvil).
///
/// Flujo: canje de sesión → limpiar → enviar trozo a trozo → ensamblar
/// (lista explícita) → verificar el SHA-256 **en el móvil**.
pub fn subir_binario(
    kanal: &mut dyn Canal,
    url_base: &str,
    api_key: &str,
    datos: &[u8],
    dest: &str,
    salida: &mut dyn Salida,
) -> Result<InformeSubida, String> {
    let token = canjear_sesion(kanal, url_base, api_key)?;
    let trozos = trocear(datos, TAM_TROZO);
    let sha_local = crate::pc::sha256_hex(datos);

    let _ = root_exec(kanal, url_base, &token, None, &comando_limpiar(DIR_SUBIDA))?;

    for (i, t) in trozos.iter().enumerate() {
        let cmd = comando_escribir_parte(DIR_SUBIDA, i, t);
        root_exec(kanal, url_base, &token, None, &cmd)?;
        salida.linea(&format!("subido {}/{}", i + 1, trozos.len()));
    }

    let nombres: Vec<String> = (0..trozos.len()).map(nombre_trozo).collect();
    let out = root_exec(
        kanal,
        url_base,
        &token,
        None,
        &comando_ensamblar(DIR_SUBIDA, dest, &nombres),
    )?;

    let mut inf = InformeSubida {
        trozos: trozos.len(),
        sha_local: sha_local.clone(),
        ..Default::default()
    };
    for linea in out.lines() {
        let l = linea.trim();
        if l.starts_with(sha_local.as_str()) {
            inf.verificado = true;
        }
        if let Some(rest) = l.strip_prefix(&sha_local) {
            let _ = rest;
        }
        // `sha256sum` imprime "<hash>  <fichero>"; `stat` imprime el tamaño.
        if let Some((hash, _f)) = l.split_once("  ") {
            if hash.eq_ignore_ascii_case(&sha_local) {
                inf.sha_remoto = hash.to_string();
            }
        }
        if let Ok(n) = l.parse::<u64>() {
            inf.bytes_remoto = n;
        }
    }
    if !inf.verificado {
        return Err(format!(
            "el SHA-256 remoto NO se pudo confirmar (esperado {sha_local})"
        ));
    }
    Ok(inf)
}

/// Completa una subida: compara DENTRO del móvil y reenvía sólo lo que falta.
pub fn completar_subida(
    kanal: &mut dyn Canal,
    url_base: &str,
    api_key: &str,
    datos: &[u8],
    dest: &str,
    salida: &mut dyn Salida,
) -> Result<InformeSubida, String> {
    let token = canjear_sesion(kanal, url_base, api_key)?;
    let trozos = trocear(datos, TAM_TROZO);
    let sha_local = crate::pc::sha256_hex(datos);
    let tamanos: Vec<u64> = trozos.iter().map(|t| t.len() as u64).collect();

    let salida_comparacion = root_exec(
        kanal,
        url_base,
        &token,
        None,
        &comando_comparar(DIR_SUBIDA, &tamanos),
    )?;
    let malos = parsear_malos(&salida_comparacion);
    let n_remoto = parsear_total_remoto(&salida_comparada_numero(&salida_comparacion));

    // Lo que hay que reenviar: los marcados MAL + los que faltan por completo.
    let mut a_reenviar: Vec<usize> = (0..trozos.len()).collect();
    if n_remoto.map(|n| n >= trozos.len()).unwrap_or(false) {
        a_reenviar = malos
            .iter()
            .filter_map(|m| {
                m.archivo
                    .strip_prefix("parte_")
                    .and_then(|i| i.parse::<usize>().ok())
            })
            .collect();
    }

    for &i in &a_reenviar {
        let cmd = comando_escribir_parte(DIR_SUBIDA, i, &trozos[i]);
        root_exec(kanal, url_base, &token, None, &cmd)?;
        salida.linea(&format!("reenviado {}", nombre_trozo(i)));
    }

    let nombres: Vec<String> = (0..trozos.len()).map(nombre_trozo).collect();
    let out = root_exec(
        kanal,
        url_base,
        &token,
        None,
        &comando_ensamblar(DIR_SUBIDA, dest, &nombres),
    )?;

    let mut inf = InformeSubida {
        trozos: trozos.len(),
        sha_local: sha_local.clone(),
        malos: malos.clone(),
        faltantes: a_reenviar.iter().map(|i| nombre_trozo(*i)).collect(),
        ..Default::default()
    };
    for linea in out.lines() {
        let l = linea.trim();
        if let Some((hash, _f)) = l.split_once("  ") {
            if hash.eq_ignore_ascii_case(&sha_local) {
                inf.sha_remoto = hash.to_string();
                inf.verificado = true;
            }
        }
        if let Ok(n) = l.parse::<u64>() {
            inf.bytes_remoto = n;
        }
    }
    if !inf.verificado {
        return Err("hash remoto NO confirmado".into());
    }
    Ok(inf)
}

/// Normaliza la salida de la comparación (el `stdout` puede venir con `\r`).
fn salida_comparada_numero(s: &str) -> String {
    s.replace('\r', "")
}

// ─────────────────────────────────────────────────────────────────────────────
// `deploy/install_pending_arm64.sh` — se ejecuta EN el móvil
// ─────────────────────────────────────────────────────────────────────────────

/// Instala un binario pendiente **en el móvil**, con verificación de SHA.
///
/// Réplica de `install_one()`:
/// * si el fichero no está ⇒ no se instala;
/// * el SHA esperado sale del `<src>.sha256` si existe (16 primeros
///   caracteres, como el shell), si no del valor por defecto;
/// * si el SHA **discrepa** ⇒ NO se instala;
/// * se usa **`mv`** y NUNCA `cp` (un binario en ejecución da "Text file busy").
///
/// Devuelve el SHA-256 (completo) del fichero instalado.
pub fn install_one(
    dir: &Path,
    src: &str,
    esperado_por_defecto: &str,
    dest: &Path,
) -> Result<String, String> {
    let origen = dir.join(src);
    if !origen.exists() {
        return Err(format!("FALTA {src} (no se instala {})", dest.display()));
    }
    let datos = std::fs::read(&origen).map_err(|e| format!("leer {src}: {e}"))?;
    let sha = crate::pc::sha256_hex(&datos);
    let esperado = match std::fs::read_to_string(format!("{}.sha256", origen.display())) {
        Ok(txt) => {
            let t = txt.trim();
            if t.len() >= 16 {
                t[..16].to_string()
            } else {
                t.to_string()
            }
        }
        Err(_) => esperado_por_defecto.to_string(),
    };
    if !sha.starts_with(&esperado) {
        return Err(format!(
            "SHA DISCREPANTE en {src}: {sha} != {esperado} -> no se instala"
        ));
    }
    std::fs::rename(&origen, dest)
        .map_err(|e| format!("mv falló ({} en uso?): {e}", dest.display()))?;
    crate::pc::escribir_atomico(
        &PathBuf::from(format!("{}.sha256", dest.display())),
        format!("{sha}\n").as_bytes(),
        0o644,
    )?;
    Ok(sha)
}

/// ¿El daemon ha vuelto a escuchar en el puerto?
///
/// MEASURED (2026-11-22): el reinicio del S21 tarda ⇒ hay que **esperar**, no
/// asumir. El puerto 9090 es `2382` en hexadecimal.
pub fn puerto_escuchando(proc_net: &str, puerto: u16) -> bool {
    !crate::pc::recuperar_movil::puerto_libre(proc_net, puerto)
}

// ─────────────────────────────────────────────────────────────────────────────
// `deploy/phone_push_arm64.sh` — desde el PC, por ADB
// ─────────────────────────────────────────────────────────────────────────────

/// Informe del push por ADB.
#[derive(Debug, Default)]
pub struct InformePush {
    /// SHA-256 del binario subido.
    pub sha: String,
    /// ¿Se verificó contra el `.sha256` de al lado?
    pub sha_verificado: bool,
    /// ¿Se puso el modo 755?
    pub chmod_ok: bool,
    /// Código HTTP de `/health` (0 = no respondió).
    pub health: u16,
}

/// Sube el binario ARM64 al móvil por ADB y verifica `/health`.
///
/// Réplica de `phone_push_arm64.sh`:
/// * el binario que sube es el que se midió (`.sha256` al lado);
/// * copia de seguridad del anterior (`.prev`);
/// * `chmod 755` **ANTES** de reiniciar (si no, el supervisor se rinde:
///   causa medida del 502);
/// * se detiene el daemon (lo relanza el supervisor);
/// * `/health` debe dar 200: no se da por bueno antes.
pub fn phone_push_arm64(
    movil: &mut dyn Movil,
    kanal: &mut dyn Canal,
    binario: &Path,
    puerto: u16,
    intentos: u32,
    salida: &mut dyn Salida,
) -> Result<InformePush, String> {
    let datos = std::fs::read(binario).map_err(|e| format!("leer {}: {e}", binario.display()))?;
    let sha = crate::pc::sha256_hex(&datos);
    let mut inf = InformePush {
        sha: sha.clone(),
        ..Default::default()
    };

    // 1. Verificación contra el `.sha256` de al lado (si existe).
    let sha_file = PathBuf::from(format!("{}.sha256", binario.display()));
    if let Ok(txt) = std::fs::read_to_string(&sha_file) {
        let esperado = txt.split_whitespace().next().unwrap_or("").to_lowercase();
        if !esperado.is_empty() && esperado != sha {
            return Err(format!(
                "sha256 NO coincide: esperado {esperado}, obtenido {sha}"
            ));
        }
        inf.sha_verificado = true;
    }

    // 2. Copia de seguridad del binario actual.
    let _ = movil.shell_root(&format!(
        "cp -f {PREFIJO_MOVIL}/megadaemon-core {PREFIJO_MOVIL}/megadaemon-core.prev 2>/dev/null"
    ));

    // 3. Subir y dar permisos.
    movil.push(&datos, &format!("{PREFIJO_MOVIL}/megadaemon-core"))?;
    let chmod = movil.shell_root(&format!("chmod 755 {PREFIJO_MOVIL}/megadaemon-core"))?;
    inf.chmod_ok = chmod.trim().is_empty() || chmod.contains("megadaemon-core");

    // 4. Parar el daemon: lo relanza el supervisor.
    let _ = movil.shell_root("pkill -f 'megadaemon-core cockpit'");

    // 5. `/health` == 200 (con reintentos).
    let url = format!("http://127.0.0.1:{puerto}/health");
    for _ in 0..intentos {
        if let Ok((200, _)) = kanal.get(&url, &[]) {
            inf.health = 200;
            break;
        }
        inf.health = 0;
    }
    if inf.health != 200 {
        return Err(format!(
            "/health no devolvió 200 tras {intentos} intentos (móvil no operativo)"
        ));
    }
    salida.linea("OK: /health = 200 (móvil operativo)");
    Ok(inf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pc::dobles::CanalFalso;

    #[test]
    fn el_troceado_respeta_el_tamano_y_los_nombres() {
        let datos = vec![7u8; 200 * 1024];
        let t = trocear(&datos, TAM_TROZO);
        assert_eq!(t.len(), 3);
        assert_eq!(t[0].len(), TAM_TROZO);
        assert_eq!(t[2].len(), 200 * 1024 - 2 * TAM_TROZO);
        assert_eq!(nombre_trozo(0), "parte_000");
        assert_eq!(nombre_trozo(147), "parte_147");
    }

    #[test]
    fn el_comando_de_escritura_cabe_en_128_kb() {
        // MEASURED: Android limita cada ARGUMENTO a 128 KB (MAX_ARG_STRLEN).
        let trozo = vec![0u8; TAM_TROZO];
        let cmd = comando_escribir_parte(DIR_SUBIDA, 0, &trozo);
        assert!(
            cmd.len() < 128 * 1024,
            "el comando mide {} bytes",
            cmd.len()
        );
        assert!(cmd.starts_with("printf %s "));
        assert!(cmd.ends_with(&format!("> {DIR_SUBIDA}/parte_000")));
    }

    #[test]
    fn el_comando_de_comparar_pasa_los_tamanos_esperados() {
        let cmd = comando_comparar(DIR_SUBIDA, &[10, 20]);
        assert!(cmd.contains("set -- 10 20"));
        assert!(cmd.contains("MAL $f $s $e"));
        assert!(cmd.contains("TOTALREMOTO"));
    }

    #[test]
    fn el_ensamblado_usa_lista_explicita_y_no_un_glob() {
        // Con un glob entran ficheros de subidas anteriores y el ensamblado
        // sale más largo que el original (bug MEASURED del script).
        let nombres = vec!["parte_000".to_string(), "parte_001".to_string()];
        let cmd = comando_ensamblar(DIR_SUBIDA, "/data/local/tmp/x", &nombres);
        assert!(cmd.contains("cat parte_000 parte_001 > /data/local/tmp/x.new"));
        assert!(!cmd.contains("cat parte_*"));
        assert!(cmd.contains("sha256sum"));
        assert!(cmd.contains("stat -c %s"));
    }

    #[test]
    fn los_trozos_malos_se_parsean() {
        let salida = "MAL parte_003 79999 81920\nTOTALREMOTO 5\n";
        let malos = parsear_malos(salida);
        assert_eq!(malos.len(), 1);
        assert_eq!(malos[0].archivo, "parte_003");
        assert_eq!(malos[0].real, 79999);
        assert_eq!(malos[0].esperado, 81920);
        assert_eq!(parsear_total_remoto(salida), Some(5));
        assert_eq!(parsear_total_remoto("nada"), None);
    }

    #[test]
    fn el_stdout_se_desempaqueta_de_todas_las_formas() {
        // Forma 1: content[0].text con JSON serializado dentro.
        let v = json!({"result": {"content": [{"text": "{\"result\": {\"stdout\": \"hola\"}}"}]}});
        assert_eq!(unwrap_stdout(&v).unwrap(), "hola");
        // Forma 2: structuredContent.result.stdout.
        let v = json!({"result": {"structuredContent": {"result": {"stdout": "hola2"}}}});
        assert_eq!(unwrap_stdout(&v).unwrap(), "hola2");
        // Forma 3: result.result.stdout.
        let v = json!({"result": {"result": {"stdout": "hola3"}}});
        assert_eq!(unwrap_stdout(&v).unwrap(), "hola3");
        // Forma 4: result.stdout.
        let v = json!({"result": {"stdout": "hola4"}});
        assert_eq!(unwrap_stdout(&v).unwrap(), "hola4");
        // Nada.
        assert!(unwrap_stdout(&json!({"result": {}})).is_none());
    }

    #[test]
    fn la_sesion_se_canjea_y_el_token_viene_en_ambos_campos() {
        let mut c = CanalFalso::nuevo().con_respuesta(
            "POST",
            "http://movil/api/session/exchange",
            200,
            "{\"auth_token\":\"tok1\"}",
        );
        assert_eq!(
            canjear_sesion(&mut c, "http://movil", "clave").unwrap(),
            "tok1"
        );

        let mut c = CanalFalso::nuevo().con_respuesta(
            "POST",
            "http://movil/api/session/exchange",
            200,
            "{\"token\":\"tok2\"}",
        );
        assert_eq!(
            canjear_sesion(&mut c, "http://movil", "clave").unwrap(),
            "tok2"
        );
    }

    #[test]
    fn la_sesion_fallida_dice_que_no_acepta_la_credencial() {
        let mut c = CanalFalso::nuevo().con_respuesta(
            "POST",
            "http://movil/api/session/exchange",
            403,
            "{}",
        );
        let e = canjear_sesion(&mut c, "http://movil", "clave").unwrap_err();
        assert!(e.contains("403"), "{e}");
    }

    #[test]
    fn la_clave_nunca_va_en_la_url() {
        let mut c = CanalFalso::nuevo().con_respuesta(
            "POST",
            "http://movil/api/session/exchange",
            200,
            "{\"auth_token\":\"t\"}",
        );
        canjear_sesion(&mut c, "http://movil", "CLAVE-SECRETA").unwrap();
        let (_, url, _, cuerpo) = c.peticiones[0].clone();
        assert!(
            !url.contains("CLAVE-SECRETA"),
            "la clave no puede ir en la URL"
        );
        assert!(cuerpo.contains("CLAVE-SECRETA"), "la clave va en el cuerpo");
    }

    #[test]
    fn instalar_uno_verifica_el_sha_y_no_toca_nada_si_discrepa() {
        let raiz = std::env::temp_dir().join(format!("f6-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        std::fs::create_dir_all(&raiz).unwrap();
        let src = "megadaemon-core";
        let dest = raiz.join("instalado");
        std::fs::write(raiz.join(src), b"contenido").unwrap();
        let sha = crate::pc::sha256_hex(b"contenido");

        // El `.sha256` manda (16 primeros, como el shell).
        std::fs::write(raiz.join(format!("{src}.sha256")), &sha).unwrap();
        let r = install_one(&raiz, src, "0000000000000000", &dest);
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(std::fs::read(&dest).unwrap(), b"contenido");
        // Tras el `mv`, el original ya no está (NUNCA `cp`).
        assert!(!raiz.join(src).exists());

        // SHA discrepante => no se instala.
        std::fs::write(raiz.join(src), b"contenido").unwrap();
        std::fs::write(raiz.join(format!("{src}.sha256")), "deadbeefdeadbeef").unwrap();
        let e = install_one(&raiz, src, "0000000000000000", &dest).unwrap_err();
        assert!(e.contains("SHA DISCREPANTE"), "{e}");
        assert!(raiz.join(src).exists(), "el original no debe moverse");

        // Fichero ausente.
        let e = install_one(&raiz, "no-existe", "0", &dest).unwrap_err();
        assert!(e.contains("FALTA"), "{e}");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn un_secreto_mal_modo_se_rechaza() {
        let raiz = std::env::temp_dir().join(format!("f6-secreto-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        std::fs::create_dir_all(&raiz).unwrap();
        let f = raiz.join("clave");
        std::fs::write(&f, "secreto").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
            let e = leer_secreto(&f).unwrap_err();
            assert!(e.contains("0600"), "{e}");
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600)).unwrap();
            assert_eq!(leer_secreto(&f).unwrap(), "secreto");
        }
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn el_push_por_adb_verifica_el_sha_y_exige_health_200() {
        let raiz = std::env::temp_dir().join(format!("f6-push-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        std::fs::create_dir_all(&raiz).unwrap();
        let bin = raiz.join("megadaemon-core");
        std::fs::write(&bin, b"arm64").unwrap();
        let sha = crate::pc::sha256_hex(b"arm64");
        std::fs::write(raiz.join("megadaemon-core.sha256"), &sha).unwrap();

        let mut movil = crate::pc::dobles::MovilFalso::nuevo();
        let mut canal =
            CanalFalso::nuevo().con_respuesta("GET", "http://127.0.0.1:9090/health", 200, "{}");
        let mut salida = crate::pc::dobles::SalidaMem::nuevo();
        let inf = phone_push_arm64(&mut movil, &mut canal, &bin, 9090, 3, &mut salida).unwrap();
        assert!(inf.sha_verificado);
        assert_eq!(inf.health, 200);
        // El binario llegó al móvil.
        assert!(movil
            .subidos
            .contains_key(&format!("{PREFIJO_MOVIL}/megadaemon-core")));

        // Sin /health 200 => error.
        let mut canal =
            CanalFalso::nuevo().con_respuesta("GET", "http://127.0.0.1:9090/health", 500, "{}");
        let e = phone_push_arm64(&mut movil, &mut canal, &bin, 9090, 2, &mut salida).unwrap_err();
        assert!(e.contains("/health"), "{e}");
        let _ = std::fs::remove_dir_all(&raiz);
    }

    #[test]
    fn el_push_con_sha_distinto_no_sube_nada() {
        let raiz = std::env::temp_dir().join(format!("f6-push2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&raiz);
        std::fs::create_dir_all(&raiz).unwrap();
        let bin = raiz.join("megadaemon-core");
        std::fs::write(&bin, b"arm64").unwrap();
        std::fs::write(raiz.join("megadaemon-core.sha256"), "deadbeef").unwrap();
        let mut movil = crate::pc::dobles::MovilFalso::nuevo();
        let mut canal = CanalFalso::nuevo();
        let mut salida = crate::pc::dobles::SalidaMem::nuevo();
        let e = phone_push_arm64(&mut movil, &mut canal, &bin, 9090, 1, &mut salida).unwrap_err();
        assert!(e.contains("sha256 NO coincide"), "{e}");
        assert!(movil.subidos.is_empty());
        let _ = std::fs::remove_dir_all(&raiz);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// SUBCOMANDO PARA EL ROOT
// ─────────────────────────────────────────────────────────────────────────────

/// Subcomandos que el root enchufa en `main.rs`.
///
/// ```text
/// megadaemon-core subir <FICHERO> --url URL --clave <FICHERO 0600> [--dest RUTA]
/// megadaemon-core subir completar <FICHERO> --url URL --clave <FICHERO 0600> [--dest RUTA]
/// megadaemon-core subir push <FICHERO> [--serial SERIAL] [--puerto N]
/// megadaemon-core subir instalar-pendiente --dir DIR --nombre NOMBRE --sha HEX --dest RUTA
/// ```
///
/// **La clave se lee de un fichero 0600** y viaja en el CUERPO HTTP: nunca
/// en `argv` (quedaría en `/proc/*/cmdline`) ni en el log.
pub fn ejecutar(args: &[String]) -> i32 {
    let pos = crate::pc::posicionales(args);
    let sub = pos.first().map(|s| s.as_str()).unwrap_or("");
    match sub {
        "instalar-pendiente" => {
            let Some(dir) = crate::pc::opcion(args, "dir") else {
                return crate::pc::uso(
                    "uso: subir instalar-pendiente --dir DIR --nombre NOMBRE --sha HEX --dest RUTA",
                );
            };
            let Some(nombre) = crate::pc::opcion(args, "nombre") else {
                return crate::pc::uso("falta --nombre");
            };
            let sha = crate::pc::opcion(args, "sha").unwrap_or_default();
            let dest = crate::pc::opcion(args, "dest")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| std::path::PathBuf::from(&dir).join(&nombre));
            match install_one(std::path::Path::new(&dir), &nombre, &sha, &dest) {
                Ok(sha) => {
                    println!(
                        "instalado: {} (sha {})",
                        dest.display(),
                        &sha[..16.min(sha.len())]
                    );
                    0
                }
                Err(e) => crate::pc::error(&e),
            }
        }
        "push" => {
            let Some(f) = pos.get(1) else {
                return crate::pc::uso("uso: subir push <FICHERO> [--serial SERIAL] [--puerto N]");
            };
            let puerto: u16 = crate::pc::opcion(args, "puerto")
                .and_then(|v| v.parse().ok())
                .unwrap_or(9090);
            let serial = crate::pc::opcion(args, "serial").unwrap_or_default();
            if serial.is_empty() {
                return crate::pc::error(
                    "falta --serial (el móvil no se puede ver desde el sandbox)",
                );
            }
            let mut movil = crate::pc::MovilAdb::nuevo_servidor(
                "127.0.0.1:5037",
                &serial,
                std::time::Duration::from_secs(20),
            );
            let mut canal = crate::pc::CanalHttp::nuevo();
            let mut salida = crate::pc::SalidaStd;
            match phone_push_arm64(
                &mut movil,
                &mut canal,
                std::path::Path::new(f),
                puerto,
                30,
                &mut salida,
            ) {
                Ok(inf) => {
                    println!("sha256: {}", inf.sha);
                    0
                }
                Err(e) => crate::pc::error(&e),
            }
        }
        "completar" | "" => {
            let Some(f) = pos.get(1) else {
                return crate::pc::uso(
                    "uso: subir <FICHERO> --url URL --clave <FICHERO> [--dest RUTA]",
                );
            };
            let Some(url) = crate::pc::opcion(args, "url") else {
                return crate::pc::uso("falta --url (la URL del túnel o del móvil)");
            };
            let Some(clave) = crate::pc::opcion(args, "clave") else {
                return crate::pc::uso("falta --clave (fichero 0600 con la API key)");
            };
            let dest = crate::pc::opcion(args, "dest")
                .unwrap_or_else(|| format!("{PREFIJO_MOVIL}/megadaemon-core"));
            let datos = match std::fs::read(f) {
                Ok(d) => d,
                Err(e) => return crate::pc::error(&format!("leer {f}: {e}")),
            };
            let api_key = match crate::pc::subir::leer_secreto(std::path::Path::new(&clave)) {
                Ok(k) => k,
                Err(e) => return crate::pc::error(&e),
            };
            let mut canal = crate::pc::CanalHttp::nuevo();
            let mut salida = crate::pc::SalidaStd;
            let r = if sub == "completar" {
                completar_subida(&mut canal, &url, &api_key, &datos, &dest, &mut salida)
            } else {
                subir_binario(&mut canal, &url, &api_key, &datos, &dest, &mut salida)
            };
            match r {
                Ok(inf) => {
                    println!("SHA-256 VERIFICADO en el móvil: {}", inf.sha_local);
                    0
                }
                Err(e) => crate::pc::error(&e),
            }
        }
        _ => crate::pc::uso(
            "uso: subir {<FICHERO>|completar <FICHERO>|push <FICHERO>|instalar-pendiente}",
        ),
    }
}
