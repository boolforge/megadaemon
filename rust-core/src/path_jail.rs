//! Jaula de rutas: ninguna ruta que venga de un agente sale de la raiz que le han dado.
//!
//! El daemon deja que un modelo escriba ficheros y lance comandos. Si el modelo pide
//! "escribe en ../../etc/passwd" o "/etc/shadow", o pega un enlace simbolico que
//! apunta fuera del espacio de trabajo, el daemon acaba escribiendo donde no debe.
//! Este modulo es la puerta: resuelve la ruta que pide el agente y la comprueba
//! contra la raiz autorizada ANTES de tocar el disco.
//!
//! Tres reglas, en este orden:
//!
//! 1. La entrada se normaliza antes de mirarla: se quita el prefijo "@" (la
//!    convencion de "adjuntar"), se expande "~", y se acepta una URL "file://"
//!    (decodificando los escapes de porcentaje, que si no son una via de escape).
//! 2. La ruta se limpia de forma LEXICA (se resuelven "." y ".." sin tocar el
//!    disco) y se comprueba que sigue dentro de la raiz. Un ".." que se sale de la
//!    raiz es un rechazo, no un recorte.
//! 3. La ruta se canoniza (que sigue los enlaces simbolicos) y se vuelve a
//!    comprobar. Asi un enlace simbolico dentro de la raiz que apunta fuera no
//!    cuela, ni al leer ni al escribir.
//!
//! Es logica pura de ficheros: no toca la red, ni el entorno, ni el tiempo, y solo
//! depende de la libreria estandar. El modulo que la consume decide que hacer con
//! el veredicto; "rust-core/src/tool_policy.rs" es el sitio natural para
//! engancharla a la auditoria de herramientas.
//!
//! Procedencia de la idea: XRSec/Aura, fichero "src-tauri/src/security.rs"
//! (simbolos "canonical_root", "ensure_inside", "resolve_existing_path",
//! "resolve_write_path"). Ese repositorio NO publica licencia, asi que no hay
//! cesion de derechos: esto NO es una copia, es una reimplementacion de la idea
//! con otra estructura, otro vocabulario y sin dependencias externas.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// Por que se rechaza una ruta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathJailError {
    /// La raiz autorizada no existe.
    RootMissing,
    /// La raiz autorizada no es una ruta absoluta.
    RootNotAbsolute,
    /// La raiz autorizada no es un directorio.
    RootNotDirectory,
    /// La ruta de entrada no se puede interpretar (URL invalida, raiz que se escapa).
    InvalidInput,
    /// La ruta resuelve fuera de la raiz autorizada.
    OutsideRoot,
    /// La ruta existe pero su version real (enlaces simbolicos) sale de la raiz.
    SymlinkEscape,
    /// La ruta no existe y hacia falta que exista.
    NotFound,
    /// Error de sistema de ficheros.
    Io(io::ErrorKind),
}

impl std::fmt::Display for PathJailError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RootMissing => write!(f, "the authorized root does not exist"),
            Self::RootNotAbsolute => write!(f, "the authorized root is not an absolute path"),
            Self::RootNotDirectory => write!(f, "the authorized root is not a directory"),
            Self::InvalidInput => write!(f, "the input path cannot be interpreted"),
            Self::OutsideRoot => write!(f, "the path is outside the authorized root"),
            Self::SymlinkEscape => write!(f, "the real path is outside the authorized root"),
            Self::NotFound => write!(f, "the path does not exist"),
            Self::Io(kind) => write!(f, "file system error: {kind:?}"),
        }
    }
}

impl std::error::Error for PathJailError {}

/// Convierte un error de sistema de ficheros en el veredicto de la jaula.
fn io_err(error: &io::Error) -> PathJailError {
    match error.kind() {
        io::ErrorKind::NotFound => PathJailError::NotFound,
        _ => PathJailError::Io(error.kind()),
    }
}

/// Devuelve el directorio personal del usuario, si el sistema lo publica.
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
}

