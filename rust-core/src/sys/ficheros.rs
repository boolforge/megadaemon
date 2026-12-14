//! **Crate file semantics**: a single source of truth.
//!
//! WHY A FILE MODULE AT THE BORDER
//! ----------------------------------------------
//! Opening and creating files is where security flaws creep in: a
//! `O_CREAT` without `O_EXCL` steps on another's file, an `open` without
//! `O_NOFOLLOW` follows a symbolic link placed in between, and
//! a file created with the `umask` of the process remains with permissions
//! wrong.  Here the semantics are **one** for the entire crate:
//!
//! * **a symbolic link is never** followed (neither on creation nor on opening);
//! * **never** overwrites an existing file on creation (`O_EXCL`);
//! * newly created files get mode **0600** (or requested mode) with `O_CLOEXEC`; writes are **atomic** (temp + `fsync` + `rename` + directory `fsync`)
//!   when the file is ours;
//! * errors are **typed** (`Error::Inseguro` for a symlink, `Error::NoUtf8`
//!   for non-UTF-8 content) and there is **never** an `unwrap()`.
//!
//! DECISION THAT IS OUT OF HERE
//! --------------------------------
//! [`escribir_atomico`] **replaces** the file (and changes its
//! owner). Some modules need to write **in place** (truncating)
//! to preserve the owner of a file belonging to another `uid`
//! (on mobile, an app file). Those modules use
//! [`abrir_para_escribir_sin_seguir`] + [`sincronizar`] and NOT this function: the
//! "in-place" vs "rename" decision belongs to the module that owns the file; what
//! is shared is safety (`O_NOFOLLOW`) and durability (`fsync`).

use super::{Error, Result};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

/// Counter for unique temporary names (within the same directory).
static CONTADOR_TMP: AtomicU64 = AtomicU64::new(0);

/// Convert a system error into a typed error **unifying** the case
/// "path is a symbolic link": the kernel reports it as `EEXIST` on
/// creation (`O_EXCL`) and as `ELOOP` on open (`O_NOFOLLOW`), but the
/// diagnosis for the caller must always be the same.
fn clasificar_ruta(path: &Path, operacion: &'static str, causa: io::Error) -> Error {
    if es_enlace_simbolico(path) {
        return Error::Inseguro {
            motivo: format!("{} es un enlace simbolico", path.display()),
        };
    }
    Error::Sys { operacion, causa }
}

/// Does the path exist (without following symbolic links)?
///
/// A broken symbolic link **does** "exist": what exists is the link.
pub fn existe(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// Is the path a symbolic link?
pub fn es_enlace_simbolico(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(md) => md.file_type().is_symlink(),
        Err(_) => false,
    }
}

/// Create the file **exclusively**: `O_CREAT|O_EXCL|O_CLOEXEC`.
///
/// * If it already exists ⇒ error (`EEXIST`): **never** overwrites a file.
/// * If the path is a symbolic link ⇒ [`Error::Inseguro`]: **never**
///   follows a link.
/// * The mode is applied **only on creation**; since `umask` may mask bits,
///   `fchmod` corrects it so the mode is exact.
pub fn crear_exclusivo(path: &Path, modo: u32) -> Result<()> {
    if es_enlace_simbolico(path) {
        return Err(Error::Inseguro {
            motivo: format!("{} es un enlace simbolico", path.display()),
        });
    }
    let mut opciones = OpenOptions::new();
    opciones
        .write(true)
        .create_new(true)
        .mode(modo & 0o777)
        .custom_flags(libc::O_CLOEXEC);
    match opciones.open(path) {
        Ok(f) => {
            f.set_permissions(fs::Permissions::from_mode(modo & 0o777))
                .map_err(|e| Error::Sys {
                    operacion: "crear_exclusivo (fchmod)",
                    causa: e,
                })?;
            Ok(())
        }
        Err(e) => Err(clasificar_ruta(path, "crear_exclusivo", e)),
    }
}

/// Create the file exclusively with **private** mode (`0600`).
pub fn crear_exclusivo_privado(path: &Path) -> Result<()> {
    crear_exclusivo(path, 0o600)
}

/// Open the file **without following links**: `O_NOFOLLOW|O_CLOEXEC|O_RDONLY`.
pub fn abrir_sin_seguir_enlaces(path: &Path) -> Result<File> {
    if es_enlace_simbolico(path) {
        return Err(Error::Inseguro {
            motivo: format!("{} es un enlace simbolico", path.display()),
        });
    }
    let mut opciones = OpenOptions::new();
    opciones
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    opciones
        .open(path)
        .map_err(|e| clasificar_ruta(path, "abrir_sin_seguir_enlaces", e))
}

