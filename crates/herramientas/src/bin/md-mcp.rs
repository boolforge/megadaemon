//! md-mcp -- the client of the MCP of the phone (the one the fleet uses).
//!
//! WHAT IT REPLACES
//! ----------------
//! `tools/md_mcp.sh` (127 lines of shell) with the SAME arguments, the SAME
//! text and the SAME exit codes.
//!
//! THE SECRETS
//! -----------
//! The URL is read from `md-secrets/instance.env` (MEGADAEMON_URL) and the
//! key from `md-secrets/master_api.key` (with `/workspace/.secrets/s21_api.key`
//! as the fallback).  The key NEVER goes to the argv of a process: it travels
//! in the headers of the request and `curl` reads them from a file with mode
//! 0600 (the convention of the crate).
//!
//! THE RECOVERY OF THE URL
//! -----------------------
//! MEASURED (2026-11-21): the hostname of the fast tunnel CHANGES on every
//! restart of the phone, so the saved URL goes stale and the fleet thinks
//! the phone is down.  The source of truth is `state/channel.json` in the
//! repository: the candidates are tried in order and the first one that
//! answers `/api/status` wins (and it is written back to `instance.env`).
//!
//! EXIT: 0 = the answer was printed; 2 = the URL or the key are missing (or
//! the usage is wrong); 3 = the phone did not accept the credential.

use megadaemon_herramientas::json::{self, campo, como_python, texto_de_json, Json};
use megadaemon_herramientas::net;

use std::io::Write;

// The channel of the repository (the source of truth of the tunnel).
const CHANNEL_URL: &str =
    "https://raw.githubusercontent.com/boolforge/megadaemon/main/state/channel.json";
// The directory of the secrets (0600, outside the repository).
const SECRETS_POR_DEFECTO: &str = "/workspace/md-secrets";
// The fallback of the key (the one of the phone).
const KEY_POR_DEFECTO: &str = "/workspace/.secrets/s21_api.key";
// The timeout of the exchange of the session.
const TIMEOUT_S: u64 = 25;
// The timeout of the call of a tool.
const TIMEOUT_TOOL_S: u64 = 180;
// The timeout of the list of the tools.
const TIMEOUT_LISTA_S: u64 = 30;
// The timeout of the recovery of the URL.
const TIMEOUT_RECUPERACION_S: u64 = 20;
// The timeout of the probe of a candidate.
const TIMEOUT_SONDA_S: u64 = 10;
// The timeout of the health of the phone.
const TIMEOUT_HEALTH_S: u64 = 12;

fn main() {
    let codigo = real_main();
    std::process::exit(codigo);
}

fn real_main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let modo = args.first().cloned().unwrap_or_default();

    let secrets = std::env::var("MD_SECRETS_DIR")
        .unwrap_or_else(|_| SECRETS_POR_DEFECTO.to_string());

    // The URL of the tunnel and the key of the instance.
    let instance = leer_png(&format!("{}/instance.env", secrets));
    let mut url = valor_de(&instance, "MEGADAEMON_URL");
    let mut key = primera_linea(&leer_png(&format!("{}/master_api.key", secrets)));
    if key.is_empty() {
        key = primera_linea(&leer_png(KEY_POR_DEFECTO));
    }
    if url.is_empty() {
        eprintln!("ERROR: no hay MEGADAEMON_URL en {}/instance.env", secrets);
        return 2;
    }
    if key.is_empty() {
        eprintln!("ERROR: no hay key en {}/master_api.key", secrets);
        return 2;
    }

    // The token of the session (the exchange of the key for a token).
    let mut tok = exchange(&url, &key);
    if tok.is_empty() {
        if !recuperar_url(&mut url, &secrets) {
            // MEASURED (2026-11-22): the phone may be ALIVE and answer 403
            // because the local key does not match the current one.  /health
            // is public and publishes the fingerprint of the key it expects.
            let esperado = fingerprint(&url);
            eprintln!("ERROR: el movil no respondio con la credencial local.");
            if !esperado.is_empty() {
                eprintln!("  el movil esta VIVO y espera la key con fingerprint '{}'.", esperado);
                eprintln!("  la key local no coincide => resincronizala (ver tools/sincronizar-key.sh).");
            } else {
                eprintln!("  (sin /health legible: el movil no es accesible por el tunel)");
            }
            return 3;
        }
        tok = exchange(&url, &key);
    }
    if tok.is_empty() {
        eprintln!("ERROR: el movil no acepto la credencial (403?)");
        return 3;
    }

    match modo.as_str() {
        "list" => listar(&url, &key, &tok),
        "raw" => {
            let ruta = args.get(1).cloned().unwrap_or_default();
            crudo(&url, &key, &tok, &ruta)
        }
        "" => {
            eprintln!("uso: md_mcp.sh <herramienta> '<args json>' | list | raw <ruta>");
            2
        }
        _ => {
            let args_json = args.get(1).cloned().unwrap_or_else(|| "{}".to_string());
            llamar(&url, &key, &tok, &modo, &args_json)
        }
    }
}

