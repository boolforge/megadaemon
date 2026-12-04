//! FRENTE 6 — port a nativo del tooling que quedaba en shell.
//!
//! QUÉ ES ESTE MÓDULO
//! ------------------
//! El objetivo del jefe es «maximizar la nativización al máximo posible, al
//! 100 %». Este `pc/` sustituye, por subcomandos nativos, el tooling que aún
//! era shell (`tools/recuperar-*.sh`, `tools/levantar_instancia.sh`,
//! `tools/estado.sh`, `tools/subir_binario_movil.sh`,
//! `tools/completar_subida_movil.sh`, `deploy/phone_push_arm64.sh`,
//! `deploy/install_pending_arm64.sh`, `deploy/build-arm64.sh`,
//! `deploy/deploy-arm64.sh`, `deploy/patch_csc_recording.sh`,
//! `deploy/fix-entorno.sh`, `deploy/repatch_csc_disclaimer.sh`, …).
//!
//! POR QUÉ HAY TRAITS (CANAL / MÓVIL / SALIDA)
//! --------------------------------------------
//! MEASURED (2026-11-30): desde el sandbox **el móvil no es accesible**: el
//! puerto ADB está bloqueado a nivel de `adbd` (no hay `adbd` escuchando) y
//! el túnel de Cloudflare ha caducado varias veces. Por eso TODO lo que
//! habla con el móvil va detrás de un trait con **doble de pruebas**:
//!
//! * [`Canal`] — HTTP (túnel, API de sesión, GitHub API, Drive).
//! * [`Movil`] — ADB (`shell`, `shell_root`, `push`, `pull`).
//! * [`Salida`] — el log en pantalla (para poder afirmar sobre él).
//!
//! Los dobles viven en [`dobles`] y son PÚBLICOS a propósito: el arnés de
//! integración (`rust-core/tests/`) es otro crate y necesita poder usarlos.
//!
//! REGLAS QUE ESTE MÓDULO RESPETA
//! ------------------------------
//! * **Nunca forkear por PID al recorrer `/proc`**: se leen los ficheros de
//!   `/proc` directamente (`std::fs`), sin `Command::new("pgrep")` ni similar.
//! * **Los secretos no van en `argv` ni en el log**: la clave se lee de un
//!   fichero 0600 y se manda por el cuerpo HTTP.
//! * **Nada destructivo fuera del prefijo**: los scripts originales sólo
//!   tocaban `/data/adb/megadaemon`, `/data/adb/service.d` y `/sdcard`; aquí
//!   esas rutas son **configurables** ([`Entorno`]), y los tests corren en un
//!   directorio temporal.
//!
//! CALIDAD (directiva del jefe)
//! ---------------------------
//! * **CERO `unsafe`**: este módulo no tiene ni una línea de `unsafe` (no
//!   habla con syscalls ni con FFI: todo es `std::fs`, `std::net` y
//!   `http_transfer`).
//! * **Sin `unwrap()` en producción**: todos los fallos son `Result` con un
//!   mensaje accionable; los `unwrap()` sólo están en los tests.
//! * **`missing_docs`** activo en este módulo.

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

/// Canal HTTP.
///
/// Se implementa de verdad con `http_transfer` (ureq + rustls) y se falsea
/// en los tests con `dobles::CanalFalso`.
pub trait Canal {
    /// GET. Devuelve `(status, cuerpo)`. Un 4xx/5xx **no** es error: es un
    /// dato (el shell original miraba el código HTTP para decidir).
    fn get(&mut self, url: &str, cabeceras: &[(String, String)]) -> Result<(u16, String), String>;

    /// POST con cuerpo.
    fn post(
        &mut self,
        url: &str,
        cabeceras: &[(String, String)],
        cuerpo: &str,
    ) -> Result<(u16, String), String>;
}

/// Canal al móvil (ADB).
///
/// `shell` es el shell del usuario; `shell_root` el de root. En Android
/// MEASURED (2026-11-25): `sudo` NO es root; para root puntual, `su -mm -c`.
pub trait Movil {
    /// Ejecuta un comando en el móvil (sin root).
    fn shell(&mut self, cmd: &str) -> Result<String, String>;

    /// Ejecuta un comando en el móvil **con root** (`su -mm -c`).
    ///
    /// MEASURED (2026-11-25, móvil): `sudo` en Android NO es root; `su -mm -c`
    /// es la forma que sí da root.
    fn shell_root(&mut self, cmd: &str) -> Result<String, String> {
        self.shell(&format!("su -mm -c {}", sh_quote(cmd)))
    }

    /// Sube un fichero (el equivalente de `adb push`).
    fn push(&mut self, datos: &[u8], destino: &str) -> Result<(), String>;

    /// Baja un fichero (el equivalente de `adb pull`).
    fn pull(&mut self, origen: &str) -> Result<Vec<u8>, String>;
}