/// Open to **write** without following links:
/// `O_WRONLY|O_CREAT|O_NOFOLLOW|O_CLOEXEC`, with mode `0600` if created.
///
/// If the file **already exists**, it retains its mode (mode is only set
/// when created).
pub fn abrir_para_escribir_sin_seguir(path: &Path) -> Result<File> {
    if es_enlace_simbolico(path) {
        return Err(Error::Inseguro {
            motivo: format!("{} es un enlace simbolico", path.display()),
        });
    }
    let nuevo = !existe(path);
    let mut opciones = OpenOptions::new();
    opciones
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    let f = opciones
        .open(path)
        .map_err(|e| clasificar_ruta(path, "abrir_para_escribir_sin_seguir", e))?;
    if nuevo {
        f.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|e| Error::Sys {
                operacion: "abrir_para_escribir_sin_seguir (fchmod)",
                causa: e,
            })?;
    }
    Ok(f)
}

/// Write **atomically**: `O_EXCL|O_CLOEXEC` temp file in the **same
/// directory** + `fsync` + `rename` + directory `fsync`.
///
/// * If the target is a symbolic link ⇒ [`Error::Inseguro`]: **not**
///   replaced.
/// * If anything fails, the temp file is deleted (best-effort) and the target stays
///   **intact**.
pub fn escribir_atomico_con_modo(path: &Path, datos: &[u8], modo: u32) -> Result<()> {
    if es_enlace_simbolico(path) {
        return Err(Error::Inseguro {
            motivo: format!("{} es un enlace simbolico: no se sustituye", path.display()),
        });
    }
    let directorio = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let nombre = path.file_name().and_then(|n| n.to_str()).unwrap_or("datos");
    let temporal = directorio.join(format!(
        ".{}.tmp-{}-{}",
        nombre,
        std::process::id(),
        CONTADOR_TMP.fetch_add(1, Ordering::Relaxed)
    ));
    let resultado = (|| -> Result<()> {
        let mut opciones = OpenOptions::new();
        opciones
            .write(true)
            .create_new(true)
            .mode(modo & 0o777)
            .custom_flags(libc::O_CLOEXEC);
        let mut f = opciones.open(&temporal).map_err(|e| Error::Sys {
            operacion: "escribir_atomico (abrir temporal)",
            causa: e,
        })?;
        f.set_permissions(fs::Permissions::from_mode(modo & 0o777))
            .map_err(|e| Error::Sys {
                operacion: "escribir_atomico (fchmod temporal)",
                causa: e,
            })?;
        f.write_all(datos).map_err(|e| Error::Sys {
            operacion: "escribir_atomico (escribir)",
            causa: e,
        })?;
        f.sync_all().map_err(|e| Error::Sys {
            operacion: "escribir_atomico (fsync)",
            causa: e,
        })?;
        drop(f);
        fs::rename(&temporal, path).map_err(|e| Error::Sys {
            operacion: "escribir_atomico (rename)",
            causa: e,
        })?;
        // Directory `fsync` makes the rename durable.
        if let Ok(d) = abrir_directorio(directorio) {
            let _ = d.sync_all();
        }
        Ok(())
    })();
    if resultado.is_err() {
        let _ = fs::remove_file(&temporal);
    }
    resultado
}

/// Write atomically with **private** mode (`0600`).
pub fn escribir_atomico(path: &Path, datos: &[u8]) -> Result<()> {
    escribir_atomico_con_modo(path, datos, 0o600)
}

/// Reads a text with **size limit** (does not load a huge file in memory).
///
/// * If the file exceeds `max_bytes` ⇒ typed error.
/// * If the content is not UTF-8 ⇒ [`Error::NoUtf8`] (kept separate from the
///   size error).
pub fn leer_texto_con_tope(path: &Path, max_bytes: u64) -> Result<String> {
    let f = abrir_sin_seguir_enlaces(path)?;
    let meta = f.metadata().map_err(|e| Error::Sys {
        operacion: "leer_texto_con_tope (stat)",
        causa: e,
    })?;
    if meta.len() > max_bytes {
        return Err(Error::Sys {
            operacion: "leer_texto_con_tope",
            causa: io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "{} pesa {} B y el tope es {} B",
                    path.display(),
                    meta.len(),
                    max_bytes
                ),
            ),
        });
    }
    let mut buffer = Vec::new();
    let mut lector = (&f).take(max_bytes.saturating_add(1));
    lector.read_to_end(&mut buffer).map_err(|e| Error::Sys {
        operacion: "leer_texto_con_tope (leer)",
        causa: e,
    })?;
    if buffer.len() as u64 > max_bytes {
        return Err(Error::Sys {
            operacion: "leer_texto_con_tope",
            causa: io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} supera el tope de {} B", path.display(), max_bytes),
            ),
        });
    }
    String::from_utf8(buffer).map_err(|_| Error::NoUtf8 {
        ruta: path.display().to_string(),
    })
}

