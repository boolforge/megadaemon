//! Payload de hooks: **lo que se inyecta** dentro del proceso de la app.
//!
//! Qué hace
//! --------
//! * **SQLite**: intercepta `sqlite3_open_v2`, `sqlite3_prepare_v2` y
//!   `sqlite3_step` y registra la ruta de la base y la consulta.
//! * **Red**: intercepta `connect`, `sendto` y `getaddrinfo` y registra
//!   **host:puerto**.  Esto es lo que **verifica el parche del endpoint**:
//!   si después de parchear sigue apareciendo
//!   `daily-cloudcode-pa.googleapis.com`, el parche no está aplicado.
//! * **Ficheros**: intercepta `open`, `openat` y `unlink` y registra ruta y
//!   acción.
//!
//! Todo va a un **NDJSON** (una línea por evento) con las credenciales
//! **redactadas** con la misma política que el shim del daemon
//! (`megadaemon-redact`).
//!
//! Por qué hay que **parchear el GOT** y no basta con exportar el símbolo
//! -----------------------------------------------------------------------
//! En Android el enlazador resuelve los símbolos **al cargar** la librería
//! (enlace inmediato): cuando el payload entra, las llamadas de la app ya
//! apuntan a la implementación original ⇒ exportar `sqlite3_prepare_v2` no
//! cambiaría nada.  Lo que sí funciona es **reescribir la ranura del GOT** de
//! cada módulo que importa ese símbolo: a partir de ahí, todas las llamadas
//! de ese módulo pasan por nuestro hook.
//!
//! El payload **no modifica los datos**: sólo lee y registra.  Y está hecho
//! para que un fallo suyo **no tumbe** la app:
//!
//! * todas las llamadas al sistema que usa el propio payload van por
//!   `syscall()` directo (nunca por el PLT) ⇒ no se auto-intercepta;
//! * el constructor va envuelto en `catch_unwind`;
//! * si un símbolo no se puede resolver, ese gancho **no se instala**;
//! * si una ranura del GOT no se puede parchear, se salta y se sigue.
//!
//! Compilación: `cargo build --release --target aarch64-linux-android`
//! (el CI lo hace; ver `.github/workflows/build.yml`).

mod elf;
mod log;
mod sys;

use libc::{c_char, c_int, c_void, size_t, sockaddr, socklen_t};
use std::sync::OnceLock;

// Los alias de firma viven en la FRONTERA (es donde se resuelve el puntero a
// función): aquí sólo se usan.
use sys::{
    FnConnect, FnGetaddrinfo, FnOpen, FnOpenat, FnSendto, FnSqliteOpenV2, FnSqlitePrepareV2,
    FnSqliteStep, FnUnlink,
};

// ========================================================================= //
// Originales (dlsym)
// ========================================================================= //

/// Las implementaciones originales (resueltas con `dlsym`).
#[derive(Default)]
struct Originales {
    sqlite3_open_v2: Option<FnSqliteOpenV2>,
    sqlite3_prepare_v2: Option<FnSqlitePrepareV2>,
    sqlite3_step: Option<FnSqliteStep>,
    connect: Option<FnConnect>,
    sendto: Option<FnSendto>,
    getaddrinfo: Option<FnGetaddrinfo>,
    open: Option<FnOpen>,
    openat: Option<FnOpenat>,
    unlink: Option<FnUnlink>,
}

static ORIGINALES: OnceLock<Originales> = OnceLock::new();

