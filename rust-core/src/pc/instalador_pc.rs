//! FRENTE 5 · Tooling del PC → nativo.
//!
//! This tree contains the **nativization** of the tooling that the boss executes
//! **on your PC (Linux)**, not on your mobile.  Everything that used to be scripts
//! `deploy/*.sh` talking con el móvil por ADB pasa a ser subcomandos nativos
//! del crate `megadaemon-core`.
//!
//! Qué se ha portado (y de qué guion):
//!
//! | módulo         | guion original                                        |
//! |----------------|-------------------------------------------------------|
//! | [`recuperar`]  | `deploy/phone-recover.sh` + `deploy/phone-recover-from-pc.sh` |
//! | [`instalar`]   | `deploy/phone_finalize.sh` + `deploy/install-phone.sh` |
//! | [`conectar`]   | `deploy/mdo.sh` + `deploy/megadaemon-connect.sh`      |
//! | [`relay`]      | `deploy/relay-pc.sh`                                   |
//! | [`rom`]        | `deploy/rom_migrate.sh` + `deploy/migrate_to_un1ca.sh`|
//! | [`backup`]     | `deploy/backup_phone.sh`                               |
//!
//! The pieces that were ALREADY native and here are **reused**, not reimplemented:
//!
//! * [`crate::adb_client`] — el cliente ADB en Rust puro (protocolo sobre
//!   socket, sin el binario `adb` de platform-tools).
//! * [`crate::rom_migration`] — la lógica de ROM (hechos, pre-flight, plan,
//!   CSC, mundo seguro).
//! * [`crate::backup_apps`] / [`crate::backup_inventory`] /
//!   [`crate::backup_vault`] — la lógica de backup (inventario, contenedor,
//! chunk upload to Drive with SHA-256 per chunk).
//! * [`crate::channel`] — el canal y su sondeo (`probe_url`).
//! * [`crate::util_fs`] (`write_atomic`), [`crate::state_dir`],
//!   [`crate::procs`], [`crate::sync`] (`shell_quote`).
//! * [`crate::self_update`], [`crate::api_key`], [`crate::cert_android`].
//!
//! CONTRACT FOR THE CLI
//! --------------------
//! Lo que el root tiene que enchufar (una línea en `lib.rs` + un brazo en el
//! `match` de `main.rs`):
//!
//! ```rust
//! // rust-core/src/lib.rs
//! pub mod pc;
//!
//! // rust-core/src/main.rs
//! "pc" => match args.get(2).map(|s| s.as_str()).unwrap_or("ayuda") {
//!     "recuperar" => {
//!         let mut movil = megadaemon_core::pc::instalador_pc::adbio::AdbServidor::nuevo(
//!             "127.0.0.1:5037", &serie, std::time::Duration::from_secs(10));
//!         let mut web = megadaemon_core::pc::instalador_pc::web::WebUreq::nuevo();
//!         let opts = megadaemon_core::pc::instalador_pc::recuperar::Opciones { /* ... */ };
//!         let inf = megadaemon_core::pc::instalador_pc::recuperar::recuperar(&mut movil, &mut web, &opts);
//!         println!("{}", inf.texto());
//!         if !inf.ok { std::process::exit(1); }
//!     }
//!     // ... los demás, igual
//!     _ => { /* usage */ }
//! }
//! ```
//!
//! Las **ocho** entradas principales (todas devuelven [`Informe`], que es
//! JSON-serializable y tiene `texto()` para imprimir):
//!
//! | subcomando | función | firma |
//! |------------|---------|--------|
//! | `pc recuperar` | [`recuperar::recuperar`] | `(&mut dyn Movil, &mut dyn Web, &Opciones) -> Informe` |
//! | `pc instalar`  | [`instalar::instalar`]  | `(&mut dyn Movil, &Opciones) -> Informe` |
//! | `pc finalizar`| [`instalar::finalizar`] | `(&mut dyn Movil, &mut dyn Web, &Opciones) -> Informe` |
//! | `pc conectar list` | [`conectar::listar_herramientas`] | `(&mut dyn Web, &Opciones) -> Informe` |
//! | `pc conectar call` | [`conectar::llamar_herramienta`] | `(&mut dyn Web, &Opciones, &str, serde_json::Value) -> Informe` |
//! | `pc conectar doctor` | [`conectar::doctor`] | `(&mut dyn Web, &Opciones) -> Informe` |
//! | `pc relay`     | [`relay::relay`] | `(&mut dyn Web, &mut dyn Descubridor, &Opciones) -> Informe` |
//! | `pc rom`       | [`rom::migrar_rom`] | `(&mut dyn Movil, &Opciones) -> Informe` |
//! | `pc backup`    | [`backup::respaldar`] | `(&mut dyn Web, &Opciones) -> Informe` |
//!
//! The actual transports that root instantiates:
//!
//! * móvil por **servidor ADB**: [`adbio::AdbServidor::nuevo`].
//! * móvil por **ADB TCP directo**: [`adbio::AdbDirecto::nuevo`].
//! * red: [`web::WebUreq::nuevo`].
//! * beacon del móvil: [`relay::BeaconLan::default`].

