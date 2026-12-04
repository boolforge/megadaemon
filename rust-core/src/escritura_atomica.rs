//! Escritura atomica que NO sigue symlinks, con cuarentena de bytes corruptos.
//!
//! ORIGEN (campaña de ingeniería inversa, tanda 3):
//! `agent-of-empires/agent-of-empires`, `src/session/storage.rs` —
//! `replace_file_no_follow`, `split_no_follow_rel`, `resolve_symlink_chain`,
//! `read_file_no_follow` — y `src/session/anchored_fs.rs` —
//! `read_recovery_bytes`, `quarantine_recovery_bytes`, `restrict_to_owner`.
//! DESTINO: `rust-core/src/state_dir.rs`.
//!
//! LA IDEA (lo que se trasplanta): el daemon escribe en su directorio de
//! estado (cuota, sesiones, notas del motor) ficheros que OTRO proceso puede
//! haber manipulado. Escribir "a pelo" tiene dos fallos:
//!
//! * si el destino es un symlink plantado por alguien, la escritura aterriza
//!   en el fichero que el link apunte, no en el sitio que el daemon cree;
//! * si el proceso muere a mitad, el fichero queda truncado y el estado
//!   siguiente lo lee como corrupto.
//!
//! El upstream resuelve las dos cosas: (1) recorre el camino componente a
//! componente abriendo cada uno con `O_NOFOLLOW` desde el descriptor del
//! directorio anterior, de modo que un ancestro cambiado por un symlink rompe
//! el recorrido en vez de redirigir la escritura; (2) escribe en un temporal
//! unico y lo renombra, que es atomico, y ademas hace `fsync` antes de
//! renombrar.
//!
//! ADAPTACION (lo que cambia al trasplantar): el upstream ancla el recorrido
//! con `openat` sobre un descriptor de directorio (crate `nix`). Aqui el
//! recorrido se hace por ruta, pero cada componente se INSPECCiona con
//! `symlink_metadata` (si es un symlink, se rechaza) y se ABRE con
//! `O_NOFOLLOW` (si es un symlink, `ELOOP`). La ventana TOCTOU entre
//! inspeccionar y abrir un ancestro se reduce pero no se elimina: el daemon
//! escribe en su propio directorio, no en un bind mount hostil, asi que el
//! riesgo residual viene de otro proceso del propio daemon.
//!
//! Por que importa: el estado del daemon es la memoria del sistema. Que un
//! symlink pueda desviar la escritura del estado de cuota, o que un corte de
//! luz deje el estado a medias, son fallos silenciosos que luego aparecen como
//! "el daemon no recuerda nada".
//!
//! ESTE MODULO NO EDITA `state_dir.rs`: es pieza propia; el modulo
//! compartido la llama.

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Numero maximo de saltos de symlink al resolver una cadena.
pub const MAX_SYMLINK_HOPS: usize = 32;

/// Secuencia para que dos escrituras en el mismo tick no elijan el mismo
/// temporal.
static SEC_TEMPORAL: AtomicU64 = AtomicU64::new(0);

/// Errores de la escritura anclada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// El camino relativo no es una ruta relativa simple (lleva `..`, es
    /// absoluta o no tiene nombre de fichero).
    RutaInvalida(String),
    /// Habia un symlink donde no debe haberlo: el enlace no se sigue.
    EnlaceSospechoso(String),
    /// Lo que hay en el sitio no es un fichero regular.
    NoEsFichero(String),
    /// El camino no existe (lectura tolerante).
    NoExiste(String),
    /// Fallo del sistema con el camino afectado.
    Sistema(String, String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::RutaInvalida(ruta) => write!(f, "ruta no valida: {ruta}"),
            Error::EnlaceSospechoso(ruta) => write!(f, "hay un symlink donde no debe: {ruta}"),
            Error::NoEsFichero(ruta) => write!(f, "no es un fichero regular: {ruta}"),
            Error::NoExiste(ruta) => write!(f, "no existe: {ruta}"),
            Error::Sistema(ruta, causa) => write!(f, "fallo en {ruta}: {causa}"),
        }
    }
}

impl std::error::Error for Error {}

/// Error de sistema con el camino afectado.
fn sistema(ruta: &Path, error: &std::io::Error) -> Error {
    Error::Sistema(ruta.display().to_string(), error.to_string())
}