/// The value of a variable of a file of secrets (the quotes and the CR/LF
/// are removed, exactly like the shell did).
fn valor_de(texto: &str, clave: &str) -> String {
    let prefijo = format!("{}=", clave);
    let mut out = String::new();
    for linea in texto.lines() {
        if let Some(resto) = linea.strip_prefix(prefijo.as_str()) {
            // The cut of the shell: everything after the FIRST '=' (the one of
            // the key), with the rest of the line untouched.
            out.push_str(resto);
        }
    }
    out.chars()
        .filter(|c| *c != '"' && *c != '\'' && *c != '\r' && *c != '\n')
        .collect()
}

/// The first line of a text (without the CR/LF).
fn primera_linea(texto: &str) -> String {
    texto
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| *c != '\r' && *c != '\n')
        .collect()
}

/// The content of a file (empty when it cannot be read).
fn leer_png(ruta: &str) -> String {
    std::fs::read_to_string(ruta).unwrap_or_default()
}

/// The headers of the MCP (the token and the key of the instance).
fn cabeceras(key: &str, tok: &str, json: bool) -> Vec<(String, String)> {
    let mut h = vec![
        ("Authorization".to_string(), format!("Bearer {}", tok)),
        ("X-API-Key".to_string(), key.to_string()),
        ("X-Seere-Auth-Token".to_string(), tok.to_string()),
    ];
    if json {
        h.push(("Content-Type".to_string(), "application/json".to_string()));
    }
    h
}

/// The exchange of the key for a token of the session.
fn exchange(url: &str, key: &str) -> String {
    let cuerpo = format!("{{\"api_key\":\"{}\"}}", key);
    let cab = vec![("Content-Type".to_string(), "application/json".to_string())];
    let r = net::curl_silencioso("POST", &format!("{}/api/session/exchange", url), Some(&cuerpo), &cab, TIMEOUT_S, false);
    let Ok(d) = json::parse(&r.stdout) else {
        return String::new();
    };
    let auth = texto_de_json(&d, "auth_token");
    if !auth.is_empty() {
        return auth;
    }
    texto_de_json(&d, "token")
}

/// The fingerprint of the key that the phone expects (the /health is public).
fn fingerprint(url: &str) -> String {
    let r = net::curl_silencioso("GET", &format!("{}/health", url), None, &[], TIMEOUT_HEALTH_S, false);
    let Ok(d) = json::parse(&r.stdout) else {
        return String::new();
    };
    texto_de_json(&d, "key_fp")
}

