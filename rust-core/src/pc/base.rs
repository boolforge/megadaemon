//! FRONT 6 — native port of the tooling that was left in the shell.
//!
//! WHAT IS THIS MODULE
//! ------------------
//! The chief's goal is to "maximize nativization as much as possible, while
//! 100%. This `pc/` replaces, with native subcommands, the tooling that is still
//! was shell (`tools/recuperar-*.sh`, `tools/levantar_instancia.sh`,
//! `tools/estado.sh`, `tools/subir_binario_movil.sh`,
//! `tools/completar_subida_movil.sh`, `deploy/phone_push_arm64.sh`,
//! `deploy/install_pending_arm64.sh`, `deploy/build-arm64.sh`,
//! `deploy/deploy-arm64.sh`, `deploy/patch_csc_recording.sh`,
//! `deploy/fix-entorno.sh`, `deploy/repatch_csc_disclaimer.sh`, …).
//!
//! WHY THERE ARE TRAITS (CHANNEL / MOBILE / OUTPUT)
//! --------------------------------------------
//! MEASURED (2026-11-30): from the sandbox **the mobile is not accessible**: the
//! ADB port is blocked at the `adbd` level (no `adbd` listening) and the
//! Cloudflare tunnel has expired multiple times. That's why EVERYTHING
//! talks to the mobile goes after a trait with **double evidence**:
//!
//! * [`Canal`] — HTTP (tunnel, session API, GitHub API, Drive).
//! * [`Movil`] — ADB (`shell`, `shell_root`, `push`, `pull`).
//! * [`Salida`] — screen log (so tests can assert on it).
//!
//! Doubles live in [`dobles`] and are PUBLIC by the way: the harness
//! integration (`rust-core/tests/`) is a separate crate and needs to use them.
//!
//! RULES THAT THIS MODULE RESPECTS
//! ------------------------------
//! * **Never fork by PID when going through `/proc`**: the files are read
//!   `/proc` directly (`std::fs`), without `Command::new("pgrep")` or similar.
//! * **The secrets do not go in `argv` nor in the log**: the key is read from a
//! file 0600 and is sent through the HTTP body.
//! * **Nothing destructive outside the prefix**: the original scripts only
//!   touched `/data/adb/megadaemon`, `/data/adb/service.d`, and `/sdcard`;
//!   here those paths are **configurable** ([`Entorno`]), and tests run in
//!   a temp directory.
//!
//! QUALITY (boss directive)
//! ---------------------------
//! * **ZERO `unsafe`**: this module has zero lines of `unsafe` (no
//!   syscalls or FFI: everything uses `std::fs`, `std::net`, and
//!   `http_transfer`).
//! * **No `unwrap()` in production**: all failures return `Result` with an
//!   actionable message; `unwrap()` lives only in tests.
//! * **`missing_docs`** enabled in this module.

#![warn(missing_docs)]

use std::path::{Path, PathBuf};
use std::time::Duration;

#[path = "build.rs"]
pub mod build;
#[path = "entorno.rs"]
pub mod entorno;
#[path = "instancia.rs"]
pub mod instancia;
#[path = "recuperar_movil.rs"]
pub mod recuperar_movil;
#[path = "subir.rs"]
pub mod subir;
#[path = "tooling.rs"]
pub mod tooling;

/// HTTP channel.
///
/// Implemented for real with `http_transfer` (ureq + rustls) and mocked
/// in tests with `dobles::CanalFalso`.
pub trait Canal {
    /// GET. Returns `(status, body)`. A 4xx/5xx is **not** an error: it is
    /// data (the original shell looked at the HTTP code to decide).
    fn get(&mut self, url: &str, cabeceras: &[(String, String)]) -> Result<(u16, String), String>;

    /// POST with body.
    fn post(
        &mut self,
        url: &str,
        cabeceras: &[(String, String)],
        cuerpo: &str,
    ) -> Result<(u16, String), String>;
}

/// Channel to the phone (ADB).
///
/// `shell` is the user's shell; `shell_root` the one for root. On Android
/// MEASURED (2026-11-25): `sudo` is NOT root; for one-shot root, use `su -mm -c`.
pub trait Movil {
    /// Run a command on your mobile (without root).
    fn shell(&mut self, cmd: &str) -> Result<String, String>;

