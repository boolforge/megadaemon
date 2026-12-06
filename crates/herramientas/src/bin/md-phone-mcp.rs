// ! md-phone-mcp -- the client of the phone (S21) through the tunnel:
// ! MCP JSON-RPC over /mcp.
//!
//! ```text
//!     md-phone-mcp <tool> '<json-args>'
//! ```
//!
// ! The credentials are NOT printed and NOT versioned: they are read from the
//! canonical file of secrets (/workspace/md-secrets/instance.env), which is
// ! 0600. The file is read here (it is a list of KEY=value), the credentials
// ! travel in the headers of the request and they NEVER go to the argv of a
// ! process (the transport reads them from a file with mode 0600).
//!
// ! EXIT: 0 = the tool answered; 1 = the call failed; 2 = the usage is wrong.

use megadaemon_herramientas::json::{de_valor, Json};
use megadaemon_herramientas::net;
use megadaemon_gates::json_lite::{self, Valor};

// / The tunnel of the instance (the default one).
const URL_POR_DEFECTO: &str = "https://graphical-subscriber-sys-oil.trycloudflare.com";
// / The file of the secrets (0600, outside the repository).
const ENV_POR_DEFECTO: &str = "/workspace/md-secrets/instance.env";
// / The timeout of the call (the tools of the daemon may take long).
const TIMEOUT_S: u64 = 1800;

fn main() {
    let codigo = real_main();
    std::process::exit(codigo);
}

fn real_main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let tool = args.first().cloned().unwrap_or_default();
    // The default of the arguments is an empty object (the shell had a type
    // there: it built the invalid text {\}).
    let argumentos_txt = args.get(1).cloned().unwrap_or_else(|| "{}".to_string());

    if tool.is_empty() {
        eprintln!("uso: phone_mcp.sh <tool> <json-args>");
        return 2;
    }

    // The URL is read BEFORE the file of secrets (the script did the same).
    let url = std::env::var("MEGADAEMON_URL").unwrap_or_else(|_| URL_POR_DEFECTO.to_string());
    let env_file = std::env::var("MEGADAEMON_ENV").unwrap_or_else(|_| ENV_POR_DEFECTO.to_string());

    let (key, tok) = credenciales(&env_file);
    if key.is_none() || tok.is_none() {
        eprintln!(
            "MEGADAEMON_API_KEY / MEGADAEMON_COCKPIT_TOKEN no estan en {} (ni en el entorno)",
            env_file
        );
        return 2;
    }
    let key = key.unwrap_or_default();
    let tok = tok.unwrap_or_default();

    // The arguments of the tool: they have to be JSON.
    let argumentos = match json_lite::parse(&argumentos_txt) {
        Ok(v) => de_valor(&v),
        Err(e) => {
            eprintln!("los argumentos no son JSON: {}", e);
            return 1;
        }
    };

    let cuerpo = Json::Obj(vec![
        ("jsonrpc".to_string(), Json::s("2.0")),
        ("id".to_string(), Json::Int(1)),
        ("method".to_string(), Json::s("tools/call")),
        (
            "params".to_string(),
            Json::Obj(vec![
                ("name".to_string(), Json::owned(tool)),
                ("arguments".to_string(), argumentos),
            ]),
        ),
    ]);

    let cabeceras = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("X-API-Key".to_string(), key),
        ("X-Seere-Auth-Token".to_string(), tok),
    ];
    let destino = format!("{}/mcp", url.trim_end_matches('/'));
    let reply = net::post(&destino, &cuerpo.compacto(), &cabeceras, TIMEOUT_S);
    if reply.code == 0 {
        println!(
            "{}",
            Json::Obj(vec![(
                "error".to_string(),
                Json::s(&format!("no hay conexion con {}", destino))
            )])
            .plano()
        );
        return 1;
    }

    // The answer of the MCP.
    let v = match json_lite::parse(&reply.body) {
        Ok(v) => v,
        Err(_) => {
            // It is not JSON: it is printed as it came.
            println!("{}", reply.body);
            return 0;
        }
    };
    let resultado = match &v {
        Valor::Obj(m) => match m.get("result") {
            Some(r) => r.clone(),
            None => v.clone(),
        },
        _ => v.clone(),
    };

    if let Valor::Obj(m) = &resultado {
        if let Some(Valor::Lista(contenido)) = m.get("content") {
            for c in contenido {
                if let Valor::Obj(cm) = c {
                    let es_texto = matches!(cm.get("type"), Some(Valor::Texto(t)) if t == "text");
                    if es_texto {
                        let texto = match cm.get("text") {
                            Some(Valor::Texto(t)) => t.clone(),
                            _ => String::new(),
                        };
                        match json_lite::parse(&texto) {
                            Ok(p) => println!("{}", de_valor(&p).pretty_indent(2)),
                            Err(_) => println!("{}", texto),
                        }
                    } else {
                        println!("{}", de_valor(c).plano());
                    }
                }
            }
            if matches!(m.get("isError"), Some(Valor::Bool(true))) {
                return 1;
            }
            return 0;
        }
    }
    println!("{}", de_valor(&v).pretty_indent(2));
    0
}

// / The credentials of the instance: the file of secrets has the priority
// /over the environment (the script sourced the file).
fn credenciales(env_file: &str) -> (Option<String>, Option<String>) {
    let del_entorno = |n: &str| std::env::var(n).ok().filter(|v| !v.is_empty());
    let mut key = del_entorno("MEGADAEMON_API_KEY");
    let mut tok = del_entorno("MEGADAEMON_COCKPIT_TOKEN");
    match std::fs::read_to_string(env_file) {
        Ok(texto) => {
            for (k, v) in variables(&texto) {
                match k.as_str() {
                    "MEGADAEMON_API_KEY" => key = Some(v),
                    "MEGADAEMON_COCKPIT_TOKEN" => tok = Some(v),
                    _ => {}
                }
            }
        }
        Err(_) => {
            eprintln!("no se puede leer el fichero de secretos: {}", env_file);
        }
    }
    (key, tok)
}

// / The variables of a file of secrets (KEY=value, one per line).
pub fn variables(texto: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for linea in texto.lines() {
        let l = linea.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let l = l.strip_prefix("export ").unwrap_or(l).trim();
        let Some((k, v)) = l.split_once('=') else {
            continue;
        };
        let k = k.trim();
        // A shell variable: it starts with a letter or an underscore.
        let primero = k.chars().next();
        let valido = match primero {
            Some(c) if c.is_ascii_alphabetic() || c == '_' => k
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_'),
            _ => false,
        };
        if !valido {
            continue;
        }
        let v = v.trim();
        let v = v.trim_matches('"').trim_matches('\'').trim();
        out.push((k.to_string(), v.to_string()));
    }
    out
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn el_fichero_de_secrets_se_lee() {
        let v = variables("MEGADAEMON_API_KEY=abc\n# a comment\nMEGADAEMON_COCKPIT_TOKEN=\"t1\"\n");
        assert_eq!(v[0], ("MEGADAEMON_API_KEY".to_string(), "abc".to_string()));
        assert_eq!(v[1], ("MEGADAEMON_COCKPIT_TOKEN".to_string(), "t1".to_string()));
    }

    # [test]
    fn el_fichero_de_secrets_ignora_lo_que_no_es_variable() {
        let v = variables("export MD_X=1\n\nno es una variable\n2BAD=2\n");
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].0, "MD_X");
    }
}