/// Separa `rel` en los directorios a recorrer y el nombre final.
///
/// Solo se admiten componentes normales: nada de `..`, nada de rutas
/// absolutas.
fn separar_rel(rel: &Path, que: &str) -> Result<(Vec<String>, String), Error> {
    let mut dirs = Vec::new();
    let mut nombre = None;
    let mut componentes = rel.components().peekable();
    while let Some(componente) = componentes.next() {
        match componente {
            Component::Normal(parte) => {
                let parte = parte.to_string_lossy().to_string();
                if componentes.peek().is_some() {
                    dirs.push(parte);
                } else {
                    nombre = Some(parte);
                }
            }
            _ => {
                return Err(Error::RutaInvalida(format!(
                    "{que} necesita una ruta relativa simple, se le dio {}",
                    rel.display()
                )))
            }
        }
    }
    let nombre = nombre
        .ok_or_else(|| Error::RutaInvalida(format!("{que} necesita un nombre de fichero")))?;
    Ok((dirs, nombre))
}

/// Comprueba que `dir` existe, no es un symlink y se puede abrir como
/// directorio sin seguir enlaces.
fn comprobar_directorio(dir: &Path) -> Result<(), Error> {
    let meta = match fs::symlink_metadata(dir) {
        Ok(meta) => meta,
        Err(error) => return Err(sistema(dir, &error)),
    };
    if meta.file_type().is_symlink() {
        return Err(Error::EnlaceSospechoso(dir.display().to_string()));
    }
    if !meta.is_dir() {
        return Err(Error::NoEsFichero(dir.display().to_string()));
    }
    let mut opciones = OpenOptions::new();
    opciones
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC);
    match opciones.open(dir) {
        Ok(_) => Ok(()),
        Err(error) if error.raw_os_error() == Some(libc::ELOOP) => {
            Err(Error::EnlaceSospechoso(dir.display().to_string()))
        }
        Err(error) => Err(sistema(dir, &error)),
    }
}

/// Recorre los directorios del camino, creando los que falten y rechazando
/// cualquier symlink por el camino.
///
/// Devuelve el directorio donde vive el fichero final.
fn preparar_directorios(root: &Path, dirs: &[String]) -> Result<PathBuf, Error> {
    if let Err(error) = fs::create_dir_all(root) {
        return Err(sistema(root, &error));
    }
    let mut actual = root.to_path_buf();
    for parte in dirs {
        actual.push(parte);
        match fs::symlink_metadata(&actual) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(Error::EnlaceSospechoso(actual.display().to_string()));
                }
                if !meta.is_dir() {
                    return Err(Error::NoEsFichero(actual.display().to_string()));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if let Err(error) = fs::create_dir(&actual) {
                    return Err(sistema(&actual, &error));
                }
            }
            Err(error) => return Err(sistema(&actual, &error)),
        }
        comprobar_directorio(&actual)?;
    }
    Ok(actual)
}

/// Igual que [`preparar_directorios`], pero sin crear nada: si falta un
/// directorio, se dice que no existe.
fn preparar_directorios_existente(root: &Path, dirs: &[String]) -> Result<PathBuf, Error> {
    let mut actual = root.to_path_buf();
    for parte in dirs {
        actual.push(parte);
        match fs::symlink_metadata(&actual) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(Error::EnlaceSospechoso(actual.display().to_string()));
                }
                if !meta.is_dir() {
                    return Err(Error::NoEsFichero(actual.display().to_string()));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(Error::NoExiste(actual.display().to_string()));
            }
            Err(error) => return Err(sistema(&actual, &error)),
        }
        comprobar_directorio(&actual)?;
    }
    Ok(actual)
}