    /// Run a command on the mobile **with root** (`su -mm -c`).
    ///
    /// MEASURED (2026-11-25, phone): `sudo` on Android is NOT root; `su -mm -c`
    /// It is the form that does give root.
    fn shell_root(&mut self, cmd: &str) -> Result<String, String> {
        self.shell(&format!("su -mm -c {}", sh_quote(cmd)))
    }

    /// Upload a file (the equivalent of `adb push`).
    fn push(&mut self, datos: &[u8], destino: &str) -> Result<(), String>;

    /// Download a file (the equivalent of `adb pull`).
    fn pull(&mut self, origen: &str) -> Result<Vec<u8>, String>;
}

/// Destination of the log on the screen (the `log()` of the scripts).
pub trait Salida {
    /// Write a line (already formatted, without a final line break).
    fn linea(&mut self, texto: &str);
}

/// Real HTTP channel (ureq via `http_transfer`).
pub struct CanalHttp {
    /// Transfer options (timeout, default headers...).
    pub opciones: crate::http_transfer::Opciones,
}

impl CanalHttp {
    /// HTTP channel with `http_transfer` defaults.
    pub fn nuevo() -> CanalHttp {
        CanalHttp {
            opciones: crate::http_transfer::Opciones::default(),
        }
    }
}

impl Default for CanalHttp {
    fn default() -> Self {
        CanalHttp::nuevo()
    }
}

impl Canal for CanalHttp {
    fn get(&mut self, url: &str, cabeceras: &[(String, String)]) -> Result<(u16, String), String> {
        let mut o = self.opciones.clone();
        o.cabeceras.extend(cabeceras.iter().cloned());
        crate::http_transfer::get_texto(url, &o)
    }

    fn post(
        &mut self,
        url: &str,
        cabeceras: &[(String, String)],
        cuerpo: &str,
    ) -> Result<(u16, String), String> {
        let mut o = self.opciones.clone();
        o.cabeceras.extend(cabeceras.iter().cloned());
        crate::http_transfer::post_texto(url, cuerpo, &o)
    }
}

/// Real mobile by ADB.
///
/// There are TWO transports, because the repo already had them measured:
///
/// * [`MovilAdb::nuevo_servidor`] — local ADB server (`127.0.0.1:5037`):
///   `host:transport:<serial>:shell:<cmd>`. What the scripts used
///   (`adb -s SERIAL shell ...`).
/// * [`MovilAdb::nuevo_directo`] — direct TCP `adbd` (port 5555): the
/// only way that works from the mobile itself, where there is no server
/// ADB, and it is also the only one that comes with native `push`/`pull`.
pub struct MovilAdb {
    /// ADB Server (if built by server).
    servidor: Option<crate::adb_client::AdbServer>,
    /// Direct `adbd` (if built in direct mode).
    directo: Option<crate::adb_client::Adbd>,
    /// Device serial (for server mode).
    serial: String,
}

impl MovilAdb {
    /// ADB server mode (`adb -s SERIAL shell ...`).
    pub fn nuevo_servidor(addr: &str, serial: &str, timeout: Duration) -> MovilAdb {
        MovilAdb {
            servidor: Some(crate::adb_client::AdbServer::new(addr, timeout)),
            directo: None,
            serial: serial.to_string(),
        }
    }

    /// Direct `adbd` mode (supports `push`/`pull` and `shell`).
    pub fn nuevo_directo(host: &str, puerto: u16, timeout: Duration) -> MovilAdb {
        MovilAdb {
            servidor: None,
            directo: Some(crate::adb_client::Adbd::new(host, puerto, timeout)),
            serial: String::new(),
        }
    }

    /// Lists the devices that the ADB server sees.
    pub fn dispositivos(&self) -> Result<Vec<crate::adb_client::Device>, String> {
        match &self.servidor {
            Some(s) => s.devices().map_err(|e| e.to_string()),
            None => Err("este canal no usa el servidor ADB".into()),
        }
    }
}

impl Movil for MovilAdb {
    fn shell(&mut self, cmd: &str) -> Result<String, String> {
        if let Some(s) = &self.servidor {
            let out = s
                .shell(&self.serial, cmd, 1 << 20)
                .map_err(|e| e.to_string())?;
            return Ok(out.output);
        }
        if let Some(d) = &mut self.directo {
            let out = d.shell(cmd, 1 << 20).map_err(|e| e.to_string())?;
            return Ok(out.output);
        }
        Err("canal ADB sin transporte".into())
    }

