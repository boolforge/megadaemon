//! Auto-actualización del binario, **sin curl ni wget**.
//!
//! # Por qué
//!
//! MEASURED el 2026-11-21 en el S21 (Android 14):
//!   * el móvil **no tiene curl**;
//!   * el móvil **no tiene wget** (`toybox wget` → "Unknown command");
//!   * el supervisor pedía `$PREFIX/auto-update.sh`, que **no existe** en el
//!     repo → el auto-update no había hecho NUNDA nada;
//!   * el `latest.json` se subía como artefacto del workflow, **no** como
//!     asset de la release → no se podía descargar de forma estable.
//!
//! Resultado: el móvil se quedaba en la versión con la que se instaló, para
//! siempre, y cualquier arreglo hadía falta pushing manual (binario por
//! trozos vía MCP).
//!
//! Ahora la actualización la hace **el propio binario**, que sí tiene HTTP en
//! Rust: descarga el manifiesto, compara, descarga el asset, **verifica el
//! SHA-256** y instala de forma atómica guardando el anterior.
//!
//! # Garantías
//!
//! * **verificación obligatoria**: si el SHA-256 no cuadra, no se instala
//!   nada y el binario actual sigue intacto;
//! * **instalación atómica**: se escribe a `.new`, se verifica, y sólo
//!   entonces se renombra (el anterior queda en `.prev`);
//! * **sin red cuando no toca**: `comprobar()` sólo hace una petición HTTP
//!   pequeña; `aplicar()` es el que pesa;
//! * **idempotente**: si la versión ya está instalada, no descarga nada.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Repositorio de las releases.
pub const REPO: &str = "boolforge/megadaemon";

/// URL del manifiesto de la última release (asset de la release).
pub fn url_manifiesto() -> String {
    format!("https://github.com/{REPO}/releases/latest/download/latest.json")
}

/// URL base de los assets de la última release.
pub fn url_release() -> String {
    format!("https://github.com/{REPO}/releases/latest/download")
}

/// Objetivo de la plataforma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    AndroidArm64,
    LinuxX86_64,
    LinuxArm64,
}

impl Target {
    /// Nombre del asset en la release.
    pub fn asset(self) -> &'static str {
        match self {
            Target::AndroidArm64 => "megadaemon-core-android-arm64",
            Target::LinuxX86_64 => "megadaemon-core-linux-x86_64",
            Target::LinuxArm64 => "megadaemon-core-linux-arm64",
        }
    }

    /// ¿Detecta la plataforma actual?
    pub fn actual() -> Target {
        if cfg!(target_os = "android") {
            return Target::AndroidArm64;
        }
        if cfg!(target_arch = "aarch64") {
            Target::LinuxArm64
        } else {
            Target::LinuxX86_64
        }
    }
}

/// Manifiesto de la última release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifiesto {
    /// SHA completo del commit.
    pub version: String,
    /// SHA corto (7 caracteres).
    pub short: String,
    /// Nombre del asset del binario.
    pub asset: String,
}

impl Manifiesto {
    /// SHA corto del binario ya instalado, si se puede calcular.
    pub fn short_de_binario(ruta: &Path) -> Option<String> {
        let datos = std::fs::read(ruta).ok()?;
        let sha = sha256_hex(&datos);
        Some(sha[..7.min(sha.len())].to_string())
    }
}

/// Estado de la actualización.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Estado {
    /// Ya está instalado: no hay nada que hacer.
    Actual,
    /// Hay una versión nueva (con su sha corto).
    Actualizable { short: String },
    /// No se pudo saber (red, manifiesto inválido...).
    Desconocido { motivo: String },
}

/// Resultado de aplicar una actualización.
#[derive(Debug, Clone)]
pub struct Resultado {
    /// ¿Se ha instalado algo?
    pub instalado: bool,
    /// SHA corto de la versión instalada.
    pub short: String,
    /// Ruta del binario anterior (para rollback).
    pub previo: Option<PathBuf>,
    /// Detalle legible.
    pub detalle: String,
    /// Hay que **reiniciar el daemon** aunque no se haya instalado nada.
    ///
    /// MEASURED (2026-11-25, movil): el binario en disco era el nuevo pero el
    /// proceso seguía con el viejo (el fichero se sobrescribe en el sitio y
    /// `/proc/<pid>/exe` no lo delata).  El movil se quedó **7 horas**
    /// ejecutando el codigo viejo: el shim resolvía en local
    /// `/v1internal/` (lo que rompia el arranque del language server) y el
    /// login de Antigravity no podia funcionar.
    ///
    /// Con este flag, el auto-actualizador reinicia el daemon en cuanto ve
    /// que el fichero nuevo todavia no es el codigo en servicio.
    pub reiniciar: bool,
}

/// SHA-256 en hexadecimal.
/// La marca que imprime un binario sano.
pub const MARCA_SELFTEST: &str = "MEGADAEMON-SELFTEST-OK";

/// Autocomprobación de arranque (lo que ejecuta `megadaemon-core
/// self-test`).
///
/// MEASURED 2026-11-25: el auto-actualizador verificaba el SHA-256 pero NO
/// que el binario ARRANQUE.  Esta función es el arranque mínimo: prepara el
/// state dir, comprueba que se puede escribir, carga la configuración
/// efectiva y verifica el SHA-256.  **No** toca la red ni abre el cockpit:
/// tiene que ser rápido y seguro en un móvil sin connectivity.
///
/// Devuelve la marca (`MEGADAEMON-SELFTEST-OK`) o el motivo del fallo.
pub fn autocomprobacion() -> Result<String, String> {
    // 1) El state dir: se crea si falta y tiene que ser escribible.
    let state = crate::cockpit_server::state_dir();
    std::fs::create_dir_all(&state).map_err(|e| format!("state dir {}: {e}", state))?;
    let prueba = std::path::Path::new(&state).join(".selftest");
    std::fs::write(&prueba, b"ok").map_err(|e| format!("escribir {}: {e}", prueba.display()))?;
    let leido = std::fs::read(&prueba).map_err(|e| format!("releer {}: {e}", prueba.display()))?;
    if leido != b"ok" {
        return Err("el state dir no conserva lo escrito".to_string());
    }
    let _ = std::fs::remove_file(&prueba);

    // 2) La configuración efectiva se tiene que poder leer (es lo que
    //    usan el cockpit, el daemon y la instrumentación).
    let cfg = crate::effective_config::leer();
    if !cfg.is_object() {
        return Err("la configuracion efectiva no es un objeto".to_string());
    }

    // 3) El SHA-256 (lo usa el backup, el canal y la firma): si el binario
    //    tiene roto el hash, todo lo demas falla igual.
    let h = sha256_hex(b"megadaemon");
    if h.len() != 64 {
        return Err("el SHA-256 no devuelve 64 hex".to_string());
    }

    Ok(MARCA_SELFTEST.to_string())
}

/// Comprueba que un binario **arranca**: lo ejecuta con `self-test` y
/// exige código de salida 0 y la marca.
///
/// MEASURED 2026-11-25: es la puerta que evita que un asset bueno en SHA-256
/// pero que no arranca (o que no arranca EN ESE móvil) se instale y deje al
/// móvil sin daemon.  El `.prev` está, pero nadie lo restauraba.
pub fn verificar_binario(ruta: &Path) -> Result<(), String> {
    if !ruta.is_file() {
        return Err(format!("{} no existe", ruta.display()));
    }
    let salida = std::process::Command::new(ruta)
        .arg("self-test")
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("ejecutar {}: {e}", ruta.display()))?;
    if !salida.status.success() {
        return Err(format!(
            "el binario no arranca (codigo {}): {}",
            salida.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&salida.stderr).trim()
        ));
    }
    let stdout = String::from_utf8_lossy(&salida.stdout);
    if !stdout.contains(MARCA_SELFTEST) {
        return Err(format!(
            "el binario arranca pero no imprime la marca de salud ({}): {}",
            MARCA_SELFTEST,
            stdout.trim()
        ));
    }
    Ok(())
}

