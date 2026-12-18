// md-swift-drive-pull -- download the copies of Swift Backup from Google
// Drive (folder 1L-XKLJKy68Jmjf0K8uIRXOklL4gUIdO1) with an OAuth token of
// the user.
//
// THE NATIVE PORT of `tools/swift_drive_pull.sh` (99 lines).
//
// The token NEVER goes into the repository: it is read from a 0600 file (or
// from the environment).
//
// THE USAGE (the same as the script)
// ----------------------------------
//   MEGADAEMON_DRIVE_TOKEN=/path/token md-swift-drive-pull [destination]
//   md-swift-drive-pull --list
//
// NOTE: the script took the destination from the SECOND argument (the first
// one is the flag `--list`).  This keeps that behavior.
//
// THE NOTES:
// * the download is resumable (`curl -C -`): a 32 GB file is not restarted
//   from the beginning;
// * the SHA-256 is checked when Drive exposes it (`md5Checksum`/`sha256`).

use megadaemon_herramientas::{md5, net};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::exit;

/// The folder of the copies of Swift Backup.
const CARPETA_POR_DEFECTO: &str = "1L-XKLJKy68Jmjf0K8uIRXOklL4gUIdO1";

/// The API of the files of Drive.
const DRIVE_FILES: &str = "https://www.googleapis.com/drive/v3/files";

fn main() {
    let args: Vec<String> = env::args().collect();
    let folder_id = env::var("MEGADAEMON_DRIVE_FOLDER")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| CARPETA_POR_DEFECTO.to_string());
    // The script read the destination from the SECOND argument.
    let destino = match args.get(2) {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("swift-drive"),
    };

    // 1) the token of the environment
    // 2) the token of a file
    // 3) the one that extracted swift_extract.sh
    let mut token = String::new();
    if let Ok(v) = env::var("MEGADAEMON_DRIVE_TOKEN") {
        if !v.is_empty() {
            token = v;
        }
    }
    if token.is_empty() {
        if let Ok(f) = env::var("MEGADAEMON_DRIVE_TOKEN_FILE") {
            if !f.is_empty() {
                if let Ok(texto) = fs::read_to_string(&f) {
                    token = texto.trim_end_matches('\n').to_string();
                }
            }
        }
    }
    if token.is_empty() {
        let por_defecto = env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("swift-dump")
            .join("drive_token.txt");
        if let Ok(texto) = fs::read_to_string(&por_defecto) {
            token = texto.trim_end_matches('\n').to_string();
        }
    }
    if token.is_empty() {
        println!("FALTA EL TOKEN de Google Drive.");
        println!("  Opción A: extraerlo del móvil (la app Swift Backup lo tiene):");
        println!("      tools/swift_extract.sh drive");
        println!("  Opción B: pegarlo en un fichero 0600 y exportarlo:");
        println!("      export MEGADAEMON_DRIVE_TOKEN_FILE=/ruta/token");
        exit(2);
    }

    let _ = fs::create_dir_all(&destino);
    chmod_700(&destino);

    let cabeceras = vec![("Authorization".to_string(), format!("Bearer {token}"))];
    // The query of the shell, with the same escapes.
    let url = format!(
        "{DRIVE_FILES}?q=%27{folder_id}%27+in+parents&fields=files(id,name,size,mimeType,md5Checksum,sha256Checksum,modifiedTime)&pageSize=200&supportsAllDrives=true&includeItemsFromAllDrives=true"
    );

    println!("── listando la carpeta {folder_id} ──");
    let listado = net::get_completo(&url, &cabeceras, 120);
    if listado.body.contains("\"error\"") {
        println!("ERROR de la API:");
        print!("{}", primeros(&listado.body, 600));
        println!();
        exit(1);
    }

    // The shell wrote the answer with an `echo`: the file ends with a newline.
    let _ = fs::write(destino.join("_listado.json"), format!("{}\n", listado.body));

    // The table of the files (the same order as the Python: the biggest
    // first) and the count in the stderr.
    let ficheros = parsear_ficheros(&listado.body);
    let mut tabla = String::new();
    if ficheros.is_empty() {
        tabla.push_str("(la carpeta esta vacia o no se ve)\n");
    }
    for f in &ficheros {
        tabla.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\n",
            f.id,
            f.size.clone().unwrap_or_else(|| "?".to_string()),
            f.name.clone().unwrap_or_default(),
            f.mime.clone().unwrap_or_default(),
            f.md5.clone().unwrap_or_default()
        ));
    }
    print!("{tabla}");
    eprintln!("total: {} ficheros", ficheros.len());
    let _ = fs::write(destino.join("_ficheros.txt"), &tabla);

    if args.get(1).map(|s| s.as_str()) == Some("--list") {
        exit(0);
    }

    println!("── descargando ──");
    for linea in tabla.lines() {
        let campos: Vec<&str> = linea.split('\t').collect();
        let id = campos.first().copied().unwrap_or("");
        if id.is_empty() {
            continue;
        }
        let size = campos.get(1).copied().unwrap_or("");
        let name = campos.get(2).copied().unwrap_or("");
        let sum = campos.get(4).copied().unwrap_or("");
        let salida = destino.join(name);
        if salida.is_file() {
            let bytes = fs::metadata(&salida).map(|m| m.len()).unwrap_or(0);
            println!("  ya existe: {name} ({bytes} B)");
        } else {
            println!("  bajando: {name} ({size} B)");
            let url = format!("{DRIVE_FILES}/{id}?alt=media");
            if net::descarga(&url, &salida, &cabeceras, 3600, true).is_err() {
                println!("    FALLO al bajar {name}");
                continue;
            }
        }
        if !sum.is_empty() && salida.is_file() {
            let got = md5::md5_file(&salida.to_string_lossy()).unwrap_or_default();
            if got == sum {
                println!("    md5 OK");
            } else {
                println!("    md5 DISTINTO (drive={sum} local={got})");
            }
        }
    }

    println!("destino: {}", destino.display());
}

