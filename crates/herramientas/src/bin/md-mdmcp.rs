//! md-mdmcp -- the MCP client of the phone with the auth of v13.4.0.
//!
//! WHAT IT REPLACES
//! ----------------
//! `tools/mdmcp.sh` (90 lines of shell) with the SAME arguments, the SAME
//! text and the SAME exit codes.
//!
//! THE AUTH (MEASURED 2026-11-22)
//! --------------------------------
//!   * `/api/session/exchange` answers {"ok":true,"token":...} (before it
//!     was "auth_token") with the API key in the body;
//!   * the protected routes need TWO headers: X-Seere-Auth-Token (the token
//!     of the session) and X-API-Key (the key of the instance).  With only
//!     one of them the daemon answers {"error":"unauthorized"}.
//!
//! THE DESTRUCTIVE CALLS
//! ---------------------
//! The arguments of the tool always carry `confirm_destructive` (the shell
//! added it with `setdefault`): a call that forgets it is refused by the
//! daemon.
//!
//! EXIT: 0 = the answer was printed; 2 = the usage is wrong.

use megadaemon_herramientas::json::{self, campo, Json};
use megadaemon_herramientas::net;

// The secrets of the instance (0600, outside the repository).
const ENV_POR_DEFECTO: &str = "/workspace/md-secrets/instance.env";
// The key of the instance (the one of the phone).
const KEY_POR_DEFECTO: &str = "/workspace/.secrets/s21_api.key";
// The file of the request (the shell wrote it and gave it to curl).
const RPC_POR_DEFECTO: &str = "/tmp/mdmcp_rpc.json";
// The timeout of the exchange of the session.
const TIMEOUT_S: u64 = 25;
// The timeout of the call of a tool.
const TIMEOUT_TOOL_S: u64 = 180;
// The timeout of the list of the tools.
const TIMEOUT_LISTA_S: u64 = 30;

fn main() {
    let codigo = real_main();
    std::process::exit(codigo);
}

fn real_main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let modo = args.first().cloned().unwrap_or_default();

    // The URL of the tunnel and the key of the instance.
    let url = url_de_instancia(ENV_POR_DEFECTO);
    let key = key_de_instancia(KEY_POR_DEFECTO);

    // The token of the session (the key is the fallback when there is none).
    let mut tok = exchange(&url, &key);
    if tok.is_empty() {
        tok = key.clone();
    }

    if modo == "list" {
        return listar(&url, &key, &tok);
    }

    // The request of the tool: the arguments are JSON and they are always
    // a dictionary with `confirm_destructive`.
    let herramienta = modo;
    let args_json = args.get(1).cloned().unwrap_or_else(|| "{}".to_string());
    let argumentos = argumentos_de(&args_json);
    let rpc = rpc_de(&herramienta, &argumentos);
    let _ = std::fs::write(RPC_POR_DEFECTO, &rpc);

    let cab = vec![
        ("Authorization".to_string(), format!("Bearer {}", tok)),
        ("X-Seere-Auth-Token".to_string(), tok.clone()),
        ("X-API-Key".to_string(), key.clone()),
        ("Content-Type".to_string(), "application/json".to_string()),
    ];
    let r = net::curl_silencioso(
        "POST",
        &format!("{}/mcp", url),
        Some(&rpc),
        &cab,
        TIMEOUT_TOOL_S,
        false,
    );
    let Ok(d) = json::parse(&r.stdout) else {
        println!("(respuesta no JSON del movil)");
        // The Python of the shell caught the error and exited with 0: the exit
        // code of the pipeline is then the one of curl.
        return r.codigo;
    };
    // The Python called `get` on the answer and on its result: when one of
    // them is not an object it fails and the exit code is 1.
    if !matches!(d, Json::Obj(_)) {
        eprintln!("la respuesta del movil no es un objeto JSON");
        return 1;
    }
    if let Some(resultado) = campo(&d, "result") {
        if !matches!(resultado, Json::Obj(_)) {
            eprintln!("el 'result' del movil no es un objeto JSON");
            return 1;
        }
    }
    println!("{}", respuesta_de(&d));
    0
}

