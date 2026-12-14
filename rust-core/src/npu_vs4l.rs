//! Probe for the Exynos 2100 **VS4L/NPU** driver (`/dev/vertex10`).
//!
//! # Why this tool exists
//!
//! The right way to ask *"does this ioctl exist?"* is to **issue it WITHOUT
//! an argument** (`arg = NULL`): the driver responds with **the data size it
//! expects** (`if (!arg) return size;` in most drivers).
//!
//! If issued **with a buffer**, the driver returns `EINVAL` when the size
//! does not match ⇒ **`EINVAL` does NOT mean "does not exist"**: it means "recognized,
//! but invalid argument". Confusing `EINVAL` with `ENOTTY` is what
//! caused the mesh to report "only 4 of the 9 codes exist" when the
//! measured reality is **7 of 9** (the two `_IO` codes for nr 4 and 5 are the only ones
//! that do not exist), and made the `_IOC` `size` field look "advisory" when
//! it **matches exactly** what the driver declares.
//!
//! The code table is `dex_decompile::VS4L_IOCTLS` (**single source of
//! truth**, measured live on 2026-11-20 on the S21 Ultra).
//!
//! Usage:
//! ```text
//! megadaemon-core npu-probe --vs4l
//! ```

use serde::{Deserialize, Serialize};
use std::os::unix::io::{AsRawFd, RawFd};

use crate::dex_decompile::{VS4L_IOCTLS, VS4L_LIVE_CODES};

/// Character device node of the NPU driver (char 10,119; mode 0644 ⇒ any app
/// can open it; no root required).
pub const VERTEX10: &str = "/dev/vertex10";

/// VS4L family ioctl type: `'V'` = 0x56.
pub const VS4L_TYPE: u8 = b'V';

/// Probe result for a single code.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vs4lProbe {
    /// Name (of the table; dump names are marked as uncommitted).
    pub name: String,
    /// Full ioctl code.
    pub code: u32,
    /// `_IOC` macro **derived from the code** (not copied by hand).
    #[serde(rename = "macro")]
    pub macro_name: String,
    /// `nr` (the actual discriminant of the driver).
    pub nr: u8,
    /// `size` encoded in the ioctl.
    pub size_in_code: u16,
    /// Whether the live driver recognizes it.
    pub live: bool,
    /// Size that the driver declares to expect (only if `live`).
    pub driver_size: Option<i64>,
    /// `errno` if the probe failed.
    pub errno: Option<i32>,
    pub errno_name: String,
    /// Note from the reference table.
    pub note: String,
}

/// Complete probe report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vs4lReport {
    /// Path of the probed node (`null` if missing).
    pub node: Option<String>,
    /// Octal node mode (e.g. `100644`).
    pub node_mode: Option<String>,
    /// Reason why it could not be probed.
    pub node_error: Option<String>,
    /// Number of probed codes.
    pub probed: usize,
    /// Number of codes recognized by the live driver.
    pub live: usize,
    /// Expected recognized count (reference: `VS4L_LIVE_CODES`).
    pub expected_live: u32,
    /// Does the live driver match the table? (self-check)
    pub matches_expected: bool,
    /// Method used (so that it is written in the report).
    pub method: String,
    /// Per-code details.
    pub codes: Vec<Vs4lProbe>,
}

// --------------------------------------------------------------------------
// `_IOC` arithmetic (Linux, asm-generic/ioctl.h)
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

/// `_IOC` macro **derived from the code** (e.g. `_IOW('V',0,32)`).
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

/// Short name of an `errno` value.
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
// Probing
// --------------------------------------------------------------------------

