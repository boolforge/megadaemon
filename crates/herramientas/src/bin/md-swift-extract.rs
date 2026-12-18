// md-swift-extract -- extract from Swift Backup, on the phone, everything that
// is needed for the RE:
// 1. the APK (to decompile);
// 2. the pieces of the backup;
// 3. the database of the app (the indexes and the preferences);
// 4. the OAuth token of Google Drive (if it is in the storage).
//
// THE NATIVE PORT of `tools/swift_extract.sh` (144 lines).
//
// THE USAGE (the same as the script)
// ----------------------------------
//   md-swift-extract apk        # only the APK
//   md-swift-extract backups    # only the pieces of the copy
//   md-swift-extract db         # only the database
//   md-swift-extract drive      # only the token of Drive
//   md-swift-extract all
//
// The destination is ./swift-dump/ (in the working directory).
// The credentials are saved in 0600 files and are NEVER uploaded to the
// repository.

use megadaemon_herramientas::{base64, json, mcp};
use std::env;
use std::fs;
use std::net::UdpSocket;
use std::path::PathBuf;
use std::process::exit;
use std::time::{Duration, Instant};

/// The package of Swift Backup in Android.
const PAQUETE: &str = "org.swiftapps.swiftbackup";

/// The port of the beacon of the LAN.
const PUERTO_BEACON: u16 = 9099;

/// The kind of the beacon of the LAN.
const KIND_BEACON: &str = "megadaemon-beacon/v1";

/// The default timeout of a call of a tool.
const TIMEOUT_POR_DEFECTO: u64 = 600;

fn main() {
    let args: Vec<String> = env::args().collect();
    let modo = args.get(1).map(|s| s.as_str()).unwrap_or("all");
    let destino = match env::var("SWIFT_DUMP_DIR") {
        Ok(v) if !v.is_empty() => PathBuf::from(v),
        _ => env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("swift-dump"),
    };
    let _ = fs::create_dir_all(&destino);
    chmod_700(&destino);

    // --- the MCP client of the phone ---------------------------------------
    let fichero_clave = env::var("MD_KEY_FILE")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/workspace/md-secrets/master_api.key".to_string());
    if !PathBuf::from(&fichero_clave).is_file() {
        println!("no hay clave API en {fichero_clave}");
        exit(2);
    }
    let clave = fs::read_to_string(&fichero_clave)
        .unwrap_or_default()
        .trim_end_matches('\n')
        .to_string();

    // The tunnel: the environment, or the beacon of the LAN.
    let tunel = match env::var("MD_TUNNEL") {
        Ok(v) if !v.is_empty() => v,
        _ => match descubrir_lan() {
            Some(u) => u,
            None => {
                println!("no se pudo localizar el móvil ( beacon LAN )");
                exit(2);
            }
        },
    };
    println!("móvil: {tunel}");

    let token = match mcp::canjear_sesion_token(&tunel, &clave, mcp::TIMEOUT_SESION) {
        Ok(t) => t,
        Err(_) => {
            println!("no se pudo canjear la sesión");
            exit(2);
        }
    };

    let timeout = env::var("MD_TIMEOUT")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(TIMEOUT_POR_DEFECTO);

    match modo {
        "apk" => modo_apk(&tunel, &clave, &token, &destino, timeout),
        "backups" => modo_backups(&tunel, &clave, &token, &destino, timeout),
        "db" => modo_db(&tunel, &clave, &token, &destino, timeout),
        "drive" => modo_drive(&tunel, &clave, &token, &destino, timeout),
        "all" => {
            modo_apk(&tunel, &clave, &token, &destino, timeout);
            modo_backups(&tunel, &clave, &token, &destino, timeout);
            modo_db(&tunel, &clave, &token, &destino, timeout);
            modo_drive(&tunel, &clave, &token, &destino, timeout);
        }
        _ => {
            println!("uso: {} [apk|backups|db|drive|all]", args[0]);
            exit(2);
        }
    }

    println!("destino: {}", destino.display());
}

/// The APK of the app.
fn modo_apk(
    tunel: &str,
    clave: &str,
    token: &str,
    destino: &PathBuf,
    timeout: u64,
) {
    println!("── APK ──");
    let ruta = sin_cr(&root_out(
        tunel,
        clave,
        token,
        &format!("pm path {PAQUETE} | head -1 | sed 's/package://'"),
        timeout,
    ));
    println!("  ruta: {ruta}");
    if !ruta.is_empty() {
        pull(tunel, clave, token, &ruta, &destino.join("swiftbackup.apk"), timeout);
        // The main DEX, in case you want it without the whole APK.
        let _ = root_out(
            tunel,
            clave,
            token,
            &format!("unzip -l '{ruta}' 2>/dev/null | head -5"),
            timeout,
        );
    }
}

