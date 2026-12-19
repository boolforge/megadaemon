// ! md-perplexity-search -- the WEB SEARCH of Perplexity, as a native tool.
//!
//! WHAT IT DOES
//! -------------
//!   It asks the Search API of Perplexity (POST https://api.perplexity.ai/search)
//!   for a QUERY and prints the ranked web results: the title, the URL and
//!   the snippet of every one of them.
//!
//! WHY IT EXISTS (and it is not the Agent API)
//! -------------------------------------------
//!   MEASURED (2026-12-18, with the key of the owner):
//!
//!   * the AGENT API (POST /v1/agent) answers HTTP 403
//!     "restricted_api_key: The Agent API requires paid credits.  Sign-up
//!     credits and Perplexity Pro or Max subscriptions do not count."  The
//!     integration of the Agent API into the parasite is implemented (the
//!     shape, the request and the extraction of the answer), but it needs
//!     credits in the console.
//!   * the ORCHESTRATOR API answers the same 403.
//!   * the classic API of Sonar is RETIRED: it answers 403 "Sonar is now
//!     the Agent API.  Use /v1/responses instead of /chat/completions".
//!   * the SEARCH API answers HTTP 200: it is the one that works with a free
//!     key, and it is the one that gives the parasite the DOCUMENTATION of
//!     what it has to write (the standard library of Rust is in the web and
//!     the disassembly of a Go function of the original is not in the
//!     training data of any model).
//!
//! THE KEY (not negotiable)
//! ------------------------
//!   * it NEVER goes to the argv (it would be visible in ps);
//!   * it NEVER goes to a log;
//!   * it is read from the environment variable PERPLEXITY_API_KEY.
//!
//! THE USE:
//!
//!   md-perplexity-search "the Rust standard library of the process"
//!   md-perplexity-search --max-results 5 "the method Stdio::piped of Rust"
//!   md-perplexity-search --json "the trait bound of Stdio"
//!
//! EXIT: 0 = the results were printed; 1 = the API refused or failed;
//! 2 = the use is wrong or the key is not in the environment.

use megadaemon_herramientas::json;
use megadaemon_herramientas::net;
use megadaemon_herramientas::VERSION;

/// The endpoint of the Search API of Perplexity.
const URL: &str = "https://api.perplexity.ai/search";

/// The help of the tool.
const HELP: &str = "\
===========================================================================
tools/perplexity-search -- the WEB SEARCH of Perplexity (the native tool).
===========================================================================

WHAT IT DOES
  It asks the Search API of Perplexity for a QUERY and prints the ranked
  web results: the title, the URL and the snippet of every one of them.

THE USE
  md-perplexity-search \"the query\"
  md-perplexity-search --max-results 5 \"the query\"
  md-perplexity-search --json \"the query\"

THE KEY
  It is read from the environment variable PERPLEXITY_API_KEY (it never goes
  to the argv: the arguments of a process are visible to every user of the
  machine).  Without it the tool says so and exits with 2.

EXIT
  0  the results were printed
  1  the API refused the request or the answer was not read
  2  the use is wrong or the key is not in the environment
";

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{HELP}");
        return std::process::ExitCode::from(0);
    }
    let mut max_results = 5usize;
    let mut as_json = false;
    let mut consulta: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--max-results" => {
                i += 1;
                let Some(valor) = args.get(i) else {
                    eprintln!("md-perplexity-search: --max-results needs a number");
                    return std::process::ExitCode::from(2);
                };
                max_results = valor.parse().unwrap_or(5);
            }
            "--json" => as_json = true,
            otra => consulta.push(otra.to_string()),
        }
        i += 1;
    }
    let consulta = consulta.join(" ");
    if consulta.trim().is_empty() {
        eprintln!("md-perplexity-search: the query is missing");
        eprint!("{HELP}");
        return std::process::ExitCode::from(2);
    }
    let Some(key) = std::env::var("PERPLEXITY_API_KEY").ok().filter(|k| !k.trim().is_empty())
    else {
        eprintln!(
            "md-perplexity-search: the key is not in the environment (PERPLEXITY_API_KEY)"
        );
        eprintln!("  it is created in the console: https://console.perplexity.ai");
        return std::process::ExitCode::from(2);
    };
    // The body is built WITHOUT format!: the parser of the format strings
    // reads the braces of the JSON as the placeholders of an argument.
    let mut cuerpo = String::from("{\"query\":");
    // The escapar of the crate ALREADY carries the quotes of the string.
    cuerpo.push_str(&json::escapar(&consulta));
    cuerpo.push_str(",\"max_results\":");
    cuerpo.push_str(&max_results.to_string());
    cuerpo.push('}');
    let cabeceras = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("Authorization".to_string(), format!("Bearer {key}")),
    ];
    let respuesta = net::post_completo(URL, &cuerpo, &cabeceras, 60);
    if !respuesta.ok() {
        eprintln!(
            "md-perplexity-search: the API answered HTTP {}",
            respuesta.code
        );
        let texto = respuesta.body.trim();
        if !texto.is_empty() {
            eprintln!("  {}", &texto[..texto.len().min(300)]);
        }
        return std::process::ExitCode::from(1);
    }
    if as_json {
        println!("{}", respuesta.body.trim());
        return std::process::ExitCode::from(0);
    }
    let Some(valor) = json::leer(&respuesta.body) else {
        eprintln!("md-perplexity-search: the answer of the API is not JSON");
        return std::process::ExitCode::from(1);
    };
    let resultados = json::lista_de(&valor, "results").unwrap_or_default();
    if resultados.is_empty() {
        println!("md-perplexity-search: no results for \"{consulta}\"");
        return std::process::ExitCode::from(0);
    }
    println!(
        "md-perplexity-search: {} result(s) for \"{}\" (version {})",
        resultados.len(),
        consulta,
        VERSION
    );
    for (n, r) in resultados.iter().enumerate() {
        let titulo = json::texto_de_valor(r, "title").unwrap_or_default();
        let url = json::texto_de_valor(r, "url").unwrap_or_default();
        let fragmento = json::texto_de_valor(r, "snippet").unwrap_or_default();
        println!();
        println!("{}. {}", n + 1, titulo);
        println!("   {url}");
        let una_linea = fragmento.replace('\n', " ");
        println!("   {}", una_linea.chars().take(300).collect::<String>());
    }
    std::process::ExitCode::from(0)
}
