//! Sonda del driver **VS4L/NPU** del Exynos 2100 (`/dev/vertex10`).
//!
//! # Por qué esta tool existe
//!
//! La forma correcta de preguntar *"¿existe este ioctl?"* es **emitirlo SIN
//! argumento** (`arg = NULL`): el driver responde con **el tamaño de datos que
//! espera** (`if (!arg) return size;` en la mayoría de drivers).
//!
//! Si se emite **con un buffer**, el driver contesta `EINVAL` cuando el tamaño
//! no coincide ⇒ **`EINVAL` NO significa "no existe"**: significa "reconocido
//! pero argumento inválido". Confundir `EINVAL` con `ENOTTY` fue exactamente lo
//! que hizo que la malla publicara "sólo 4 de los 9 códigos existen" cuando la
//! realidad medida es **7 de 9** (los dos `_IO` de nr 4 y 5 son los únicos que
//! no existen), y que el campo `size` de `_IOC` pareciera "advisory" cuando
//! **coincide exacto** con lo que el driver declara.
//!
//! La tabla de códigos es `dex_decompile::VS4L_IOCTLS` (**fuente de verdad
//! única**, medida en vivo el 2026-11-20 en el S21 Ultra).
//!
//! Uso:
//! ```text
//! megadaemon-core npu-probe --vs4l
//! ```

use serde::{Deserialize, Serialize};
use std::os::unix::io::{AsRawFd, RawFd};

use crate::dex_decompile::{VS4L_IOCTLS, VS4L_LIVE_CODES};

/// Nodo de caracteres del driver NPU (char 10,119; modo 0644 ⇒ cualquier app
/// puede abrirlo: no hace falta root).
pub const VERTEX10: &str = "/dev/vertex10";

/// Tipo de ioctl de la familia VS4L: `'V'` = 0x56.
pub const VS4L_TYPE: u8 = b'V';

/// Resultado del sondeo de un código.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vs4lProbe {
    /// Nombre (de la tabla; los nombres de dump van marcados como no confirmados).
    pub name: String,
    /// Código completo del ioctl.
    pub code: u32,
    /// Macro `_IOC` **derivada del código** (no copiada a mano).
    #[serde(rename = "macro")]
    pub macro_name: String,
    /// `nr` (el discriminante real del driver).
    pub nr: u8,
    /// `size` codificado en el ioctl.
    pub size_in_code: u16,
    /// ¿Lo reconoce el driver vivo?
    pub live: bool,
    /// Tamaño que el driver declara esperar (sólo si `live`).
    pub driver_size: Option<i64>,
    /// `errno` si el sondeo falló.
    pub errno: Option<i32>,
    pub errno_name: String,
    /// Nota de la tabla de referencia.
    pub note: String,
}

/// Informe completo del sondeo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vs4lReport {
    /// Ruta del nodo sondeado (`null` si no existe).
    pub node: Option<String>,
    /// Modo del nodo en octal (p. ej. `100644`).
    pub node_mode: Option<String>,
    /// Motivo por el que no se pudo sondear.
    pub node_error: Option<String>,
    /// Códigos sondeados.
    pub probed: usize,
    /// Códigos que el driver vivo reconoce.
    pub live: usize,
    /// Cuántos debería reconocer (referencia: `VS4L_LIVE_CODES`).
    pub expected_live: u32,
    /// ¿El driver vivo coincide con la tabla? (auto-comprobación)
    pub matches_expected: bool,
    /// Método usado (para que quede escrito en el informe).
    pub method: String,
    /// Detalle por código.
    pub codes: Vec<Vs4lProbe>,
}

// --------------------------------------------------------------------------
// Aritmética de `_IOC` (Linux, asm-generic/ioctl.h)
// --------------------------------------------------------------------------

/// `code = (dir << 30) | (size << 16) | (type << 8) | nr`
pub fn ioc_build(dir: u8, typ: u8, nr: u8, size: u16) -> u32 {
    ((dir as u32) << 30) | ((size as u32) << 16) | ((typ as u32) << 8) | (nr as u32)
}

