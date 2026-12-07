//! `pc/backup` — PORT NATIVO de `deploy/backup_phone.sh` (192 líneas).
//!
//! What did the script do?
//! ------------------
//! Hard mobile restriction (S21 Ultra): 5.9 GB free and a pack of tens
//! of GB ⇒ **there cannot be an intermediate local copy**.  The script:
//!
//! 1. It calculated the SHA-256 of each file (and each chunk) by reading it.
//! 2. Piped the range directly to `curl` (resumable Drive session).
//! 3. It never wrote the data to disk: only the *manifest*.
//! 4. With `--verify` I reread each chunk from Drive and compared the SHA-256.
//!
//! Aquí
//! ----
//! * The manifest is generated **native** (streaming: the file is never loaded
//! integer in memory) and with the **same chunk type** as the
//!   backup del crate ([`crate::backup_apps::ChunkHash`]).
//! * The upload reuses the crate's **native** Drive engine
//!   ([`crate::backup_apps::upload_file_chunked_hashed`]), que calcula el
//! SHA-256 **over the same bytes it sends** (the script hashed them in
//! one pass and sent them on another ⇒ two trips by mobile).
//! * Verification rereads each chunk **from Drive** and compares the hash
//! (same as the script), and you can also re-verify the origin with
//!   [`crate::backup_apps::verify_chunks`].
//!
//! The two flows that the script had:
//!
//! | flujo | cómo |
//! |-------|------|
//! | sesión reanudable (`--session`) | `PUT` por trozo con `Content-Range` |
//! | carpeta de Drive (`--folder`) | [`crate::backup_apps::upload_file_chunked_hashed`] |

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Digest;

use super::web::Web;
use super::{ErrorPc, Informe, Linea, Resultado};
use crate::backup_apps::ChunkHash;

/// Default chunk size (8 MiB, like the script).
pub const CHUNK_BYTES_POR_DEFECTO: u64 = 8 * 1024 * 1024;

/// Prefijo remoto por defecto.
pub const PREFIJO_POR_DEFECTO: &str = "MegaDaemon/backup";

/// Manifest entry: a file with its chunks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntradaManifiesto {
    /// File path.
    pub path: String,
    /// Tamaño en bytes.
    pub size: u64,
    /// SHA-256 of the entire file.
    pub sha256: String,
    /// Chunks (with their SHA-256).
    pub chunks: Vec<ChunkHash>,
}

/// The full manifest (metadata, **never** the data).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifiesto {
    /// Tamaño de trozo en bytes.
    pub chunk_bytes: u64,
    /// Ficheros.
    pub files: Vec<EntradaManifiesto>,
    /// Total de bytes.
    pub total_bytes: u64,
}

/// Opciones del backup.
#[derive(Debug, Clone)]
pub struct Opciones {
    /// Ficheros o directorios a respaldar.
    pub fuentes: Vec<PathBuf>,
    /// Drive resumable session URI (script flow).
    pub session: Option<String>,
    /// File ID in Drive (to verify).
    pub file_id: Option<String>,
    /// Carpeta de Drive (flujo nativo de `backup_apps`).
    pub folder_id: Option<String>,
    /// Prefijo remoto.
    pub out_prefix: String,
    /// Tamaño de trozo.
    pub chunk_bytes: u64,
    /// Dónde se escribe el manifiesto.
    pub manifest: PathBuf,
    /// Verificar el destino.
    pub verify: bool,
    /// Only generate the manifest (do not upload anything).
    pub solo_manifiesto: bool,
    /// Plan solamente (no subir nada).
    pub dry_run: bool,
    /// Instance status (for Drive authentication).
    pub state_dir: Option<String>,
    /// Reintentos por trozo.
    pub max_retries: usize,
}

impl Default for Opciones {
    fn default() -> Self {
        Opciones {
            fuentes: Vec::new(),
            session: None,
            file_id: None,
            folder_id: None,
            out_prefix: PREFIJO_POR_DEFECTO.to_string(),
            chunk_bytes: CHUNK_BYTES_POR_DEFECTO,
            manifest: PathBuf::from("backup-manifest.json"),
            verify: false,
            solo_manifiesto: false,
            dry_run: true,
            state_dir: None,
            max_retries: 3,
        }
    }
}

