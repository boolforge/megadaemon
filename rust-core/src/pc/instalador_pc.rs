//! FRONT 5 · PC tooling → native.
//!
//! This tree contains the **nativization** of the tooling that the boss executes
//! **on your PC (Linux)**, not on your mobile.  Everything that used to be scripts
//! `deploy/*.sh` talking to the mobile via ADB becomes native subcommands
//! of the `megadaemon-core` crate.
//!
//! What was ported (and from which script):
//!
//! | module         | original script                                       |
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
//! * [`crate::adb_client`] — the ADB client in pure Rust (protocol over
//!   socket, without platform-tools' `adb` binary).
//! * [`crate::rom_migration`] — ROM logic (facts, pre-flight, plan,
//!   CSC, safe world).
//! * [`crate::backup_apps`] / [`crate::backup_inventory`] /
//!   [`crate::backup_vault`] — backup logic (inventory, container,
//! chunk upload to Drive with SHA-256 per chunk).
//! * [`crate::channel`] — channel and its probe (`probe_url`).
//! * [`crate::util_fs`] (`write_atomic`), [`crate::state_dir`],
//!   [`crate::procs`], [`crate::sync`] (`shell_quote`).
//! * [`crate::self_update`], [`crate::api_key`], [`crate::cert_android`].
//!
//! CONTRACT FOR THE CLI
//! --------------------
//! What root has to plug in (one line in `lib.rs` + one arm in
//! `match` in `main.rs`):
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
//!     // ... same for the rest
//!     _ => { /* usage */ }
//! }
//! ```
//!
//! The **eight** main entry points (all return [`Informe`], which is
//! JSON-serializable and provides `texto()` for printing):
//!
//! | subcommand | function | signature |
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
//! * phone via **ADB server**: [`adbio::AdbServidor::nuevo`].
//! * phone via **direct ADB TCP**: [`adbio::AdbDirecto::nuevo`].
//! * network: [`web::WebUreq::nuevo`].
//! * mobile beacon: [`relay::BeaconLan::default`].

//!
//! THE I/O BOUNDARY
//! -----------------
//! In the sandbox **there is no phone** (ADB blocked at the `adbd` level),
//! so everything talking to the phone goes through [`adbio::Movil`], which
//! has three implementations:
//!
//! * [`adbio::AdbServidor`] — local **ADB server** (`127.0.0.1:5037`,
//!   i.e. platform-tools' `adb` on the boss's PC).
//! * [`adbio::AdbDirecto`] — **direct** `adbd` over TCP (`<ip>:5555`), the
//! same native client as [`crate::adb_client::Adbd`].
//! * [`adbio::MovilFalso`] — a **test double** that replies from a script
//! and record calls: allows you to verify 100% of the logic without
//!   hardware.
//!
//! Hard rules respected here:
//!
//! * **Never** `fork()` is done by PID when traversing `/proc` (it is used
//!   [`crate::procs::procesos`], which does not fork).
//! * **Never** shell out to external `adb`: the native ADB client in
//!   [`crate::adb_client`] already speaks the protocol.
//! * Errors tell **what happened** and **what to do**.
//!
//! HOW IT WIRES INTO THE CRATE
//! -----------------------------
//! This file is **no longer** the `mod.rs` of `pc/`: it is the submodule
//! `pc::instalador_pc`. The other front under `pc/` (remaining tooling)
//! It lives in `pc/base.rs`, so root's `pc/mod.rs` looks like this:
//!
//! ```rust
//! pub mod base;
//! #[path = "instalador_pc.rs"]
//! pub mod instalador_pc;
//! ```
//!
//! Public paths are `megadaemon_core::pc::instalador_pc::<module>`.
//! Internally, submodules use **parent-relative** paths (`super::`),
//! so this file can be renamed without touching anything else.

// The submodules live **flat** in `pc/` (next to those on the other front), like this
// so the path is explicit: otherwise Rust would look for `pc/instalador_pc/adbio.rs`.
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
/// State subdirectory inside [`PREFIX_MOVIL`].
pub const STATE_MOVIL: &str = "/data/local/tmp/megadaemon/state";
/// Magisk services boot directory (`service.d`).
pub const SERVICE_D: &str = "/data/adb/service.d";
/// Daemon supervisor (Magisk `service.d`).
pub const SUPERVISOR: &str = "/data/adb/service.d/99-megadaemon.sh";
/// Supervisor keeper (Magisk `service.d`).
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
/// Ports probed by `phone-recover.sh` to decide if the daemon was
/// healthy (9090 + three aliases).
pub const PUERTOS_SONDEO: &[u16] = &[9090, 3030, 8090, 3000];

/// PC tooling error.
///
/// All messages say **what happened** and **what to do** (never just "mistakes").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorPc {
    /// Local I/O failure (file, network, ...).
    Io(String),
    /// ADB protocol failure (forwarded from `adb_client::AdbError`).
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

/// Many crate modules return `Result<_, String>` ⇒ convert them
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
    /// Everything OK.
    Ok,
    /// Warning: it could have been done, but there is something to look at.
    Aviso,
    /// Failure: the operation could NOT be completed.
    Error,
}

/// One line from the report (what happened and what to do).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Linea {
    /// Line status.
    pub estado: Estado,
    /// What was checked or done.
    pub paso: String,
    /// Human-readable details (no secrets).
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
    /// Overall verdict.
    pub ok: bool,
    /// Title of the operation (for the report).
    pub operacion: String,
    /// Report lines, in order.
    pub lineas: Vec<Linea>,
    /// Structured report data (free-form JSON).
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

    /// Were there any errors?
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

/// Strips `\r` appended by ADB at the end of each line.
///
/// MEASURED (2026-11-23): `adb shell` on Windows/WSL and some `adbd`s end
/// each line with `\r`; without stripping, `"SI\r" != "SI"` and script
/// comparisons fail.
pub fn quitar_cr(s: &str) -> String {
    s.replace('\r', "")
}

/// Temporary counter (so that two calls from the same process do not
/// collide).
static TEMPORALES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Creates an **exclusive temporary directory** (guaranteed new).
///
/// `create_dir` (not `create_dir_all`) ⇒ if the name already exists, **fails**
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

/// Writes an **exclusive** file (`O_EXCL`) with mode 0600.
///
/// `create_new(true)` on Unix is `O_CREAT|O_EXCL`: if the file exists or
/// if the path is a **symlink**, the write **fails** instead of following the
/// symlink (the classic `/tmp` attack). `std` opens files with
/// `O_CLOEXEC` ⇒ not inherited by child processes.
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

/// Splits output into lines without `\r` and without trailing blank lines.
pub fn lineas_limpias(s: &str) -> Vec<String> {
    let v: Vec<String> = quitar_cr(s)
        .lines()
        .map(|l| l.trim_end().to_string())
        .collect();
    // MEASURED (2026-11-30): `adb` output ends with a BLANK line (trailing
    // "\n\n") that polluted report line counts. Trailing blank lines are
    // of the report.  Empty lines **at the end** are removed (those at the
    // middle are preserved: they are data).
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
        // Content is from the first write.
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