/// Decodifica los escapes de porcentaje de una URL "file://".
///
/// Sin esto, "%2e%2e" pasaria por un nombre de fichero normal y la limpieza
/// posterior no veria el ".." que esconde.
fn percent_decode(text: &str) -> Result<String, PathJailError> {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err(PathJailError::InvalidInput);
            }
            let high = (bytes[index + 1] as char)
                .to_digit(16)
                .ok_or(PathJailError::InvalidInput)?;
            let low = (bytes[index + 2] as char)
                .to_digit(16)
                .ok_or(PathJailError::InvalidInput)?;
            out.push(((high << 4) | low) as u8);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| PathJailError::InvalidInput)
}

/// Convierte una URL "file://" en ruta local.
///
/// Solo se acepta el host vacio o "localhost": una URL con host es un recurso
/// remoto, no un fichero local, y no debe convertirse en ruta.
fn file_url_to_path(text: &str) -> Result<PathBuf, PathJailError> {
    let rest = &text[7..];
    let (authority, path) = match rest.find('/') {
        Some(position) => (&rest[..position], &rest[position..]),
        None => (rest, ""),
    };
    if !authority.is_empty() && !authority.eq_ignore_ascii_case("localhost") {
        return Err(PathJailError::InvalidInput);
    }
    let decoded = percent_decode(path)?;
    if decoded.is_empty() {
        return Err(PathJailError::InvalidInput);
    }
    Ok(PathBuf::from(decoded))
}

/// Normaliza la ruta que pide el agente antes de comprobarla.
///
/// Quita el prefijo "@" (adjuntar), expande "~" contra el directorio personal y
/// traduce una URL "file://" a ruta local. El resto se deja como estaba.
pub fn normalize_input(target: &Path) -> Result<PathBuf, PathJailError> {
    let raw = target.to_str().ok_or(PathJailError::InvalidInput)?;
    let stripped = raw.strip_prefix('@').unwrap_or(raw);

    if stripped == "~" {
        return home_dir().ok_or(PathJailError::InvalidInput);
    }
    if let Some(rest) = stripped.strip_prefix("~/") {
        let home = home_dir().ok_or(PathJailError::InvalidInput)?;
        return Ok(home.join(rest));
    }
    if stripped.len() >= 7 && stripped[..7].eq_ignore_ascii_case("file://") {
        return file_url_to_path(stripped);
    }
    Ok(PathBuf::from(stripped))
}

/// Limpia la ruta de forma lexica: resuelve "." y ".." sin tocar el disco.
///
/// Un ".." que se pasa de la raiz de la ruta se considera un escape y se
/// rechaza, en vez de recortarse: recortarlo dejaria pasar rutas que no
/// pertenecen a la raiz.
pub fn lexical_clean(path: &Path) -> Result<PathBuf, PathJailError> {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(Path::new("/")),
            Component::CurDir => {}
            Component::ParentDir => {
                let popped = out.pop();
                if !popped {
                    return Err(PathJailError::InvalidInput);
                }
                if out.as_os_str().is_empty() && !path.is_absolute() {
                    return Err(PathJailError::InvalidInput);
                }
            }
            Component::Normal(name) => out.push(name),
        }
    }
    if out.as_os_str().is_empty() {
        return Err(PathJailError::InvalidInput);
    }
    Ok(out)
}

/// Comprueba que la ruta canonica de la raiz autorizada existe y es un directorio.
pub fn canonical_root(root: &Path) -> Result<PathBuf, PathJailError> {
    if !root.is_absolute() {
        return Err(PathJailError::RootNotAbsolute);
    }
    let canonical = fs::canonicalize(root).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => PathJailError::RootMissing,
        _ => PathJailError::Io(error.kind()),
    })?;
    if !canonical.is_dir() {
        return Err(PathJailError::RootNotDirectory);
    }
    Ok(canonical)
}

/// Comprueba que la ruta sigue dentro de la raiz.
///
/// La comparacion es por componentes, no por texto: "/raiz" no puede pasar por
/// "/raizotra".
pub fn ensure_inside(root: &Path, candidate: &Path) -> Result<(), PathJailError> {
    if candidate.starts_with(root) {
        Ok(())
    } else {
        Err(PathJailError::OutsideRoot)
    }
}

/// Prepara la ruta candidata: normaliza, limpia y comprueba que no se sale.
fn candidate_for(root: &Path, target: &Path) -> Result<PathBuf, PathJailError> {
    let normalized = normalize_input(target)?;
    let joined = if normalized.is_absolute() {
        normalized
    } else {
        root.join(normalized)
    };
    let cleaned = lexical_clean(&joined)?;
    ensure_inside(root, &cleaned)?;
    Ok(cleaned)
}