/// Collect regular files from sources (without symlinks, ordered).
///
/// Equivalente al `find "$s" -type f | sort` del guion.
pub fn recoger_ficheros(fuentes: &[PathBuf]) -> Vec<PathBuf> {
    let mut salida = Vec::new();
    for s in fuentes {
        if s.is_file() {
            salida.push(s.clone());
        } else if s.is_dir() {
            crate::util_fs::walk_files(s, &mut salida);
        }
    }
    salida
}

/// Generate the manifest: SHA-256 of the file and each chunk.
///
/// **Streaming**: the file is read piece by piece, never the entire file in memory
/// (the script did the same with its python, but calculated the hash of the file
/// **and** that of each piece in the same pass: here too, and the result is
/// himself).
pub fn generar_manifiesto(ficheros: &[PathBuf], chunk_bytes: u64) -> Resultado<Manifiesto> {
    let chunk_bytes = chunk_bytes.max(1);
    let mut files = Vec::new();
    let mut total_bytes = 0u64;
    for ruta in ficheros {
        let mut f = std::fs::File::open(ruta)
            .map_err(|e| ErrorPc::Io(format!("no se pudo abrir {}: {e}", ruta.display())))?;
        let size = f
            .metadata()
            .map_err(|e| ErrorPc::Io(format!("no se pudo medir {}: {e}", ruta.display())))?
            .len();
        let mut hasher = sha2::Sha256::new();
        let mut chunks: Vec<ChunkHash> = Vec::new();
        let mut offset: u64 = 0;
        let mut index: u32 = 0;
        let mut buf = vec![0u8; chunk_bytes as usize];
        loop {
            let mut leidos = 0usize;
            while leidos < buf.len() {
                let n = f
                    .read(&mut buf[leidos..])
                    .map_err(|e| ErrorPc::Io(format!("no se pudo leer {}: {e}", ruta.display())))?;
                if n == 0 {
                    break;
                }
                leidos += n;
            }
            if leidos == 0 {
                break;
            }
            let trozo = &buf[..leidos];
            hasher.update(trozo);
            chunks.push(ChunkHash {
                index,
                offset,
                len: leidos as u64,
                sha256: crate::backup_apps::sha256_bytes(trozo),
            });
            offset += leidos as u64;
            index += 1;
            if leidos < buf.len() {
                break;
            }
        }
        total_bytes += size;
        files.push(EntradaManifiesto {
            path: ruta.display().to_string(),
            size,
            sha256: hex(&hasher.finalize()),
            chunks,
        });
    }
    Ok(Manifiesto {
        chunk_bytes,
        files,
        total_bytes,
    })
}

