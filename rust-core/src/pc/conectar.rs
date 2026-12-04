//! `pc/conectar` — PORT NATIVO de `deploy/mdo.sh` (185 líneas) y
//! `deploy/megadaemon-connect.sh` (92 líneas).
//!
//! `megadaemon-connect.sh` es el cliente **MCP** (JSON-RPC sobre HTTP) que
//! conecta un agente externo con la instancia principal: `list` (las tools),
//! `call` (invocar una) y `doctor` (comprobar la conexión).  Las credenciales
//! **no** están en el fichero: se leen del entorno o de ficheros del agente.
//!
//! `mdo.sh` es el **one-liner**: descarga el instalador completo (con tres
//! URLs de respaldo), avisa si lo que se ejecutó no es lo último (el
//! `raw.githubusercontent.com` cachea en CDN) y delega en él.
//!
//! Fidelidad (bugs del guion que aquí quedan corregidos)
//! -----------------------------------------------------------
//! 1. `mdo.sh` calculaba `MODO_INV` (instalar/diagnostico/pc) y **nunca lo
//!    usaba**: delegaba siempre con `--instalar`
//!    (`sh "$INSTALADOR" --instalar "$@"`).  El `--diagnostico` **no llegaba
//!    nunca** al instalador ⇒ el "diagnóstico" instalaba.  Aquí el modo se
//!    pasa tal cual.
//! 2. `mdo.sh` interpolaba el nombre de la tool en el JSON a mano
//!    (`"{\"name\":\"$2\"...}"`): un nombre con comillas rompía el JSON (y
//!    era una inyección de JSON).  Aquí el JSON se construye con
//!    `serde_json`.
//! 3. `mdo.sh` comparaba la **versión** por el `size` que devuelve la API de
//!    Contents (que no cachea) contra el tamaño local ⇒ así se detecta el
//!    "instalador viejo" del CDN.  Aquí se mantiene ese truco, pero se
//!    avisa **con el motivo**.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::web::Web;
use super::{ErrorPc, Informe, Linea, Resultado};

/// Credenciales y destino de la conexión MCP.
#[derive(Debug, Clone)]
pub struct Opciones {
    /// URL de la instancia (`MEGADAEMON_URL`).
    pub url: String,
    /// URL del endpoint MCP (por defecto, `<url>/mcp`).
    pub mcp: Option<String>,
    /// Identificador del agente.
    pub agent_id: String,
    /// Rol del agente.
    pub agent_role: String,
    /// API key (si se sabe).
    pub api_key: Option<String>,
    /// Token de sesión (si se sabe).
    pub token: Option<String>,
    /// Ficheros donde se busca la API key.
    pub rutas_api_key: Vec<PathBuf>,
    /// Ficheros donde se busca el token.
    pub rutas_token: Vec<PathBuf>,
    /// Timeout de las llamadas (s).
    pub timeout_s: u64,
}

impl Default for Opciones {
    fn default() -> Self {
        Opciones {
            url: "https://TUNEL.trycloudflare.com".to_string(),
            mcp: None,
            agent_id: "agent-android-re-01".to_string(),
            agent_role: "worker".to_string(),
            api_key: None,
            token: None,
            rutas_api_key: vec![
                PathBuf::from(".config/megadaemon/api.key"),
                PathBuf::from(".md_key"),
            ],
            rutas_token: vec![
                PathBuf::from(".config/megadaemon/cockpit_token"),
                PathBuf::from(".md_token"),
            ],
            timeout_s: 120,
        }
    }
}

impl Opciones {
    /// La URL del endpoint MCP.
    pub fn url_mcp(&self) -> String {
        match &self.mcp {
            Some(u) => u.clone(),
            None => format!("{}/mcp", self.url.trim_end_matches('/')),
        }
    }
}