/// Looks for the live tunnel in `state/channel.json` and writes it back.
///
/// It returns true when a candidate answered `/api/status`.
fn recuperar_url(url: &mut String, secrets: &str) -> bool {
    if std::env::var("MD_MCP_NO_REFRESH").unwrap_or_default() == "1" {
        return false;
    }
    let r = net::curl_silencioso("GET", CHANNEL_URL, None, &[], TIMEOUT_RECUPERACION_S, true);
    if r.codigo != 0 {
        return false;
    }
    let Ok(d) = json::parse(&r.stdout) else {
        return false;
    };
    let Some(candidata) = candidata_del_canal(&d) else {
        return false;
    };
    if candidata == *url {
        return false;
    }
    // The probe: any answer of the daemon means that the tunnel is alive.
    let p = net::curl_silencioso("GET", &format!("{}/api/status", candidata), None, &[], TIMEOUT_SONDA_S, false);
    if p.codigo != 0 {
        return false;
    }
    eprintln!("URL recuperada de state/channel.json: {}", candidata);
    *url = candidata.clone();
    let fichero = format!("{}/instance.env", secrets);
    if std::path::Path::new(&fichero).is_file() {
        let texto = leer_png(&fichero);
        let nuevo: String = texto
            .lines()
            .map(|l| {
                if l.starts_with("MEGADAEMON_URL=") {
                    format!("MEGADAEMON_URL={}", candidata)
                } else {
                    l.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let nuevo = if texto.ends_with('\n') {
            format!("{}\n", nuevo)
        } else {
            nuevo
        };
        let _ = std::fs::write(&fichero, nuevo);
    }
    true
}

/// Is the value empty (the sense of `or` in the shell)?
fn es_vacio(v: &Json) -> bool {
    match v {
        Json::Null => true,
        Json::Bool(b) => !*b,
        Json::Int(i) => *i == 0,
        Json::Num(n) => *n == 0.0,
        Json::Str(s) => s.is_empty(),
        Json::Arr(a) => a.is_empty(),
        Json::Obj(o) => o.is_empty(),
    }
}

/// The candidate of the channel (the first key that is an http URL).
fn candidata_del_canal(d: &Json) -> Option<String> {
    for clave in ["quick", "duckdns", "public", "url"] {
        if let Some(Json::Str(v)) = campo(d, clave) {
            if v.starts_with("http") {
                return Some(v.trim_end_matches('/').to_string());
            }
        }
    }
    None
}

/// The list of the tools of the phone.
fn listar(url: &str, key: &str, tok: &str) -> i32 {
    let cuerpo = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}";
    let cab = cabeceras(key, tok, true);
    let r = net::curl_silencioso("POST", &format!("{}/mcp", url), Some(cuerpo), &cab, TIMEOUT_LISTA_S, false);
    let Ok(d) = json::parse(&r.stdout) else {
        eprintln!("la respuesta del movil no es JSON");
        return 1;
    };
    let Some(resultado) = campo(&d, "result") else {
        eprintln!("la respuesta del movil no tiene 'result'");
        return 1;
    };
    let Some(Json::Arr(herramientas)) = campo(resultado, "tools") else {
        eprintln!("la respuesta del movil no tiene 'tools'");
        return 1;
    };
    for h in herramientas {
        let Some(Json::Str(nombre)) = campo(h, "name") else {
            eprintln!("una herramienta del movil no tiene 'name'");
            return 1;
        };
        let descripcion = match campo(h, "description") {
            Some(Json::Str(d)) => d.clone(),
            _ => String::new(),
        };
        let descripcion: String = descripcion.chars().take(90).collect();
        // The Python printed " ", the name, "-" and the description: the
        // separator of print adds one more space.
        println!("  {} - {}", nombre, descripcion);
    }
    0
}

/// A raw GET to a route of the daemon (the body is printed as it comes).
fn crudo(url: &str, key: &str, tok: &str, ruta: &str) -> i32 {
    let cab = cabeceras(key, tok, false);
    let r = net::curl_silencioso("GET", &format!("{}{}", url, ruta), None, &cab, TIMEOUT_LISTA_S, false);
    let mut salida = std::io::stdout();
    let _ = salida.write_all(r.stdout.as_bytes());
    let _ = salida.flush();
    r.codigo
}

/// The call of a tool of the phone.
fn llamar(url: &str, key: &str, tok: &str, herramienta: &str, args: &str) -> i32 {
    let cuerpo = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{{\"name\":\"{}\",\"arguments\":{}}}}}",
        herramienta, args
    );
    let cab = cabeceras(key, tok, true);
    let r = net::curl_silencioso("POST", &format!("{}/mcp", url), Some(&cuerpo), &cab, TIMEOUT_TOOL_S, false);
    let Ok(d) = json::parse(&r.stdout) else {
        eprintln!("la respuesta del movil no es JSON");
        return 1;
    };
    // The Python called `get` on the answer: when it is not an object it
    // fails and the exit code is 1.
    if !matches!(d, Json::Obj(_)) {
        eprintln!("la respuesta del movil no es un objeto JSON");
        return 1;
    }
    let resultado = campo(&d, "result").cloned().unwrap_or(Json::Obj(Vec::new()));
    // The same with the result: the Python called `get` on it too.
    if !matches!(resultado, Json::Obj(_)) {
        eprintln!("el 'result' del movil no es un objeto JSON");
        return 1;
    }

    // The server answers with the structured content OR with the text of the
    // content: the first one that carries a result wins.
    let mut inner: Option<Json> = None;
    if let Json::Obj(_) = &resultado {
        if let Some(Json::Obj(sc)) = campo(&resultado, "structuredContent") {
            let sc_json = Json::Obj(sc.clone());
            // The Python used `or`: an empty result falls back to the content.
            inner = match campo(&sc_json, "result") {
                Some(v) if !es_vacio(v) => Some(v.clone()),
                _ => Some(sc_json),
            };
        } else if let Some(v @ Json::Obj(_)) = campo(&resultado, "result") {
            inner = Some(v.clone());
        }
    }

    if let Some(inner) = inner {
        if let Json::Obj(_) = &inner {
            let stdout = texto_de_json(&inner, "stdout");
            print!("{}", stdout);
            let _ = std::io::stdout().flush();
            let stderr = texto_de_json(&inner, "stderr");
            if !stderr.is_empty() {
                let recortado: String = stderr.chars().take(800).collect();
                eprintln!("STDERR: {}", recortado);
            }
            let rc = como_python(campo(&inner, "exit_code"));
            let ms = como_python(campo(&inner, "duration_ms"));
            eprintln!("[rc={} {}ms]", rc, ms);
            return 0;
        }
    }

    // The other shape: the text of the content carries the result.
    if let Json::Obj(_) = &resultado {
        if let Some(Json::Arr(contenido)) = campo(&resultado, "content") {
            for c in contenido {
                let texto = match campo(c, "text") {
                    Some(Json::Str(t)) => t.clone(),
                    _ => String::new(),
                };
                if let Ok(j) = json::parse(&texto) {
                    let rr = match campo(&j, "result") {
                        Some(v) => v.clone(),
                        None => j.clone(),
                    };
                    if let Json::Obj(_) = &rr {
                        if campo(&rr, "stdout").is_some() {
                            print!("{}", texto_de_json(&rr, "stdout"));
                            let _ = std::io::stdout().flush();
                            eprintln!("[rc={}]", como_python(campo(&rr, "exit_code")));
                            continue;
                        }
                    }
                }
                println!("{}", texto);
            }
            return 0;
        }
    }
    0
}

# [cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_valor_de_una_variable_ignora_las_comillas() {
        let t = "MEGADAEMON_URL=\"https://x.trycloudflare.com\"\nOTRO=1\n";
        assert_eq!(valor_de(t, "MEGADAEMON_URL"), "https://x.trycloudflare.com");
    }

    #[test]
    fn el_valor_toma_lo_que_hay_despues_del_primer_igual() {
        let t = "MEGADAEMON_URL=https://x/?a=b&c=d\n";
        assert_eq!(valor_de(t, "MEGADAEMON_URL"), "https://x/?a=b&c=d");
    }

    #[test]
    fn la_primera_linea_no_trae_el_salto() {
        assert_eq!(primera_linea("clave\nresto\n"), "clave");
        assert_eq!(primera_linea(""), "");
    }

    #[test]
    fn la_candidata_del_canal_es_la_primera_que_responde() {
        let d = json::parse("{\"duckdns\": \"http://d\", \"quick\": \"https://q/\"}").unwrap();
        assert_eq!(candidata_del_canal(&d), Some("https://q".to_string()));
        let d = json::parse("{\"otro\": \"http://d\"}").unwrap();
        assert_eq!(candidata_del_canal(&d), None);
    }
}