//!
//! LA FRONTERA DE E/S
//! -----------------
//! En el sandbox **no hay móvil** (ADB bloqueado a nivel de `adbd`), así que
//! todo lo que habla con el teléfono pasa por el trait [`adbio::Movil`], que
//! tiene tres implementaciones:
//!
//! * [`adbio::AdbServidor`] — el **servidor ADB** local (`127.0.0.1:5037`,
//!   o sea el `adb` de platform-tools que tiene el jefe en el PC).
//! * [`adbio::AdbDirecto`] — `adbd` **directo** por TCP (`<ip>:5555`), el
//!   mismo cliente nativo de [`crate::adb_client::Adbd`].
//! * [`adbio::MovilFalso`] — un **doble de pruebas** que responde a un guion
//!   y graba las llamadas: permite verificar el 100 % de la lógica sin
//!   hardware.
//!
//! Reglas duras respetadas aquí:
//!
//! * **Nunca** se hace `fork()` por PID al recorrer `/proc` (se usa
//!   [`crate::procs::procesos`], que no bifurca).
//! * **Nunca** se llama al binario `adb` externo: el cliente ADB nativo de
//!   [`crate::adb_client`] ya sabe hablar el protocolo.
//! * Errors tell **what happened** and **what to do**.
//!
//! CÓMO SE ENCHUCHA EN EL CRATE
//! -----------------------------
//! Este fichero **ya no** es el `mod.rs` de `pc/`: es el submódulo
//! `pc::instalador_pc`.  El otro frente del árbol `pc/` (el tooling restante)
//! vive en `pc/base.rs`, así que el `pc/mod.rs` del root queda así:
//!
//! ```rust
//! pub mod base;
//! #[path = "instalador_pc.rs"]
//! pub mod instalador_pc;
//! ```
//!
//! Y las rutas públicas son `megadaemon_core::pc::instalador_pc::<módulo>`.
//! Por dentro los submódulos usan rutas **relativas al padre** (`super::`),
//! so this file can be renamed without touching anything else.

// Los submódulos viven **planos** en `pc/` (junto a los del otro frente), así
// que la ruta es explícita: sin esto Rust buscaría `pc/instalador_pc/adbio.rs`.
#[path = "adbio.rs"]
pub mod adbio;
#[path = "backup.rs"]
pub mod backup;
#[path = "conectar.rs"]
pub mod conectar;
#[path = "instalar.rs"]
pub mod instalar;
#[path = "recuperar.rs"]
pub mod recuperar;
#[path = "relay.rs"]
pub mod relay;
#[path = "rom.rs"]
pub mod rom;
#[path = "web.rs"]
pub mod web;

use serde::{Deserialize, Serialize};