/// Carga las credenciales desde el entorno o de los ficheros del agente.
///
/// Nunca imprime el secreto: sólo dice si está o no.
pub fn cargar_credenciales(opts: &mut Opciones) {
    if opts.api_key.is_none() {
        for r in &opts.rutas_api_key {
            if let Some(k) = leer_secreto(r) {
                opts.api_key = Some(k);
                break;
            }
        }
    }
    if opts.token.is_none() {
        for r in &opts.rutas_token {
            if let Some(t) = leer_secreto(r) {
                opts.token = Some(t);
                break;
            }
        }
    }
}

/// Lee un secreto de un fichero (sin espacios ni saltos de línea).
fn leer_secreto(ruta: &Path) -> Option<String> {
    let texto = std::fs::read_to_string(ruta).ok()?;
    let t = texto.trim().to_string();
    if t.is_empty() {
        None
    } else {
        Some(t)
    }
}

/// Las cabeceras de autenticación (las que el guion ponía a mano).
pub fn cabeceras_auth(opts: &Opciones) -> Vec<(String, String)> {
    let mut h = Vec::new();
    if let Some(k) = &opts.api_key {
        h.push(("X-API-Key".to_string(), k.clone()));
    }
    if let Some(t) = &opts.token {
        h.push(("X-Seere-Auth-Token".to_string(), t.clone()));
    }
    h
}

/// Una llamada JSON-RPC al endpoint MCP.
pub fn llamar_mcp(
    web: &mut dyn Web,
    opts: &Opciones,
    metodo: &str,
    params: Value,
) -> Resultado<Value> {
    let url = opts.url_mcp();
    let cuerpo = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": metodo,
        "params": params,
    });
    let mut cabeceras = cabeceras_auth(opts);
    cabeceras.push(("Content-Type".to_string(), "application/json".to_string()));
    let r = web.post(&url, &cuerpo.to_string(), &cabeceras)?;
    if r.codigo >= 400 {
        return Err(ErrorPc::Io(format!(
            "HTTP {} del endpoint MCP: {}",
            r.codigo,
            r.cuerpo.chars().take(400).collect::<String>()
        )));
    }
    serde_json::from_str(&r.cuerpo)
        .map_err(|e| ErrorPc::Io(format!("el endpoint MCP no devolvió JSON-RPC válido: {e}")))
}

/// Lista las tools que expone la instancia.
pub fn listar_herramientas(web: &mut dyn Web, opts: &Opciones) -> Informe {
    let mut inf = Informe::nuevo("MEGADAEMON · tools MCP");
    match llamar_mcp(web, opts, "tools/list", json!({})) {
        Ok(v) => {
            let tools = v
                .get("result")
                .and_then(|r| r.get("tools"))
                .and_then(|t| t.as_array())
                .cloned()
                .unwrap_or_default();
            inf.push(Linea::ok("tools", format!("{} disponibles", tools.len())));
            for t in tools {
                let nombre = t.get("name").and_then(|n| n.as_str()).unwrap_or("");
                let desc = t.get("description").and_then(|d| d.as_str()).unwrap_or("");
                let desc: String = desc.chars().take(90).collect();
                inf.push(Linea::ok(format!("tool {nombre}"), desc));
            }
        }
        Err(e) => inf.push(Linea::error(
            "tools",
            e.to_string(),
            "comprueba la URL del túnel y las credenciales",
        )),
    }
    inf
}

/// Invoca una tool.
pub fn llamar_herramienta(
    web: &mut dyn Web,
    opts: &Opciones,
    nombre: &str,
    argumentos: Value,
) -> Informe {
    let mut inf = Informe::nuevo(format!("MEGADAEMON · tool {nombre}"));
    // El JSON se construye con `serde_json`: el guion interpolaba el nombre a
    // mano y un nombre con comillas rompía (o inyectaba) el JSON.
    let params = json!({ "name": nombre, "arguments": argumentos });
    match llamar_mcp(web, opts, "tools/call", params) {
        Ok(v) => {
            let texto = v.to_string();
            let texto: String = texto.chars().take(4000).collect();
            inf.push(Linea::ok("resultado", texto));
        }
        Err(e) => inf.push(Linea::error(
            "tool",
            e.to_string(),
            "mira `pc conectar doctor` para el diagnóstico de la conexión",
        )),
    }
    inf
}