/// Open a directory (`O_DIRECTORY|O_CLOEXEC`) for `fsync` and `openat`.
pub fn abrir_directorio(path: &Path) -> Result<File> {
    let mut opciones = OpenOptions::new();
    opciones
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_CLOEXEC);
    opciones.open(path).map_err(|e| Error::Sys {
        operacion: "abrir_directorio",
        causa: e,
    })
}

/// Sync an already-open file (`fsync`) so data reaches disk.
///
/// Kept separate from [`escribir_atomico`] on purpose (see module docs): some modules
/// need to write **in place** to avoid changing the owner of the
/// file.
pub fn sincronizar(f: &File) -> Result<()> {
    f.sync_all().map_err(|e| Error::Sys {
        operacion: "sincronizar (fsync)",
        causa: e,
    })
}

/// Change an existing file's mode to `0600` (best-effort, typed).
///
/// If the path is a symbolic link ⇒ [`Error::Inseguro`]: **not** followed.
pub fn endurecer_fichero(path: &Path) -> Result<()> {
    let f = abrir_sin_seguir_enlaces(path)?;
    f.set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|e| Error::Sys {
            operacion: "endurecer_fichero (fchmod)",
            causa: e,
        })?;
    Ok(())
}

/// Delete the file if it exists (**idempotent**: `Ok(false)` if absent).
///
/// If the path is a symbolic link ⇒ [`Error::Inseguro`] (neither deleted nor
/// followed: the caller decides).
pub fn eliminar_si_existe(path: &Path) -> Result<bool> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(Error::Sys {
            operacion: "eliminar_si_existe (stat)",
            causa: e,
        }),
        Ok(md) => {
            if md.file_type().is_symlink() {
                return Err(Error::Inseguro {
                    motivo: format!("{} es un enlace simbolico: no se borra", path.display()),
                });
            }
            if md.is_dir() {
                return Err(Error::Sys {
                    operacion: "eliminar_si_existe",
                    causa: io::Error::new(io::ErrorKind::IsADirectory, "es un directorio"),
                });
            }
            match fs::remove_file(path) {
                Ok(()) => Ok(true),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
                Err(e) => Err(Error::Sys {
                    operacion: "eliminar_si_existe",
                    causa: e,
                }),
            }
        }
    }
}