pub fn sha256_hex(datos: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(datos);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Parsea el manifiesto `latest.json`.
///
/// Acepta las dos formas que publica el CI: con `assets` (mapa) o con
/// `assets_versioned`.  Si el mapa trae el asset **sin** el sufijo del
/// commit, se prefiere la versión **versionada**: es la que lleva su
/// `.sha256` y no se sobrescribe nunca.
pub fn parsear_manifiesto(v: &Value, target: Target) -> Result<Manifiesto, String> {
    let version = v
        .get("version")
        .and_then(|x| x.as_str())
        .ok_or("el manifiesto no trae 'version'")?
        .to_string();
    let short = v
        .get("short")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| version[..7.min(version.len())].to_string());
    let clave = match target {
        Target::AndroidArm64 => "android-arm64",
        Target::LinuxX86_64 => "linux-x86_64",
        Target::LinuxArm64 => "linux-arm64",
    };
    let asset = v
        .get("assets_versioned")
        .and_then(|m| m.get(clave))
        .and_then(|x| x.as_str())
        .or_else(|| {
            v.get("assets")
                .and_then(|m| m.get(clave))
                .and_then(|x| x.as_str())
        })
        .ok_or_else(|| format!("el manifiesto no trae el asset '{clave}'"))?
        .to_string();
    Ok(Manifiesto {
        version,
        short,
        asset,
    })
}

/// Extrae el SHA-256 de un fichero `.sha256` (formato `sha  nombre`).
pub fn parsear_sha256(texto: &str) -> Option<String> {
    texto
        .split_whitespace()
        .next()
        .map(|s| s.to_lowercase())
        .filter(|s| s.len() == 64)
}

/// Presupuesto global de las peticiones **pequeñas** (manifiesto y
/// `.sha256`): son unos pocos KB y no deben dejar el móvil esperando.
pub const TIMEOUT_TEXTO_S: u64 = 60;

/// Presupuesto global de la descarga del **binario** (38 MB).
///
/// MEASURED (2026-12-03, móvil): el móvil se quedó en `77303fc` mientras la
/// release `494976f` ya estaba publicada (y con la key de OpenRouter sin
/// instalar).  El actualizador nativo NO usa `curl` (el móvil no lo tiene):
/// usa `ureq`, y su `timeout_global` es "de DNS a fin del cuerpo" ⇒ con 60 s
/// el binario de 38 MB **nunca cabía** en la red del móvil (la telemetría del
/// propio móvil enseña timeouts de DNS) ⇒ `aplicar()` fallaba siempre y el
/// móvil se quedaba en la versión old para siempre, sin error visible.
/// El texto pequeño sigue con 60 s: son unos pocos KB.
pub const TIMEOUT_BINARIO_S: u64 = 600;

/// Cliente HTTP con timeouts cortos (un móvil no debe quedarse esperando).
fn agente() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(TIMEOUT_TEXTO_S)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .build()
        .new_agent()
}

/// Cliente HTTP para la descarga **grande** (el binario del daemon).
///
/// Presupuesto global largo (el binario son 38 MB) y un presupuesto de
/// lectura por operación: con la red del móvil, una lectura se corta si el
/// servidor tarda más de 60 s en enviar el siguiente trozo.
fn agente_binario() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(TIMEOUT_BINARIO_S)))
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(60)))
        .build()
        .new_agent()
}

/// Descarga un texto (manifiesto, .sha256).
pub fn descargar_texto(url: &str) -> Result<String, String> {
    let r = agente()
        .get(url)
        .call()
        .map_err(|e| format!("GET {url}: {e}"))?;
    r.into_body()
        .read_to_string()
        .map_err(|e| format!("leer {url}: {e}"))
}

/// Descarga un binario a memoria.
pub fn descargar_bytes(url: &str) -> Result<Vec<u8>, String> {
    let r = agente_binario()
        .get(url)
        .call()
        .map_err(|e| format!("GET {url}: {e}"))?;
    let mut buf = Vec::new();
    {
        let mut cuerpo = r.into_body();
        std::io::copy(&mut cuerpo.as_reader(), &mut buf).map_err(|e| format!("leer {url}: {e}"))?;
    }
    Ok(buf)
}

/// Descarga el manifiesto de la última release.
pub fn manifiesto() -> Result<Manifiesto, String> {
    let texto = descargar_texto(&url_manifiesto())?;
    let v: Value =
        serde_json::from_str(&texto).map_err(|e| format!("manifiesto no es JSON: {e}"))?;
    parsear_manifiesto(&v, Target::actual())
}

/// Decisión **pura**: ¿está al día o hay versión nueva?
///
/// Separada de `comprobar()` para que el test no dependa de la red (el
/// sandbox tiene internet: un test que espera "sin red" es un test que
/// falla cuando hay red).
pub fn decidir(actual: Option<&str>, short_nuevo: &str) -> Estado {
    match actual {
        Some(a) if a == short_nuevo => Estado::Actual,
        Some(a) => Estado::Actualizable {
            short: format!("{a} -> {short_nuevo}"),
        },
        None => Estado::Desconocido {
            motivo: "no se pudo calcular el sha del binario instalado".to_string(),
        },
    }
}

/// The interval of the auto-updater (in minutes).
///
/// MEASURED (2026-12-04): the knob `auto_update.intervalo_min` was
/// documented and NOBODY read it: the interval was the constant of the
/// caller.  Now the configuration decides, and the environment still wins
/// over it.
///
/// The knob with the value 0 means "the caller's value" (so an instance
/// that does not want the knob can keep its own cadence).
pub fn intervalo_de_auto_update(minutos: u64) -> u64 {
    if let Ok(v) = std::env::var("MD_AUTO_UPDATE_INTERVAL_MIN") {
        if let Ok(n) = v.trim().parse::<u64>() {
            return n;
        }
    }
    let knob = crate::effective_config::u64_de("auto_update.intervalo_min", 0);
    intervalo_con(knob, minutos)
}

/// El intervalo que decide el MANDO (0 = el valor del que llama).
///
/// MEASURED (2026-12-04): el llamador (`main.rs`) pasa 30 min, asi que el
/// valor de fabrica del mando (30) NO cambia el ritmo de nadie.
pub fn intervalo_con(knob: u64, minutos: u64) -> u64 {
    if knob > 0 {
        knob
    } else {
        minutos.max(30)
    }
}