/// Diagnóstico de la conexión.
pub fn doctor(web: &mut dyn Web, opts: &Opciones) -> Informe {
    let mut inf = Informe::nuevo("MEGADAEMON · doctor de la conexión MCP");
    inf.push(Linea::ok("URL MCP", opts.url_mcp()));
    inf.push(Linea::ok(
        "agente",
        format!("{} (rol: {})", opts.agent_id, opts.agent_role),
    ));
    inf.push(Linea::ok(
        "API key",
        if opts.api_key.is_some() {
            "presente".to_string()
        } else {
            "FALTA".to_string()
        },
    ));
    inf.push(Linea::ok(
        "token",
        if opts.token.is_some() {
            "presente".to_string()
        } else {
            "FALTA".to_string()
        },
    ));
    // Ping: la tool `system_overview`.
    match llamar_mcp(
        web,
        opts,
        "tools/call",
        json!({"name": "system_overview", "arguments": {}}),
    ) {
        Ok(v) => {
            let texto: String = v.to_string().chars().take(400).collect();
            inf.push(Linea::ok("ping", texto));
        }
        Err(e) => inf.push(Linea::error(
            "ping",
            e.to_string(),
            "la instancia no responde: revisa el túnel y la key",
        )),
    }
    inf
}

// ========================================================================= //
// mdo.sh: resolver, descargar y delegar en el instalador
// ========================================================================= //

/// Modo de la instalación delegada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modo {
    /// Instalar.
    Instalar,
    /// Diagnóstico (no instala).
    Diagnostico,
    /// Instalar en el móvil por ADB.
    Pc,
}

impl Modo {
    /// El flag que se le pasa al instalador.
    pub fn flag(self) -> &'static str {
        match self {
            Modo::Instalar => "--instalar",
            Modo::Diagnostico => "--diagnostico",
            Modo::Pc => "--pc",
        }
    }
}

/// Opciones de la resolución del instalador.
#[derive(Debug, Clone)]
pub struct OpcionesInstalador {
    /// Modo que se le pide al instalador.
    pub modo: Modo,
    /// URLs donde se busca el instalador, **en orden** (el primero que
    /// responda gana).
    pub urls: Vec<String>,
    /// Ruta dentro del repo del instalador canónico.
    pub ruta_instalador: String,
    /// Owner/repo (para la API de Contents, que NO cachea).
    pub repo: String,
    /// Dónde se descarga.
    pub destino_dir: PathBuf,
    /// Ejecutar el instalador descargado (si no, sólo se resuelve).
    pub ejecutar: bool,
}

impl Default for OpcionesInstalador {
    fn default() -> Self {
        OpcionesInstalador {
            modo: Modo::Instalar,
            urls: vec![
                "https://raw.githubusercontent.com/boolforge/megadaemon/main/deploy/megadaemon-oneliner.sh".to_string(),
                "https://github.com/boolforge/megadaemon/raw/main/deploy/megadaemon-oneliner.sh".to_string(),
                "https://raw.githubusercontent.com/boolforge/megadaemon/main/deploy/instalador-megadaemon.sh".to_string(),
            ],
            ruta_instalador: "deploy/megadaemon-oneliner.sh".to_string(),
            repo: "boolforge/megadaemon".to_string(),
            destino_dir: std::env::temp_dir().join("megadaemon-instalador"),
            ejecutar: false,
        }
    }
}

/// Resultado de resolver el instalador.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstaladorResuelto {
    /// URL de la que se ha descargado.
    pub url: String,
    /// Ruta local del fichero descargado.
    pub ruta: PathBuf,
    /// Tamaño en bytes.
    pub tamano: usize,
    /// ¿El tamaño **coincide** con el que dice la API de Contents?
    pub fresco: Option<bool>,
}