/// The URL of the instance (the file that is missing says so, like grep).
fn url_de_instancia(ruta: &str) -> String {
    if !std::path::Path::new(ruta).exists() {
        eprintln!("grep: {}: No such file or directory", ruta);
        return String::new();
    }
    let texto = std::fs::read_to_string(ruta).unwrap_or_default();
    let mut out = String::new();
    for linea in texto.lines() {
        if let Some(resto) = linea.strip_prefix("MEGADAEMON_URL=") {
            // The cut of the shell: everything after the FIRST '=' (the one of
            // the key), with the rest of the line untouched.
            out.push_str(resto);
        }
    }
    out.chars()
        .filter(|c| *c != '"' && *c != '\'' && *c != '\r' && *c != '\n')
        .collect()
}

/// The key of the instance (the file that is missing says so, like cat).
fn key_de_instancia(ruta: &str) -> String {
    if !std::path::Path::new(ruta).exists() {
        eprintln!("cat: {}: No such file or directory", ruta);
        return String::new();
    }
    let texto = std::fs::read_to_string(ruta).unwrap_or_default();
    texto
        .trim_end_matches('\n')
        .trim_end_matches('\r')
        .to_string()
}

/// The exchange of the key for a token of the session.
fn exchange(url: &str, key: &str) -> String {
    let cuerpo = format!("{{\"api_key\":\"{}\"}}", key);
    let cab = vec![("Content-Type".to_string(), "application/json".to_string())];
    let r = net::curl_silencioso("POST", &format!("{}/api/session/exchange", url), Some(&cuerpo), &cab, TIMEOUT_S, false);
    let Ok(d) = json::parse(&r.stdout) else {
        return String::new();
    };
    let token = match campo(&d, "token") {
        Some(Json::Str(t)) => t.clone(),
        _ => String::new(),
    };
    if !token.is_empty() {
        return token;
    }
    match campo(&d, "auth_token") {
        Some(Json::Str(t)) => t.clone(),
        _ => String::new(),
    }
}

/// The list of the tools of the phone.
fn listar(url: &str, key: &str, tok: &str) -> i32 {
    let cuerpo = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}";
    let cab = vec![
        ("Authorization".to_string(), format!("Bearer {}", tok)),
        ("X-Seere-Auth-Token".to_string(), tok.to_string()),
        ("X-API-Key".to_string(), key.to_string()),
        ("Content-Type".to_string(), "application/json".to_string()),
    ];
    let r = net::curl_silencioso("POST", &format!("{}/mcp", url), Some(cuerpo), &cab, TIMEOUT_LISTA_S, false);
    let d = match json::parse(&r.stdout) {
        Ok(d) => d,
        Err(e) => {
            // The Python of the shell answered the same thing (its own
            // message of the parser: the empty body is the usual case).
            if r.stdout.trim().is_empty() {
                println!("no se pudo listar: Expecting value: line 1 column 1 (char 0)");
            } else {
                println!("no se pudo listar: {}", e);
            }
            // The pipeline of the shell ended with the Python (which exits 0),
            // so the exit code is the one of curl.
            return r.codigo;
        }
    };
    let herramientas = match campo(&d, "result").and_then(|r| campo(r, "tools")) {
        Some(Json::Arr(l)) => l.clone(),
        _ => {
            println!("no se pudo listar: la respuesta no tiene la lista de las herramientas");
            return r.codigo;
        }
    };
    for h in &herramientas {
        let nombre = match campo(h, "name") {
            Some(Json::Str(n)) => n.clone(),
            _ => String::new(),
        };
        let descripcion = match campo(h, "description") {
            Some(Json::Str(d)) => d.clone(),
            _ => String::new(),
        };
        let descripcion: String = descripcion.chars().take(80).collect();
        // The Python printed " ", the name, "-" and the description: the
        // separator of print adds one more space.
        println!("  {} - {}", nombre, descripcion);
    }
    println!("TOTAL: {}", herramientas.len());
    0
}