/// Canonical prefix for mobile deployment.
pub const PREFIX_MOVIL: &str = "/data/local/tmp/megadaemon";
/// Subdirectorio de estado dentro del [`PREFIX_MOVIL`].
pub const STATE_MOVIL: &str = "/data/local/tmp/megadaemon/state";
/// Directorio de arranque de los servicios de Magisk (`service.d`).
pub const SERVICE_D: &str = "/data/adb/service.d";
/// Supervisor del daemon (Magisk `service.d`).
pub const SUPERVISOR: &str = "/data/adb/service.d/99-megadaemon.sh";
/// Guardián del supervisor (Magisk `service.d`).
pub const KEEPER: &str = "/data/adb/service.d/97-megadaemon-keeper.sh";
/// Channel Launcher (Cloudflare) as a Magisk Service.
pub const CLOUDFLARED_SERVICE: &str = "/data/adb/service.d/98-cloudflared.sh";
/// Daemon environment file on the mobile.
pub const ENV_MOVIL: &str = "/data/local/tmp/megadaemon/megadaemon.env";
/// Daemon binary on mobile.
pub const BIN_MOVIL: &str = "/data/local/tmp/megadaemon/megadaemon-core";
/// Channel publisher on mobile (probes tunnel: mobile does not have curl).
pub const PUBLICADOR_MOVIL: &str = "/data/local/tmp/megadaemon/channel-publish";
/// Canonical domain of the channel (the one read by the fleet).
pub const DOMINIO_CANONICO: &str = "mdtmfnc.duckdns.org";
/// DuckDNS subdomain that publishes the PC relay.
pub const DDNS_NAME: &str = "mdtmfnc";
/// Main cockpit port on the mobile.
pub const PUERTO_COCKPIT: u16 = 9090;
/// Alias ​​ports where the cockpit also listens.
pub const PUERTOS_ALIAS: &[u16] = &[3000, 3030, 8090, 8080];
/// Puertos que el guion `phone-recover.sh` sondeaba para decidir si el daemon
/// estaba sano (9090 + tres alias).
pub const PUERTOS_SONDEO: &[u16] = &[9090, 3030, 8090, 3000];

/// Error del tooling del PC.
///
/// All messages say **what happened** and **what to do** (never just "mistakes").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorPc {
    /// Fallo de E/S local (fichero, red...).
    Io(String),
    /// Fallo del protocolo ADB (reenviado de `adb_client::AdbError`).
    Adb(String),
    /// The pre-flight has blocked the operation (with the block list).
    Bloqueo(String),
    /// A dependency on the environment (caddy, token, binary...) is missing.
    Falta(String),
    /// The device is not responding or is not in the expected state.
    Dispositivo(String),
    /// Invalid user input.
    Entrada(String),
}

impl std::fmt::Display for ErrorPc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ErrorPc::Io(s) => write!(f, "E/S: {s}"),
            ErrorPc::Adb(s) => write!(f, "ADB: {s}"),
            ErrorPc::Bloqueo(s) => write!(f, "bloqueado: {s}"),
            ErrorPc::Falta(s) => write!(f, "falta: {s}"),
            ErrorPc::Dispositivo(s) => write!(f, "dispositivo: {s}"),
            ErrorPc::Entrada(s) => write!(f, "entrada: {s}"),
        }
    }
}

impl std::error::Error for ErrorPc {}

impl From<crate::adb_client::AdbError> for ErrorPc {
    fn from(e: crate::adb_client::AdbError) -> Self {
        ErrorPc::Adb(e.to_string())
    }
}

/// Muchos módulos del crate devuelven `Result<_, String>` ⇒ se convierten
/// as is (without losing the message, which is what the user reads).
impl From<String> for ErrorPc {
    fn from(s: String) -> Self {
        ErrorPc::Io(s)
    }
}

/// Result of a PC tooling operation.
pub type Resultado<T> = std::result::Result<T, ErrorPc>;

/// Status of a report line: what the user has to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Estado {
    /// Todo bien.
    Ok,
    /// Warning: it could have been done, but there is something to look at.
    Aviso,
    /// Fallo: la operación NO se pudo completar.
    Error,
}

/// One line from the report (what happened and what to do).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Linea {
    /// Line status.
    pub estado: Estado,
    /// Qué se ha comprobado o hecho.
    pub paso: String,
    /// Detalle legible (sin secretos).
    pub detalle: String,
    /// What to do if things go wrong (empty if not necessary).
    pub accion: Option<String>,
}

impl Linea {
    /// Success line.
    pub fn ok(paso: impl Into<String>, detalle: impl Into<String>) -> Linea {
        Linea {
            estado: Estado::Ok,
            paso: paso.into(),
            detalle: detalle.into(),
            accion: None,
        }
    }