    fn push(&mut self, datos: &[u8], destino: &str) -> Result<(), String> {
        let d = self
            .directo
            .as_mut()
            .ok_or("push necesita el modo adbd directo")?;
        d.push_file(destino, datos)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn pull(&mut self, origen: &str) -> Result<Vec<u8>, String> {
        let d = self
            .directo
            .as_mut()
            .ok_or("pull necesita el modo adbd directo")?;
        d.pull_file(origen, 64 << 20).map_err(|e| e.to_string())
    }
}

/// Output to `stdout`.
pub struct SalidaStd;

impl Salida for SalidaStd {
    fn linea(&mut self, texto: &str) {
        println!("{texto}");
    }
}

/// Single-quotes a value for the shell.
///
/// VERBATIM COPY of `android::sh_quote` (`rust-core/src/android.rs:55`):
/// `crate::android::sh_quote` cannot be used here because `android.rs`
/// pulls in `cockpit_server` and the heavy module chain; behavior is
/// identical and pinned by `la_quilla_escapa_la_comilla_simple`.
///
pub fn sh_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        if c == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

/// Lowercase hexadecimal SHA-256.
pub fn sha256_hex(datos: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let d = Sha256::digest(datos);
    let mut s = String::with_capacity(64);
    for b in d {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Standard base64 (`A-Za-z0-9+/`, with `=`).
///
/// `base64ct` is used (the same crate that the repo already uses) to NOT add
/// new dependencies to the real crate.
pub fn b64_encode(datos: &[u8]) -> String {
    use base64ct::{Base64, Encoding};
    Base64::encode_string(datos)
}

/// Standard base64 decode. Returns `Err` on invalid base64.
pub fn b64_decode(texto: &str) -> Result<Vec<u8>, String> {
    use base64ct::{Base64, Encoding};
    Base64::decode_vec(texto).map_err(|e| format!("invalid base64: {e}"))
}

/// Write a file ATOMICLY and with the requested mode.
///
/// Reuses `util_fs::write_atomic` (which already does `rename` + `chmod`).
pub fn escribir_atomico(destino: &Path, datos: &[u8], modo: u32) -> Result<(), String> {
    crate::util_fs::write_atomic(destino, datos, modo)
}

/// Reads a file; returns `None` if missing.
pub fn leer_si_existe(ruta: &Path) -> Option<String> {
    std::fs::read_to_string(ruta).ok()
}

/// Mobile environment routes.
///
/// MEASURED (2026-11-25): The canonical path of the daemon on mobile is
/// `/data/adb/megadaemon` (**persistent**); `/data/local/tmp/megadaemon` is
/// VOLATILE (it is deleted when restarting) and was the cause of the mobile losing power.
/// daemon after each reboot.
#[derive(Debug, Clone)]
pub struct Entorno {
    /// Persistent daemon prefix.
    pub prefijo: PathBuf,
    /// State directory.
    pub estado: PathBuf,
    /// Daemon binary.
    pub binario: PathBuf,
    /// Supervisor environment file (`megadaemon.env`).
    pub env_file: PathBuf,
    /// Daemon log.
    pub log: PathBuf,
    /// Magisk services directory (`service.d`).
    pub service_d: PathBuf,
    /// Shared storage root (`/sdcard`).
    pub sdcard: PathBuf,
}

impl Entorno {
    /// Real mobile environment (measured routes).
    pub fn mobile() -> Entorno {
        Entorno {
            prefijo: PathBuf::from("/data/adb/megadaemon"),
            estado: PathBuf::from("/data/adb/megadaemon/state"),
            binario: PathBuf::from("/data/adb/megadaemon/megadaemon-core"),
            env_file: PathBuf::from("/data/adb/megadaemon/megadaemon.env"),
            log: PathBuf::from("/sdcard/megadaemon.log"),
            service_d: PathBuf::from("/data/adb/service.d"),
            sdcard: PathBuf::from("/sdcard"),
        }
    }

    /// Test environment: everything under `raiz` (nothing outside).
    pub fn bajo(raiz: &Path) -> Entorno {
        Entorno {
            prefijo: raiz.join("data/adb/megadaemon"),
            estado: raiz.join("data/adb/megadaemon/state"),
            binario: raiz.join("data/adb/megadaemon/megadaemon-core"),
            env_file: raiz.join("data/adb/megadaemon/megadaemon.env"),
            log: raiz.join("sdcard/megadaemon.log"),
            service_d: raiz.join("data/adb/service.d"),
            sdcard: raiz.join("sdcard"),
        }
    }

    /// Tunnel URL file path.
    pub fn tunnel_url(&self) -> PathBuf {
        self.prefijo.join("tunnel.url")
    }

    /// Tunnel log file path.
    pub fn tunnel_log(&self) -> PathBuf {
        self.prefijo.join("tunnel.log")
    }

    /// Shim log path (NDJSON of requested routes).
    pub fn shim_ndjson(&self) -> PathBuf {
        self.estado.join("agyshim.ndjson")
    }

    /// Create the environment directories (idempotent).
    pub fn preparar(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.estado).map_err(|e| format!("estado: {e}"))?;
        std::fs::create_dir_all(&self.service_d).map_err(|e| format!("service.d: {e}"))?;
        // `sdcard` is a DIRECTORY: create it directly, not its parent
        // (if not, the log `sdcard/megadaemon.log` has nowhere to fall).
        let _ = std::fs::create_dir_all(&self.sdcard);
        Ok(())
    }
}

/// Parses `--key value` (or `--key=value`) from an argument list.
///
/// Returns `None` if the option is not present.
pub fn opcion(args: &[String], nombre: &str) -> Option<String> {
    let prefijo = format!("--{nombre}");
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == &prefijo {
            return args.get(i + 1).cloned();
        }
        if let Some(v) = a.strip_prefix(&format!("{prefijo}=")) {
            return Some(v.to_string());
        }
        i += 1;
    }
    None
}

/// Whether the `--name` flag is present.
pub fn bandera(args: &[String], nombre: &str) -> bool {
    args.iter().any(|a| a == &format!("--{nombre}"))
}

/// Arguments that are NOT options (nor the values ​​of an option).
pub fn posicionales(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a.starts_with("--") {
            // `--key value`: the value is NOT positional.
            if !a.contains('=') && i + 1 < args.len() && !args[i + 1].starts_with("--") {
                i += 1;
            }
        } else {
            out.push(a.clone());
        }
        i += 1;
    }
    out
}