/// The pieces of the copy.
fn modo_backups(
    tunel: &str,
    clave: &str,
    token: &str,
    destino: &PathBuf,
    timeout: u64,
) {
    println!("── piezas de la copia ──");
    let base = primera_linea(&root_out(
        tunel,
        clave,
        token,
        "ls -d /sdcard/SwiftBackup/accounts/*/backups 2>/dev/null | head -1",
        timeout,
    ));
    println!("  base: {base}");
    if base.is_empty() {
        return;
    }
    let listado = root_out(
        tunel,
        clave,
        token,
        &format!(
            "find '{base}' -type f -printf '%s %p\n' 2>/dev/null | sort -rn | head -60"
        ),
        timeout,
    );
    // The shell redirected the answer of the tool to the file: the
    // `print` of the python added a newline at the end.
    let _ = fs::write(destino.join("backup-files.txt"), format!("{listado}\n"));
    print!("{listado}");
    // The text files (the v1::: and the .wfi) fit whole; the 7z and the PNGs
    // are left listed to decide (they are big).
    let candidatos = root_out(
        tunel,
        clave,
        token,
        &format!(
            "find '{base}' -type f \\( -name '*.xml' -o -name '*.extra' -o -name '*.wfi' \\) -printf '%p\n' 2>/dev/null"
        ),
        timeout,
    );
    for linea in sin_cr(&candidatos).lines().take(40) {
        if linea.is_empty() {
            continue;
        }
        let nombre = linea.rsplit('/').next().unwrap_or(linea).to_string();
        pull(
            tunel,
            clave,
            token,
            linea,
            &destino.join("backups").join(&nombre),
            timeout,
        );
    }
}

/// The database of the app.
fn modo_db(tunel: &str, clave: &str, token: &str, destino: &PathBuf, timeout: u64) {
    println!("── base de datos de la app ──");
    for f in [
        "databases/swiftbackup-db",
        "databases/swiftbackup-db-wal",
        "shared_prefs/org.swiftapps.swiftbackup_preferences.xml",
    ] {
        let nombre = f.rsplit('/').next().unwrap_or(f);
        pull(
            tunel,
            clave,
            token,
            &format!("/data/data/{PAQUETE}/{f}"),
            &destino.join("app").join(nombre),
            timeout,
        );
    }
}

/// The OAuth token of Google Drive (if it is in the storage of the app).
fn modo_drive(tunel: &str, clave: &str, token: &str, destino: &PathBuf, timeout: u64) {
    println!("── token de Google Drive ──");
    let fichero = destino.join("drive_token.txt");
    let busqueda = root_out(
        tunel,
        clave,
        token,
        &format!(
            r#"grep -rhaoE 'ya29\.[A-Za-z0-9_.-]{{40,}}' /data/data/{PAQUETE} 2>/dev/null | head -1"#
        ),
        timeout,
    );
    let contenido = primera_linea(&sin_cr(&busqueda));
    let _ = fs::write(&fichero, format!("{contenido}\n"));
    if !contenido.is_empty() {
        chmod_600(&fichero);
        println!("  token guardado en {} (600)", fichero.display());
    } else {
        let _ = fs::remove_file(&fichero);
        println!("  NO VERIFICADO: no se ha encontrado un token 'ya29.*' en el almacenamiento de la app");
        println!("  (puede estar cifrado con el Keystore: en ese caso hay que descargarlo desde la app)");
    }
}

/// Calls the MCP of the phone and returns the `stdout` of the tool.
///
/// The tool is `root_exec` and the command travels with its `max_chars`
/// (the answer of the tool is capped by the daemon).
fn root_out(tunel: &str, clave: &str, token: &str, comando: &str, timeout: u64) -> String {
    let argumentos = json::Json::Obj(vec![
        ("command".to_string(), json::Json::owned(comando.to_string())),
        ("max_chars".to_string(), json::Json::Int(524_288)),
    ]);
    match mcp::tools_call(tunel, token, Some(clave), "root_exec", &argumentos, timeout) {
        Ok(respuesta) => {
            let salida = mcp::stdout_de(&respuesta).unwrap_or_else(|| {
                if json::leer(&respuesta).is_none() {
                    "ERROR: the answer of the phone is not JSON".to_string()
                } else {
                    String::new()
                }
            });
            // The shell captured the answer with `$(...)`: the trailing
            // newlines are gone.
            salida.trim_end_matches('\n').to_string()
        }
        Err(e) => format!("ERROR: {e}"),
    }
}