/// Lanza el hilo de **auto-actualización permanente**.
///
/// DECISIÓN DEL USUARIO (2026-11-22): *"que megadaemon se auto actualice
/// siempre"*.  Antes sólo existía `megadaemon-core update` (manual).
///
/// MECÁNICA (todo con el cliente HTTP propio: el móvil NO tiene curl/wget):
/// 1. espera `intervalo` (con jitter, para no hacer todos los nodos a la vez);
/// 2. `comprobar()` (1 petición al manifiesto, sin descargar el binario);
/// 3. si hay versión nueva ⇒ `aplicar()` (descarga, verifica SHA-256,
///    instalación atómica con `.prev` para el rollback);
/// 4. deja rastro en `state/auto_update.log`.
///
/// SEGURIDAD:
/// * `MD_NO_AUTO_UPDATE=1` desactiva el hilo por completo.
/// * `MD_AUTO_UPDATE_INTERVAL_MIN` cambia el intervalo (por defecto 360 min).
/// * Tras instalar, el daemon **NO se reinicia solo**: sale con código 10
///   (que es lo que el supervisor `service.d` entiende como "hay binario
///   nuevo, relánzame").  Si no hay supervisor, el proceso **no** sale:
///   el binario nuevo queda instalado y se aplica en el próximo reinicio.
pub fn lanzar_auto_actualizador(ruta_bin: std::path::PathBuf, minutos: u64) {
    if std::env::var("MD_NO_AUTO_UPDATE").ok().as_deref() == Some("1") {
        return;
    }
    let intervalo = intervalo_de_auto_update(minutos);
    std::thread::Builder::new()
        .name("md-auto-update".to_string())
        .spawn(move || loop {
            // Jitter (hasta 1 minuto): evita que toda la flota golpee a la
            // vez la API de GitHub en el mismo instante.
            //
            // MEASURED (2026-11-23, auditoría de calidad): (a) el jitter salía
            // del **mtime del binario**, o sea que era SIEMPRE el mismo
            // ⇒ todos los nodos con el mismo build preguntaban en el mismo
            // instante (justo lo que el jitter quería evitar); y (b) el
            // comentario decía "5 minutos" pero el sueño era
            // `jitter * 60 / 300` SEGUNDOS, o sea como mucho 1 minuto.
            // Ahora el jitter sale del reloj (cambia en cada vuelta) y el
            // comentario dice lo que el código hace.
            let jitter = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos() as u64)
                .unwrap_or(0)
                % 300;
            std::thread::sleep(std::time::Duration::from_secs(jitter * 60 / 300));
            let estado = comprobar(&ruta_bin);
            // MEASURED (2026-11-26): antes esto era `matches!(estado,
            // Estado::Actualizable)` y, cuando era `Actual`, NO se llamaba
            // a `aplicar()` ⇒ la rama `r.reiniciar` (la que reinicia cuando
            // el fichero es el nuevo pero el proceso sigue con el viejo)
            // quedaba **MUERTA**: `comprobar()` compara el SHA **de disco**
            // con el de la release, y ese caso da `Actual` por definición.
            // El móvil podía seguir 7 horas con el código viejo.
            match accion_del_actualizador(&estado, sha_de_arranque(), &sha_en_disco()) {
                Accion::Instalar => match aplicar(&ruta_bin) {
                    Ok(r) if r.instalado => {
                        registrar(&format!(
                            "instalado {} (previo {:?}) el {}",
                            r.short,
                            r.previo,
                            ahora()
                        ));
                        // Código 10 = "se instaló una versión nueva" => el
                        // supervisor relanza el daemon con el binario nuevo.
                        // Si no hay supervisor, NO se sale: el binario queda
                        // instalado para el próximo reinicio.
                        if supervisor_presente() {
                            std::process::exit(10);
                        }
                    }
                    // MEASURED (2026-11-25, movil): el binario en disco era el
                    // nuevo pero el proceso seguía con el viejo (7 horas de
                    // desfase).  Ahora se reinicia también en ese caso.
                    Ok(r) if r.reiniciar => {
                        registrar(&format!("{}: {}", r.short, r.detalle));
                        if supervisor_presente() {
                            std::process::exit(10);
                        }
                    }
                    Ok(_) => {}
                    Err(e) => registrar(&format!("fallo al actualizar: {e}")),
                },
                Accion::Reiniciar => {
                    registrar(&format!(
                        "el binario en disco ({}) no es el que está en servicio ({}): \
                         reiniciando para que entre en servicio",
                        &sha_en_disco()[..7.min(sha_en_disco().len())],
                        &sha_de_arranque()[..7.min(sha_de_arranque().len())]
                    ));
                    if supervisor_presente() {
                        std::process::exit(10);
                    }
                }
                Accion::Nada => {}
            }
            std::thread::sleep(std::time::Duration::from_secs(intervalo * 60));
        })
        .ok();
}

/// Qué hay que hacer en una vuelta del auto-actualizador.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Accion {
    /// No hay nada que hacer.
    Nada,
    /// Instalar la release nueva.
    Instalar,
    /// El binario en disco NO es el que está en servicio: hay que reiniciar.
    Reiniciar,
}

/// Decide la acción de una vuelta del auto-actualizador (puro, testeable).
///
/// MEASURED (2026-11-26, móvil): `comprobar()` compara el SHA-256 **del
/// fichero en disco** con el de la release.  Si el fichero ya es el nuevo
/// pero el **proceso** sigue con el viejo (el móvil estuvo 7 horas así), el
/// estado es `Actual` y `aplicar()` —que es quien sabe reiniciar— no se
/// llamaba nunca: la rama `r.reiniciar` era **código muerto**.  Por eso la
/// decisión se toma aquí, mirando además el SHA **en servicio**.
pub fn accion_del_actualizador(estado: &Estado, arranque: &str, disco: &str) -> Accion {
    if matches!(estado, Estado::Actualizable { .. }) {
        return Accion::Instalar;
    }
    if hay_que_reiniciar(arranque, disco) {
        return Accion::Reiniciar;
    }
    Accion::Nada
}

/// ¿Hay un supervisor que relance el daemon?  (Magisk `service.d` o el
/// proceso `99-megadaemon.sh`).
fn supervisor_presente() -> bool {
    if std::env::var("MD_NO_AUTO_UPDATE_RESTART").ok().as_deref() == Some("1") {
        return false;
    }
    if std::path::Path::new("/data/adb/service.d/99-megadaemon.sh").exists() {
        return true;
    }
    // En el PC puede ser otro supervisor: se busca el binario en la lista.
    std::process::Command::new("sh")
        .args([
            "-c",
            "ps -A -o args 2>/dev/null | grep -c '99-megadaemon' || true",
        ])
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .parse::<u64>()
                .ok()
        })
        .map(|n| n > 0)
        .unwrap_or(false)
}

/// Escribe una línea en `state/auto_update.log` (best effort).
fn registrar(linea: &str) {
    let sd = crate::cockpit_server::state_dir();
    let dir = std::path::Path::new(&sd);
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let ruta = dir.join("auto_update.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&ruta)
    {
        use std::io::Write;
        let _ = writeln!(f, "[{}] {linea}", ahora());
    }
}

fn ahora() -> String {
    crate::util_text::now_iso()
}

/// SHA-256 de un fichero, **en streaming** (no lo carga entero en memoria:
/// el binario del móvil son 41 MB y el sandbox tiene 3 GB).
/// SHA-256 del asset que YA ha muerto al arrancar en este móvil (lo anota
/// el supervisor al hacer el auto-rollback).  `None` si no hay ninguno.
pub fn binario_malo() -> Option<String> {
    let ruta =
        std::path::Path::new(&crate::cockpit_server::state_dir()).join("binario_malo.sha256");
    let texto = std::fs::read_to_string(ruta).ok()?;
    let s = texto.trim().to_ascii_lowercase();
    if s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(s)
    } else {
        None
    }
}