/// Exit code for usage errors.
pub const RC_USO: i32 = 2;

/// Exit code for runtime errors.
pub const RC_ERROR: i32 = 1;

/// Prints an error to `stderr` and returns the exit code.
pub fn error(msg: &str) -> i32 {
    eprintln!("ERROR: {msg}");
    RC_ERROR
}

/// Prints usage to `stderr` and returns the usage error exit code.
pub fn uso(msg: &str) -> i32 {
    eprintln!("{msg}");
    RC_USO
}

/// Test doubles (public by the way: used by the integration harness).
pub mod dobles {
    use super::{Canal, Movil, Salida};
    use std::collections::HashMap;

    /// Fake HTTP channel: responds by table and **records** the requests.
    #[derive(Default)]
    pub struct CanalFalso {
        /// Responses by `(method, URL)`. Body is `(status, text)`.
        pub respuestas: HashMap<(String, String), (u16, String)>,
        /// Recorded requests: `(method, url, headers, body)`.
        pub peticiones: Vec<(String, String, Vec<(String, String)>, String)>,
    }

    impl CanalFalso {
        /// Empty fake channel.
        pub fn nuevo() -> CanalFalso {
            CanalFalso::default()
        }

        /// Registers a response for `(method, url)`.
        pub fn con_respuesta(mut self, metodo: &str, url: &str, status: u16, cuerpo: &str) -> Self {
            self.respuestas.insert(
                (metodo.to_string(), url.to_string()),
                (status, cuerpo.to_string()),
            );
            self
        }
    }

    impl Canal for CanalFalso {
        fn get(
            &mut self,
            url: &str,
            cabeceras: &[(String, String)],
        ) -> Result<(u16, String), String> {
            self.peticiones
                .push(("GET".into(), url.into(), cabeceras.to_vec(), String::new()));
            match self.respuestas.get(&("GET".to_string(), url.to_string())) {
                Some(r) => Ok(r.clone()),
                None => Ok((0, String::new())),
            }
        }

        fn post(
            &mut self,
            url: &str,
            cabeceras: &[(String, String)],
            cuerpo: &str,
        ) -> Result<(u16, String), String> {
            self.peticiones.push((
                "POST".into(),
                url.into(),
                cabeceras.to_vec(),
                cuerpo.to_string(),
            ));
            match self.respuestas.get(&("POST".to_string(), url.to_string())) {
                Some(r) => Ok(r.clone()),
                None => Ok((0, String::new())),
            }
        }
    }