/// Destino del log en pantalla (el `log()` de los scripts).
pub trait Salida {
    /// Escribe una línea (ya formateada, sin salto de línea final).
    fn linea(&mut self, texto: &str);
}

/// Canal HTTP real (ureq vía `http_transfer`).
pub struct CanalHttp {
    /// Opciones de la transferencia (timeout, cabeceras por defecto…).
    pub opciones: crate::http_transfer::Opciones,
}

impl CanalHttp {
    /// Canal HTTP con los valores por defecto de `http_transfer`.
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

/// Móvil real por ADB.
///
/// Hay DOS transportes, porque el repo ya los tenía medidos:
///
/// * [`MovilAdb::nuevo_servidor`] — el servidor ADB local (`127.0.0.1:5037`):
///   `host:transport:<serial>:shell:<cmd>`. Es lo que usaban los scripts
///   (`adb -s SERIAL shell ...`).
/// * [`MovilAdb::nuevo_directo`] — `adbd` TCP directo (puerto 5555): es el
///   único modo que funciona desde el propio móvil, donde no hay servidor
///   ADB, y además es el único que trae `push`/`pull` nativos.
pub struct MovilAdb {
    /// Servidor ADB (si se construyó por servidor).
    servidor: Option<crate::adb_client::AdbServer>,
    /// `adbd` directo (si se construyó por directo).
    directo: Option<crate::adb_client::Adbd>,
    /// Serial del dispositivo (para el modo servidor).
    serial: String,
    /// Timeout de red.
    timeout: Duration,
}

impl MovilAdb {
    /// Modo servidor ADB (`adb -s SERIAL shell ...`).
    pub fn nuevo_servidor(addr: &str, serial: &str, timeout: Duration) -> MovilAdb {
        MovilAdb {
            servidor: Some(crate::adb_client::AdbServer::new(addr, timeout)),
            directo: None,
            serial: serial.to_string(),
            timeout,
        }
    }

    /// Modo `adbd` directo (sirve para `push`/`pull` y para `shell`).
    pub fn nuevo_directo(host: &str, puerto: u16, timeout: Duration) -> MovilAdb {
        MovilAdb {
            servidor: None,
            directo: Some(crate::adb_client::Adbd::new(host, puerto, timeout)),
            serial: String::new(),
            timeout,
        }
    }