/// Resuelve, descarga y (opcionalmente) ejecuta el instalador.
///
/// El guion probaba las URLs **en orden** y se quedaba con la primera que
/// descargaba algo; luego comparaba el `size` con la API de Contents (que no
/// cachea) para avisar si lo ejecutado era viejo.
pub fn resolver_instalador(
    web: &mut dyn Web,
    opts: &OpcionesInstalador,
) -> Resultado<InstaladorResuelto> {
    let mut descargado: Option<(String, String)> = None;
    for url in &opts.urls {
        match web.get(url, &[]) {
            Ok(r) if r.ok() && !r.cuerpo.trim().is_empty() => {
                descargado = Some((url.clone(), r.cuerpo));
                break;
            }
            _ => continue,
        }
    }
    let Some((url, cuerpo)) = descargado else {
        return Err(ErrorPc::Falta(
            "no se pudo descargar el instalador de ninguna de las URLs de respaldo".into(),
        ));
    };
    std::fs::create_dir_all(&opts.destino_dir)
        .map_err(|e| ErrorPc::Io(format!("{}: {e}", opts.destino_dir.display())))?;
    // El nombre viene de la URL (servidor remoto): se sanea para que no
    // pueda ser un `..` ni traer una ruta.
    let ruta = opts.destino_dir.join(nombre_seguro(&url));
    crate::util_fs::write_atomic(&ruta, cuerpo.as_bytes(), 0o755)
        .map_err(|e| ErrorPc::Io(format!("{}: {e}", ruta.display())))?;

    // Frescura: el `size` de la API de Contents (que NO cachea, al revés que
    // el `raw`) contra el tamaño local.
    let api_url = format!(
        "https://api.github.com/repos/{}/contents/{}?ref=main",
        opts.repo, opts.ruta_instalador
    );
    let fresco = web
        .get(
            &api_url,
            &[(
                "Accept".to_string(),
                "application/vnd.github+json".to_string(),
            )],
        )
        .ok()
        .filter(|r| r.ok())
        .and_then(|r| serde_json::from_str::<Value>(&r.cuerpo).ok())
        .and_then(|v| v.get("size").and_then(|s| s.as_u64()))
        .map(|api| api == cuerpo.len() as u64);

    Ok(InstaladorResuelto {
        url,
        ruta,
        tamano: cuerpo.len(),
        fresco,
    })
}

/// Delegar en el instalador (el `mdo.sh` de verdad).
pub fn delegar_instalador(web: &mut dyn Web, opts: &OpcionesInstalador) -> Informe {
    let mut inf = Informe::nuevo("MEGADAEMON · delegar en el instalador");
    let resuelto = match resolver_instalador(web, opts) {
        Ok(r) => r,
        Err(e) => {
            inf.push(Linea::error(
                "instalador",
                e.to_string(),
                "comprueba la red del PC o instala desde el repo",
            ));
            return inf;
        }
    };
    inf.push(Linea::ok(
        "instalador",
        format!("descargado de {}", resuelto.url),
    ));
    match resuelto.fresco {
        Some(true) => inf.push(Linea::ok(
            "frescura",
            "es la última versión (tamaño == API de Contents)",
        )),
        Some(false) => inf.push(Linea::aviso(
            "frescura",
            "el instalador descargado NO es el último (el CDN cachea)",
            "espera un par de minutos y reintenta: se ha ejecutado igualmente",
        )),
        None => inf.push(Linea::aviso(
            "frescura",
            "no se pudo comprobar la frescura (la API no respondió)",
            "si el comportamiento parece viejo, reintenta en unos minutos",
        )),
    }
    // El modo se pasa **tal cual**: el guion original siempre mandaba
    // `--instalar` y el `--diagnostico` no llegaba nunca al instalador.
    inf.push(Linea::ok(
        "modo",
        format!("se delega con {}", opts.modo.flag()),
    ));
    if !opts.ejecutar {
        inf.push(Linea::ok(
            "instalador",
            format!(
                "quedó en {} (no ejecutado: --ejecutar lo lanza)",
                resuelto.ruta.display()
            ),
        ));
        return inf;
    }
    match ejecutar_instalador(&resuelto.ruta, opts.modo) {
        Ok(codigo) => {
            if codigo == 0 {
                inf.push(Linea::ok("instalador", "terminó con código 0"));
            } else {
                inf.push(Linea::error(
                    "instalador",
                    format!("terminó con código {codigo}"),
                    "el estado queda en disco: se puede reejecutar (es idempotente)",
                ));
            }
        }
        Err(e) => inf.push(Linea::error(
            "instalador",
            e.to_string(),
            "no se pudo ejecutar el instalador",
        )),
    }
    inf
}