    /// Warning line (with the action to follow).
    pub fn aviso(
        paso: impl Into<String>,
        detalle: impl Into<String>,
        accion: impl Into<String>,
    ) -> Linea {
        Linea {
            estado: Estado::Aviso,
            paso: paso.into(),
            detalle: detalle.into(),
            accion: Some(accion.into()),
        }
    }

    /// Error line (with the action to follow).
    pub fn error(
        paso: impl Into<String>,
        detalle: impl Into<String>,
        accion: impl Into<String>,
    ) -> Linea {
        Linea {
            estado: Estado::Error,
            paso: paso.into(),
            detalle: detalle.into(),
            accion: Some(accion.into()),
        }
    }
}

/// Report of an operation: the lines + a verdict.
///
/// The report is **JSON-serializable** so that the CLI can print it by
/// screen or dump it to a file without reimplementing anything.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Informe {
    /// Veredicto global.
    pub ok: bool,
    /// Title of the operation (for the report).
    pub operacion: String,
    /// Report lines, in order.
    pub lineas: Vec<Linea>,
    /// Datos estructurados del informe (JSON libre).
    #[serde(default)]
    pub datos: serde_json::Value,
}

impl Informe {
    /// New report, still empty.
    pub fn nuevo(operacion: impl Into<String>) -> Informe {
        Informe {
            ok: true,
            operacion: operacion.into(),
            lineas: Vec::new(),
            datos: serde_json::Value::Null,
        }
    }

    /// Add a line and recalculate the verdict.
    pub fn push(&mut self, linea: Linea) {
        if linea.estado == Estado::Error {
            self.ok = false;
        }
        self.lineas.push(linea);
    }

    /// ¿Hubo algún error?
    pub fn tiene_errores(&self) -> bool {
        self.lineas.iter().any(|l| l.estado == Estado::Error)
    }

    /// Readable rendering (one line per thing).
    pub fn texto(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!("── {} ──\n", self.operacion));
        for l in &self.lineas {
            let marca = match l.estado {
                Estado::Ok => "OK   ",
                Estado::Aviso => "AVISO",
                Estado::Error => "ERROR",
            };
            s.push_str(&format!("[{marca}] {}: {}\n", l.paso, l.detalle));
            if let Some(a) = &l.accion {
                s.push_str(&format!("         → {a}\n"));
            }
        }
        s.push_str(if self.ok {
            "Resultado: OK\n"
        } else {
            "Resultado: CON ERRORES\n"
        });
        s
    }
}

/// Quita los `\r` que mete ADB al final de cada línea.
///
/// MEASURED (2026-11-23): `adb shell` en Windows/WSL y algunos `adbd` terminan
/// cada línea con `\r`; si no se quitan, `"SI\r" != "SI"` y las comparaciones
/// del guion fallan.
pub fn quitar_cr(s: &str) -> String {
    s.replace('\r', "")
}

/// Temporary counter (so that two calls from the same process do not
/// pisen).
static TEMPORALES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Crea un **directorio temporal exclusivo** (nuevo de verdad).
///
/// `create_dir` (y no `create_dir_all`) ⇒ si el nombre ya existe, **falla** en
/// instead of reusing a directory that someone else may have prepared.  The name
/// It carries the PID and a counter, so two different processes do not collide.
pub fn dir_temporal_exclusivo(prefijo: &str) -> Resultado<std::path::PathBuf> {
    let base = std::env::temp_dir();
    for _ in 0..64 {
        let n = TEMPORALES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let cand = base.join(format!("{prefijo}-{}-{n}", std::process::id()));
        match std::fs::create_dir(&cand) {
            Ok(()) => return Ok(cand),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(ErrorPc::Io(format!(
                    "no se pudo crear el temporal {}: {e}",
                    cand.display()
                )))
            }
        }
    }
    Err(ErrorPc::Io(
        "no se pudo crear un temporal exclusivo tras 64 intentos".into(),
    ))
}