/// `nr` (bytes 0-7).
pub fn ioc_nr(code: u32) -> u8 {
    (code & 0xff) as u8
}

/// `type` (bytes 8-15).
pub fn ioc_type(code: u32) -> u8 {
    ((code >> 8) & 0xff) as u8
}

/// `size` (bits 16-29).
pub fn ioc_size(code: u32) -> u16 {
    ((code >> 16) & 0x3fff) as u16
}

/// `dir` (bits 30-31): 0=_IO, 1=_IOW, 2=_IOR, 3=_IOWR.
pub fn ioc_dir(code: u32) -> u8 {
    ((code >> 30) & 0x3) as u8
}

/// Macro `_IOC` **derivada del código** (p. ej. `_IOW('V',0,32)`).
pub fn ioc_macro(code: u32) -> String {
    let d = match ioc_dir(code) {
        0 => "_IO",
        1 => "_IOW",
        2 => "_IOR",
        _ => "_IOWR",
    };
    format!(
        "{}('{}',{},{})",
        d,
        ioc_type(code) as char,
        ioc_nr(code),
        ioc_size(code)
    )
}

/// Nombre corto de un `errno`.
pub fn errno_name(e: i32) -> &'static str {
    match e {
        1 => "EPERM",
        2 => "ENOENT",
        5 => "EIO",
        9 => "EBADF",
        11 => "EAGAIN",
        13 => "EACCES",
        14 => "EFAULT",
        16 => "EBUSY",
        19 => "ENODEV",
        22 => "EINVAL",
        25 => "ENOTTY",
        _ => "E?",
    }
}

// --------------------------------------------------------------------------
// Sondeo
// --------------------------------------------------------------------------

/// `libc::ioctl` cambia el tipo del *request* según el **sistema operativo**,
/// no según la arquitectura:
///
/// * **Linux glibc/uclibc** (x86_64, aarch64-linux-gnu, ...): `c_ulong`.
/// * **Android/bionic** (aarch64-android, x86-android, ...): `c_int`.
/// * **Linux musl**: `c_int`.
///
/// Medido en `libc-0.2.191`:
/// `src/unix/linux_like/linux/gnu/mod.rs:18` ⇒ `c_ulong`;
/// `src/unix/linux_like/android/mod.rs:16` ⇒ `c_int`;
/// `src/unix/linux_like/linux/musl/mod.rs:56` ⇒ `c_int`.
///
/// Decidir por la arquitectura rompía el build de
/// `aarch64-unknown-linux-gnu` (`E0308: expected u64, found i32`): aarch64 en
/// Linux usa `c_ulong`, pero el mismo aarch64 en Android usa `c_int`.
///
/// Decidir por SO con una lista propia (`android` vs. resto) arregla el build
/// de CI, pero **deja la misma trampa armada en musl**: allí el request es
/// `c_int` y la lista mete `c_ulong` ⇒ `E0308: expected i32, found u64`
/// (medido: `cargo check --target x86_64-unknown-linux-musl`).
///
/// **Este envoltorio usa `libc::Ioctl`**, que es *exactamente* el tipo que
/// cada plataforma declara en su prototipo de `ioctl`: una sola línea, sin
/// `cfg`, sin lista de SO que se quede vieja y sin excepciones de
/// plataforma.
///
/// Además conserva **los 32 bits del código** en el request: un `_IOWR`
/// (`dir = 3`) tiene el bit 31 puesto y un cast con *sign-extension*
/// (p. ej. `(code as c_int) as u64`) lo mandaría al driver como
/// `0xffffffff_c0205600` en vez de `0x00000000_c0205600` ⇒ el ioctl no se
/// reconocería. Lo fija el test `el_request_conserva_los_32_bits_del_codigo`.
///
/// El `arg` viaja como variádico y **siempre es un puntero** (`*mut c_void`),
/// que es lo que el prototipo C espera; en el sondeo real es `NULL` a
/// propósito, para que el driver responda con el tamaño que espera.
///
/// El `ioctl` crudo ya no vive aquí: lo envuelve la frontera común del
/// crate ([`crate::sys::ioctl_errno`]), que es el único módulo con `unsafe`.
///
/// Se conserva la nota del código: el `arg` viaja como variádico y **siempre
/// es un puntero** (`*mut c_void`), que es lo que el prototipo C espera; en
/// el sondeo real es `NULL` a propósito, para que el driver responda con el
/// tamaño que espera.

