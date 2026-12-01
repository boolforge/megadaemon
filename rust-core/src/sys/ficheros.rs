//! **Semántica de ficheros del crate**: una sola fuente de verdad.
//!
//! POR QUÉ UN MÓDULO DE FICHEROS EN LA FRONTERA
//! ----------------------------------------------
//! Abrir y crear ficheros es donde se cuelan los fallos de seguridad: un
//! `O_CREAT` sin `O_EXCL` pisa el fichero de otro, un `open` sin
//! `O_NOFOLLOW` sigue un enlace simbólico que alguien ha puesto en medio, y
//! un fichero creado con el `umask` del proceso se queda con permisos
//! equivocados.  Aquí la semántica es **una sola** para todo el crate:
//!
//! * **nunca** se sigue un enlace simbólico (ni al crear ni al abrir);
//! * **nunca** se pisa un fichero existente al crear (`O_EXCL`);
//! * lo que se crea nace **0600** (o el modo que se pida) y con `O_CLOEXEC`;//! * la escritura es **atómica** (temporal + `fsync` + `rename` + `fsync` del
//!   directorio) cuando el fichero es nuestro;
//! * los errores son **tipados** (`Error::Inseguro` para un enlace, `Error::NoUtf8`
//!   para un contenido que no es UTF-8) y **nunca** hay `unwrap()`.
//!
//! DECISIÓN QUE QUEDA FUERA DE AQUÍ
//! --------------------------------
//! [`escribir_atomico`] **sustituye** el fichero (y con él cambia el
//! propietario).  Hay módulos que necesitan escribir **en el sitio** (truncando)
//! para no cambiar el propietario de un fichero que pertenece a otra `uid`
//! (en el móvil, un fichero de la app).  Esos módulos usan
//! [`abrir_para_escribir_sin_seguir`] + [`sincronizar`] y NO esta función: la
//! decisión "in situ" vs "rename" es del módulo que conoce el fichero; lo que
//! se comparte es la seguridad (`O_NOFOLLOW`) y la durabilidad (`fsync`).

use super::{Error, Result};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

/// Contador para nombres temporales únicos (dentro del mismo directorio).
static CONTADOR_TMP: AtomicU64 = AtomicU64::new(0);

/// Convierte un error de sistema en un error tipado **unificando** el caso
/// "la ruta es un enlace simbólico": el kernel lo reporta como `EEXIST` al
/// crear (`O_EXCL`) y como `ELOOP` al abrir (`O_NOFOLLOW`), pero el
/// diagnóstico para quien llama debe ser siempre el mismo.
fn clasificar_ruta(path: &Path, operacion: &'static str, causa: io::Error) -> Error {
    if es_enlace_simbolico(path) {
        return Error::Inseguro {
            motivo: format!("{} es un enlace simbolico", path.display()),
        };
    }
    Error::Sys { operacion, causa }
}

/// ¿Existe la ruta (sin seguir enlaces simbólicos)?
///
/// Un enlace simbólico roto **sí** "existe": lo que existe es el enlace.
pub fn existe(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// ¿Es la ruta un enlace simbólico?
pub fn es_enlace_simbolico(path: &Path) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(md) => md.file_type().is_symlink(),
        Err(_) => false,
    }
}

/// Crea el fichero **en exclusiva**: `O_CREAT|O_EXCL|O_CLOEXEC`.
///
/// * Si ya existe ⇒ error (`EEXIST`): **nunca** pisa un fichero.
/// * Si la ruta es un enlace simbólico ⇒ [`Error::Inseguro`]: **nunca** se
///   sigue un enlace.
/// * El modo se aplica **sólo al crear**; como el `umask` puede recortarlo,
///   se corrige con `fchmod` para que sea exacto.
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

/// Crea el fichero en exclusiva con modo **privado** (`0600`).
pub fn crear_exclusivo_privado(path: &Path) -> Result<()> {
    crear_exclusivo(path, 0o600)
}

/// Abre el fichero **sin seguir enlaces**: `O_NOFOLLOW|O_CLOEXEC|O_RDONLY`.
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

/// Abre para **escribir** sin seguir enlaces:
/// `O_WRONLY|O_CREAT|O_NOFOLLOW|O_CLOEXEC`, con modo `0600` si se crea.
///
/// Si el fichero **ya existe**, conserva su modo (sólo se cambia el del que
/// se crea).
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

/// Escribe **atómicamente**: temporal `O_EXCL|O_CLOEXEC` en el **mismo
/// directorio** + `fsync` + `rename` + `fsync` del directorio.
///
/// * Si el destino es un enlace simbólico ⇒ [`Error::Inseguro`]: **no** se
///   sustituye.
/// * Si algo falla, el temporal se borra (best-effort) y el destino queda
///   **intacto**.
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
        // El `fsync` del directorio deja la entrada durable.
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