fn originales() -> &'static Originales {
    ORIGINALES.get_or_init(|| {
        // Las direcciones de nuestros ganchos: sirven para no resolverlos a
        // nosotros mismos.
        let p_prepare: FnSqlitePrepareV2 = sqlite3_prepare_v2;
        let p_step: FnSqliteStep = sqlite3_step;
        let p_open_v2: FnSqliteOpenV2 = sqlite3_open_v2;
        let p_connect: FnConnect = connect;
        let p_sendto: FnSendto = sendto;
        let p_getaddrinfo: FnGetaddrinfo = getaddrinfo;
        let p_open: FnOpen = hook_open;
        let p_openat: FnOpenat = openat;
        let p_unlink: FnUnlink = unlink;

        Originales {
            sqlite3_open_v2: sys::resolver("sqlite3_open_v2", p_open_v2 as *const () as *const c_void),
            sqlite3_prepare_v2: sys::resolver(
                "sqlite3_prepare_v2",
                p_prepare as *const () as *const c_void,
            ),
            sqlite3_step: sys::resolver("sqlite3_step", p_step as *const () as *const c_void),
            connect: sys::resolver("connect", p_connect as *const () as *const c_void),
            sendto: sys::resolver("sendto", p_sendto as *const () as *const c_void),
            getaddrinfo: sys::resolver("getaddrinfo", p_getaddrinfo as *const () as *const c_void),
            open: sys::resolver("open", p_open as *const () as *const c_void),
            openat: sys::resolver("openat", p_openat as *const () as *const c_void),
            unlink: sys::resolver("unlink", p_unlink as *const () as *const c_void),
        }
    })
}

// ========================================================================= //
// Utilidades
// ========================================================================= //

