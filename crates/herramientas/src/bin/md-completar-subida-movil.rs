// md-completar-subida-movil -- complete the upload of a binary to the phone:
// it compares the size of every piece INSIDE the device and resends only the
// missing ones.
//
// THE NATIVE PORT of `tools/completar_subida_movil.sh` (159 lines).
//
// WHY THIS SHAPE (MEASURED 2026-11-22)
// -------------------------------------
// * the phone does NOT have curl or wget;
// * the whole command is ONE argument of `su -mm -c` and Android caps every
//   ARGUMENT at 128 KB (MAX_ARG_STRLEN) => with 80 KiB of binary the command
//   is around 108 KB and it fits;
// * the OUTPUT of the root_exec comes truncated (~4 KB) => listing the 147
//   pieces from the outside does not fit.  That is why the comparison is made
//   ON THE PHONE: the expected sizes travel and only the wrong ones come
//   back.
//
// THE USAGE (the same as the script)
// ----------------------------------
//   md-completar-subida-movil <local_file> [mobile_destination] [sha256]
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
        .unwrap_or_else(|| "md-completar-subida-movil".to_string());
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
            eprintln!("md-completar-subida-movil: cannot read the instance URL: {e}");
            exit(1);
        }
    };
    let clave = match subida::clave_api() {
        Ok(k) => k,
        Err(e) => {
            eprintln!("md-completar-subida-movil: cannot read the API key: {e}");
            exit(1);
        }
    };

    let datos = match fs::read(&local) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("md-completar-subida-movil: cannot read {local}: {e}");
            exit(1);
        }
    };
    let sha_local = sha::sha256_hex(&datos);

    let token = match mcp::canjear_sesion(&url, &clave, mcp::TIMEOUT_SESION) {
        Ok(t) => t,
        Err(_) => {
            eprintln!("ERROR: sin token de sesion");
            exit(3);
        }
    };

    let tmp = PathBuf::from(env::temp_dir()).join(format!("md-completar-{}", std::process::id()));
    if fs::create_dir_all(&tmp).is_err() {
        eprintln!("md-completar-subida-movil: cannot create the temporary directory");
        exit(1);
    }
    let rpc = tmp.join("rpc.json");

    let trozos = subida::trocear(&datos, subida::TAM_TROZO);
    let nombres: Vec<String> = (0..trozos.len()).map(subida::nombre_trozo).collect();
    println!("trozos locales: {}", trozos.len());

    // --- 1. The comparison INSIDE the phone ---------------------------------
    let tamanos: Vec<u64> = trozos.iter().map(|t| t.len() as u64).collect();
    let comparacion = subida::comando_comparar(subida::DIR_SUBIDA, &tamanos);
    let argumentos = json::Json::Obj(vec![("command".to_string(), json::Json::owned(comparacion))]);
    let remota = match rpc_por_fichero(&url, &token, &rpc, &argumentos) {
        Ok(r) => mcp::stdout_de(&r).unwrap_or_default(),
        Err(_) => String::new(),
    };
    let malos = subida::parsear_malos(&remota);
    let n_remoto = subida::parsear_total_remoto(&remota);
    println!(
        "trozos en el movil: {} / {}",
        n_remoto.unwrap_or(0),
        trozos.len()
    );
    println!("trozos con tamano incorrecto: {}", malos.len());

    // --- 2. The pieces that are resent -------------------------------------
    // The ones that the phone declared WRONG are dropped; the ones that are
    // missing completely (the phone has less pieces than expected) are all
    // sent again.
    let mut a_reenviar: Vec<usize> = (0..trozos.len()).collect();
    if n_remoto.unwrap_or(0) >= trozos.len() {
        a_reenviar = Vec::new();
        for (i, _) in trozos.iter().enumerate() {
            let nombre = subida::nombre_trozo(i);
            if malos.iter().any(|m| m.archivo == nombre) {
                a_reenviar.push(i);
            }
        }
    } else {
        println!("  (el movil tiene menos trozos de los esperados: se reintentan los no verificados)");
    }
    println!("a reenviar: {}", a_reenviar.len());

    for i in a_reenviar.iter().copied() {
        let nombre = nombres[i].clone();
        let comando = format!(
            "printf %s {} | base64 -d > {}/{} && stat -c %s {}/{}",
            megadaemon_herramientas::base64::encode(trozos[i]),
            subida::DIR_SUBIDA,
            nombre,
            subida::DIR_SUBIDA,
            nombre
        );
        let argumentos =
            json::Json::Obj(vec![("command".to_string(), json::Json::owned(comando))]);
        let salida = match rpc_por_fichero(&url, &token, &rpc, &argumentos) {
            Ok(r) => mcp::stdout_de(&r).unwrap_or_default(),
            Err(_) => String::new(),
        };
        let esperado = trozos[i].len();
        let got: String = salida.chars().filter(|c| *c != ' ' && *c != '\n').collect();
        if got == esperado.to_string() {
            println!("  ok {nombre} ({esperado} B)");
        } else {
            eprintln!("  FALLO {nombre} (esperado {esperado}, obtenido '{got}')");
        }
    }

    // --- 3. The assembly and the verification -------------------------------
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
    print!("{}", primeros(&format!("{salida}\n"), 400));
    println!();
    let _ = fs::remove_dir_all(&tmp);
    if salida.contains(&sha_local) {
        println!("SHA-256 VERIFICADO en el móvil: {sha_local}");
    } else {
        eprintln!("AVISO: hash remoto NO confirmado");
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