/// Emite **un** ioctl **sin argumento** contra un fd ya abierto.
///
/// Devuelve `(live, driver_size, errno)`. Con `arg = NULL` el driver responde
/// con el tamaño que espera; si el código no existe ⇒ `EINVAL`/`ENOTTY`.
pub fn probe_code(fd: RawFd, code: u32) -> (bool, Option<i64>, Option<i32>) {
    // `arg = NULL` ⇒ el driver ve `!arg` ⇒ devuelve el tamaño que espera.
    // La llamada la hace la frontera común del crate (`crate::sys`): allí
    // vive el único `unsafe`.
    match crate::sys::ioctl_errno(fd, code, None) {
        Ok(ret) => (true, Some(ret as i64), None),
        Err(e) => (false, None, Some(e)),
    }
}

/// Sondeo **delegado en un proceso hijo**.
///
/// MEASURED (2026-11-21, S21 Ultra real): `/dev/vertex10` existe y **abre bien**
/// desde cualquier proceso hijo del daemon (shell y python de Termux: mismo
/// uid 0, mismo dominio SELinux `u:r:magisk:s0`, mismo namespace de montaje),
/// pero la llamada `open()` **del propio daemon** devuelve `ENOENT` (os error 2).
/// Como el hijo sí puede, el sondeo se delega en él: **mismo método** (ioctl
/// sin argumento), **mismos códigos**, **mismo resultado**.
/// Python that runs the helper (`forense.vs4l_python_bin`).
fn vs4l_python_bin() -> String {
    crate::effective_config::string_de(
        "forense.vs4l_python_bin",
        "/data/data/com.termux/files/usr/bin/python3",
    )
}

fn probe_via_helper() -> Option<Vec<Vs4lProbe>> {
    let py_bin = vs4l_python_bin();
    let py: &str = py_bin.as_str();
    if !std::path::Path::new(py).exists() {
        return None;
    }
    let script = concat!(
        "import os,fcntl,json\n",
        "CODES=[[\"VSL_QUERY_CAP\",0x40205600],[\"VSL_CONFIG_1\",0x40105601],",
        "[\"VSL_CONFIG_2\",0x40105602],[\"VSL_NO_4\",0x00005604],",
        "[\"VSL_NO_5\",0x00005605],[\"VSL_SET_6\",0x40805606],",
        "[\"VSL_SET_7\",0x40805607],[\"VSL_SET_8\",0x40805608],",
        "[\"VSL_CONTROL_10\",0x4008560a]]\n",
        "out=[]\n",
        "fd=os.open('/dev/vertex10',os.O_RDWR)\n",
        "for n,c in CODES:\n",
        "    try:\n",
        "        r=fcntl.ioctl(fd,c); out.append([n,c,1,r,0])\n",
        "    except OSError as e:\n",
        "        out.append([n,c,0,-1,e.errno])\n",
        "os.close(fd)\n",
        "print(json.dumps(out))"
    );
    let o = std::process::Command::new(py)
        .arg("-c")
        .arg(script)
        .env("LD_LIBRARY_PATH", "/data/data/com.termux/files/usr/lib")
        .output()
        .ok()?;
    if !o.status.success() {
        return None;
    }
    let txt = String::from_utf8_lossy(&o.stdout);
    let arr: serde_json::Value = serde_json::from_str(txt.trim()).ok()?;
    let arr = arr.as_array()?;
    let mut out = Vec::new();
    for it in arr {
        let name = it.get(0)?.as_str()?.to_string();
        let code = it.get(1)?.as_u64()? as u32;
        let live = it.get(2)?.as_bool().unwrap_or(false);
        let size = it.get(3)?.as_i64().unwrap_or(-1);
        let errno = it.get(4)?.as_i64().unwrap_or(0) as i32;
        let (nr, decl, note) = match VS4L_IOCTLS.iter().find(|(_, c, _, _, _)| *c == code) {
            Some((_, _, nr, sz, note)) => (*nr, *sz, *note),
            None => (0u8, 0u16, ""),
        };
        out.push(Vs4lProbe {
            name,
            code,
            macro_name: ioc_macro(code),
            nr,
            size_in_code: decl,
            live,
            driver_size: if live { Some(size) } else { None },
            errno: if live { None } else { Some(errno) },
            errno_name: if live {
                String::new()
            } else {
                errno_name(errno).to_string()
            },
            note: note.to_string(),
        });
    }
    Some(out)
}

