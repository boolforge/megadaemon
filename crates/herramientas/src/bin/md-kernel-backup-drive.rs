// md-kernel-backup-drive -- upload to Google Drive the images of the boot
// partitions that are ALREADY dumped on the phone (the return point before
// touching the kernel).
//
// THE NATIVE PORT of `tools/kernel_backup_drive.sh` (113 lines).
//
// THE USAGE (the same as the script)
// ----------------------------------
//   su -mm -c 'md-kernel-backup-drive [DIR] [FOLDER_ID] [PREFIX]'
//
// THE DATA:
// * the OAuth token is MINTED BY THE PHONE with its `gdrive_credentials.json`
//   (0600, in the state dir of the daemon) => the credential never goes
//   through the tunnel nor through this repository (which is public);
// * the upload is resumable, in pieces of 8 MiB (Drive requires multiples
//   of 256 KiB);
// * the verification: the MD5 that Drive returns and the SHA-256 of the
//   local file;
// * it does NOT touch any partition: it only reads the files already dumped.
//
// The answer: one JSON per partition with
// {file, drive_id, name, md5_drive, size_drive, sha256_local, bytes}.

use megadaemon_herramientas::{json, net, para, sha};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::exit;

/// The file with the credentials of Drive (minted in the phone).
/// It lives in the state dir of the daemon:
/// /data/user/0/com.agy/files/megadaemon/state
const CRED: &str = "/data/user/0/com.agy/files/megadaemon/state/gdrive_credentials.json";

/// The endpoint of the refresh of a token.
const OAUTH_TOKEN: &str = "https://oauth2.googleapis.com/token";

/// The endpoint of the resumable upload.
const DRIVE_UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3/files";

/// The endpoint of the files.
const DRIVE_FILES: &str = "https://www.googleapis.com/drive/v3/files";

/// The size of a piece (8 MiB, like the script).
const CHUNK_BYTES: u64 = 8 * 1024 * 1024;

fn main() {
    let args: Vec<String> = env::args().collect();
    let src_dir = match args.get(1) {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => PathBuf::from("/data/local/tmp/kernel-backup"),
    };
    let folder_id = match args.get(2) {
        Some(v) if !v.is_empty() => v.clone(),
        _ => "15FRlRwDQdAicoZcfKFOTzeWqJQMjXIC0".to_string(),
    };
    let name_prefix = match args.get(3) {
        Some(v) if !v.is_empty() => v.clone(),
        _ => "kernel-backup".to_string(),
    };

    if !Path::new(CRED).is_file() {
        say(&format!("ABORT: falta {CRED}"));
        exit(1);
    }
    if !src_dir.is_dir() {
        say(&format!("ABORT: no existe {}", src_dir.display()));
        exit(1);
    }

    // --- 1. the access token (minted on the phone) -------------------------
    let token = match mintear_token() {
        Ok(t) if !t.is_empty() => t,
        _ => {
            say("ABORT: no se pudo mintear el token");
            exit(1);
        }
    };
    say(&format!(
        "token minteado en el móvil ({} chars)",
        token.chars().count()
    ));

    // --- 2. the upload of every .img ---------------------------------------
    let _ = fs::create_dir_all(&src_dir);
    let mut imagenes: Vec<PathBuf> = match fs::read_dir(&src_dir) {
        Ok(entradas) => entradas
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().map(|e| e == "img").unwrap_or(false))
            .filter(|p| p.is_file())
            .collect(),
        Err(_) => Vec::new(),
    };
    imagenes.sort();

    for ruta in imagenes {
        let base = match ruta.file_name() {
            Some(n) => n.to_string_lossy().to_string(),
            None => continue,
        };
        let size = match fs::metadata(&ruta) {
            Ok(m) => m.len(),
            Err(_) => continue,
        };
        let sha_local = match sha::sha256_file(&ruta.to_string_lossy()) {
            Ok(s) => s,
            Err(_) => continue,
        };
        let name = format!("{name_prefix}-{base}");

        say(&format!("subiendo {base} ({size} B) -> Drive"));

        // 2.1 the resumable session
        let cuerpo = json::Json::Obj(vec![
            ("name".to_string(), json::Json::owned(name.clone())),
            (
                "parents".to_string(),
                json::Json::Arr(vec![json::Json::owned(folder_id.clone())]),
            ),
            (
                "appProperties".to_string(),
                json::Json::Obj(vec![("sha256".to_string(), json::Json::owned(sha_local.clone()))]),
            ),
        ])
        .compacto();
        let cabeceras = vec![
            ("Authorization".to_string(), format!("Bearer {token}")),
            (
                "Content-Type".to_string(),
                "application/json; charset=UTF-8".to_string(),
            ),
            (
                "X-Upload-Content-Type".to_string(),
                "application/octet-stream".to_string(),
            ),
            ("X-Upload-Content-Length".to_string(), size.to_string()),
        ];
        let url = format!("{DRIVE_UPLOAD}?uploadType=resumable&supportsAllDrives=true");
        let r = net::post_completo(&url, &cuerpo, &cabeceras, 120);
        let sesion = cabecera_de(&r.headers, "location");
        if sesion.is_empty() {
            say(&format!("ABORT: no se pudo abrir la sesion de subida para {base}"));
            exit(1);
        }

        // 2.2 the pieces
        let mut offset: u64 = 0;
        while offset < size {
            let len = CHUNK_BYTES.min(size - offset);
            let fin = offset + len - 1;
            let datos = match leer_trozo(&ruta, offset, len) {
                Ok(d) => d,
                Err(_) => {
                    say(&format!(
                        "ABORT: fallo en el trozo {offset} de {base} (rc=1)"
                    ));
                    exit(1);
                }
            };
            let cabeceras_pieza = vec![
                ("Authorization".to_string(), format!("Bearer {token}")),
                (
                    "Content-Type".to_string(),
                    "application/octet-stream".to_string(),
                ),
                (
                    "Content-Range".to_string(),
                    format!("bytes {offset}-{fin}/{size}"),
                ),
            ];
            let r = net::put_bytes(&sesion, &datos, &cabeceras_pieza, 900);
            if r.code == 0 {
                say(&format!(
                    "ABORT: fallo en el trozo {offset} de {base} (rc=1)"
                ));
                exit(1);
            }
            offset += len;
            say(&format!("  {base}: {offset}/{size}"));
        }

        // 2.3 the id and the MD5 of Drive
        let q = format!("name='{name}' and trashed=false");
        let campos = format!(
            "q={}&fields={}&supportsAllDrives=true",
            net::urlencode(&[("q".to_string(), q)]),
            net::urlencode(&[(
                "fields".to_string(),
                "files(id,name,size,md5Checksum,mimeType)".to_string()
            )])
        );
        let url = format!("{DRIVE_FILES}?{campos}");
        let cabeceras = vec![("Authorization".to_string(), format!("Bearer {token}"))];
        let r = net::get_completo(&url, &cabeceras, 120);
        let ficheros = json::leer(&r.body)
            .and_then(|v| json::lista_de(&v, "files"))
            .unwrap_or_default();
        match ficheros.first() {
            Some(f) => {
                let linea = json::Json::Obj(vec![
                    ("file".to_string(), json::Json::owned(base.clone())),
                    ("drive_id".to_string(), texto_o_nulo(f, "id")),
                    ("name".to_string(), texto_o_nulo(f, "name")),
                    ("md5_drive".to_string(), texto_o_nulo(f, "md5Checksum")),
                    ("size_drive".to_string(), texto_o_nulo(f, "size")),
                    (
                        "sha256_local".to_string(),
                        json::Json::owned(sha_local.clone()),
                    ),
                    ("bytes".to_string(), json::Json::Int(size as i64)),
                ])
                .plano();
                println!("{linea}");
            }
            None => {
                let linea = json::Json::Obj(vec![
                    ("file".to_string(), json::Json::owned(base.clone())),
                    (
                        "error".to_string(),
                        json::Json::s("no encontrado en Drive"),
                    ),
                    (
                        "sha256_local".to_string(),
                        json::Json::owned(sha_local.clone()),
                    ),
                    ("bytes".to_string(), json::Json::Int(size as i64)),
                ])
                .plano();
                println!("{linea}");
            }
        }
    }
    say("fin");
}