    /// Lista los dispositivos que ve el servidor ADB.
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

/// Salida por `stdout`.
pub struct SalidaStd;

impl Salida for SalidaStd {
    fn linea(&mut self, texto: &str) {
        println!("{texto}");
    }
}

/// Quilla un valor para el shell.
///
/// COPIA LITERAL de `android::sh_quote` (`rust-core/src/android.rs:55`):
/// aquí no se puede usar `crate::android::sh_quote` porque `android.rs`
/// arrastra `cockpit_server` y toda la cadena de módulos pesados; el
/// comportamiento es idéntico y lo fija el test
/// `la_quilla_escapa_la_comilla_simple`.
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

/// SHA-256 en hexadecimal (minúsculas).
pub fn sha256_hex(datos: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let d = Sha256::digest(datos);
    let mut s = String::with_capacity(64);
    for b in d {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Base64 estándar (alfabeto `A-Za-z0-9+/`, con `=`).
///
/// Se usa `base64ct` (el mismo crate que ya usa el repo) para NO añadir
/// dependencias nuevas al crate real.
pub fn b64_encode(datos: &[u8]) -> String {
    use base64ct::{Base64, Encoding};
    Base64::encode_string(datos)
}

/// Base64 estándar inverso. Devuelve `Err` si no es base64 válido.
pub fn b64_decode(texto: &str) -> Result<Vec<u8>, String> {
    use base64ct::{Base64, Encoding};
    Base64::decode_vec(texto).map_err(|e| format!("invalid base64: {e}"))
}

/// Escribe un fichero de forma ATÓMICA y con el modo pedido.
///
/// Reutiliza `util_fs::write_atomic` (que ya hace `rename` + `chmod`).
pub fn escribir_atomico(destino: &Path, datos: &[u8], modo: u32) -> Result<(), String> {
    crate::util_fs::write_atomic(destino, datos, modo)
}

/// Lee un fichero; si no existe, devuelve `None`.
pub fn leer_si_existe(ruta: &Path) -> Option<String> {
    std::fs::read_to_string(ruta).ok()
}

/// Rutas del entorno del móvil.
///
/// MEASURED (2026-11-25): la ruta canónica del daemon en el móvil es
/// `/data/adb/megadaemon` (**persistente**); `/data/local/tmp/megadaemon` es
/// VOLÁTIL (se borra al reiniciar) y fue la causa de que el móvil perdiera el
/// daemon tras cada reinicio.
#[derive(Debug, Clone)]
pub struct Entorno {
    /// Prefijo persistente del daemon.
    pub prefijo: PathBuf,
    /// Directorio de estado.
    pub estado: PathBuf,
    /// Binario del daemon.
    pub binario: PathBuf,
    /// Fichero de entorno del supervisor (`megadaemon.env`).
    pub env_file: PathBuf,
    /// Log del daemon.
    pub log: PathBuf,
    /// Directorio de servicios de Magisk (`service.d`).
    pub service_d: PathBuf,
    /// Raíz del almacenamiento compartido (`/sdcard`).
    pub sdcard: PathBuf,
}

impl Entorno {
    /// Entorno real del móvil (rutas medidas).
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

    /// Entorno de pruebas: todo bajo `raiz` (nada fuera).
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

    /// Ruta del fichero de la URL del túnel.
    pub fn tunnel_url(&self) -> PathBuf {
        self.prefijo.join("tunnel.url")
    }

    /// Ruta del log del túnel.
    pub fn tunnel_log(&self) -> PathBuf {
        self.prefijo.join("tunnel.log")
    }

    /// Ruta del shim (NDJSON de rutas pedidas).
    pub fn shim_ndjson(&self) -> PathBuf {
        self.estado.join("agyshim.ndjson")
    }

    /// Crea los directorios del entorno (idempotente).
    pub fn preparar(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.estado).map_err(|e| format!("estado: {e}"))?;
        std::fs::create_dir_all(&self.service_d).map_err(|e| format!("service.d: {e}"))?;
        // El `sdcard` es un DIRECTORIO: hay que crearlo él, no su padre
        // (si no, el log `sdcard/megadaemon.log` no tiene dónde caer).
        let _ = std::fs::create_dir_all(&self.sdcard);
        Ok(())
    }
}

/// Parsea `--clave valor` (o `--clave=valor`) de una lista de argumentos.
///
/// Devuelve `None` si la opción no está.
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

/// ¿Está la bandera `--nombre`?
pub fn bandera(args: &[String], nombre: &str) -> bool {
    args.iter().any(|a| a == &format!("--{nombre}"))
}

/// Los argumentos que NO son opciones (ni los valores de una opción).
pub fn posicionales(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a.starts_with("--") {
            // `--clave valor`: el valor NO es un posicional.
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

/// Código de salida de error de uso.
pub const RC_USO: i32 = 2;

/// Código de salida de error de ejecución.
pub const RC_ERROR: i32 = 1;

/// Imprime un error por `stderr` y devuelve el código de salida.
pub fn error(msg: &str) -> i32 {
    eprintln!("ERROR: {msg}");
    RC_ERROR
}

/// Imprime el uso por `stderr` y devuelve el código de error de uso.
pub fn uso(msg: &str) -> i32 {
    eprintln!("{msg}");
    RC_USO
}

/// Dobles de pruebas (públicos a propósito: los usa el arnés de integración).
pub mod dobles {
    use super::{Canal, Movil, Salida};
    use std::collections::HashMap;

    /// Canal HTTP falso: responde por tabla y **registra** las peticiones.
    #[derive(Default)]
    pub struct CanalFalso {
        /// Respuestas por (método, URL). El cuerpo es `(status, texto)`.
        pub respuestas: HashMap<(String, String), (u16, String)>,
        /// Peticiones registradas: `(metodo, url, cabeceras, cuerpo)`.
        pub peticiones: Vec<(String, String, Vec<(String, String)>, String)>,
    }

    impl CanalFalso {
        /// Canal falso vacío.
        pub fn nuevo() -> CanalFalso {
            CanalFalso::default()
        }

        /// Programa una respuesta para `(metodo, url)`.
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

    /// Móvil falso: responde por tabla de comandos y guarda lo escrito.
    #[derive(Default)]
    pub struct MovilFalso {
        /// Respuestas por comando EXACTO (si no, se prueba por prefijo).
        pub respuestas: HashMap<String, String>,
        /// Comandos ejecutados, en orden.
        pub comandos: Vec<String>,
        /// Ficheros «subidos» (destino -> contenido).
        pub subidos: HashMap<String, Vec<u8>>,
        /// Si está a `true`, `shell_root` se comporta igual que `shell`.
        pub root_igual: bool,
    }

    impl MovilFalso {
        /// Móvil falso vacío.
        pub fn nuevo() -> Self {
            MovilFalso::default()
        }

        /// Programa la salida de un comando exacto.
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
            // Coincidencia por prefijo: los guiones del móvil empiezan
            // siempre por la misma raíz.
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

    /// Salida en memoria: se puede afirmar sobre las líneas.
    #[derive(Default)]
    pub struct SalidaMem {
        /// Líneas escritas.
        pub lineas: Vec<String>,
    }

    impl SalidaMem {
        /// Salida en memoria vacía.
        pub fn nuevo() -> Self {
            SalidaMem::default()
        }

        /// ¿Alguna línea contiene el fragmento?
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
        // MEASURED: SHA-256 del vector vacío.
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