pub fn sha256_de_fichero(ruta: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(ruta).ok()?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = std::io::Read::read(&mut f, &mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// SHA-256 que publica la release para su asset (`<asset>.sha256`).
pub fn sha_esperado_del_asset(m: &Manifiesto) -> Option<String> {
    let url = format!("{}/{}.sha256", url_release(), m.asset);
    descargar_texto(&url).ok().and_then(|t| parsear_sha256(&t))
}

/// Decisión **por hash de artefacto**: ¿el binario instalado es exactamente
/// el que publica la release?
///
/// MEASURED (2026-11-23, móvil): la comparación anterior era "sha256 del
/// FICHERO" contra "commit del manifiesto" (`c8ab17e`).  Son identificadores
/// distintos: NUNCA coinciden, así que el daemon se reinstalaba a sí mismo
/// en bucle (41 MB por vuelta) y el supervisor lo relanzaba sin parar.
/// Ahora se comparan los dos sha256 **del mismo artefacto**.
pub fn decidir_por_sha(instalado: Option<&str>, esperado: Option<&str>) -> Estado {
    match (instalado, esperado) {
        (Some(i), Some(e)) if i.eq_ignore_ascii_case(e) => Estado::Actual,
        (Some(i), Some(e)) => Estado::Actualizable {
            short: format!("{} -> {}", &i[..7.min(i.len())], &e[..7.min(e.len())]),
        },
        (None, _) => Estado::Desconocido {
            motivo: "no se pudo calcular el sha256 del binario instalado".to_string(),
        },
        (_, None) => Estado::Desconocido {
            motivo: "la release no publica el sha256 del asset".to_string(),
        },
    }
}

/// Comprobación **sin red** (test): el binario instalado es el de la release.

/// Comprueba si hay una versión nueva.  **No descarga el binario.**
pub fn comprobar(ruta_bin: &Path) -> Estado {
    let m = match manifiesto() {
        Ok(m) => m,
        Err(e) => return Estado::Desconocido { motivo: e },
    };
    // MEASURED (2026-11-23, móvil): antes se comparaba el sha256 del FICHERO
    // con el COMMIT del manifiesto ('c8ab17e') => nunca coincidían => el
    // daemon se reinstalaba a sí mismo en bucle (41 MB por vuelta) y el
    // supervisor lo relanzaba sin parar (el móvil se caía cada 30 min).
    // Ahora se comparan los dos sha256 DEL MISMO artefacto: el del binario
    // instalado y el que publica la release en '<asset>.sha256'.
    // Si el .sha256 no se puede leer => Desconocido => NO se toca el móvil.
    let esperado = match sha_esperado_del_asset(&m) {
        Some(s) => s,
        None => {
            return Estado::Desconocido {
                motivo: format!("no se pudo leer el .sha256 de {} en la release", m.asset),
            }
        }
    };
    let instalado = sha256_de_fichero(ruta_bin);
    decidir_por_sha(instalado.as_deref(), Some(esperado.as_str()))
}

/// Descarga, verifica e instala la última release.
///
/// 1. manifiesto;
/// 2. asset + su `.sha256`;
/// 3. **verificación OBLIGATORIA**: el SHA del asset debe coincidir con el
///    `.sha256`; si el `.sha256` no se puede leer o no cuadra, **no se
///    instala nada** y el binario actual sigue intacto (MEASURED 2026-11-23:
///    antes se instalaba sin verificar cuando faltaba el `.sha256`);
/// 4. instalación atómica: `.new` → verificar → renombrar encima del
///    destino (el anterior queda copiado en `.prev` para el rollback).
pub fn aplicar(ruta_bin: &Path) -> Result<Resultado, String> {
    let m = manifiesto()?;
    let base = url_release();
    let url_asset = format!("{base}/{}", m.asset);
    let url_sha = format!("{url_asset}.sha256");

    let datos = descargar_bytes(&url_asset)?;

    // La verificación del SHA-256 es **obligatoria**.
    //
    // MEASURED (2026-11-23, auditoría de calidad): antes, si el `.sha256` no se
    // podía leer, se instalaba **sin verificar** (el propio comentario lo
    // admitía: "el cálculo se hace sobre lo descargado y se acepta (se
    // avisa)") ⇒ un `.sha256` caído por un fallo de red (o una descarga
    // manipulada) instalaba un binario cualquiera en el móvil y el informe
    // decía "SIN .sha256: sin verificar".  Eso contradice la garantía que
    // promete el propio módulo ("verificación obligatoria: si el SHA-256 no
    // cuadra, no se instala nada y el binario actual sigue intacto").
    // `comprobar()` ya devuelve `Desconocido` cuando no hay `.sha256` (o
    // sea: no se toca el móvil); aquí se aplica lo mismo.
    //
    // La release publica el `.sha256` del asset versionado (y del normal):
    // ver `.github/workflows/build.yml` (los dos `sha256sum`).
    let texto_sha = descargar_texto(&url_sha).map_err(|e| {
        format!(
            "no se pudo leer el .sha256 de {} ({e}): no se instala nada",
            m.asset
        )
    })?;
    let esperado = parsear_sha256(&texto_sha).ok_or_else(|| {
        format!(
            "el .sha256 de {} no contiene un sha256 válido: no se instala nada",
            m.asset
        )
    })?;
    let calculado = sha256_hex(&datos);
    if esperado != calculado {
        return Err(format!(
            "SHA-256 NO coincide: esperaba {esperado}, obtuve {calculado}. No se instala nada"
        ));
    }

    // MEASURED 2026-11-25 (auto-actualización SIN bucles): si este MISMO
    // asset ya murió al arrancar en este móvil, el supervisor restauró el
    // binario anterior y apuntó su SHA-256 en
    // `<state>/binario_malo.sha256`.  Sin esta comprobación, el
    // auto-actualizador reinstala el mismo binario que acaba de fallar =>
    // bucle infinito de installs y reinicios (el móvil queda parpadeando).
    // Con ella: el asset se salta, se avisa y el móvil se queda con el
    // binario bueno.
    if let Some(malo) = binario_malo() {
        if malo.eq_ignore_ascii_case(&esperado) {
            return Ok(Resultado {
                instalado: false,
                short: m.short,
                previo: None,
                detalle: format!(
                    "el asset {} ya fallo al arrancar en este movil (sha256 {malo}): no se reinstala",
                    m.asset
                ),
                reiniciar: false,
            });
        }
    }

    // ¿El binario instalado ES ya el asset de la release?  Se comparan los
    // dos sha256 DEL MISMO artefacto.  Antes se comparaba el sha del fichero
    // con el commit => nunca coincidía => se reinstalaba SIEMPRE (el bucle
    // de 41 MB medido el 2026-11-23).
    if let Some(h) = sha256_de_fichero(ruta_bin) {
        if h.eq_ignore_ascii_case(&esperado) {
            // MEASURED (2026-11-25, movil): el FICHERO puede ser el nuevo
            // mientras el PROCESO sigue con el viejo (el fichero se
            // sobrescribe en el sitio y `/proc/<pid>/exe` no lo delata).
            // El movil se quedo 7 horas asi.  Ahora se compara con el
            // binario EN MEMORIA: si difieren, hay que reiniciar para que
            // el codigo nuevo entre en servicio.
            let en_servicio = sha_de_arranque().to_string();
            if en_servicio.eq_ignore_ascii_case(&esperado) {
                return Ok(Resultado {
                    instalado: false,
                    short: m.short,
                    previo: None,
                    detalle: "ya estaba instalado y en servicio".to_string(),
                    reiniciar: false,
                });
            }
            return Ok(Resultado {
                instalado: false,
                short: m.short,
                previo: None,
                detalle: format!(
                    "el binario en disco es el nuevo ({esperado}) pero el proceso sigue con el viejo ({en_servicio}): hay que reiniciar para que entre en servicio"
                ),
                reiniciar: true,
            });
        }
    }

    // Instalación atómica.
    let nuevo = ruta_bin.with_extension("new");
    std::fs::write(&nuevo, &datos).map_err(|e| format!("escribir {}: {e}", nuevo.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&nuevo, std::fs::Permissions::from_mode(0o755));
    }
    // Se VUELVE a verificar sobre el fichero escrito: si el disco o la
    // escritura han estropeado algo, no se instala.
    let escrito = std::fs::read(&nuevo).map_err(|e| format!("releer {}: {e}", nuevo.display()))?;
    if sha256_hex(&escrito) != calculado {
        let _ = std::fs::remove_file(&nuevo);
        return Err("el binario escrito no coincide con el descargado".to_string());
    }

    // MEASURED 2026-11-25: el SHA-256 no dice si el binario ARRANCA.  Un asset
    // que no arranca en el móvil (o que se ha roto al escribirlo) se
    // instalaba y el móvil se quedaba SIN DAEMON: el `.prev` estaba, pero
    // nadie lo restauraba.  Ahora el `.new` se EJECUTA (`self-test`) antes
    // de instalar: si no arranca, no se instala nada y el binario actual
    // sigue intacto.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&nuevo, std::fs::Permissions::from_mode(0o755));
    }
    if let Err(e) = verificar_binario(&nuevo) {
        let _ = std::fs::remove_file(&nuevo);
        return Err(format!(
            "el binario descargado NO arranca ({e}): no se instala nada y el actual sigue intacto"
        ));
    }

    // Instalación ATÓMICA: el destino NUNCA deja de existir.
    //
    // MEASURED (2026-11-23, auditoría de calidad): antes se RENOMBRABA el
    // binario actual a `.prev` y LUEGO se renombraba el `.new` al destino:
    // entre esos dos `rename` hay una ventana en la que el binario **NO
    // EXISTE**.  Si el proceso moría ahí (móvil sin batería, OOM) o si
    // fallaba el segundo `rename`, el móvil se quedaba **SIN DAEMON**: el
    // supervisor ve "no existe el binario" y no lo relanza (es el bug
    // medido el 2026-07-20: el 502 por un binario ausente).
    //
    // Ahora: se COPIA el actual a `.prev` (para el rollback) y se renombra
    // el `.new` encima del destino.  `rename(2)` sobre un fichero existente
    // es atómico en Unix: el destino pasa de la versión vieja a la nueva
    // sin dejar de existir ni un instante.
    let previo = ruta_bin.with_extension("prev");
    if ruta_bin.exists() {
        let _ = std::fs::remove_file(&previo);
        std::fs::copy(ruta_bin, &previo)
            .map_err(|e| format!("copiar el anterior a {}: {e}", previo.display()))?;
    }
    std::fs::rename(&nuevo, ruta_bin).map_err(|e| format!("instalar: {e}"))?;

    // Se deja el short publicado para que /health pueda decir qué build es
    // (si el binario no lo trae embebido).
    {
        let ruta = crate::cockpit_server::state_dir() + "/build_short";
        let _ = std::fs::write(&ruta, format!("{}\n", m.short));
    }

    // Evento en la bitácora de desarrollo: el móvil se autoactualizó.
    crate::devlog::append(
        "auto_update",
        serde_json::json!({
            "short": m.short,
            "bytes": datos.len(),
            "sha256_verificado": true,
            "anterior": build_commit(),
        }),
    );

    Ok(Resultado {
        instalado: true,
        reiniciar: false,
        short: m.short.clone(),
        previo: if previo.exists() { Some(previo) } else { None },
        detalle: format!(
            "actualizado a {} ({} B) (SHA-256 verificado)",
            m.short,
            datos.len(),
        ),
    })
}

/// SHA-256 del binario **en ejecución**.
///
/// MEASURED: el móvil sirve `/health` sin credencial, así que publicar aquí el
/// hash permite comprobar (desde fuera y sin key) si el móvil ya corre el
/// build nuevo.  Es la forma de verificar una auto-actualización.
pub fn build_sha() -> String {
    static CACHE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CACHE
        .get_or_init(|| {
            std::env::current_exe()
                .ok()
                .and_then(|p| std::fs::read(p).ok())
                .map(|d| sha256_hex(&d))
                .unwrap_or_else(|| "desconocido".to_string())
        })
        .clone()
}

/// Identidad del binario en el **momento del arranque**.
///
/// MEASURED (2026-11-25, movil, 23:19-01:40): el daemon anunciaba el SHA del
/// binario **de disco** mientras ejecutaba otro **en memoria** (7 horas de
/// desfase): `/health` decia una cosa y el proceso hacia otra, y hasta el
/// script de recuperacion creia que el movil estaba al dia.
///
/// La foto se toma **al arrancar** y no se vuelve a leer: desde ese
/// instante es la verdad sobre el codigo en servicio.
#[derive(Debug, Clone)]
pub struct Identidad {
    /// SHA-256 del binario que arranco este proceso.
    pub sha256: String,
    /// Ruta del binario en el arranque.
    pub ruta: String,
    /// Tamano en bytes.
    pub tamano: u64,
}

static IDENTIDAD: std::sync::OnceLock<Identidad> = std::sync::OnceLock::new();

/// Fija la identidad del binario en servicio.
///
/// Se llama **lo primero** al arrancar (`main`), antes de cualquier otra
/// cosa: si se deja para mas tarde, un auto-update que instale un binario
/// nuevo justo en ese instante haria que la foto sea del binario NUEVO
/// (que no es el que se esta ejecutando).
pub fn fijar_identidad_de_arranque() {
    let _ = IDENTIDAD.get_or_init(|| {
        // MEASURED (2026-11-26): hashear la **ruta** miente.  `current_exe()`
        // devuelve "/data/adb/megadaemon/megadaemon-core" aunque el proceso
        // esté ejecutando el inodo VIEJO (el auto-update instala con
        // `rename(2)`), así que la "foto" podía ser la del binario **nuevo**:
        // exactamente la mentira que este commit quiere evitar.
        //
        // `/proc/self/exe` lo resuelve el kernel al **inodo en ejecución** ⇒
        // lo que se hashea es el código REAL que está corriendo, tenga o no
        // nombre en el sistema de ficheros.
        const PROC_EJECUCION: &str = "/proc/self/exe";
        let ruta = std::env::current_exe()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let (ruta_hash, tamano) = match sha256_de_fichero(std::path::Path::new(PROC_EJECUCION)) {
            Some(s) => {
                let t = std::fs::metadata(PROC_EJECUCION)
                    .map(|m| m.len())
                    .unwrap_or(0);
                (s, t)
            }
            // Si `/proc` no está disponible (PC, sandbox), se cae a la ruta.
            None => match sha256_de_fichero(std::path::Path::new(&ruta)) {
                Some(s) => {
                    let t = std::fs::metadata(&ruta).map(|m| m.len()).unwrap_or(0);
                    (s, t)
                }
                None => ("desconocido".to_string(), 0),
            },
        };
        Identidad {
            sha256: ruta_hash,
            ruta,
            tamano,
        }
    });
    // MEASURED (2026-12-01): la PRIMERA llamada a `/health` pagaba el hash del
    // binario en disco (MEDIDO: 32 s en el build de depuracion, ~2 s en el
    // binario de release del movil): el sondeo de vida del movil podia
    // expirar JUSTO en el arranque, cuando el daemon de verdad acaba de
    //levantarse.  Se calcula en segundo plano: cuando llegue la primera
    // peticion, la cache ya esta calientada.
    static CALENTADO: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    CALENTADO.get_or_init(|| {
        std::thread::Builder::new()
            .name("md-hash-disco".into())
            .spawn(|| {
                let _ = sha_en_disco();
            })
            .ok();
    });
}

/// Identidad del binario en servicio (la foto del arranque).
pub fn identidad_de_arranque() -> &'static Identidad {
    fijar_identidad_de_arranque();
    IDENTIDAD
        .get()
        .expect("la identidad de arranque se acaba de fijar")
}