/// Pulls a file of the phone (with `fs_read` and base64).
fn pull(
    tunel: &str,
    clave: &str,
    token: &str,
    remoto: &str,
    local: &PathBuf,
    timeout: u64,
) {
    let argumentos = json::Json::Obj(vec![
        ("path".to_string(), json::Json::owned(remoto.to_string())),
        ("base64".to_string(), json::Json::Bool(true)),
        ("max_bytes".to_string(), json::Json::Int(8_388_608)),
    ]);
    // The shell wrote the answer of the call in a file: when the call
    // fails the file is EMPTY and the decoder writes an empty file.
    let respuesta =
        match mcp::tools_call(tunel, token, Some(clave), "fs_read", &argumentos, timeout) {
            Ok(r) => r,
            Err(_) => String::new(),
        };
    // The answer of the tool goes to a file next to the destination (the
    // shell wrote it there) and it is read from there.
    let temporal = PathBuf::from(format!("{}.b64.json", local.display()));
    let _ = fs::write(&temporal, &respuesta);
    let guardada = fs::read_to_string(&temporal).unwrap_or(respuesta.clone());
    // The answer of the tool is the base64 inside `result.content[0].text`;
    // when the shape is not the expected one the whole answer is used.
    let b64 = match texto_del_contenido(&guardada) {
        Some(t) => t,
        None => guardada.clone(),
    };
    match base64::decode(&b64) {
        Ok(datos) => {
            if let Some(padre) = local.parent() {
                let _ = fs::create_dir_all(padre);
            }
            let _ = fs::write(local, &datos);
            chmod_600(local);
            println!("{}: {} bytes", local.display(), datos.len());
        }
        Err(e) => {
            println!("invalid base64: {e}");
        }
    }
    let _ = fs::remove_file(&temporal);
}

/// The text of `result.content[0].text` of the answer of a tool.
fn texto_del_contenido(respuesta: &str) -> Option<String> {
    let v = json::leer(respuesta)?;
    let r = json::valor_de(&v, "result")?;
    let lista = json::lista_de(r, "content")?;
    let primero = lista.first()?;
    json::texto_opcional(primero, "text")
}

/// The text of a value that IS a string.
fn valor_texto(v: &json::Valor) -> Option<String> {
    match v {
        json::Valor::Texto(s) => Some(s.clone()),
        _ => None,
    }
}

/// Finds the phone with the beacon of the LAN.
///
/// The beacon is a UDP packet in broadcast (port 9099): the phone emits it
/// and this listens.  It is the same protocol of `tools/lan_discover.py`.
fn descubrir_lan() -> Option<String> {
    let escucha = env::var("MEGADAEMON_BEACON_BIND").unwrap_or_else(|_| "127.0.0.1".to_string());
    let socket = UdpSocket::bind((escucha.as_str(), PUERTO_BEACON)).ok()?;
    let _ = socket.set_read_timeout(Some(Duration::from_millis(500)));
    let limite = Instant::now() + Duration::from_secs(15);
    let mut buffer = [0u8; 4096];
    while Instant::now() < limite {
        let Ok((leidos, _)) = socket.recv_from(&mut buffer) else {
            continue;
        };
        let texto = String::from_utf8_lossy(&buffer[..leidos]).to_string();
        let Some(v) = json::leer(&texto) else {
            continue;
        };
        if json::texto_opcional(&v, "kind").as_deref() != Some(KIND_BEACON) {
            continue;
        }
        let url = json::texto_opcional(&v, "url").unwrap_or_default();
        if !url.is_empty() {
            return Some(url);
        }
        let ips = json::lista_de(&v, "ips").unwrap_or_default();
        if let Some(ip) = ips.first().and_then(valor_texto) {
            let puerto = json::numero_de(&v, "port").unwrap_or(9090.0);
            return Some(format!("http://{ip}:{puerto}"));
        }
        return Some(String::new());
    }
    None
}

/// The text without the carriage returns (`tr -d '\r'`).
fn sin_cr(texto: &str) -> String {
    texto.chars().filter(|c| *c != '\r').collect()
}

/// The first line of a text (`head -1`).
fn primera_linea(texto: &str) -> String {
    texto.lines().next().unwrap_or("").to_string()
}

/// Closes a file (0600): it is a credential.
fn chmod_600(ruta: &PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(m) = fs::metadata(ruta) {
        let mut p = m.permissions();
        p.set_mode(0o600);
        let _ = fs::set_permissions(ruta, p);
    }
}

/// Closes a directory (0700): the dump is private.
fn chmod_700(ruta: &PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(m) = fs::metadata(ruta) {
        let mut p = m.permissions();
        p.set_mode(0o700);
        let _ = fs::set_permissions(ruta, p);
    }
}