/// Escribe `contenido` en `destino` de forma atomica y sin seguir symlinks.
///
/// El temporal se crea con `create_new` (nunca existe, luego no puede ser un
/// enlace plantado), se sincroniza a disco y se renombra encima del destino.
/// Si algo falla, el temporal se borra y el destino anterior se queda intacto.
fn escribir_en_directorio(
    dir: &Path,
    destino: &str,
    contenido: &[u8],
    modo: u32,
) -> Result<(), Error> {
    let temporal = format!(
        ".{}.{}.{}.tmp",
        destino,
        std::process::id(),
        SEC_TEMPORAL.fetch_add(1, Ordering::Relaxed)
    );
    let ruta_temporal = dir.join(&temporal);
    let ruta_destino = dir.join(destino);

    let mut opciones = OpenOptions::new();
    opciones.write(true).create_new(true).mode(modo);
    let mut fichero = match opciones.open(&ruta_temporal) {
        Ok(fichero) => fichero,
        Err(error) => return Err(sistema(&ruta_temporal, &error)),
    };
    // La umask recorta los permisos al crear; se fijan despues para que sean
    // exactamente los pedidos.
    if let Err(error) = fichero.set_permissions(fs::Permissions::from_mode(modo)) {
        let _ = fs::remove_file(&ruta_temporal);
        return Err(sistema(&ruta_temporal, &error));
    }
    if let Err(error) = fichero.write_all(contenido) {
        let _ = fs::remove_file(&ruta_temporal);
        return Err(sistema(&ruta_temporal, &error));
    }
    if let Err(error) = fichero.sync_all() {
        let _ = fs::remove_file(&ruta_temporal);
        return Err(sistema(&ruta_temporal, &error));
    }
    drop(fichero);
    // rename(2) no sigue el symlink del destino: sustituye el enlace, no lo
    // que el enlace apunte.
    if let Err(error) = fs::rename(&ruta_temporal, &ruta_destino) {
        let _ = fs::remove_file(&ruta_temporal);
        return Err(sistema(&ruta_destino, &error));
    }
    Ok(())
}

/// Escribe `contenido` en `root`/`rel` sin seguir ningun symlink.
///
/// La raiz es el ancla de confianza (un directorio del propio daemon); por
/// debajo de ella no se sigue ningun enlace.
pub fn replace_file_no_follow(root: &Path, rel: &Path, contenido: &[u8]) -> Result<(), Error> {
    replace_file_no_follow_as(root, rel, contenido, 0o644)
}

/// Igual que [`replace_file_no_follow`], pero con permisos explicitos.
///
/// El modo 0600 es el que corresponde a los ficheros que guardan secretos
/// (credenciales plegadas, claves de sesion).
pub fn replace_file_no_follow_as(
    root: &Path,
    rel: &Path,
    contenido: &[u8],
    modo: u32,
) -> Result<(), Error> {
    let (dirs, nombre) = separar_rel(rel, "replace_file_no_follow")?;
    let dir = preparar_directorios(root, &dirs)?;
    escribir_en_directorio(&dir, &nombre, contenido, modo)
}

/// Lee `root`/`rel` como texto sin seguir ningun symlink.
///
/// Devuelve `None` cuando no esta, cuando no es un fichero regular o cuando
/// hay un symlink plantado: quien llama fusiona lo que lee, asi que la
/// ausencia es la respuesta que cierra el paso.
pub fn read_file_no_follow(root: &Path, rel: &Path) -> Result<Option<String>, Error> {
    let (dirs, nombre) = separar_rel(rel, "read_file_no_follow")?;
    let dir = match preparar_directorios_existente(root, &dirs) {
        Ok(dir) => dir,
        Err(Error::NoExiste(_)) => return Ok(None),
        Err(error) => return Err(error),
    };
    leer_en_directorio(&dir, &nombre)
}

/// Lee un fichero regular del directorio sin seguir enlaces.
fn leer_en_directorio(dir: &Path, nombre: &str) -> Result<Option<String>, Error> {
    let ruta = dir.join(nombre);
    let meta = match fs::symlink_metadata(&ruta) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(sistema(&ruta, &error)),
    };
    if meta.file_type().is_symlink() {
        return Ok(None);
    }
    if !meta.is_file() {
        return Ok(None);
    }
    let mut opciones = OpenOptions::new();
    opciones
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    let mut fichero = match opciones.open(&ruta) {
        Ok(fichero) => fichero,
        Err(error) if error.raw_os_error() == Some(libc::ELOOP) => return Ok(None),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(sistema(&ruta, &error)),
    };
    let mut contenido = String::new();
    match fichero.read_to_string(&mut contenido) {
        Ok(_) => Ok(Some(contenido)),
        Err(_) => Ok(None),
    }
}