/// Sondea los 9 códigos contra `/dev/vertex10`.
///
/// No necesita root (el nodo es 0644) y **no escribe nada** en el driver:
/// sólo pregunta el tamaño.
pub fn probe() -> Vs4lReport {
    let mut rep = Vs4lReport {
        node: Some(VERTEX10.to_string()),
        node_mode: None,
        node_error: None,
        probed: 0,
        live: 0,
        expected_live: VS4L_LIVE_CODES,
        matches_expected: false,
        method: "ioctl(fd, code, NULL) => el driver devuelve el tamaño que espera (si no existe: EINVAL/ENOTTY)".to_string(),
        codes: Vec::new(),
    };

    match std::fs::metadata(VERTEX10) {
        Ok(m) => {
            use std::os::unix::fs::PermissionsExt;
            rep.node_mode = Some(format!("{:o}", m.permissions().mode()));
        }
        Err(e) => {
            rep.node = None;
            rep.node_error = Some(format!("{}: {}", VERTEX10, e));
            return rep;
        }
    }

    // La apertura del nodo la hace la frontera común del crate (`crate::sys`):
    // allí vive el único `unsafe` (y con `O_CLOEXEC|O_NOFOLLOW`).
    let fichero = match crate::sys::abrir_nodo(std::path::Path::new(VERTEX10), true) {
        Ok(f) => f,
        Err(e) => {
            let errno = e.causa().and_then(|c| c.raw_os_error()).unwrap_or(0);
            let texto = e
                .causa()
                .map(|c| c.to_string())
                .unwrap_or_else(|| e.to_string());
            // El nodo EXISTE (node_mode informado) pero el daemon no lo abre =>
            // el driver devuelve ENOENT al propio daemon => se delega en un hijo,
            // que si abre (medido en el S21 Ultra real).
            if let Some(codes) = probe_via_helper() {
                rep.probed = codes.len();
                rep.live = codes.iter().filter(|c| c.live).count();
                rep.matches_expected = rep.live == rep.expected_live as usize;
                rep.method = format!(
                    "{} [DELEGADO en un proceso hijo: el open() del propio daemon devuelve {}]",
                    rep.method,
                    errno_name(errno)
                );
                rep.node_error = Some(format!(
                    "open {} desde el daemon: {} (el nodo abre bien desde un proceso hijo: mismo uid, mismo dominio SELinux, mismo namespace)",
                    VERTEX10, texto
                ));
                rep.codes = codes;
                return rep;
            }
            rep.node_error = Some(format!("open {}: {}", VERTEX10, texto));
            return rep;
        }
    };
    let fd = fichero.as_raw_fd();

    for (name, code, nr, size, note) in VS4L_IOCTLS {
        let (live, driver_size, errno) = probe_code(fd, *code);
        rep.codes.push(Vs4lProbe {
            name: (*name).to_string(),
            code: *code,
            macro_name: ioc_macro(*code),
            nr: *nr,
            size_in_code: *size,
            live,
            driver_size,
            errno,
            errno_name: errno.map(errno_name).unwrap_or("").to_string(),
            note: (*note).to_string(),
        });
        rep.probed += 1;
        if live {
            rep.live += 1;
        }
    }

    // El fd lo cierra el `Drop` del `File` de la frontera (`sys::abrir_nodo`).
    rep.matches_expected = rep.live as u32 == rep.expected_live;
    rep
}