/// Create a **private** directory (`0700`) idempotently.
pub fn crear_directorio_privado(path: &Path) -> Result<()> {
    let mut constructor = fs::DirBuilder::new();
    constructor.recursive(true).mode(0o700);
    constructor.create(path).map_err(|e| Error::Sys {
        operacion: "crear_directorio_privado",
        causa: e,
    })?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(|e| Error::Sys {
        operacion: "crear_directorio_privado (chmod)",
        causa: e,
    })?;
    Ok(())
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Private temporary directory per test (no shared `/tmp`).
    fn dir_de_test(nombre: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!(
            "md-sys-ficheros-{}-{}-{}",
            std::process::id(),
            nombre,
            CONTADOR_TMP.fetch_add(1, Ordering::Relaxed)
        ));
        crear_directorio_privado(&d).expect("crear directorio de test");
        d
    }

    #[test]
    fn crear_exclusivo_no_pisa_y_nace_privado() {
        let d = dir_de_test("exclusivo");
        let f = d.join("datos.bin");
        crear_exclusivo_privado(&f).expect("crear");
        // Second attempt: error (never overwrites).
        assert!(crear_exclusivo_privado(&f).is_err(), "no debe pisar");
        // Exact mode 0600 (`umask` does not mask it).
        let md = std::fs::symlink_metadata(&f).expect("stat");
        assert_eq!(md.permissions().mode() & 0o777, 0o600);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn la_escritura_atomica_deja_el_contenido_y_el_temporal_no() {
        let d = dir_de_test("atomico");
        let f = d.join("datos.txt");
        escribir_atomico(&f, b"hola").expect("escribir");
        assert_eq!(leer_texto_con_tope(&f, 1024).expect("leer"), "hola");
        // There is no temporary left in the directory.
        let restos: Vec<_> = fs::read_dir(&d)
            .expect("leer dir")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.contains(".tmp-"))
            .collect();
        assert!(restos.is_empty(), "temporales: {:?}", restos);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn un_enlace_simbolico_es_inseguro() {
        let d = dir_de_test("enlace");
        let real = d.join("real.txt");
        fs::write(&real, b"x").expect("write");
        let enlace = d.join("enlace.txt");
        std::os::unix::fs::symlink(&real, &enlace).expect("symlink");
        assert!(es_enlace_simbolico(&enlace));
        assert!(
            existe(&enlace),
            "el enlace existe aunque apunte a algo real"
        );
        assert!(
            matches!(
                crear_exclusivo_privado(&enlace),
                Err(Error::Inseguro { .. })
            ),
            "crear sobre un enlace debe ser Inseguro"
        );
        assert!(abrir_sin_seguir_enlaces(&enlace).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn el_tope_de_lectura_y_el_utf8_tienen_errores_distintos() {
        let d = dir_de_test("lectura");
        let f = d.join("datos.txt");
        escribir_atomico(&f, b"0123456789").expect("escribir");
        assert!(leer_texto_con_tope(&f, 4).is_err(), "el tope debe cortar");
        let bin = d.join("bin.dat");
        escribir_atomico(&bin, &[0xff, 0xfe, 0xfd]).expect("escribir");
        assert!(
            matches!(leer_texto_con_tope(&bin, 1024), Err(Error::NoUtf8 { .. })),
            "contenido binario debe ser NoUtf8"
        );
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn borrar_es_idempotente() {
        let d = dir_de_test("borrar");
        let f = d.join("datos.txt");
        escribir_atomico(&f, b"x").expect("escribir");
        assert!(eliminar_si_existe(&f).expect("borrar"));
        assert!(!eliminar_si_existe(&f).expect("borrar otra vez"));
        let _ = fs::remove_dir_all(&d);
    }
}

/// A memory-mapped, **READ-ONLY** file.
///
/// MEASURED (2026-11-30): implemented with `libc::mmap` rather than the
/// `memmap2` crate, for two measured reasons:
/// * the **type bench** (`md-gates tipos`) compiles this file
///   with `rustc --emit=metadata` and WITHOUT cargo: it only has the `libc` rlib,
///   so an extra external dependency (like `memmap2`) would prevent it from
///   validating this file (which is exactly what needs to be validated);
/// * `libc` is already a crate dependency ⇒ **zero** new dependencies.
///
/// The `unsafe` lives here (at the boundary) and the rest of the crate receives a
/// `&[u8]`.
pub struct Mapa {
    ptr: *mut u8,
    len: usize,
}

impl Mapa {
    /// Maps a file in memory to read it **without copying it**.
    ///
    /// Returns `None` if the file is empty (a 0-byte `mmap` fails) or if the
    /// kernel disallows mapping it (the caller must fall back to
    /// [`std::fs::read`]).
    ///
    /// # Contract
    ///
    /// The mapping is **READ-ONLY** and the file **is not mutated** while
    /// the mapping is alive (the caller does not expose `&mut File`).
    pub fn mapear(f: &File) -> Option<Mapa> {
        let len = f.metadata().ok()?.len() as usize;
        if len == 0 {
            return None;
        }
        // SAFETY: `fd` is a valid, OPEN file descriptor (the mapping can only
        // exist while the file is open); `PROT_READ` with
        // `MAP_PRIVATE` ⇒ the mapping is READ-ONLY and process writes
        // do not modify the file (nor vice versa).
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ,
                libc::MAP_PRIVATE,
                std::os::unix::io::AsRawFd::as_raw_fd(f),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return None;
        }
        Some(Mapa {
            ptr: ptr as *mut u8,
            len,
        })
    }

    /// The mapped bytes.
    pub fn as_slice(&self) -> &[u8] {
        // SAFETY: pointer and length came from `mmap` (which guarantees
        // `len` mapped bytes) and the mapping remains live for the lifetime of `self`.
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl std::ops::Deref for Mapa {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        self.as_slice()
    }
}

impl Drop for Mapa {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: `self.ptr`/`self.len` were returned by `mmap` and the
            // mapping has not been freed before (only this `Drop` frees it).
            unsafe {
                libc::munmap(self.ptr as *mut libc::c_void, self.len);
            }
        }
    }
}

// SAFETY: the map is READ ONLY and does not write to the file; what two
// threads reading it at the same time is safe (the kernel allows it).
unsafe impl Send for Mapa {}
unsafe impl Sync for Mapa {}