/// Lee los bytes en crudo de un fichero para poder recuperarlos.
///
/// Devuelve `None` si el fichero no esta. Si en su sitio hay un symlink, se
/// rechaza: la evidencia de recuperacion tiene que ser el fichero de verdad.
pub fn read_recovery_bytes(ruta: &Path) -> Result<Option<Vec<u8>>, Error> {
    let meta = match fs::symlink_metadata(ruta) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(sistema(ruta, &error)),
    };
    if meta.file_type().is_symlink() {
        return Err(Error::EnlaceSospechoso(ruta.display().to_string()));
    }
    if !meta.is_file() {
        return Err(Error::NoEsFichero(ruta.display().to_string()));
    }
    let mut opciones = OpenOptions::new();
    opciones
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC);
    let mut fichero = match opciones.open(ruta) {
        Ok(fichero) => fichero,
        Err(error) if error.raw_os_error() == Some(libc::ELOOP) => {
            return Err(Error::EnlaceSospechoso(ruta.display().to_string()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(sistema(ruta, &error)),
    };
    let mut bytes = Vec::new();
    if let Err(error) = fichero.read_to_end(&mut bytes) {
        return Err(sistema(ruta, &error));
    }
    Ok(Some(bytes))
}

/// Deja los bytes corruptos en un fichero de cuarentena junto al original.
///
/// Devuelve la ruta del fichero de cuarentena. El original NO se toca: la
/// cuarentena es la evidencia, y el daemon decide despues si lo borra.
pub fn quarantine_recovery_bytes(ruta: &Path, bytes: &[u8]) -> Result<PathBuf, Error> {
    let dir = match ruta.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let nombre = match ruta.file_name() {
        Some(nombre) => nombre.to_string_lossy().to_string(),
        None => {
            return Err(Error::RutaInvalida(format!(
                "no se puede aislar {:?}",
                ruta.display()
            )))
        }
    };
    let cuarentena = format!(
        "{}.quarantine-{}-{}",
        nombre,
        std::process::id(),
        SEC_TEMPORAL.fetch_add(1, Ordering::Relaxed)
    );
    let ruta_cuarentena = dir.join(&cuarentena);

    let mut opciones = OpenOptions::new();
    opciones.write(true).create_new(true).mode(0o600);
    let mut fichero = match opciones.open(&ruta_cuarentena) {
        Ok(fichero) => fichero,
        Err(error) => return Err(sistema(&ruta_cuarentena, &error)),
    };
    if let Err(error) = fichero.write_all(bytes) {
        let _ = fs::remove_file(&ruta_cuarentena);
        return Err(sistema(&ruta_cuarentena, &error));
    }
    if let Err(error) = fichero.sync_all() {
        let _ = fs::remove_file(&ruta_cuarentena);
        return Err(sistema(&ruta_cuarentena, &error));
    }
    drop(fichero);
    // El directorio tambien se sincroniza: si no, la entrada puede no existir
    // tras un corte, aunque los bytes si esten.
    if let Ok(dir_fichero) = File::open(&dir) {
        let _ = dir_fichero.sync_all();
    }
    Ok(ruta_cuarentena)
}

/// Deja el fichero solo para su dueno (0600).
///
/// Si el fichero no existe, no hay nada que restringir.
pub fn restrict_to_owner(ruta: &Path) -> Result<(), Error> {
    let meta = match fs::symlink_metadata(ruta) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(sistema(ruta, &error)),
    };
    if meta.file_type().is_symlink() {
        return Err(Error::EnlaceSospechoso(ruta.display().to_string()));
    }
    if !meta.is_file() {
        return Err(Error::NoEsFichero(ruta.display().to_string()));
    }
    fs::set_permissions(ruta, fs::Permissions::from_mode(0o600))
        .map_err(|error| sistema(ruta, &error))
}

/// Resuelve `ruta` siguiendo la cadena de symlinks hasta el fichero real.
///
/// Se usa para los ficheros de configuracion del usuario, que suelen ser
/// enlaces a un repositorio de dotfiles: renombrar encima del enlace
/// desincronizaria ese repositorio. Tope de [`MAX_SYMLINK_HOPS`].
pub fn resolve_symlink_chain(ruta: &Path) -> Result<PathBuf, Error> {
    let mut actual = ruta.to_path_buf();
    let mut saltos = 0usize;
    loop {
        match fs::symlink_metadata(&actual) {
            Ok(meta) if !meta.file_type().is_symlink() => return Ok(actual),
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(actual),
            Err(error) => return Err(sistema(&actual, &error)),
        }
        if saltos >= MAX_SYMLINK_HOPS {
            return Err(Error::RutaInvalida(format!(
                "cadena de symlinks demasiado profunda: {}",
                ruta.display()
            )));
        }
        let destino = match fs::read_link(&actual) {
            Ok(destino) => destino,
            Err(error) => return Err(sistema(&actual, &error)),
        };
        actual = if destino.is_absolute() {
            destino
        } else {
            actual
                .parent()
                .map(|padre| padre.join(&destino))
                .unwrap_or_else(|| destino)
        };
        saltos += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// Directorio temporal que se borra al terminar el test.
    struct Temporal(PathBuf);

    impl Temporal {
        fn nuevo(nombre: &str) -> Temporal {
            // El nombre lleva un nonce POR CORRIDA. Con solo PID y contador no
            // es unico entre ejecuciones: el SO recicla los PID y el contador
            // se repite, asi que dos corridas (o dos procesos a la vez, como
            // los de los agentes) pueden acabar en el MISMO directorio y
            // heredar los temporales que dejo la anterior. Con el nonce cada
            // corrida tiene su directorio y los tests no se pisan.
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let raiz = std::env::temp_dir().join(format!(
                "md_escritura_{}_{}_{}_{}",
                std::process::id(),
                nonce,
                SEC_TEMPORAL.fetch_add(1, Ordering::Relaxed),
                nombre
            ));
            let _ = fs::remove_dir_all(&raiz);
            fs::create_dir_all(&raiz).expect("se crea el temporal");
            Temporal(raiz)
        }

        fn ruta(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Temporal {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn escribe_y_vuelve_a_leer() {
        let temporal = Temporal::nuevo("ida_y_vuelta");
        let raiz = temporal.ruta();
        replace_file_no_follow(raiz, Path::new("notas/estado.json"), b"contenido")
            .expect("escribe");
        let leido = read_file_no_follow(raiz, Path::new("notas/estado.json")).expect("lee");
        assert_eq!(leido, Some("contenido".to_string()));
    }

    #[test]
    fn no_escribe_a_traves_de_un_symlink_plantado() {
        let temporal = Temporal::nuevo("symlink_destino");
        let raiz = temporal.ruta();
        let victima = temporal.ruta().join("victima.txt");
        fs::write(&victima, b"intacto").expect("victima");
        symlink(&victima, temporal.ruta().join("estado.json")).expect("symlink");

        replace_file_no_follow(raiz, Path::new("estado.json"), b"nuevo").expect("escribe encima");

        let contenido_victima = fs::read_to_string(&victima).expect("lee victima");
        assert_eq!(
            contenido_victima, "intacto",
            "la escritura no puede seguir el enlace plantado"
        );
    }

    #[test]
    fn no_sigue_un_symlink_en_un_directorio_intermedio() {
        let temporal = Temporal::nuevo("symlink_ancestro");
        let raiz = temporal.ruta();
        let fuera = temporal.ruta().join("fuera");
        fs::create_dir_all(&fuera).expect("directorio destino");
        symlink(&fuera, temporal.ruta().join("sub")).expect("symlink");

        let resultado = replace_file_no_follow(raiz, Path::new("sub/estado.json"), b"x");

        assert!(
            matches!(resultado, Err(Error::EnlaceSospechoso(_))),
            "un ancestro symlink debe romper el recorrido, no redirigirlo"
        );
        assert!(
            !fuera.join("estado.json").exists(),
            "no se escribe nada en el directorio apuntado"
        );
    }

    #[test]
    fn rechaza_rutas_con_puntos_negativos() {
        let temporal = Temporal::nuevo("puntos_negativos");
        let resultado =
            replace_file_no_follow(temporal.ruta(), Path::new("../fuera/estado.json"), b"x");
        assert!(matches!(resultado, Err(Error::RutaInvalida(_))));
    }

    #[test]
    fn rechaza_rutas_absolutas() {
        let temporal = Temporal::nuevo("absoluta");
        let resultado =
            replace_file_no_follow(temporal.ruta(), Path::new("/etc/estado.json"), b"x");
        assert!(matches!(resultado, Err(Error::RutaInvalida(_))));
    }

    #[test]
    fn no_deja_ficheros_temporales() {
        let temporal = Temporal::nuevo("temporales");
        replace_file_no_follow(temporal.ruta(), Path::new("estado.json"), b"x").expect("escribe");
        let mut entradas: Vec<String> = fs::read_dir(temporal.ruta())
            .expect("lista")
            .filter_map(|entrada| entrada.ok())
            .map(|entrada| entrada.file_name().to_string_lossy().to_string())
            .collect();
        entradas.sort();
        assert_eq!(entradas, vec!["estado.json".to_string()]);
    }

    #[test]
    fn la_lectura_no_devuelve_el_contenido_de_un_symlink() {
        let temporal = Temporal::nuevo("lectura_symlink");
        let victima = temporal.ruta().join("victima.txt");
        fs::write(&victima, b"secreto").expect("victima");
        symlink(&victima, temporal.ruta().join("estado.json")).expect("symlink");

        let leido = read_file_no_follow(temporal.ruta(), Path::new("estado.json")).expect("lee");
        assert_eq!(leido, None, "un enlace plantado no se lee");
    }

    #[test]
    fn los_bytes_corruptos_se_ponen_en_cuarentena() {
        let temporal = Temporal::nuevo("cuarentena");
        let ruta = temporal.ruta().join("estado.json");
        fs::write(&ruta, b"contenido original").expect("original");

        let cuarentena = quarantine_recovery_bytes(&ruta, &[0u8, 1u8, 2u8, b'r', b'o', b't', b'o'])
            .expect("cuarentena");

        assert!(cuarentena.exists(), "la cuarentena existe");
        assert_ne!(cuarentena, ruta, "la cuarentena no pisa el original");
        assert_eq!(
            fs::read(&cuarentena).expect("lee cuarentena"),
            vec![0u8, 1u8, 2u8, b'r', b'o', b't', b'o']
        );
        assert_eq!(
            fs::read_to_string(&ruta).expect("lee original"),
            "contenido original",
            "el original queda intacto como evidencia"
        );
    }

    #[test]
    fn restringir_al_dueno_deja_el_fichero_en_0600() {
        let temporal = Temporal::nuevo("restrict_to_owner");
        let ruta = temporal.ruta().join("secreto.json");
        fs::write(&ruta, b"x").expect("fichero");
        fs::set_permissions(&ruta, fs::Permissions::from_mode(0o644)).expect("permisos");

        restrict_to_owner(&ruta).expect("restringe");

        let modo = fs::metadata(&ruta).expect("meta").permissions().mode() & 0o777;
        assert_eq!(modo, 0o600);
    }

    #[test]
    fn los_bytes_de_recuperacion_son_los_del_fichero() {
        let temporal = Temporal::nuevo("recovery_bytes");
        let ruta = temporal.ruta().join("estado.json");
        fs::write(&ruta, b"bytes exactos").expect("fichero");

        let bytes = read_recovery_bytes(&ruta).expect("lee");
        assert_eq!(bytes, Some(b"bytes exactos".to_vec()));

        let ausente = read_recovery_bytes(&temporal.ruta().join("nada.json")).expect("lee");
        assert_eq!(ausente, None);
    }

    #[test]
    fn resuelve_la_cadena_de_symlinks() {
        let temporal = Temporal::nuevo("cadena");
        let real = temporal.ruta().join("real.txt");
        fs::write(&real, b"x").expect("real");
        let enlace = temporal.ruta().join("enlace.txt");
        symlink(&real, &enlace).expect("symlink");

        let resuelto = resolve_symlink_chain(&enlace).expect("resuelve");
        assert_eq!(resuelto, real);
    }

    #[test]
    fn una_escritura_se_puede_releer_completa() {
        let temporal = Temporal::nuevo("integridad");
        let contenido = vec![b'a'; 4096];
        replace_file_no_follow(temporal.ruta(), Path::new("grande.bin"), &contenido)
            .expect("escribe");
        let leido = fs::read(temporal.ruta().join("grande.bin")).expect("lee");
        assert_eq!(leido.len(), 4096, "el fichero esta completo, no truncado");
    }
}