/// Hexadecimal de un digest de SHA-256.
fn hex(digest: &[u8]) -> String {
    let mut s = String::with_capacity(digest.len() * 2);
    for b in digest {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// El respaldo completo.
///
/// * `web` — la red (real o doble).
/// * `opts` — qué respaldar y cómo.
pub fn respaldar(web: &mut dyn Web, opts: &Opciones) -> Informe {
    let mut inf = Informe::nuevo("MEGADAEMON · backup del móvil a Drive");

    if opts.fuentes.is_empty() {
        inf.push(Linea::error(
            "fuentes",
            "hace falta al menos un --src",
            "pasa el estado del móvil: --src <ruta>",
        ));
        return inf;
    }
    let ficheros = recoger_ficheros(&opts.fuentes);
    if ficheros.is_empty() {
        inf.push(Linea::error(
            "fuentes",
            "no hay ficheros que respaldar",
            "comprueba las rutas",
        ));
        return inf;
    }

    // --- 1) Manifiesto --------------------------------------------------------
    let manifiesto = match generar_manifiesto(&ficheros, opts.chunk_bytes) {
        Ok(m) => m,
        Err(e) => {
            inf.push(Linea::error(
                "manifiesto",
                e.to_string(),
                "no se pudo calcular el manifiesto",
            ));
            return inf;
        }
    };
    let trozos: usize = manifiesto.files.iter().map(|f| f.chunks.len()).sum();
    let texto = match serde_json::to_string_pretty(&manifiesto) {
        Ok(t) => t,
        Err(e) => {
            inf.push(Linea::error(
                "manifiesto",
                format!("no se pudo serializar el manifiesto: {e}"),
                "el backup no puede continuar sin el manifiesto",
            ));
            return inf;
        }
    };
    match crate::util_fs::write_atomic(&opts.manifest, texto.as_bytes(), 0o644) {
        Ok(()) => inf.push(Linea::ok(
            "manifiesto",
            format!(
                "{} ficheros, {} bytes, {} trozos -> {}",
                manifiesto.files.len(),
                manifiesto.total_bytes,
                trozos,
                opts.manifest.display()
            ),
        )),
        Err(e) => {
            inf.push(Linea::error(
                "manifiesto",
                e.to_string(),
                "no se pudo escribir el manifiesto",
            ));
            return inf;
        }
    }

    if opts.solo_manifiesto {
        inf.push(Linea::ok(
            "manifiesto",
            "sólo manifiesto (--list): no se sube nada",
        ));
        return inf;
    }
    if opts.dry_run && opts.session.is_none() && opts.folder_id.is_none() {
        inf.push(Linea::ok("dry-run", "no se ha subido nada"));
        inf.push(Linea::aviso(
            "destino",
            "sin --session ni --folder no hay destino: nada que subir",
            "pasa --session <uri> (sesión reanudable) o --folder <id de Drive>",
        ));
        return inf;
    }
    if opts.dry_run {
        inf.push(Linea::ok("dry-run", "no se ha subido nada (--dry-run)"));
        return inf;
    }

    // --- 2) Subida ------------------------------------------------------------
    let mut subidos = 0usize;
    let mut fallidos = 0usize;
    for entrada in &manifiesto.files {
        let ruta = PathBuf::from(&entrada.path);
        let remoto = format!("{}/{}", opts.out_prefix, nombre_fichero(&ruta));
        match subir_fichero(web, opts, &ruta, &remoto, entrada) {
            Ok(n) => {
                subidos += n;
                inf.push(Linea::ok(
                    "subida",
                    format!("{remoto}: {} trozos ({} B)", n, entrada.size),
                ));
            }
            Err(e) => {
                fallidos += 1;
                inf.push(Linea::error(
                    "subida",
                    format!("{remoto}: {e}"),
                    "reintenta: el backup es idempotente",
                ));
            }
        }
    }
    if fallidos > 0 {
        inf.push(Linea::error(
            "subida",
            format!("{fallidos} ficheros no se pudieron subir"),
            "revisa la red y repite (el manifiesto ya está escrito)",
        ));
        return inf;
    }
    inf.push(Linea::ok("subida", format!("subidos {subidos} ficheros")));

    // --- 3) Verificación en el destino ----------------------------------------
    if opts.verify {
        match verificar_destino(web, opts, &manifiesto) {
            Ok((verificados, malos)) => {
                if malos > 0 {
                    inf.push(Linea::error(
                        "verificación",
                        format!("{malos} de {verificados} trozos no verifican en el destino"),
                        "el destino no coincide con el origen: NO confíes en esta copia",
                    ));
                } else {
                    inf.push(Linea::ok(
                        "verificación",
                        format!("verificados {verificados} trozos en el destino"),
                    ));
                }
            }
            Err(e) => inf.push(Linea::error(
                "verificación",
                e.to_string(),
                "la verificación necesita --file-id (o una carpeta de Drive)",
            )),
        }
    }
    inf
}

/// The name of the file in the destination.
pub fn nombre_fichero(ruta: &Path) -> String {
    ruta.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "sin-nombre".to_string())
}

/// Upload a file in pieces.
///
/// If there is a Drive **folder**, the crate's native engine is used
/// ([`crate::backup_apps::upload_file_chunked_hashed`]), que hashea **los
/// mismos bytes que envía**.  Si hay **sesión reanudable**, se hace el `PUT`
/// por trozo con `Content-Range`, como el guion.
pub fn subir_fichero(
    web: &mut dyn Web,
    opts: &Opciones,
    ruta: &Path,
    _remoto: &str,
    entrada: &EntradaManifiesto,
) -> Resultado<usize> {
    if let Some(folder) = &opts.folder_id {
        let (subido, _chunks) = crate::backup_apps::upload_file_chunked_hashed(
            ruta,
            &nombre_fichero(ruta),
            folder,
            opts.state_dir.as_deref(),
            opts.chunk_bytes,
            opts.max_retries,
        )?;
        let _ = subido;
        return Ok(entrada.chunks.len());
    }
    let session = opts
        .session
        .as_ref()
        .ok_or_else(|| ErrorPc::Falta("sin --session ni --folder no hay destino".into()))?;
    let mut f = std::fs::File::open(ruta)
        .map_err(|e| ErrorPc::Io(format!("no se pudo abrir {}: {e}", ruta.display())))?;
    let mut subidos = 0usize;
    for trozo in &entrada.chunks {
        f.seek(SeekFrom::Start(trozo.offset))
            .map_err(|e| ErrorPc::Io(format!("no se pudo buscar en {}: {e}", ruta.display())))?;
        let mut buf = vec![0u8; trozo.len as usize];
        f.read_exact(&mut buf)
            .map_err(|e| ErrorPc::Io(format!("no se pudo leer {}: {e}", ruta.display())))?;
        let rango = format!(
            "bytes {}-{}/{}",
            trozo.offset,
            trozo.offset + trozo.len - 1,
            entrada.size
        );
        let cabeceras = vec![
            (
                "Content-Type".to_string(),
                "application/octet-stream".to_string(),
            ),
            ("Content-Range".to_string(), rango),
        ];
        let r = web.put(session, &buf, &cabeceras)?;
        if !(200..300).contains(&r.codigo) {
            return Err(ErrorPc::Io(format!(
                "el destino rechazó el trozo {}: HTTP {}",
                trozo.index, r.codigo
            )));
        }
        subidos += 1;
    }
    Ok(subidos)
}

/// Verify the destination: reread each chunk and compare its SHA-256.
///
/// Es lo que hacía el guion con `curl -H "Range: ..." | sha256sum`.
pub fn verificar_destino(
    web: &mut dyn Web,
    opts: &Opciones,
    manifiesto: &Manifiesto,
) -> Resultado<(usize, usize)> {
    let file_id = opts
        .file_id
        .as_ref()
        .ok_or_else(|| ErrorPc::Falta("--verify necesita --file-id".into()))?;
    let url = format!("https://www.googleapis.com/drive/v3/files/{file_id}?alt=media");
    let mut verificados = 0usize;
    let mut malos = 0usize;
    for f in &manifiesto.files {
        for c in &f.chunks {
            let rango = format!("bytes {}-{}", c.offset, c.offset + c.len - 1);
            let r = web.get(&url, &[("Range".to_string(), rango.clone())])?;
            if !r.ok() && r.codigo != 206 {
                return Err(ErrorPc::Io(format!(
                    "el destino no devolvió el rango {rango} (HTTP {})",
                    r.codigo
                )));
            }
            let hash = crate::backup_apps::sha256_bytes(&r.bytes);
            verificados += 1;
            if hash != c.sha256 {
                malos += 1;
            }
        }
    }
    Ok((verificados, malos))
}

/// Re-verify the **origin** with the crate backup engine.
///
/// Returns the pieces that DO NOT fit (empty = all good).
pub fn verificar_origen(ruta: &Path, chunks: &[ChunkHash]) -> Vec<String> {
    crate::backup_apps::verify_chunks(ruta, chunks).unwrap_or_default()
}

/// The manifest, as JSON (for the CLI).
pub fn manifiesto_json(m: &Manifiesto) -> Resultado<String> {
    serde_json::to_string_pretty(m).map_err(|e| ErrorPc::Io(format!("json: {e}")))
}

/// A summary of the manifest (files, bytes, chunks).
pub fn resumen(m: &Manifiesto) -> BTreeMap<String, Value> {
    let mut v = BTreeMap::new();
    v.insert("ficheros".to_string(), json!(m.files.len()));
    v.insert("bytes".to_string(), json!(m.total_bytes));
    v.insert(
        "trozos".to_string(),
        json!(m.files.iter().map(|f| f.chunks.len()).sum::<usize>()),
    );
    v.insert("chunk_bytes".to_string(), json!(m.chunk_bytes));
    v
}

#[cfg(test)]
mod tests {
    use super::super::web::WebFalso;
    use super::*;

    fn arena() -> PathBuf {
        // MEASURED (2026-12-01): six tests used the SAME temporal (the pid
        // NOT enough: the tests run IN PARALLEL within the same process) ⇒
        // one deleted the other's directory (or sneaked in a
        // `manifiesto.json` en la lista de ficheros) y el CI salía rojo de
        // intermittently.  Each call uses its own directory.
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("md-f5-backup-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).expect("dir");
        std::fs::write(dir.join("a.txt"), b"0123456789").expect("a");
        std::fs::write(dir.join("sub/b.txt"), b"abc").expect("b");
        dir
    }

    #[test]
    fn se_recogen_solo_ficheros_regulares_y_ordenados() {
        let dir = arena();
        let ficheros = recoger_ficheros(&[dir.clone()]);
        let nombres: Vec<String> = ficheros
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(nombres, vec!["a.txt".to_string(), "b.txt".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_manifiesto_tiene_el_hash_del_fichero_y_de_cada_trozo() {
        let dir = arena();
        let ficheros = recoger_ficheros(&[dir.join("a.txt")]);
        let m = generar_manifiesto(&ficheros, 4).expect("manifiesto");
        assert_eq!(m.files.len(), 1);
        let f = &m.files[0];
        assert_eq!(f.size, 10);
        assert_eq!(f.chunks.len(), 3); // 4 + 4 + 2
        assert_eq!(f.chunks[0].len, 4);
        assert_eq!(f.chunks[2].len, 2);
        assert_eq!(f.chunks[0].offset, 0);
        assert_eq!(f.chunks[1].offset, 4);
        assert_eq!(f.chunks[2].offset, 8);
        // The hash of the entire file.
        assert_eq!(f.sha256, crate::backup_apps::sha256_bytes(b"0123456789"));
        // And the one with the first piece.
        assert_eq!(
            f.chunks[0].sha256,
            crate::backup_apps::sha256_bytes(b"0123")
        );
        assert_eq!(m.total_bytes, 10);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_manifiesto_se_escribe_en_disco() {
        let dir = arena();
        let manifiesto = dir.join("manifiesto.json");
        let ficheros = recoger_ficheros(&[dir.clone()]);
        let opts = Opciones {
            fuentes: vec![dir.clone()],
            manifest: manifiesto.clone(),
            solo_manifiesto: true,
            dry_run: false,
            ..Default::default()
        };
        let mut w = WebFalso::nuevo();
        let inf = respaldar(&mut w, &opts);
        assert!(inf.ok);
        assert!(manifiesto.exists());
        let texto = std::fs::read_to_string(&manifiesto).expect("leer");
        let m: Manifiesto = serde_json::from_str(&texto).expect("json");
        assert_eq!(m.files.len(), 2);
        // With --list NOTHING is uploaded.
        assert!(w.llamadas().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_subida_por_sesion_envia_un_put_por_trozo_con_content_range() {
        let dir = arena();
        let ficheros = recoger_ficheros(&[dir.join("a.txt")]);
        let m = generar_manifiesto(&ficheros, 4).expect("manifiesto");
        let mut w = WebFalso::nuevo().responde("https://drive/session", 200, "");
        let opts = Opciones {
            fuentes: vec![dir.clone()],
            session: Some("https://drive/session".to_string()),
            dry_run: false,
            ..Default::default()
        };
        let n = subir_fichero(
            &mut w,
            &opts,
            &ficheros[0],
            "MegaDaemon/backup/a.txt",
            &m.files[0],
        )
        .expect("subida");
        assert_eq!(n, 3);
        let puts: Vec<&String> = w
            .llamadas()
            .iter()
            .filter(|c| c.starts_with("PUT"))
            .collect();
        assert_eq!(puts.len(), 3);
        assert!(puts[0].contains("4 B"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_verificacion_relee_el_destino_y_compara_los_hashes() {
        let dir = arena();
        let ficheros = recoger_ficheros(&[dir.join("a.txt")]);
        let m = generar_manifiesto(&ficheros, 10).expect("manifiesto");
        // The destination returns the same content => everything fits.
        let mut w = WebFalso::nuevo().responde(
            "https://www.googleapis.com/drive/v3/files",
            206,
            "0123456789",
        );
        let opts = Opciones {
            file_id: Some("fid".to_string()),
            ..Default::default()
        };
        let (v, malos) = verificar_destino(&mut w, &opts, &m).expect("verificar");
        assert_eq!(v, 1);
        assert_eq!(malos, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn la_verificacion_detecta_un_trozo_distinto() {
        let dir = arena();
        let ficheros = recoger_ficheros(&[dir.join("a.txt")]);
        let m = generar_manifiesto(&ficheros, 10).expect("manifiesto");
        let mut w = WebFalso::nuevo().responde(
            "https://www.googleapis.com/drive/v3/files",
            206,
            "XXXXXXXXXX",
        );
        let opts = Opciones {
            file_id: Some("fid".into()),
            ..Default::default()
        };
        let (_, malos) = verificar_destino(&mut w, &opts, &m).expect("verificar");
        assert_eq!(malos, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sin_fuentes_el_informe_lo_dice() {
        let mut w = WebFalso::nuevo();
        let inf = respaldar(&mut w, &Opciones::default());
        assert!(!inf.ok);
        assert!(inf.texto().contains("--src"));
    }
}