/// A line of the log (the shell printed the UTC time in front of it).
fn say(texto: &str) {
    println!("[{}] {}", para::hora_utc(), texto);
}

/// The value of a header of the answer (the `Location` of the session).
fn cabecera_de(cabeceras: &str, nombre: &str) -> String {
    for linea in cabeceras.lines() {
        let Some((clave, valor)) = linea.split_once(':') else {
            continue;
        };
        if clave.trim().eq_ignore_ascii_case(nombre) {
            return valor.trim().to_string();
        }
    }
    String::new()
}

/// The text of a key of a parsed JSON, or `null`.
fn texto_o_nulo(v: &json::Valor, clave: &str) -> json::Json {
    match json::texto_de_valor(v, clave) {
        Some(t) => json::Json::owned(t),
        None => json::Json::Null,
    }
}

/// Mints an access token with the credentials of the phone.
fn mintear_token() -> Result<String, String> {
    let texto = fs::read_to_string(CRED).map_err(|e| format!("{e}"))?;
    let credenciales = json::leer(&texto).ok_or("credentials are not JSON")?;
    let cliente = json::texto_de_valor(&credenciales, "client_id").ok_or("no client_id")?;
    let secreto = json::texto_de_valor(&credenciales, "client_secret").ok_or("no client_secret")?;
    let refresco = json::texto_de_valor(&credenciales, "refresh_token").ok_or("no refresh_token")?;
    let campos = vec![
        ("client_id".to_string(), cliente),
        ("client_secret".to_string(), secreto),
        ("refresh_token".to_string(), refresco),
        ("grant_type".to_string(), "refresh_token".to_string()),
    ];
    let r = net::post_formulario(OAUTH_TOKEN, &campos, &[], 60);
    if r.code == 0 {
        return Err("no hay conexión con el OAuth de Google".to_string());
    }
    let v = json::leer(&r.body).ok_or("la respuesta no es JSON")?;
    Ok(json::texto_de_valor(&v, "access_token").unwrap_or_default())
}

/// Reads a piece of a file (the bytes of the range).
fn leer_trozo(ruta: &Path, offset: u64, len: u64) -> std::io::Result<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = fs::File::open(ruta)?;
    f.seek(SeekFrom::Start(offset))?;
    let mut buf = vec![0u8; len as usize];
    f.read_exact(&mut buf)?;
    Ok(buf)
}