/// Escribe un fichero **exclusivo** (`O_EXCL`) con modo 0600.
///
/// `create_new(true)` en Unix es `O_CREAT|O_EXCL`: si el fichero ya existe, o
/// if the path is a **symlink**, the write **fails** instead of following the
/// enlace (que es el ataque clásico sobre `/tmp`).  `std` abre sus ficheros
/// con `O_CLOEXEC` ⇒ no se heredan al ejecutar procesos hijos.
pub fn escribir_exclusivo(
    dir: &std::path::Path,
    nombre: &str,
    datos: &[u8],
) -> Resultado<std::path::PathBuf> {
    let ruta = dir.join(nombre);
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&ruta)
            .map_err(|e| ErrorPc::Io(format!("no se pudo crear {}: {e}", ruta.display())))?;
        f.write_all(datos)
            .map_err(|e| ErrorPc::Io(format!("no se pudo escribir {}: {e}", ruta.display())))?;
        f.sync_all()
            .map_err(|e| ErrorPc::Io(format!("no se pudo sincronizar {}: {e}", ruta.display())))?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&ruta, datos)
            .map_err(|e| ErrorPc::Io(format!("no se pudo escribir {}: {e}", ruta.display())))?;
    }
    Ok(ruta)
}

/// Delete a temporary (file and directory) without a failure being a problem.
pub fn limpiar_temporal(dir: &std::path::Path) {
    let _ = std::fs::remove_dir_all(dir);
}

/// Divide una salida en líneas ya sin `\r` y sin líneas vacías al final.
pub fn lineas_limpias(s: &str) -> Vec<String> {
    let v: Vec<String> = quitar_cr(s)
        .lines()
        .map(|l| l.trim_end().to_string())
        .collect();
    // MEASURED (2026-11-30): la salida de `adb` acaba con una línea VACÍA
    // (el "\n\n" del final) y esa cola se colaba en el recuento de líneas
    // of the report.  Empty lines **at the end** are removed (those at the
    // medio se conservan: son datos).
    let mut fin = v.len();
    while fin > 0 && v[fin - 1].is_empty() {
        fin -= 1;
    }
    v.into_iter().take(fin).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quitar_cr_limpia_el_salto_de_adb() {
        assert_eq!(quitar_cr("SI\r\nNO\r\n"), "SI\nNO\n");
        assert_eq!(quitar_cr("sin cr"), "sin cr");
    }

    #[test]
    fn lineas_limpias_no_deja_cola_vacia() {
        let v = lineas_limpias("a\r\nb\r\n\r\n");
        assert_eq!(v, vec!["a".to_string(), "b".to_string()]);
    }

    #[test]
    fn un_error_en_el_informe_lo_convierte_en_malo() {
        let mut i = Informe::nuevo("prueba");
        assert!(i.ok);
        i.push(Linea::ok("a", "bien"));
        assert!(i.ok);
        i.push(Linea::error("b", "mal", "arreglar"));
        assert!(!i.ok);
        assert!(i.tiene_errores());
        assert!(i.texto().contains("ERROR"));
        assert!(i.texto().contains("→ arreglar"));
    }

    #[test]
    fn el_temporal_es_exclusivo_y_no_pisa_un_fichero_que_ya_esta() {
        let dir = dir_temporal_exclusivo("md-f5-test").expect("dir");
        let ruta = escribir_exclusivo(&dir, "x.bin", b"hola").expect("escritura");
        assert!(ruta.exists());
        // The SECOND write of the same name must FAIL (O_EXCL).
        let e = escribir_exclusivo(&dir, "x.bin", b"otro");
        assert!(e.is_err(), "O_EXCL: no se puede sobrescribir");
        // El contenido es el primero.
        assert_eq!(std::fs::read(&ruta).expect("leer"), b"hola");
        limpiar_temporal(&dir);
        assert!(!ruta.exists());
    }

    #[test]
    fn dos_temporales_distintos_no_chocan() {
        let a = dir_temporal_exclusivo("md-f5-test").expect("a");
        let b = dir_temporal_exclusivo("md-f5-test").expect("b");
        assert_ne!(a, b);
        limpiar_temporal(&a);
        limpiar_temporal(&b);
    }

    #[test]
    fn el_informe_se_puede_serializar() {
        let mut i = Informe::nuevo("prueba");
        i.push(Linea::ok("a", "bien"));
        let j = serde_json::to_string(&i).expect("json");
        assert!(j.contains("\"ok\":true"));
        assert!(j.contains("\"estado\":\"ok\""));
    }
}