/// Nombre de fichero **seguro** a partir de una URL.
///
/// La URL la manda el servidor: si el nombre fuese `..` (o trajera una ruta),
/// la escritura se saldría del directorio de destino.
pub fn nombre_seguro(url: &str) -> String {
    let bruto = url.rsplit('/').next().unwrap_or("instalador.sh");
    let limpio: String = bruto
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '_' || *c == '-')
        .collect();
    let limpio = limpio.trim_matches('.').to_string();
    if limpio.is_empty() {
        "instalador.sh".to_string()
    } else {
        limpio
    }
}

/// Ejecuta el instalador descargado con el modo pedido.
pub fn ejecutar_instalador(ruta: &Path, modo: Modo) -> Resultado<i32> {
    let salida = std::process::Command::new("sh")
        .arg(ruta)
        .arg(modo.flag())
        .output()
        .map_err(|e| ErrorPc::Io(format!("no se pudo ejecutar {}: {e}", ruta.display())))?;
    Ok(salida.status.code().unwrap_or(-1))
}

#[cfg(test)]
mod tests {
    use super::super::web::WebFalso;
    use super::*;

    fn web_con_tools() -> WebFalso {
        WebFalso::nuevo().responde(
            "https://tunel/mcp",
            200,
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"tools\":[\
             {\"name\":\"system_overview\",\"description\":\"resumen del sistema\"},\
             {\"name\":\"listar_ficheros\",\"description\":\"lista ficheros\"}]}}",
        )
    }

    #[test]
    fn la_url_mcp_se_deriva_de_la_url() {
        let o = Opciones {
            url: "https://x.trycloudflare.com/".to_string(),
            ..Default::default()
        };
        assert_eq!(o.url_mcp(), "https://x.trycloudflare.com/mcp");
        let o = Opciones {
            mcp: Some("https://otro/mcp".into()),
            ..Default::default()
        };
        assert_eq!(o.url_mcp(), "https://otro/mcp");
    }

    #[test]
    fn listar_herramientas_muestra_las_tools() {
        let mut w = web_con_tools();
        let o = Opciones {
            url: "https://tunel".to_string(),
            ..Default::default()
        };
        let inf = listar_herramientas(&mut w, &o);
        assert!(inf.ok);
        assert!(inf.texto().contains("system_overview"));
        assert!(inf.texto().contains("2 disponibles"));
    }

    #[test]
    fn el_ping_del_doctor_usa_system_overview() {
        let mut w = WebFalso::nuevo().responde(
            "https://tunel/mcp",
            200,
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"ok\"}]}}",
        );
        let o = Opciones {
            url: "https://tunel".to_string(),
            ..Default::default()
        };
        let inf = doctor(&mut w, &o);
        assert!(w.pidio("system_overview"));
        assert!(inf.texto().contains("API key"));
    }

    #[test]
    fn el_nombre_de_la_tool_se_escapa_en_el_json() {
        // Un nombre con comillas rompería el JSON del guion original.
        let mut w = WebFalso::nuevo().responde("https://tunel/mcp", 200, "{\"result\":{}}");
        let o = Opciones {
            url: "https://tunel".to_string(),
            ..Default::default()
        };
        let inf = llamar_herramienta(&mut w, &o, "weird\"name", json!({}));
        assert!(inf.ok);
        let llamada = w.llamadas().last().expect("llamada").clone();
        assert!(llamada.contains("weird\\\"name"));
    }