/// Resuelve una ruta que debe existir y devuelve su camino real.
///
/// Devuelve el camino canonico (con enlaces simbolicos resueltos), no la ruta
/// literal que pidio el agente, para que quien la use no pueda saltarse la
/// comprobacion por un enlace intermedio.
pub fn resolve_existing_path(root: &Path, target: &Path) -> Result<PathBuf, PathJailError> {
    let canonical = canonical_root(root)?;
    let candidate = candidate_for(&canonical, target)?;
    let real = fs::canonicalize(&candidate).map_err(|error| io_err(&error))?;
    if !real.starts_with(&canonical) {
        return Err(PathJailError::SymlinkEscape);
    }
    Ok(real)
}

/// Resuelve una ruta que se puede escribir todavia (puede no existir).
///
/// Si la ruta existe, se comprueba su version real. Si no existe, se sube por los
/// directorios hasta el primero que existe, se comprueba ese, y se devuelve la
/// ruta literal: el fichero puede aparecer entre medias, asi que el consumidor
/// tiene que abrirlo con la ruta canonica que se le da, no con la que pidio el
/// agente.
pub fn resolve_write_path(root: &Path, target: &Path) -> Result<PathBuf, PathJailError> {
    let canonical = canonical_root(root)?;
    let candidate = candidate_for(&canonical, target)?;

    if fs::symlink_metadata(&candidate).is_ok() {
        let real = fs::canonicalize(&candidate).map_err(|error| io_err(&error))?;
        if !real.starts_with(&canonical) {
            return Err(PathJailError::SymlinkEscape);
        }
        return Ok(candidate);
    }

    let mut ancestor = candidate.parent().ok_or(PathJailError::InvalidInput)?;
    while fs::symlink_metadata(ancestor).is_err() {
        ancestor = ancestor.parent().ok_or(PathJailError::InvalidInput)?;
    }
    let real_ancestor = fs::canonicalize(ancestor).map_err(|error| io_err(&error))?;
    if !real_ancestor.starts_with(&canonical) {
        return Err(PathJailError::SymlinkEscape);
    }
    Ok(candidate)
}