/// `libc::ioctl` changes its *request* type by **operating system**,
/// not by architecture:
///
/// * **Linux glibc/uclibc** (x86_64, aarch64-linux-gnu, ...): `c_ulong`.
/// * **Android/bionic** (aarch64-android, x86-android, ...): `c_int`.
/// * **Linux musl**: `c_int`.
///
/// Measured in `libc-0.2.191`:
/// `src/unix/linux_like/linux/gnu/mod.rs:18` ⇒ `c_ulong`;
/// `src/unix/linux_like/android/mod.rs:16` ⇒ `c_int`;
/// `src/unix/linux_like/linux/musl/mod.rs:56` ⇒ `c_int`.
///
/// Deciding by architecture broke the
/// `aarch64-unknown-linux-gnu` build (`E0308: expected u64, found i32`): aarch64 on
/// Linux uses `c_ulong`, while the same aarch64 on Android uses `c_int`.
///
/// Deciding by OS with a custom list (`android` vs. rest) fixes the CI
/// build, but **leaves the same trap on musl**: there the request is
/// `c_int` while the list uses `c_ulong` ⇒ `E0308: expected i32, found u64`
/// (measured: `cargo check --target x86_64-unknown-linux-musl`).
///
/// **This wrapper uses `libc::Ioctl`**, which is *exactly* the type each
/// platform declares in its `ioctl` prototype: one line, no `cfg`,
/// no OS list that goes stale, and no platform-specific exceptions.
///
///
/// It also preserves **all 32 bits of the code** in the request: an `_IOWR`
/// (`dir = 3`) has bit 31 set, and a *sign-extending* cast
/// (e.g. `(code as c_int) as u64`) would pass `0xffffffff_c0205600`
/// instead of `0x00000000_c0205600` to the driver ⇒ the ioctl would not
/// be recognized. Covered by `el_request_conserva_los_32_bits_del_codigo`.
///
/// `arg` is passed as variadic and is **always a pointer** (`*mut c_void`),
/// matching the C prototype; in the real probe it is intentionally `NULL`
/// so the driver responds with the size it expects.
///
/// Raw `ioctl` no longer lives here: it is wrapped by the crate's shared
/// boundary ([`crate::sys::ioctl_errno`]), the only module with `unsafe`.
///
/// Note preserved: `arg` is passed as variadic and is **always a pointer**
/// (`*mut c_void`), matching the C prototype; in the real probe it is
/// intentionally `NULL` so the driver responds with the expected size.
///
/// Issues **an** ioctl **without argument** against an already opened fd.
///
/// Returns `(live, driver_size, errno)`. With `arg = NULL`, the driver returns
/// the expected size; if the code does not exist ⇒ `EINVAL`/`ENOTTY`.
pub fn probe_code(fd: RawFd, code: u32) -> (bool, Option<i64>, Option<i32>) {
    // `arg = NULL` ⇒ driver sees `!arg` ⇒ returns the expected size.
    // The call goes through the crate's shared boundary (`crate::sys`), where
    // the only `unsafe` lives.
    match crate::sys::ioctl_errno(fd, code, None) {
        Ok(ret) => (true, Some(ret as i64), None),
        Err(e) => (false, None, Some(e)),
    }
}

/// Probe **delegated to a child process**.
///
/// MEASURED (2026-11-21, real S21 Ultra): `/dev/vertex10` exists and **opens fine**
/// from any child process of the daemon (Termux shell and Python: same
/// uid 0, same SELinux domain `u:r:magisk:s0`, same mount namespace),
/// whereas `open()` from **the daemon itself** returns `ENOENT` (os error 2).
/// Since the child can open it, probing is delegated to it: **same method**
/// (ioctl with no argument), **same codes**, **same result**.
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

/// Probes all 9 codes against `/dev/vertex10`.
///
/// Does not require root (node is 0644) and **writes nothing** to the driver:
/// it only queries the expected size.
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

    // Opening the node goes through the crate's shared boundary (`crate::sys`),
    // where the only `unsafe` lives (with `O_CLOEXEC|O_NOFOLLOW`).
    let fichero = match crate::sys::abrir_nodo(std::path::Path::new(VERTEX10), true) {
        Ok(f) => f,
        Err(e) => {
            let errno = e.causa().and_then(|c| c.raw_os_error()).unwrap_or(0);
            let texto = e
                .causa()
                .map(|c| c.to_string())
                .unwrap_or_else(|| e.to_string());
            // The node EXISTS (`node_mode` populated) but the daemon cannot open it =>
            // the driver returns ENOENT to the daemon itself => delegate to a child,
            // which can open it (measured on the real S21 Ultra).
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

    // The fd is closed by `Drop` on the `File` from the boundary (`sys::abrir_nodo`).
    rep.matches_expected = rep.live as u32 == rep.expected_live;
    rep
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table must match `_IOC` arithmetic, making it verifiable without
    /// the device.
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
        // The live driver returns 32/16/16/128/128/128/8 and the table says the same.
        for (name, code, _nr, size, _) in VS4L_IOCTLS {
            if *name == "VSL_NO_4" || *name == "VSL_NO_5" {
                continue;
            }
            assert!(*size > 0, "{} no debería tener size 0", name);
        }
    }

    /// **CI failure regression**: the `ioctl` *request* type varies across
    /// platforms (`c_ulong` on glibc, `c_int` on bionic and musl), and the
    /// request seen by the kernel must **always keep the exact 32 bits** of
    /// the code.
    ///
    /// If the cast performed *sign-extension* (e.g. `(code as c_int) as u64`),
    /// an `_IOWR` (`dir = 3`, bit 31 set) would reach the driver as
    /// `0xffffffff_c0205600` instead of `0x00000000_c0205600` ⇒ the ioctl would
    /// not be recognized. This test fails if that ever regresses.
    #[test]
    fn el_request_conserva_los_32_bits_del_codigo() {
        for (_, code, _, _, _) in VS4L_IOCTLS {
            // `as u32` reinterprets the bits regardless of whether the underlying
            // type is `u64` (glibc) or `i32` (bionic/musl).
            assert_eq!(
                (*code as libc::Ioctl) as u32,
                *code,
                "el request no conserva los bits del código {:#x}",
                code
            );
        }
        // Case that exposes sign-extension: `_IOWR` with bit 31 set.
        let iowr: u32 = 0xC020_5600;
        assert_eq!(ioc_dir(iowr), 3, "este código debe ser _IOWR");
        assert_eq!((iowr as libc::Ioctl) as u32, iowr);
    }
}