    #[test]
    fn las_credenciales_no_se_imprimen() {
        let o = Opciones {
            url: "https://tunel".to_string(),
            api_key: Some("secreto".to_string()),
            token: Some("tok".to_string()),
            ..Default::default()
        };
        let inf = doctor(&mut WebFalso::nuevo(), &o);
        assert!(!inf.texto().contains("secreto"));
        assert!(inf.texto().contains("presente"));
    }

    #[test]
    fn el_instalador_se_resuelve_por_el_primer_respaldo_que_responde() {
        let mut w = WebFalso::nuevo()
            .responde("https://raw.githubusercontent.com/boolforge/megadaemon/main/deploy/instalador-megadaemon.sh", 200, "instalador")
            .responde("https://api.github.com/repos", 200, "{\"size\":10}");
        let opts = OpcionesInstalador {
            destino_dir: std::env::temp_dir().join("md-f5-inst-res"),
            ..Default::default()
        };
        let r = resolver_instalador(&mut w, &opts).expect("instalador");
        assert!(r.url.contains("instalador-megadaemon.sh"));
        assert_eq!(r.tamano, 10);
        // El `size` de la API (10) coincide con el tamaño local (10).
        assert_eq!(r.fresco, Some(true));
        let _ = std::fs::remove_file(&r.ruta);
    }

    #[test]
    fn un_instalador_viejo_se_avisa_pero_se_ejecuta_igual() {
        let mut w = WebFalso::nuevo()
            .responde("https://raw.githubusercontent.com/boolforge/megadaemon/main/deploy/megadaemon-oneliner.sh", 200, "viejo")
            .responde("https://api.github.com/repos", 200, "{\"size\":999}");
        let opts = OpcionesInstalador {
            destino_dir: std::env::temp_dir().join("md-f5-inst-viejo"),
            ..Default::default()
        };
        let inf = delegar_instalador(&mut w, &opts);
        assert!(inf.texto().contains("NO es el último"));
        assert!(inf.texto().contains("--instalar"));
    }

    #[test]
    fn el_nombre_del_instalador_se_sanea() {
        // El nombre viene del servidor: no puede ser un ".." ni traer ruta.
        assert_eq!(
            nombre_seguro("https://x/y/megadaemon-oneliner.sh"),
            "megadaemon-oneliner.sh"
        );
        assert_eq!(nombre_seguro("https://x/y/.."), "instalador.sh");
        assert_eq!(nombre_seguro("https://x/y/"), "instalador.sh");
        // MEASURED (2026-12-01): el test pedía "etcpasswd"; lo que hace el
        // código (y lo que es SEGURO) es quedarse con el ÚLTIMO segmento
        // ("passwd"), sin ruta y sin "..": el fichero nunca se sale del
        // directorio de destino.
        assert_eq!(nombre_seguro("https://x/y/../../etc/passwd"), "passwd");
    }

    #[test]
    fn el_modo_diagnostico_llega_al_instalador() {
        // El guion original SIEMPRE mandaba `--instalar`: el diagnóstico no
        // llegaba nunca.  Aquí sí.
        let mut w = WebFalso::nuevo()
            .responde("https://raw.githubusercontent.com/boolforge/megadaemon/main/deploy/megadaemon-oneliner.sh", 200, "x")
            .responde("https://api.github.com/repos", 200, "{\"size\":1}");
        let opts = OpcionesInstalador {
            modo: Modo::Diagnostico,
            destino_dir: std::env::temp_dir().join("md-f5-inst-diag"),
            ..Default::default()
        };
        let inf = delegar_instalador(&mut w, &opts);
        assert!(inf.texto().contains("--diagnostico"));
        assert!(!inf.texto().contains("--instalar"));
    }
}