/// Escribe atómicamente con modo **privado** (`0600`).
pub fn escribir_atomico(path: &Path, datos: &[u8]) -> Result<()> {
    escribir_atomico_con_modo(path, datos, 0o600)
}

/// Lee un texto con **tope de tamaño** (no carga un fichero enorme en memoria).
///
/// * Si el fichero supera `max_bytes` ⇒ error tipado.
/// * Si el contenido no es UTF-8 ⇒ [`Error::NoUtf8`] (no se mezcla con el
///   error de tamaño).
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

/// Abre un directorio (`O_DIRECTORY|O_CLOEXEC`) para `fsync` y `openat`.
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

/// Sincroniza un fichero ya abierto (`fsync`): los datos pasan a disco.
///
/// Va aparte de [`escribir_atomico`] a propósito (ver el módulo): hay módulos
/// que necesitan escribir **en el sitio** para no cambiar el propietario del
/// fichero.
pub fn sincronizar(f: &File) -> Result<()> {
    f.sync_all().map_err(|e| Error::Sys {
        operacion: "sincronizar (fsync)",
        causa: e,
    })
}

/// Cambia el modo de un fichero existente a `0600` (best-effort, tipado).
///
/// Si la ruta es un enlace simbólico ⇒ [`Error::Inseguro`]: **no** se sigue.
pub fn endurecer_fichero(path: &Path) -> Result<()> {
    let f = abrir_sin_seguir_enlaces(path)?;
    f.set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|e| Error::Sys {
            operacion: "endurecer_fichero (fchmod)",
            causa: e,
        })?;
    Ok(())
}

/// Borra el fichero si existe (**idempotente**: `Ok(false)` si no estaba).
///
/// Si la ruta es un enlace simbólico ⇒ [`Error::Inseguro`] (no se borra ni se
/// sigue: decide el llamante).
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

/// Crea un directorio **privado** (`0700`) de forma idempotente.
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

    /// Directorio temporal propio de cada test (nada de `/tmp` compartido).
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
        // Segundo intento: error (nunca pisa).
        assert!(crear_exclusivo_privado(&f).is_err(), "no debe pisar");
        // Modo exacto 0600 (el `umask` no lo recortar).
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
        // No queda ningún temporal en el directorio.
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

/// Un fichero mapeado en memoria, de **SOLO LECTURA**.
///
/// MEASURED (2026-11-30): se implementa con `libc::mmap` y NO con el crate
/// `memmap2`, por dos razones medidas:
/// * el **banco de tipos** (`tools/banco-tipos.sh`) compila este fichero
///   con `rustc --emit=metadata` y SIN cargo: sólo tiene el rlib de `libc`,
///   así que una dependencia externa más (como `memmap2`) lo dejaba sin
///   poder validar este fichero (que es justo lo que hay que validar);
/// * `libc` ya es dependencia del crate ⇒ **cero** dependencias nuevas.
///
/// El `unsafe` vive aquí (en la frontera) y el resto del crate recibe un
/// `&[u8]`.
pub struct Mapa {
    ptr: *mut u8,
    len: usize,
}

impl Mapa {
    /// Mapea un fichero en memoria para leerlo **sin copiarlo**.
    ///
    /// `None` si el fichero está vacío (un `mmap` de 0 bytes falla) o si el
    /// kernel no deja mapearlo (el llamante cae a leerlo con
    /// [`std::fs::read`]).
    ///
    /// # Contrato
    ///
    /// El mapa es de **SOLO LECTURA** y el fichero **no se muta** mientras
    /// vive el mapa (el llamante no expone `&mut File`).
    pub fn mapear(f: &File) -> Option<Mapa> {
        let len = f.metadata().ok()?.len() as usize;
        if len == 0 {
            return None;
        }
        // SAFETY: `fd` es un descriptor válido y ABIERTO (el mapa sólo puede
        // existir mientras el fichero esté abierto); `PROT_READ` con
        // `MAP_PRIVATE` ⇒ el mapa es de SOLO LECTURA y las escrituras del
        // proceso no tocan el fichero (ni al revés).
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

    /// Los bytes mapeados.
    pub fn as_slice(&self) -> &[u8] {
        // SAFETY: el puntero y la longitud los puso `mmap` (que garantiza
        // `len` bytes mapped) y el mapa sigue vivo mientras existe `self`.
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
            // SAFETY: `self.ptr`/`self.len` son los que devolvió `mmap` y el
            // mapa no se ha liberado antes (sólo lo libera este `Drop`).
            unsafe {
                libc::munmap(self.ptr as *mut libc::c_void, self.len);
            }
        }
    }
}

// SAFETY: el mapa es de SOLO LECTURA y no escribe en el fichero; que dos
// hilos lo lean a la vez es seguro (el kernel lo permite).
unsafe impl Send for Mapa {}
unsafe impl Sync for Mapa {}