/// The arguments of the tool: a dictionary, always with confirm_destructive.
fn argumentos_de(texto: &str) -> Json {
    let mut args = match json::parse(texto) {
        Ok(Json::Obj(m)) => Json::Obj(m),
        _ => Json::Obj(Vec::new()),
    };
    if let Json::Obj(m) = &mut args {
        if !m.iter().any(|(k, _)| k == "confirm_destructive") {
            m.push(("confirm_destructive".to_string(), Json::Bool(true)));
        }
    }
    args
}

/// The request of the call (the exact text of the Python).
fn rpc_de(herramienta: &str, argumentos: &Json) -> String {
    format!(
        "{{\"jsonrpc\": \"2.0\", \"id\": 1, \"method\": \"tools/call\", \"params\": {{\"name\": \"{}\", \"arguments\": {}}}}}",
        herramienta,
        argumentos.plano()
    )
}

/// The answer of the call, in the shape of the shell.
fn respuesta_de(d: &Json) -> String {
    let resultado = campo(d, "result").cloned().unwrap_or(Json::Obj(Vec::new()));
    let mut out = String::new();
    if let Json::Obj(_) = &resultado {
        // The content of the first block of the answer.
        if let Some(Json::Arr(contenido)) = campo(&resultado, "content") {
            if let Some(primero) = contenido.first() {
                if let Json::Obj(_) = primero {
                    let texto = match campo(primero, "text") {
                        Some(Json::Str(t)) => t.clone(),
                        _ => "{}".to_string(),
                    };
                    let inner = json::parse(&texto).unwrap_or(Json::Obj(Vec::new()));
                    if let Json::Obj(_) = &inner {
                        match campo(&inner, "result") {
                            Some(res @ Json::Obj(_)) => {
                                out = como_texto(campo(res, "stdout"));
                                let stderr = como_texto(campo(res, "stderr"));
                                if !stderr.is_empty() {
                                    out.push_str("\nSTDERR: ");
                                    out.push_str(&stderr);
                                }
                                if out.is_empty() {
                                    out = res.plano();
                                }
                            }
                            _ => {
                                if let Some(err) = campo(&inner, "error") {
                                    out = format!("ERR: {}", err.plano());
                                } else if out.is_empty() {
                                    out = inner.plano();
                                }
                            }
                        }
                    }
                }
            }
        }
        // The structured content (when the answer did not carry anything).
        if out.is_empty() {
            if let Some(sc @ Json::Obj(_)) = campo(&resultado, "structuredContent") {
                out = sc.plano();
            }
        }
    }
    if out.is_empty() {
        out = d.plano();
    }
    if out.chars().count() > 800 {
        out = out.chars().take(800).collect();
    }
    out
}

/// The text of a value (empty when it is not a string).
fn como_texto(v: Option<&Json>) -> String {
    match v {
        Some(Json::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_argumentos_siempre_llevan_confirm_destructive() {
        let a = argumentos_de("{}");
        assert_eq!(a.plano(), "{\"confirm_destructive\": true}");
    }

    #[test]
    fn los_argumentos_que_no_son_json_valen_lo_mismo() {
        let a = argumentos_de("no soy json");
        assert_eq!(a.plano(), "{\"confirm_destructive\": true}");
    }

    #[test]
    fn los_argumentos_conservan_el_orden() {
        let a = argumentos_de("{\"b\": 1, \"a\": 2}");
        assert_eq!(a.plano(), "{\"b\": 1, \"a\": 2, \"confirm_destructive\": true}");
    }

    #[test]
    fn un_argumento_que_ya_trae_confirm_destructive_no_se_repite() {
        let a = argumentos_de("{\"confirm_destructive\": false}");
        assert_eq!(a.plano(), "{\"confirm_destructive\": false}");
    }

    #[test]
    fn la_respuesta_trae_el_stdout_del_resultado() {
        let d = json::parse("{\"result\": {\"content\": [{\"text\": \"{\\\"result\\\": {\\\"stdout\\\": \\\"hola\\\"}}\"}]}}").unwrap();
        assert_eq!(respuesta_de(&d), "hola");
    }

    #[test]
    fn la_respuesta_vacia_es_el_json_del_principio() {
        let d = json::parse("{\"result\": {}}").unwrap();
        assert_eq!(respuesta_de(&d), "{\"result\": {}}");
    }
}