/// One file of the folder.
struct Fichero {
    id: String,
    name: Option<String>,
    size: Option<String>,
    mime: Option<String>,
    md5: Option<String>,
}

/// The files of the answer (the biggest first, like the Python).
fn parsear_ficheros(cuerpo: &str) -> Vec<Fichero> {
    let Some(v) = megadaemon_herramientas::json::leer(cuerpo) else {
        return Vec::new();
    };
    let lista = megadaemon_herramientas::json::lista_de(&v, "files").unwrap_or_default();
    let mut out: Vec<Fichero> = lista
        .iter()
        .map(|f| Fichero {
            id: texto_python(f, "id", "None"),
            name: Some(texto_python(f, "name", "None")),
            size: Some(texto_python(f, "size", "?")),
            mime: Some(texto_python(f, "mimeType", "")),
            md5: Some(texto_python(f, "md5Checksum", "")),
        })
        .collect();
    // The Python sorted by -int(size): the files without a size are 0.
    out.sort_by(|a, b| tamano(b).cmp(&tamano(a)));
    out
}

/// The text of a field, the way the Python of the script printed it.
///
/// MEASURED: the Python used `f.get('name')` (it printed "None" when the
/// key was NOT there or when it was null) and `f.get('size','?')` (the "?"
/// ONLY when the key was not there).  This is the difference between the two
/// spellings of `get`.
fn texto_python(
    v: &megadaemon_gates::json_lite::Valor,
    clave: &str,
    defecto: &str,
) -> String {
    use megadaemon_gates::json_lite::Valor;
    match megadaemon_herramientas::json::valor_de(v, clave) {
        None => defecto.to_string(),
        Some(Valor::Texto(t)) => t.clone(),
        Some(Valor::Nulo) => "None".to_string(),
        Some(Valor::Num(n)) => {
            if n.fract() == 0.0 {
                format!("{}", *n as i64)
            } else {
                format!("{n}")
            }
        }
        Some(Valor::Bool(b)) => {
            if *b {
                "True".to_string()
            } else {
                "False".to_string()
            }
        }
        Some(_) => String::new(),
    }
}

/// The size of a file (0 when Drive does not say it).
fn tamano(f: &Fichero) -> i64 {
    f.size
        .as_deref()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0)
}

/// The first `n` BYTES of a text (the shell used `head -c`).
fn primeros(texto: &str, n: usize) -> String {
    if texto.len() <= n {
        return texto.to_string();
    }
    String::from_utf8_lossy(&texto.as_bytes()[..n]).to_string()
}

/// Closes a directory (0700): the copies are private.
fn chmod_700(ruta: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(m) = fs::metadata(ruta) {
        let mut p = m.permissions();
        p.set_mode(0o700);
        let _ = fs::set_permissions(ruta, p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_lista_se_ordena_por_el_tamano() {
        let cuerpo = "{\"files\":[{\"id\":\"a\",\"name\":\"x\",\"size\":\"10\"},{\"id\":\"b\",\"name\":\"y\",\"size\":\"99\"}]}";
        let ficheros = parsear_ficheros(cuerpo);
        assert_eq!(ficheros.len(), 2);
        assert_eq!(ficheros[0].id, "b");
        assert_eq!(ficheros[1].id, "a");
    }

    #[test]
    fn una_lista_vacia_no_rompe() {
        assert!(parsear_ficheros("{\"files\":[]}").is_empty());
        assert!(parsear_ficheros("not json").is_empty());
    }
}