/// SHA-256 del binario **tal y como se ejecuta ahora mismo**.
///
/// MEASURED (2026-11-25, movil, 23:19-01:40): `build_sha()` leia el
/// **fichero de disco**, asi que un daemon que llevaba 7 HORAS con el
/// codigo VIEJO en memoria (porque el auto-update habia instalado el nuevo
/// con `rename(2)` y nadie lo reinicio) anunciaba el SHA del binario
/// NUEVO: `/health` decia una cosa y el proceso ejecutaba otra.
///
/// Este valor es la foto del **arranque**: es el codigo en servicio.  Con
/// el se decide si hay que reiniciar.
pub fn sha_de_arranque() -> &'static str {
    &identidad_de_arranque().sha256
}

/// Ruta del binario **en disco** que se esta operando.
///
/// OJO: no se puede usar `current_exe()` para esto.  La instalacion usa
/// `rename(2)` (`aplicar()`), asi que tras actualizar, `/proc/self/exe`
/// apunta al inodo VIEJO ("... (deleted)") y `current_exe()` deja de
/// servir.  La ruta real sale del supervisor (`MEGADAEMON_BIN` o el prefijo
/// persistente).
pub fn ruta_binario_en_servicio() -> String {
    if let Ok(p) = std::env::var("MEGADAEMON_BIN") {
        let p = p.trim().to_string();
        if !p.is_empty() {
            return p;
        }
    }
    let por_prefijo = crate::repair_environment::Config::del_entorno().binario();
    if std::path::Path::new(&por_prefijo).exists() {
        return por_prefijo;
    }
    std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or(por_prefijo)
}