/// Dice si una ruta concreta cae dentro de la raiz autorizada, sin tocar el disco.
///
/// Es la version barata: solo compara componentes. Para decidir si se puede
/// escribir, hay que usar "resolve_write_path".
pub fn is_inside(root: &Path, candidate: &Path) -> bool {
    candidate.starts_with(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static CONTADOR: AtomicU64 = AtomicU64::new(0);

    /// Crea un arbol temporal con una raiz, un directorio fuera y un fichero dentro.
    fn escenario() -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let base = std::env::temp_dir().join(format!(
            "md-path-jail-{}-{}-{}",
            std::process::id(),
            nanos,
            CONTADOR.fetch_add(1, Ordering::SeqCst)
        ));
        let root = base.join("root");
        let outside = base.join("outside");
        fs::create_dir_all(root.join("sub")).expect("root");
        fs::create_dir_all(&outside).expect("outside");
        fs::write(root.join("inside.txt"), "ok").expect("inside");
        fs::write(outside.join("secret.txt"), "secreto").expect("secret");
        base
    }

    fn canon(path: &Path) -> PathBuf {
        fs::canonicalize(path).expect("canonical")
    }

    #[test]
    fn una_ruta_relativa_dentro_se_resuelve() {
        let base = escenario();
        let root = base.join("root");
        let resuelta = resolve_existing_path(&root, Path::new("inside.txt")).expect("resuelve");
        assert_eq!(resuelta, canon(&root.join("inside.txt")));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn los_puntos_dos_que_se_salen_se_rechazan() {
        let base = escenario();
        let root = base.join("root");
        assert_eq!(
            resolve_existing_path(&root, Path::new("../outside/secret.txt")),
            Err(PathJailError::OutsideRoot)
        );
        assert_eq!(
            resolve_existing_path(&root, Path::new("../../etc/passwd")),
            Err(PathJailError::OutsideRoot)
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn los_puntos_dos_que_se_quedan_dentro_se_resuelven() {
        let base = escenario();
        let root = base.join("root");
        let resuelta =
            resolve_existing_path(&root, Path::new("sub/../inside.txt")).expect("resuelve");
        assert_eq!(resuelta, canon(&root.join("inside.txt")));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn una_ruta_absoluta_fuera_se_rechaza() {
        let base = escenario();
        let root = base.join("root");
        assert_eq!(
            resolve_existing_path(&root, Path::new("/etc/passwd")),
            Err(PathJailError::OutsideRoot)
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn la_url_de_fichero_que_apunta_fuera_se_rechaza() {
        let base = escenario();
        let root = base.join("root");
        assert_eq!(
            resolve_existing_path(&root, Path::new("file:///etc/passwd")),
            Err(PathJailError::OutsideRoot)
        );
        assert_eq!(
            resolve_existing_path(&root, Path::new("@file:///etc/passwd")),
            Err(PathJailError::OutsideRoot)
        );
        assert_eq!(
            resolve_existing_path(&root, Path::new("file://evil.com/tmp/x")),
            Err(PathJailError::InvalidInput)
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn los_escapes_de_porcentaje_no_ocultan_un_escape() {
        let base = escenario();
        let root = base.join("root");
        let fuera = canon(&base.join("outside/secret.txt"));
        let url = format!("file://{}", fuera.to_string_lossy().replace("%2e", "%2e"));
        let escapada = url.replace("/outside/", "/%2e%2e/outside/");
        assert_eq!(
            resolve_existing_path(&root, Path::new(&escapada)),
            Err(PathJailError::OutsideRoot)
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn la_tecla_de_arroba_es_el_prefijo_de_adjuntar() {
        let base = escenario();
        let root = base.join("root");
        let resuelta = resolve_existing_path(&root, Path::new("@inside.txt")).expect("resuelve");
        assert_eq!(resuelta, canon(&root.join("inside.txt")));
        let _ = fs::remove_dir_all(base);
    }

    #[cfg(unix)]
    #[test]
    fn un_enlace_simbolico_hacia_fuera_se_rechaza() {
        use std::os::unix::fs::symlink;

        let base = escenario();
        let root = base.join("root");
        symlink(base.join("outside/secret.txt"), root.join("enlace.txt")).expect("enlace");
        assert_eq!(
            resolve_existing_path(&root, Path::new("enlace.txt")),
            Err(PathJailError::SymlinkEscape)
        );
        assert_eq!(
            resolve_write_path(&root, Path::new("enlace.txt")),
            Err(PathJailError::SymlinkEscape)
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn escribir_dentro_se_puede_y_fuera_no() {
        let base = escenario();
        let root = base.join("root");
        let nuevo = resolve_write_path(&root, Path::new("nuevo.txt")).expect("escribe");
        assert!(nuevo.starts_with(&canon(&root)));
        assert_eq!(
            resolve_write_path(&root, Path::new("../outside/nuevo.txt")),
            Err(PathJailError::OutsideRoot)
        );
        assert_eq!(
            resolve_write_path(&root, Path::new("/tmp/cualquiera.txt")),
            Err(PathJailError::OutsideRoot)
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn escribir_en_un_directorio_que_aun_no_existe_se_puede() {
        let base = escenario();
        let root = base.join("root");
        let nuevo = resolve_write_path(&root, Path::new("aun/no/existe.txt")).expect("escribe");
        assert!(nuevo.starts_with(&canon(&root)));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn una_raiz_que_no_existe_o_no_es_directorio_se_rechaza() {
        let base = escenario();
        let root = base.join("root");
        assert_eq!(
            canonical_root(&base.join("no-existe")),
            Err(PathJailError::RootMissing)
        );
        assert_eq!(
            canonical_root(&root.join("inside.txt")),
            Err(PathJailError::RootNotDirectory)
        );
        assert_eq!(
            canonical_root(Path::new("relativa")),
            Err(PathJailError::RootNotAbsolute)
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn una_raiza_que_se_parece_no_cuenta_como_raiz() {
        let base = escenario();
        let root = canon(&base.join("root"));
        let parecida = PathBuf::from(format!("{}-otra", root.to_string_lossy()));
        assert!(!is_inside(&root, &parecida));
        assert!(is_inside(&root, &root.join("sub")));
        let _ = fs::remove_dir_all(base);
    }
}