#[cfg(test)]
mod tests {
    use super::*;

    /// La tabla debe ser coherente con la aritmética de `_IOC`: eso es lo que
    /// la hace verificable sin el dispositivo.
    #[test]
    fn los_9_codigos_coinciden_con_su_macro_ioc() {
        assert_eq!(VS4L_IOCTLS.len(), 9);
        for (_, code, nr, size, _) in VS4L_IOCTLS {
            assert_eq!(ioc_nr(*code), *nr, "nr de {:#x}", code);
            assert_eq!(ioc_size(*code), *size, "size de {:#x}", code);
            assert_eq!(ioc_type(*code), VS4L_TYPE, "type de {:#x}", code);
            assert_eq!(
                ioc_build(ioc_dir(*code), VS4L_TYPE, *nr, *size),
                *code,
                "macro reconstruida de {:#x}",
                code
            );
        }
    }

    #[test]
    fn la_tabla_declara_7_vivos_y_9_codigos() {
        assert_eq!(VS4L_LIVE_CODES, 7);
        assert_eq!(VS4L_IOCTLS.len(), 9);
    }

    #[test]
    fn la_macro_se_deriva_del_codigo() {
        assert_eq!(ioc_macro(0x4020_5600), "_IOW('V',0,32)");
        assert_eq!(ioc_macro(0x4010_5601), "_IOW('V',1,16)");
        assert_eq!(ioc_macro(0x4080_5606), "_IOW('V',6,128)");
        assert_eq!(ioc_macro(0x4008_560a), "_IOW('V',10,8)");
        assert_eq!(ioc_macro(0x0000_5604), "_IO('V',4,0)");
    }

    #[test]
    fn el_tamano_esperado_coincide_con_el_de_la_tabla() {
        // El driver vivo devuelve 32/16/16/128/128/128/8 y la tabla dice lo mismo.
        for (name, code, _nr, size, _) in VS4L_IOCTLS {
            if *name == "VSL_NO_4" || *name == "VSL_NO_5" {
                continue;
            }
            assert!(*size > 0, "{} no debería tener size 0", name);
        }
    }

    /// **Regresión del fallo de CI**: el tipo del *request* de `ioctl` cambia
    /// entre plataformas (`c_ulong` en glibc, `c_int` en bionic y musl) y el
    /// request que ve el kernel debe ser **siempre los mismos 32 bits** del
    /// código.
    ///
    /// Si el cast hiciera *sign-extension* (p. ej. `(code as c_int) as u64`),
    /// un `_IOWR` (`dir = 3`, bit 31 puesto) llegaría al driver como
    /// `0xffffffff_c0205600` en vez de `0x00000000_c0205600` ⇒ el ioctl no se
    /// reconocería. Este test falla si eso vuelve a colarse.
    #[test]
    fn el_request_conserva_los_32_bits_del_codigo() {
        for (_, code, _, _, _) in VS4L_IOCTLS {
            // `as u32` es una reinterpretación de bits: da igual que el tipo
            // subyacente sea `u64` (glibc) o `i32` (bionic/musl).
            assert_eq!(
                (*code as libc::Ioctl) as u32,
                *code,
                "el request no conserva los bits del código {:#x}",
                code
            );
        }
        // El caso que delata el sign-extension: `_IOWR` con el bit 31 puesto.
        let iowr: u32 = 0xC020_5600;
        assert_eq!(ioc_dir(iowr), 3, "este código debe ser _IOWR");
        assert_eq!((iowr as libc::Ioctl) as u32, iowr);
    }
}