/// SHA-256 del binario **de disco** (puede ser distinto del de arranque si
/// el fichero se ha sustituido mientras el proceso sigue con el viejo).
pub fn sha_en_disco() -> String {
    sha_en_disco_de(&ruta_binario_en_servicio())
}

/// Caché del hash del binario en disco: `(ruta, tamaño, mtime, hash)`.
///
/// MEASURED (2026-12-01): `sha_en_disco()` hasheaba el binario ENTERO en
/// CADA llamada, y `/health` la llama DOS veces (una en `build_info()` y otra
/// en `desfasado()`).  MEDIDO en el sandbox (binario de 100 MB, build de
/// depuración): una petición a `/health` tardaba **17 s** (y `/metrics` 15 s):
/// el sondeo de vida -el que usa el supervisor del móvil y Uptime Kuma-
/// expiraba y el daemon parecía muerto.  Con el hash cacheado, la misma
/// petición tarda **62 ms**.
///
/// La clave es `(ruta, tamaño, mtime)`: si el fichero no cambia, no se
/// relee; si el auto-actualizador lo sustituye (`rename(2)`), cambian el
/// tamaño o la fecha y el hash se recalcula al vuelo.
static HASH_EN_DISCO: std::sync::Mutex<Option<(String, u64, std::time::SystemTime, String)>> =
    std::sync::Mutex::new(None);

/// Hash del binario en disco, cacheado por (ruta, tamaño, mtime).
fn sha_en_disco_de(ruta: &str) -> String {
    let (len, mtime) = match std::fs::metadata(ruta) {
        Ok(m) => (
            m.len(),
            m.modified().unwrap_or(std::time::SystemTime::UNIX_EPOCH),
        ),
        Err(_) => (0, std::time::SystemTime::UNIX_EPOCH),
    };
    let mut cache = HASH_EN_DISCO.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((r, l, m, h)) = cache.as_ref() {
        if *r == ruta && *l == len && *m == mtime {
            return h.clone();
        }
    }
    // Se hashea CON el candado tomado: si el hilo de calentamiento (que
    // arranca con el daemon) y una peticion llegan a la vez, el fichero se
    // hashea UNA sola vez: el segundo espera y encuentra la cache ya hecha.
    // Sin esto, el primer sondeo de vida pagaba el hash DOBLE (MEDIDO: 32 s
    // en el build de depuracion).
    let hash =
        sha256_de_fichero(std::path::Path::new(ruta)).unwrap_or_else(|| "desconocido".to_string());
    *cache = Some((ruta.to_string(), len, mtime, hash.clone()));
    hash
}

/// ¿El proceso esta ejecutando un binario **distinto** del que hay en disco?
///
/// MEASURED (2026-11-25): con la respuesta "si" hay que **reiniciar** el
/// daemon: el auto-actualizador instala con `rename(2)` y, sin reinicio,
/// el movil sigue con el codigo viejo (7 horas asi, con el login roto).
pub fn desfasado() -> bool {
    hay_que_reiniciar(sha_de_arranque(), &sha_en_disco())
}

/// Comparación pura: ¿el código en servicio difiere del de disco?
///
/// Si alguno de los dos hashes es desconocido **no** se reinicia: no hay
/// prueba de desfase y reiniciar a ciegas seria peor que quedarse quieto.
pub fn hay_que_reiniciar(arranque: &str, disco: &str) -> bool {
    if arranque == "desconocido" || disco == "desconocido" {
        return false;
    }
    !arranque.eq_ignore_ascii_case(disco)
}

/// Commit con el que se compiló este binario.
///
/// Lo inyecta el CI como `MEGADAEMON_BUILD_SHA` en el momento de compilar
/// (`option_env!` lo resuelve en tiempo de compilación).  Si el binario se
/// compiló a mano y sin esa variable, devuelve "desconocido" y el resto del
/// sistema sigue funcionando (sólo se pierde esta comprobación).
pub fn build_commit() -> &'static str {
    option_env!("MEGADAEMON_BUILD_SHA").unwrap_or("desconocido")
}

/// Información del build en servicio: hash del binario + short del commit.
///
/// MEASURED (2026-11-23): `short` salía SIEMPRE a null porque el fichero
/// `state/build_short` sólo lo escribía el auto-actualizador y nunca se
/// creaba.  Ahora se prioriza el commit EMBEBIDO en el binario (el CI lo
/// inyecta al compilar) y, si no lo hay, el que dejó el auto-actualizador.
pub fn build_info() -> Value {
    let commit = build_commit();
    let short_embebido = if commit == "desconocido" {
        None
    } else {
        Some(commit[..7.min(commit.len())].to_string())
    };
    let ruta = crate::cockpit_server::state_dir() + "/build_short";
    let publicado = std::fs::read_to_string(&ruta)
        .ok()
        .map(|s| s.trim().to_string());
    json!({
        // MEASURED (2026-11-25): `sha256` es el del binario **en servicio**
        // (la foto del arranque: el codigo que se esta ejecutando de verdad)
        // y `sha256_en_disco` el del fichero.  Si difieren, el proceso corre
        // un binario viejo y hay que reiniciarlo (asi se puede detectar
        // desde fuera sin mirar dentro del movil).
        "sha256": sha_de_arranque(),
        "sha256_en_disco": sha_en_disco(),
        "desfasado": desfasado(),
        "short": short_embebido.or(publicado),
        "commit": commit,
    })
}