/// Recorta un detalle para que el NDJSON no crezca sin límite.
fn recortar(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

/// ¿Es una ruta "interna" que no interesa observar?
fn ruta_interna(ruta: &str) -> bool {
    const INTERNAS: &[&str] = &[
        "/proc/",
        "/sys/",
        "/dev/",
        "/apex/",
        "/system/",
        "/vendor/",
        "/data/local/tmp/megadaemon",
        "/megadaemon/hooks",
    ];
    INTERNAS.iter().any(|p| ruta.starts_with(p) || ruta.contains(p))
}

/// Describe un `sockaddr` como `host:puerto` (o `unix:...`).
///
/// MEDIDO (2026-12-01): la lectura de la memoria del `sockaddr` vive en la
/// FRONTERA ([`sys::describir_sockaddr`]): aquí no queda ningún `unsafe`.
fn describir_sockaddr(addr: *const sockaddr, len: socklen_t) -> String {
    sys::describir_sockaddr(addr, len)
}

// ========================================================================= //
// Ganchos
// ========================================================================= //

/// `sqlite3_open_v2`: ruta de la base de datos.
#[no_mangle]
pub extern "C" fn sqlite3_open_v2(
    filename: *const c_char,
    pp_db: *mut *mut c_void,
    flags: c_int,
    vfs: *const c_char,
) -> c_int {
    let ruta = sys::leer_cstr(filename, 1024);
    log::evento("sqlite", "open", ruta.as_deref());
    match originales().sqlite3_open_v2 {
        Some(f) => f(filename, pp_db, flags, vfs),
        None => -1,
    }
}

/// `sqlite3_prepare_v2`: la consulta.
#[no_mangle]
pub extern "C" fn sqlite3_prepare_v2(
    db: *mut c_void,
    sql: *const c_char,
    n_byte: c_int,
    stmt: *mut *mut c_void,
    tail: *mut *const c_char,
) -> c_int {
    let texto = sys::leer_cstr(sql, 4096).map(|s| recortar(&s, 400));
    log::evento("sqlite", "prepare", texto.as_deref());
    match originales().sqlite3_prepare_v2 {
        Some(f) => f(db, sql, n_byte, stmt, tail),
        None => -1,
    }
}

/// `sqlite3_step`: la ejecución de la consulta.
#[no_mangle]
pub extern "C" fn sqlite3_step(stmt: *mut c_void) -> c_int {
    log::evento("sqlite", "step", Some("stmt"));
    match originales().sqlite3_step {
        Some(f) => f(stmt),
        None => -1,
    }
}

/// `connect`: el host y el puerto de cada socket.
#[no_mangle]
pub extern "C" fn connect(sockfd: c_int, addr: *const sockaddr, len: socklen_t) -> c_int {
    let destino = describir_sockaddr(addr, len);
    log::evento("red", "connect", Some(&destino));
    match originales().connect {
        Some(f) => f(sockfd, addr, len),
        None => -1,
    }
}

/// `sendto`: el destino y el tamaño ( **nunca** el contenido: puede llevar la
/// credencial).
#[no_mangle]
pub extern "C" fn sendto(
    sockfd: c_int,
    buf: *const c_void,
    len: size_t,
    flags: c_int,
    dest: *const sockaddr,
    addrlen: socklen_t,
) -> isize {
    let destino = describir_sockaddr(dest, addrlen);
    log::evento("red", "sendto", Some(&format!("{} bytes -> {}", len, destino)));
    match originales().sendto {
        Some(f) => f(sockfd, buf, len, flags, dest, addrlen),
        None => -1,
    }
}

/// `getaddrinfo`: el **nombre** que la app resuelve.  Es el gancho que
/// verifica el parche del endpoint.
#[no_mangle]
pub extern "C" fn getaddrinfo(
    node: *const c_char,
    service: *const c_char,
    hints: *const libc::addrinfo,
    res: *mut *mut libc::addrinfo,
) -> c_int {
    let n = sys::leer_cstr(node, 512);
    let s = sys::leer_cstr(service, 64);
    let mut detalle = String::new();
    if let Some(n) = &n {
        detalle.push_str(n);
    }
    if let Some(s) = &s {
        if !detalle.is_empty() {
            detalle.push(':');
        }
        detalle.push_str(s);
    }
    log::evento("red", "getaddrinfo", Some(&detalle));
    match originales().getaddrinfo {
        Some(f) => f(node, service, hints, res),
        None => -1,
    }
}

/// `open`: fichero abierto.
///
/// MEDIDO (2026-12-01): esta función **no** se exporta con el nombre `open`
/// (y por eso se llama `hook_open` en Rust).  Motivo: la std declara el
/// símbolo `open` del runtime con firma **variádica**
/// (`unsafe extern "C" fn(*const i8, i32, ...) -> i32`) ⇒ definirlo con
/// `#[no_mangle]` (o con `#[export_name]`) y otra firma da el error del
/// compilador *"invalid definition of the runtime `open` symbol used by the
/// standard library"*, y con la firma variádica exacta Rust **no deja leer**
/// el argumento `mode` (el modo con el que se crea el fichero) ⇒ el gancho
/// no podría reenviar la llamada.
///
/// **Qué se pierde**: los módulos que se carguen **después** del payload no
/// enlazan su `open` con el gancho (los que ya estaban cargados **sí**: el
/// parche del GOT les reescribe la ranura, que es el mecanismo principal y
/// el único que funciona en Android, como explica el módulo).
/// El resto de los ganchos (`sqlite3_*`, `connect`, `sendto`, `getaddrinfo`,
/// `openat`, `unlink`) **sí** se exportan, porque sus firmas coinciden con
/// las de la std y no hay conflicto.
pub extern "C" fn hook_open(path: *const c_char, flags: c_int, mode: libc::c_uint) -> c_int {
    if let Some(p) = sys::leer_cstr(path, 1024) {
        if !ruta_interna(&p) {
            log::evento("ficheros", "open", Some(&recortar(&p, 512)));
        }
    }
    match originales().open {
        Some(f) => f(path, flags, mode),
        None => -1,
    }
}

/// `openat`: fichero abierto (con directorio de referencia).
#[no_mangle]
pub extern "C" fn openat(
    dirfd: c_int,
    path: *const c_char,
    flags: c_int,
    mode: libc::c_uint,
) -> c_int {
    if let Some(p) = sys::leer_cstr(path, 1024) {
        if !ruta_interna(&p) {
            log::evento("ficheros", "openat", Some(&recortar(&p, 512)));
        }
    }
    match originales().openat {
        Some(f) => f(dirfd, path, flags, mode),
        None => -1,
    }
}

/// `unlink`: fichero borrado.
#[no_mangle]
pub extern "C" fn unlink(path: *const c_char) -> c_int {
    if let Some(p) = sys::leer_cstr(path, 1024) {
        if !ruta_interna(&p) {
            log::evento("ficheros", "unlink", Some(&recortar(&p, 512)));
        }
    }
    match originales().unlink {
        Some(f) => f(path),
        None => -1,
    }
}

// ========================================================================= //
// Instalación (parcheo del GOT)
// ========================================================================= //

/// Una zona de memoria del proceso actual.
struct Zona {
    inicio: u64,
    fin: u64,
    ruta: String,
    permisos: String,
}

impl Zona {
    fn contiene(&self, addr: u64) -> bool {
        addr >= self.inicio && addr < self.fin
    }
}

/// Lee `/proc/self/maps`.
fn zonas_propio() -> Vec<Zona> {
    let mut out = Vec::new();
    let texto = match std::fs::read_to_string("/proc/self/maps") {
        Ok(t) => t,
        Err(_) => return out,
    };
    for linea in texto.lines() {
        let partes: Vec<&str> = linea.split_whitespace().collect();
        if partes.len() < 5 {
            continue;
        }
        let (ini, fin) = match partes[0].split_once('-') {
            Some((a, b)) => (
                u64::from_str_radix(a, 16).unwrap_or(0),
                u64::from_str_radix(b, 16).unwrap_or(0),
            ),
            None => continue,
        };
        let ruta = if partes.len() > 5 {
            partes[5..].join(" ")
        } else {
            String::new()
        };
        out.push(Zona {
            inicio: ini,
            fin: fin,
            ruta,
            permisos: partes[1].to_string(),
        });
    }
    out
}

/// Bias de carga de una librería (dirección de su primer segmento).
fn bias_de(zonas: &[Zona], ruta: &str) -> u64 {
    let mut mejor: Option<u64> = None;
    for z in zonas {
        if z.ruta != ruta {
            continue;
        }
        let v = z.inicio;
        mejor = Some(match mejor {
            Some(b) => b.min(v),
            None => v,
        });
    }
    mejor.unwrap_or(0)
}

/// Dirección de nuestro gancho para un nombre de símbolo (si lo tenemos).
fn destino_de(nombre: &str) -> Option<u64> {
    // MEDIDO (2026-12-01): los alias de firma son los de la FRONTERA y son
    // SEGUROS (`extern "C" fn`, no `unsafe extern "C" fn`): la ABI en C es
    // idéntica, pero así el gancho no necesita bloques `unsafe`.
    let p: Option<*const ()> = match nombre {
        "sqlite3_open_v2" => {
            let f: FnSqliteOpenV2 = sqlite3_open_v2;
            Some(f as *const ())
        }
        "sqlite3_prepare_v2" => {
            let f: FnSqlitePrepareV2 = sqlite3_prepare_v2;
            Some(f as *const ())
        }
        "sqlite3_step" => {
            let f: FnSqliteStep = sqlite3_step;
            Some(f as *const ())
        }
        "connect" => {
            let f: FnConnect = connect;
            Some(f as *const ())
        }
        "sendto" => {
            let f: FnSendto = sendto;
            Some(f as *const ())
        }
        "getaddrinfo" => {
            let f: FnGetaddrinfo = getaddrinfo;
            Some(f as *const ())
        }
        "open" => {
            let f: FnOpen = hook_open;
            Some(f as *const ())
        }
        "openat" => {
            let f: FnOpenat = openat;
            Some(f as *const ())
        }
        "unlink" => {
            let f: FnUnlink = unlink;
            Some(f as *const ())
        }
        _ => None,
    };
    p.map(|x| x as u64)
}

/// Escribe un puntero en una ranura del GOT (con `mprotect` si hace falta).
fn escribir_ranura(zonas: &[Zona], addr: u64, valor: u64) -> bool {
    let pagina = addr & !0xFFF;
    let zona = zonas.iter().find(|z| z.contiene(pagina));
    let writable = zona.map(|z| z.permisos.as_bytes().get(1) == Some(&b'w')).unwrap_or(false);
    let prot_final = if zona
        .map(|z| z.permisos.starts_with("r-x"))
        .unwrap_or(false)
    {
        (libc::PROT_READ | libc::PROT_EXEC) as i32
    } else {
        (libc::PROT_READ) as i32
    };
    // MEDIDO (2026-12-01): el `mprotect` y la escritura en la ranura del GOT
    // viven en la FRONTERA ([`sys::escribir_ranura`]); aquí sólo se decide
    // si hay que cambiar la protección de la página.
    sys::escribir_ranura(
        pagina,
        addr,
        valor,
        if writable { None } else { Some(prot_final) },
    )
}

/// Instala los ganchos parcheando el GOT de los módulos cargados.
fn parchear_got() -> (usize, usize) {
    let zonas = zonas_propio();
    // Rutas únicas de librerías (con su bias).
    let mut vistas: Vec<(String, u64)> = Vec::new();
    for z in &zonas {
        if z.ruta.is_empty() || !z.ruta.starts_with('/') {
            continue;
        }
        if vistas.iter().any(|(r, _)| *r == z.ruta) {
            continue;
        }
        vistas.push((z.ruta.clone(), bias_de(&zonas, &z.ruta)));
    }
    let mut parcheadas = 0usize;
    let mut modulos = 0usize;
    for (ruta, bias) in &vistas {
        let e = match elf::Elf::cargar(ruta) {
            Ok(e) => e,
            Err(_) => continue,
        };
        let mut tocadas = 0usize;
        for rel in e.relocaciones() {
            let destino = match destino_de(&rel.nombre) {
                Some(d) => d,
                None => continue,
            };
            let ranura = bias + rel.offset;
            if escribir_ranura(&zonas, ranura, destino) {
                tocadas += 1;
            }
        }
        if tocadas > 0 {
            modulos += 1;
            parcheadas += tocadas;
        }
    }
    (parcheadas, modulos)
}

/// Punto de entrada: instala los ganchos.
///
/// Se puede llamar a mano (`dlsym("megadaemon_hooks_init")`) y además se
/// llama **automáticamente** al cargar la librería (`.init_array`).
#[no_mangle]
pub extern "C" fn megadaemon_hooks_init() {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let o = originales();
        let resueltos = [
            o.sqlite3_open_v2.is_some(),
            o.sqlite3_prepare_v2.is_some(),
            o.sqlite3_step.is_some(),
            o.connect.is_some(),
            o.sendto.is_some(),
            o.getaddrinfo.is_some(),
            o.open.is_some(),
            o.openat.is_some(),
            o.unlink.is_some(),
        ]
        .iter()
        .filter(|x| **x)
        .count();
        log::evento(
            "meta",
            "arranque",
            Some(&format!(
                "payload cargado: {} originales resueltos, proceso={}",
                resueltos,
                std::process::id()
            )),
        );
        let (parcheadas, modulos) = parchear_got();
        log::evento(
            "meta",
            "parche",
            Some(&format!(
                "{} ranuras del GOT parcheadas en {} módulos",
                parcheadas, modulos
            )),
        );
    }));
}

/// Constructor: se ejecuta al hacer `dlopen` de la librería.
#[used]
#[link_section = ".init_array"]
static CONSTRUCTOR: extern "C" fn() = megadaemon_hooks_init;

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn los_nueve_ganchos_estan_declarados() {
        for n in [
            "sqlite3_open_v2",
            "sqlite3_prepare_v2",
            "sqlite3_step",
            "connect",
            "sendto",
            "getaddrinfo",
            "open",
            "openat",
            "unlink",
        ] {
            assert!(destino_de(n).is_some(), "falta el gancho {}", n);
        }
        assert!(destino_de("no_existe").is_none());
    }

    #[test]
    fn las_rutas_internas_se_ignoran() {
        assert!(ruta_interna("/proc/self/maps"));
        assert!(ruta_interna("/system/build.prop"));
        assert!(!ruta_interna("/data/data/com.agy.app/files/sesiones.db"));
    }

    #[test]
    fn recorta_los_detalles_largos() {
        let s = "a".repeat(500);
        let r = recortar(&s, 10);
        assert_eq!(r.chars().count(), 11);
    }
}
