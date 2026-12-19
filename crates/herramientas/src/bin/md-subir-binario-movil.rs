// md-subir-binario-movil -- upload a big binary to the phone, WITHOUT curl
// and WITHOUT wget on the phone.
//
// THE NATIVE PORT of `tools/subir_binario_movil.sh` (124 lines).
//
// THE REAL CONSTRAINTS (MEASURED 2026-11-22 on the S21 Ultra)
// -----------------------------------------------------------
// * the phone does NOT have curl or wget (`toybox wget` -> rc=127);
// * Linux caps every ARGUMENT at 128 KB (MAX_ARG_STRLEN) and the argv at
//   2 MB (ARG_MAX) => neither the sandbox nor the phone shell accepts a
//   700 KB argument;
// * `printf %s a b c` CONCATENATES its arguments => ~1.4 MB of base64
//   travel split in pieces of 90 KB (this is what is used here);
// * the body of the HTTP request has NO such limit => the JSON of the call
//   travels in a FILE that curl reads with `--data-binary @file`.
//
// THE USAGE (the same as the script)
// ----------------------------------
//   md-subir-binario-movil <local_file> [mobile_destination] [sha256]
//
// The third argument is accepted and ignored: the script read it and never
// used it (the hash of the local file is computed here anyway).

use megadaemon_herramientas::{json, mcp, sha, subida};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::exit;

const DESTINO_POR_DEFECTO: &str = "/data/local/tmp/megadaemon/megadaemon-core";

fn main() {
    let args: Vec<String> = env::args().collect();
    let programa = args
        .first()
        .cloned()
        .unwrap_or_else(|| "md-subir-binario-movil".to_string());
    if args.len() < 2 {
        eprintln!("usage: {programa} <local_file> [mobile_destination] [sha256]");
        exit(1);
    }
    let local = args[1].clone();
    let destino = match args.get(2) {
        Some(v) if !v.is_empty() => v.clone(),
        _ => DESTINO_POR_DEFECTO.to_string(),
    };

    let url = match subida::url_de_instancia() {
        Ok(u) => u,
        Err(e) => {
            eprintln!("md-subir-binario-movil: cannot read the instance URL: {e}");
            exit(1);
        }
    };
    let clave = match subida::clave_api() {
        Ok(k) => k,
        Err(e) => {
            eprintln!("md-subir-binario-movil: cannot read the API key: {e}");
            exit(1);
        }
    };

    let datos = match fs::read(&local) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("md-subir-binario-movil: cannot read {local}: {e}");
            exit(1);
        }
    };
    let sha_local = sha::sha256_hex(&datos);
    println!("subiendo {local} ({} B) -> {destino}", datos.len());
    println!("sha256 local: {sha_local}");

    let token = match mcp::canjear_sesion(&url, &clave, mcp::TIMEOUT_SESION) {
        Ok(t) => t,
        Err(_) => {
            eprintln!("ERROR: no obtuve token de sesión");
            exit(3);
        }
    };

    let tmp = PathBuf::from(env::temp_dir()).join(format!("md-subir-{}", std::process::id()));
    if fs::create_dir_all(&tmp).is_err() {
        eprintln!("md-subir-binario-movil: cannot create the temporary directory");
        exit(1);
    }
    let rpc = tmp.join("rpc.json");

    let trozos = subida::trocear(&datos, subida::TAM_TROZO);
    println!(
        "trozos: {} (80 KiB cada uno; el comando completo debe caber en 128 KB)",
        trozos.len()
    );

    // The directory of the upload is cleaned before the pieces arrive.
    let limpiar = json::Json::Obj(vec![(
        "command".to_string(),
        json::Json::owned(subida::comando_limpiar(subida::DIR_SUBIDA)),
    )]);
    let _ = rpc_por_fichero(&url, &token, &rpc, &limpiar);

    for (i, trozo) in trozos.iter().enumerate() {
        let comando = subida::comando_escribir_parte(subida::DIR_SUBIDA, i, trozo);
        let argumentos = json::Json::Obj(vec![("command".to_string(), json::Json::owned(comando))]);
        let respuesta = match rpc_por_fichero(&url, &token, &rpc, &argumentos) {
            Ok(r) => r,
            Err(_) => String::new(),
        };
        if respuesta.is_empty() {
            eprintln!("FALLO: sin respuesta en el trozo {}", i + 1);
            let _ = fs::remove_dir_all(&tmp);
            exit(1);
        }
        print!("\rsubidos {}/{}", i + 1, trozos.len());
        use std::io::Write;
        let _ = std::io::stdout().flush();
    }
    println!();

    println!("ensamblando y verificando...");
    let nombres: Vec<String> = (0..trozos.len()).map(subida::nombre_trozo).collect();
    let comando = subida::comando_ensamblar(subida::DIR_SUBIDA, &destino, &nombres);
    let argumentos = json::Json::Obj(vec![("command".to_string(), json::Json::owned(comando))]);
    // The shell captured the answer with `$(...)`: the trailing newlines
    // are gone and the `echo` of the answer adds one back.
    let salida = match rpc_por_fichero(&url, &token, &rpc, &argumentos) {
        Ok(r) => mcp::stdout_de(&r)
            .unwrap_or_default()
            .trim_end_matches('\n')
            .to_string(),
        Err(_) => String::new(),
    };
    print!("{}", primeros(&format!("{salida}\n"), 500));
    println!();
    let _ = fs::remove_dir_all(&tmp);
    if salida.contains(&sha_local) {
        println!("SHA-256 VERIFICADO en el móvil: {sha_local}");
    } else {
        eprintln!("AVISO: hash remoto no confirmado (ver salida arriba)");
        exit(2);
    }
}

/// The body of the JSON-RPC of a call of a tool.
fn cuerpo_rpc(herramienta: &str, argumentos: &json::Json) -> String {
    json::Json::Obj(vec![
        ("jsonrpc".to_string(), json::Json::s("2.0")),
        ("id".to_string(), json::Json::Int(1)),
        ("method".to_string(), json::Json::s("tools/call")),
        (
            "params".to_string(),
            json::Json::Obj(vec![
                ("name".to_string(), json::Json::s(herramienta)),
                ("arguments".to_string(), argumentos.clone()),
            ]),
        ),
    ])
    .compacto()
}

/// Calls the MCP `root_exec` with a body that goes in a FILE.
///
/// The body of the call of a piece of a binary is ~110 KB: it CANNOT travel
/// in the argv of curl (the limit is 128 KB and the JSON adds more).
fn rpc_por_fichero(
    url: &str,
    token: &str,
    ruta: &PathBuf,
    argumentos: &json::Json,
) -> Result<String, String> {
    let cuerpo = cuerpo_rpc("root_exec", argumentos);
    fs::write(ruta, cuerpo).map_err(|e| format!("{}: {e}", ruta.display()))?;
    mcp::tools_call_fichero(url, token, None, ruta, mcp::TIMEOUT_TOOL)
}

/// The first `n` BYTES of a text (the shell used `head -c`).
fn primeros(texto: &str, n: usize) -> String {
    if texto.len() <= n {
        return texto.to_string();
    }
    String::from_utf8_lossy(&texto.as_bytes()[..n]).to_string()
}