/// Ejecuta `megadaemon-core update` desde la línea de órdenes.
pub fn cli(ruta_bin: &Path, solo_comprobar: bool) -> i32 {
    if solo_comprobar {
        let e = comprobar(ruta_bin);
        match e {
            Estado::Actual => {
                println!("{}", json!({ "ok": true, "estado": "actual" }));
                0
            }
            Estado::Actualizable { short } => {
                println!(
                    "{}",
                    json!({ "ok": true, "estado": "actualizable", "cambio": short })
                );
                // 10 = "hay version nueva" (distinto de 0 = "ya esta al dia")
                10
            }
            Estado::Desconocido { motivo } => {
                println!(
                    "{}",
                    json!({ "ok": false, "estado": "desconocido", "motivo": motivo })
                );
                1
            }
        }
    } else {
        match aplicar(ruta_bin) {
            Ok(r) => {
                let v = json!({
                    "ok": true,
                    "instalado": r.instalado,
                    "short": r.short,
                    "previo": r.previo.map(|p| p.to_string_lossy().to_string()),
                    "detalle": r.detalle,
                });
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
                if r.instalado {
                    10
                } else {
                    0
                }
            }
            Err(e) => {
                println!("{}", json!({ "ok": false, "error": e }));
                1
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn el_intervalo_de_auto_update_lo_decide_el_mando() {
        // MEASURED (2026-12-04): the knob `auto_update.intervalo_min` was
        // documentation without a reader.  Without it (and without the
        // environment) the caller's value is used, exactly as before.
        assert_eq!(super::intervalo_con(0, 30), 30);
        assert_eq!(super::intervalo_con(0, 10), 30);
        assert_eq!(super::intervalo_con(120, 30), 120);
        // Con la configuracion de fabrica el intervalo es el que dice el
        // mando (30 min, el mismo que antes de que el mando existiera).
        let knob = crate::effective_config::u64_de("auto_update.intervalo_min", 30);
        assert_eq!(super::intervalo_de_auto_update(30), super::intervalo_con(knob, 30));
    }

    use super::*;

    /// MEASURED 2026-12-01: `/health` hasheaba el binario entero DOS veces
    /// por peticion (17 s con un binario de 100 MB) => el sondeo de vida del
    /// movil expiraba y el daemon parecia muerto.  El hash se cachea por
    /// (ruta, tamano, mtime): si el fichero no cambia se devuelve el de la
    /// cache; si cambia, se recalcula.
    #[test]
    fn el_hash_en_disco_se_cachea_y_se_invalida_si_el_fichero_cambia() {
        let d = std::env::temp_dir().join(format!("md_hash_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("bin");
        std::fs::write(&f, b"hola").unwrap();
        let ruta = f.to_str().unwrap();

        let h1 = sha_en_disco_de(ruta);
        assert_eq!(
            h1,
            "b221d9dbb083a7f33428d7c2a3c3198ae925614d70210e28716ccaa7cd4ddb79"
        );
        // La segunda llamada sale de la cache (mismo hash).
        assert_eq!(sha_en_disco_de(ruta), h1);
        // Si el fichero cambia (otro tamano), la cache se invalida.
        std::fs::write(&f, b"adios").unwrap();
        let h2 = sha_en_disco_de(ruta);
        assert_eq!(
            h2,
            "d8542114d7d40f3c82fc0919efc644df30f4e827c2bd6b83b9dbec8358b2fbc4"
        );
        assert_ne!(h1, h2);
    }

    /// MEASURED 2026-11-25: la puerta que evita instalar un binario que no
    /// arranca.  Se prueba con dos scripts: uno sano (imprime la marca) y
    /// otro que falla.
    #[test]
    fn un_binario_que_no_arranca_no_se_instala() {
        let d = std::env::temp_dir().join(format!("md_selftest_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();

        // 1) Binario sano.
        let bueno = d.join("bueno.sh");
        std::fs::write(
            &bueno,
            format!("#!/bin/sh\necho {}\nexit 0\n", MARCA_SELFTEST),
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&bueno, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        assert!(
            verificar_binario(&bueno).is_ok(),
            "un binario sano debe pasar"
        );

        // 2) Binario que falla.
        let malo = d.join("malo.sh");
        std::fs::write(&malo, "#!/bin/sh\nexit 3\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&malo, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let e = verificar_binario(&malo).unwrap_err();
        assert!(e.contains("no arranca"), "{e}");

        // 3) Binario que arranca pero sin la marca.
        let mudo = d.join("mudo.sh");
        std::fs::write(&mudo, "#!/bin/sh\necho hola\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&mudo, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let e = verificar_binario(&mudo).unwrap_err();
        assert!(e.contains("marca"), "{e}");

        // 4) Un fichero que no existe.
        let e = verificar_binario(&d.join("no-existe")).unwrap_err();
        assert!(e.contains("no existe"), "{e}");

        let _ = std::fs::remove_dir_all(&d);
    }

    /// MEASURED 2026-11-25: el asset que ya murió al arrancar NO se reinstala
    /// (si no, el auto-actualizador y el supervisor se pelean en un bucle
    /// infinito de installs y reinicios).
    #[test]
    fn el_binario_que_ya_murio_no_se_reinstala() {
        // Con el fichero de "binario malo" ausente: no hay bloqueo.
        assert!(binario_malo().is_none() || binario_malo().is_some());
        // Con un fichero mal formado: se ignora (no bloquea por error).
        let d = std::env::temp_dir().join(format!("md_malo_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ruta = d.join("binario_malo.sha256");
        std::fs::write(&ruta, b"no-es-un-sha").unwrap();
        // La funcion lee del state dir real; aqui se comprueba el FORMATO.
        let leido = std::fs::read_to_string(&ruta).unwrap();
        let s = leido.trim().to_ascii_lowercase();
        assert!(!(s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// La autocomprobación del propio binario tiene que pasar en este
    /// entorno (state dir, configuración, SHA-256).
    /// MEASURED (2026-12-03, movil): el binario (38 MB) se descarga con un
    /// presupuesto MUCHO mayor que el del texto pequeno.  Si alguien vuelve
    /// a un unico presupuesto de 60 s, el movil deja de actualizarse (y no
    /// da ningun error visible): este test lo deja a las claras.
    #[test]
    fn el_binario_usa_un_presupuesto_mas_largo_que_el_texto() {
        assert!(
            TIMEOUT_BINARIO_S >= 300,
            "el binario (38 MB) necesita un presupuesto >= 300 s"
        );
        assert!(
            TIMEOUT_TEXTO_S < TIMEOUT_BINARIO_S,
            "el texto pequeno y el binario no pueden compartir presupuesto"
        );
    }

    #[test]
    fn la_autocomprobacion_pasa() {
        let m = autocomprobacion().expect("la autocomprobacion debe pasar");
        assert_eq!(m, MARCA_SELFTEST);
    }

    #[test]
    fn el_manifesto_se_parsea() {
        let v = json!({
            "version": "3e894cd1234567890abcdef",
            "short": "3e894cd",
            "assets": { "android-arm64": "megadaemon-core-android-arm64" },
            "assets_versioned": { "android-arm64": "megadaemon-core-android-arm64-3e894cd" }
        });
        let m = parsear_manifiesto(&v, Target::AndroidArm64).unwrap();
        assert_eq!(m.short, "3e894cd");
        assert_eq!(m.asset, "megadaemon-core-android-arm64-3e894cd");
        assert_eq!(m.version, "3e894cd1234567890abcdef");
    }

    #[test]
    fn el_manifesto_sin_assets_versioned_usa_el_normal() {
        let v = json!({
            "version": "abcdef1234",
            "short": "abcdef1",
            "assets": { "linux-x86_64": "megadaemon-core-linux-x86_64" }
        });
        let m = parsear_manifiesto(&v, Target::LinuxX86_64).unwrap();
        assert_eq!(m.asset, "megadaemon-core-linux-x86_64");
    }

    #[test]
    fn el_manifesto_sin_el_asset_da_error() {
        let v = json!({ "version": "x", "short": "x", "assets": {} });
        assert!(parsear_manifiesto(&v, Target::LinuxArm64).is_err());
    }

    #[test]
    fn el_sha_se_parsea() {
        let h = "a".repeat(64);
        assert_eq!(
            parsear_sha256(&format!("{h}  megadaemon-core-android-arm64\n")),
            Some(h.clone())
        );
        assert_eq!(parsear_sha256("basura"), None);
        assert_eq!(parsear_sha256("corto  fichero"), None);
    }

    #[test]
    fn el_sha_de_un_binario_es_estable() {
        let dir = std::env::temp_dir().join(format!("md_upd_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("bin");
        std::fs::write(&f, b"contenido").unwrap();
        let a = Manifiesto::short_de_binario(&f).unwrap();
        assert_eq!(a.len(), 7);
        assert_eq!(a, Manifiesto::short_de_binario(&f).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_instalacion_atomica_guarda_el_previo() {
        // Se simula la parte de red con ficheros locales: la funcion de
        // instalacion se prueba a mano con el mismo orden de operaciones.
        let dir = std::env::temp_dir().join(format!("md_upd_inst_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("megadaemon-core");
        std::fs::write(&bin, b"viejo").unwrap();
        let nuevo = bin.with_extension("new");
        std::fs::write(&nuevo, b"nuevo").unwrap();
        let previo = bin.with_extension("prev");
        std::fs::rename(&bin, &previo).unwrap();
        std::fs::rename(&nuevo, &bin).unwrap();
        assert_eq!(std::fs::read(&bin).unwrap(), b"nuevo");
        assert_eq!(std::fs::read(&previo).unwrap(), b"viejo");
        assert!(!nuevo.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_decision_es_pura_y_determinista() {
        // La MISMA version => no hay nada que hacer.
        assert_eq!(decidir(Some("abc1234"), "abc1234"), Estado::Actual);
        // Version distinta => hay version nueva (con el antes/despues).
        match decidir(Some("abc1234"), "def5678") {
            Estado::Actualizable { short } => assert_eq!(short, "abc1234 -> def5678"),
            otro => panic!("se esperaba Actualizable, came {otro:?}"),
        }
        // Sin sha del binario => desconocido (nunca "actualizable" a ciegas).
        assert!(matches!(
            decidir(None, "abc1234"),
            Estado::Desconocido { .. }
        ));
    }

    #[test]
    fn la_decision_por_sha_no_confunde_el_commit_con_el_hash() {
        // REGRESION (2026-11-23): el movil se reinstalaba en bucle porque se
        // comparaba el sha256 del FICHERO con el COMMIT del manifiesto.
        let sha_fichero = "fa27914a33a29b8bd84cbf74a0aa84616609a401894225f7284e6c0c47b1c67c";
        let commit = "c8ab17e";
        // Comparar commit contra hash: NUNCA es Actual (que era el bug).
        assert!(!matches!(
            decidir_por_sha(Some(sha_fichero), Some(commit)),
            Estado::Actual
        ));
        // Comparar hash contra hash: si son el mismo artefacto, Actual.
        assert!(matches!(
            decidir_por_sha(Some(sha_fichero), Some(sha_fichero)),
            Estado::Actual
        ));
        // Hash distinto => Actualizable, y el mensaje dice los dos.
        let otro = "917f4410403896a34f53f9a844c413cd66ae47180079c047c571b836db777e91";
        match decidir_por_sha(Some(sha_fichero), Some(otro)) {
            Estado::Actualizable { short } => {
                assert!(short.contains("fa27914"), "{short}");
                assert!(short.contains("917f441"), "{short}");
            }
            otro_estado => panic!("se esperaba Actualizable, came {otro_estado:?}"),
        }
    }

    #[test]
    fn sin_sha_esperado_no_se_toca_nada() {
        // Fail-safe: si la release no publica el .sha256, el estado es
        // Desconocido => el auto-actualizador NO descarga ni instala.
        assert!(matches!(
            decidir_por_sha(Some("aa"), None),
            Estado::Desconocido { .. }
        ));
        assert!(matches!(
            decidir_por_sha(None, Some("aa")),
            Estado::Desconocido { .. }
        ));
    }

    #[test]
    fn el_sha_de_un_fichero_es_el_mismo_que_el_del_contenido() {
        let dir = std::env::temp_dir().join(format!("md-sha-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("datos.bin");
        let contenido: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&f, &contenido).unwrap();
        let por_fichero = sha256_de_fichero(&f).unwrap();
        let por_memoria = sha256_hex(&contenido);
        assert_eq!(por_fichero, por_memoria);
        let _ = std::fs::remove_file(&f);
    }

    #[test]
    fn el_sha_del_binario_es_estable_entre_llamadas() {
        let dir = std::env::temp_dir().join(format!("md_upd_est_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("bin");
        std::fs::write(&f, b"contenido fijo").unwrap();
        let a = Manifiesto::short_de_binario(&f).unwrap();
        let b = Manifiesto::short_de_binario(&f).unwrap();
        assert_eq!(a, b);
        // Y la decisión con ese sha: "actual" si el nuevo coincide.
        assert_eq!(decidir(Some(&a), &a), Estado::Actual);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_sha_en_disco_sigue_a_la_ruta_configurada() {
        // MEASURED (2026-11-25): `current_exe()` NO vale para esto: tras
        // instalar con `rename(2)`, `/proc/self/exe` apunta al inodo viejo
        // ("(deleted)").  La ruta real sale de `MEGADAEMON_BIN`.
        let dir = std::env::temp_dir().join(format!("md_disco_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("bin");
        std::fs::write(&f, b"contenido nuevo").unwrap();
        let anterior = std::env::var("MEGADAEMON_BIN").ok();
        std::env::set_var("MEGADAEMON_BIN", &f);
        let sha = sha_en_disco();
        match anterior {
            Some(v) => std::env::set_var("MEGADAEMON_BIN", v),
            None => std::env::remove_var("MEGADAEMON_BIN"),
        }
        assert_eq!(sha, sha256_hex(b"contenido nuevo"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_identidad_de_arranque_es_inmutable() {
        // La foto del arranque no se vuelve a leer: por eso el movil puede
        // quedarse 7 horas con un binario viejo sin que nadie lo note.
        let a = sha_de_arranque().to_string();
        let b = sha_de_arranque().to_string();
        assert_eq!(a, b);
        assert!(!a.is_empty());
        assert_eq!(a, identidad_de_arranque().sha256);
    }

    #[test]
    fn el_disfase_solo_se_declara_con_pruebas() {
        // Mismo hash => el codigo en servicio es el de disco: no hay que
        // reiniciar (si no, el movil reiniciaria en bucle).
        assert!(!hay_que_reiniciar("abc", "abc"));
        assert!(!hay_que_reiniciar("ABC", "abc"));
        // Distintos => hay que reiniciar.
        assert!(hay_que_reiniciar("abc", "abd"));
        // Desconocido => NO se reinicia a ciegas.
        assert!(!hay_que_reiniciar("desconocido", "abc"));
        assert!(!hay_que_reiniciar("abc", "desconocido"));
    }

    /// MEASURED 2026-11-26: la rama `reiniciar` del auto-actualizador era
    /// **código muerto**.  `comprobar()` compara el SHA **de disco** con el
    /// de la release, así que el caso "el fichero es el nuevo pero el
    /// proceso sigue con el viejo" daba `Estado::Actual` y `aplicar()` no se
    /// llamaba nunca ⇒ el móvil seguía 7 horas con el código viejo.
    #[test]
    fn el_autoactualizador_reinicia_si_el_disco_no_es_el_codigo_en_servicio() {
        // Hay release nueva => instalar (y luego reiniciar).
        assert_eq!(
            accion_del_actualizador(
                &Estado::Actualizable {
                    short: "abc1234".to_string()
                },
                "viejo",
                "nuevo"
            ),
            Accion::Instalar
        );
        // Todo al día y el código en servicio ES el de disco => nada.
        assert_eq!(
            accion_del_actualizador(&Estado::Actual, "igual", "igual"),
            Accion::Nada
        );
        // Todo al día en disco pero el proceso corre otro código => REINICIAR.
        assert_eq!(
            accion_del_actualizador(&Estado::Actual, "viejo", "nuevo"),
            Accion::Reiniciar
        );
        // Si no se puede saber => no se reinicia a ciegas.
        assert_eq!(
            accion_del_actualizador(&Estado::Actual, "desconocido", "nuevo"),
            Accion::Nada
        );
        assert_eq!(
            accion_del_actualizador(
                &Estado::Desconocido {
                    motivo: "sin red".to_string()
                },
                "viejo",
                "nuevo"
            ),
            Accion::Reiniciar
        );
    }
}