    /// Fake mobile: responds by command table and saves what was written.
    #[derive(Default)]
    pub struct MovilFalso {
        /// Responses by EXACT command (if not, tested by prefix).
        pub respuestas: HashMap<String, String>,
        /// Executed commands, in order.
        pub comandos: Vec<String>,
        /// "Uploaded" files (destination -> contents).
        pub subidos: HashMap<String, Vec<u8>>,
        /// When `true`, `shell_root` behaves identically to `shell`.
        pub root_igual: bool,
    }

    impl MovilFalso {
        /// Empty fake mobile.
        pub fn nuevo() -> Self {
            MovilFalso::default()
        }

        /// Schedule the output of an exact command.
        pub fn con_respuesta(mut self, cmd: &str, salida: &str) -> Self {
            self.respuestas.insert(cmd.to_string(), salida.to_string());
            self
        }
    }

    impl Movil for MovilFalso {
        fn shell(&mut self, cmd: &str) -> Result<String, String> {
            self.comandos.push(cmd.to_string());
            if let Some(r) = self.respuestas.get(cmd) {
                return Ok(r.clone());
            }
            // Prefix Match: Mobile scripts start
            // always from the same root.
            for (k, v) in self.respuestas.iter() {
                if cmd.starts_with(k.as_str()) {
                    return Ok(v.clone());
                }
            }
            Ok(String::new())
        }

        fn shell_root(&mut self, cmd: &str) -> Result<String, String> {
            if self.root_igual {
                return self.shell(cmd);
            }
            self.comandos
                .push(format!("su -mm -c '{}'", cmd.replace('\'', "'\\''")));
            Ok(String::new())
        }

        fn push(&mut self, datos: &[u8], destino: &str) -> Result<(), String> {
            self.subidos.insert(destino.to_string(), datos.to_vec());
            Ok(())
        }

        fn pull(&mut self, origen: &str) -> Result<Vec<u8>, String> {
            Ok(self.subidos.get(origen).cloned().unwrap_or_default())
        }
    }

    /// Output in memory: it can be stated on the lines.
    #[derive(Default)]
    pub struct SalidaMem {
        /// Written lines.
        pub lineas: Vec<String>,
    }

    impl SalidaMem {
        /// Empty in-memory output.
        pub fn nuevo() -> Self {
            SalidaMem::default()
        }

        /// Does any line contain the fragment?
        pub fn contiene(&self, frag: &str) -> bool {
            self.lineas.iter().any(|l| l.contains(frag))
        }
    }

    impl Salida for SalidaMem {
        fn linea(&mut self, texto: &str) {
            self.lineas.push(texto.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_quilla_escapa_la_comilla_simple() {
        assert_eq!(sh_quote("ls"), "'ls'");
        assert_eq!(sh_quote("a'b"), "'a'\\''b'");
        assert_eq!(sh_quote(""), "''");
    }

    #[test]
    fn sha256_hex_es_el_de_always() {
        // MEASURED: SHA-256 of the empty byte slice.
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(sha256_hex(b"abc").len(), 64);
    }

    #[test]
    fn base64_va_y_vuelve() {
        assert_eq!(b64_encode(b"hola"), "aG9sYQ==");
        assert_eq!(b64_decode("aG9sYQ==").unwrap(), b"hola");
        assert!(b64_decode("no es base64!!").is_err());
    }

    #[test]
    fn el_entorno_de_pruebas_no_sale_de_la_raiz() {
        let raiz = Path::new("/tmp/xyz");
        let e = Entorno::bajo(raiz);
        assert!(e.prefijo.starts_with(raiz));
        assert!(e.estado.starts_with(raiz));
        assert!(e.service_d.starts_with(raiz));
        assert!(e.binario.starts_with(raiz));
    }

    #[test]
    fn el_movil_falso_registra_los_comandos() {
        let mut m = dobles::MovilFalso::nuevo().con_respuesta("ls -l", "total 0");
        assert_eq!(m.shell("ls -l").unwrap(), "total 0");
        assert_eq!(m.comandos.len(), 1);
    }

    #[test]
    fn shell_root_del_movil_falso_usa_su_m_mm() {
        let mut m = dobles::MovilFalso::nuevo();
        m.shell_root("id").unwrap();
        assert_eq!(m.comandos[0], "su -mm -c 'id'");
    }
}
