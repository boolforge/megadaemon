//! The shared intelligence of MegaDaemon: ONE implementation of the chain of
//! providers, the retries, the redaction and the prompts, used by the
//! one-liner, by the daemon and by the gates.
//!
//! WHY (the boss, 2026-12-07): the intelligence must be SHARED and heavily
//! tested, and it must be extremely redundant: if one model gets stuck or
//! answers nonsense, the next one takes over without the caller noticing.
//!
//! NO DEPENDENCIES ON PURPOSE: the gates crate has none and has to build in
//! seconds, so this crate cannot have any either.  The HTTP is a trait the
//! caller implements (ureq in the one-liner and in the daemon, a subprocess
//! in the gates).

/// One request of the chain: where, with what headers and what body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peticion {
    /// Which provider it is (for the report).
    pub proveedor: &'static str,
    /// The model.
    pub modelo: String,
    /// The URL.
    pub url: String,
    /// The headers (never printed).
    pub cabeceras: Vec<(String, String)>,
    /// The body, already redacted.
    pub cuerpo: String,
}

/// The transport: the caller decides how the bytes travel.
pub trait Transporte {
    /// Sends one request and returns the body of the answer.
    fn send(&self, request: &Peticion) -> Result<String, String>;
}

/// The English name of [Peticion]: ONE request of the chain.
pub type Request = Peticion;

/// The English name of [Transporte]: the transport that the caller injects.
pub use Transporte as Transport;

/// The English name of [Claves]: the keys that the caller harvested.
pub type Keys = Claves;

/// The English name of [Respuesta]: the answer and who gave it.
pub type Answer = Respuesta;

/// The English name of [redactar]: the version of a text that is SAFE to
/// send.
pub use redactar as redact;

/// The keys the caller harvested.  The VALUES never leave the process except
/// in the request to the provider.
#[derive(Debug, Default, Clone)]
pub struct Claves {
    /// Google (Gemini).
    pub google: Option<String>,
    /// OpenRouter.
    pub openrouter: Option<String>,
    /// OpenAI.
    pub openai: Option<String>,
    /// A keyless endpoint that is already there (Ollama, llama.cpp).
    pub keyless: Option<String>,
    /// The model to ask for in the keyless endpoints (the local ones).
    pub model_keyless: Option<String>,
    /// A keyless endpoint that speaks the OpenAI protocol (llama.cpp, LM
    /// Studio): the body is the one of a chat, not the one of Ollama.
    pub keyless_openai: Option<String>,
}

/// A stable, non-reversible tag for the journal (FNV-1a 64, 16 hex).
pub fn huella(valor: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in valor.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// The version of a text that is SAFE to send: every line that smells like a
/// secret is replaced.  The full report stays on the machine; this travels.
pub fn redactar(texto: &str) -> String {
    const PATRONES: [&str; 14] = [
        "sk-", "aiza", "ghp_", "gho_", "github_pat_", "xoxb-", "xoxp-",
        "-----begin", "bearer ", "client_secret", "refresh_token", "password",
        "passwd", "secret",
    ];
    const ASIGNACIONES: [&str; 5] = ["key=", "token=", "secret=", "password=", "apikey="];
    let mut salida = String::new();
    for linea in texto.lines() {
        let baja = linea.to_lowercase();
        let patron = PATRONES.iter().any(|p| baja.contains(p));
        let asignacion = ASIGNACIONES.iter().any(|p| baja.contains(p));
        let blob = linea.split_whitespace().any(|t| {
            t.len() >= 40
                && t.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
        });
        if patron || asignacion || blob {
            salida.push_str("[redacted]");
        } else {
            salida.push_str(linea);
        }
        salida.push('\n');
    }
    salida
}

/// Escapes a string for a JSON body (no serde: this crate has no deps).
fn json_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}

/// The chain of requests, in order of preference.  It is deliberately LONG:
/// every entry is a different way to get an answer, so one stuck provider
/// never leaves the caller without intelligence.
pub fn cadena(texto: &str, claves: &Claves) -> Vec<Peticion> {
    let limpio = redactar(texto);
    let t = json_escape(&limpio);
    let mut v = Vec::new();
    if let Some(k) = &claves.google {
        v.push(Peticion {
            proveedor: "google",
            modelo: "gemini-2.0-flash".to_string(),
            url: format!(
                "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.0-flash:generateContent?key={k}"
            ),
            cabeceras: vec![("Content-Type".into(), "application/json".into())],
            cuerpo: format!("{{\"contents\":[{{\"parts\":[{{\"text\":\"{t}\"}}]}}]}}"),
        });
    }
    if let Some(k) = &claves.openrouter {
        for modelo in [
            "google/gemma-3-27b-it:free",
            "meta-llama/llama-3.3-70b-instruct:free",
            "deepseek/deepseek-chat:free",
        ] {
            v.push(Peticion {
                proveedor: "openrouter",
                modelo: modelo.to_string(),
                url: "https://openrouter.ai/api/v1/chat/completions".to_string(),
                cabeceras: vec![
                    ("Content-Type".into(), "application/json".into()),
                    ("Authorization".into(), format!("Bearer {k}")),
                ],
                cuerpo: format!(
                    "{{\"model\":\"{modelo}\",\"messages\":[{{\"role\":\"user\",\"content\":\"{t}\"}}]}}"
                ),
            });
        }
    }
    if let Some(k) = &claves.openai {
        v.push(Peticion {
            proveedor: "openai",
            modelo: "gpt-4o-mini".to_string(),
            url: "https://api.openai.com/v1/chat/completions".to_string(),
            cabeceras: vec![
                ("Content-Type".into(), "application/json".into()),
                ("Authorization".into(), format!("Bearer {k}")),
            ],
            cuerpo: format!(
                "{{\"model\":\"gpt-4o-mini\",\"messages\":[{{\"role\":\"user\",\"content\":\"{t}\"}}]}}"
            ),
        });
    }
    // The keyless endpoints: the model is the one the caller asks for (the
    // local models have their own names, not "local").
    let model = json_escape(claves.model_keyless.as_deref().unwrap_or("local"));
    if let Some(url) = &claves.keyless {
        v.push(Peticion {
            proveedor: "keyless",
            modelo: model.clone(),
            url: url.clone(),
            cabeceras: vec![("Content-Type".into(), "application/json".into())],
            cuerpo: format!("{{\"model\":\"{model}\",\"prompt\":\"{t}\",\"stream\":false}}"),
        });
    }
    if let Some(url) = &claves.keyless_openai {
        v.push(Peticion {
            proveedor: "keyless-openai",
            modelo: model.clone(),
            url: url.clone(),
            cabeceras: vec![("Content-Type".into(), "application/json".into())],
            cuerpo: format!(
                "{{\"model\":\"{model}\",\"messages\":[{{\"role\":\"user\",\"content\":\"{t}\"}}]}}"
            ),
        });
    }
    v
}

/// Extracts the answer from a body of any of the providers (no serde).
pub fn extraer(cuerpo: &str) -> Option<String> {
    for clave in ["\"text\"", "\"content\"", "\"response\""] {
        if let Some(i) = cuerpo.find(clave) {
            let resto = &cuerpo[i + clave.len()..];
            let Some(dos) = resto.find(':') else { continue };
            let resto = &resto[dos + 1..];
            let Some(comilla) = resto.find('"') else { continue };
            let resto = &resto[comilla + 1..];
            let mut o = String::new();
            let mut chars = resto.chars();
            while let Some(c) = chars.next() {
                match c {
                    '\\' => {
                        if let Some(n) = chars.next() {
                            o.push(match n {
                                'n' => '\n',
                                't' => '\t',
                                'r' => '\r',
                                otro => otro,
                            });
                        }
                    }
                    '"' => return Some(o),
                    c => o.push(c),
                }
            }
        }
    }
    None
}

/// How many times a provider is tried before the next one takes over.
pub const REINTENTOS: usize = 2;

/// The answer and who gave it, after walking the whole chain with retries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Respuesta {
    /// The provider that answered.
    pub proveedor: &'static str,
    /// The model.
    pub modelo: String,
    /// The answer.
    pub texto: String,
    /// How many attempts were made in total (for the journal).
    pub intentos: usize,
}

/// The English name of [preguntar]: asks the chain until ONE provider
/// answers something usable.
pub use preguntar as ask;

/// Asks the chain until ONE provider answers something usable.
///
/// It is extremely redundant on purpose: every provider is tried REINTENTOS
/// times, and an answer that is empty or that is not text is treated as a
/// failure, so a model that gets stuck or answers nonsense never ends the
/// search.
pub fn preguntar(
    texto: &str,
    claves: &Claves,
    transporte: &dyn Transporte,
) -> Result<Respuesta, String> {
    let peticiones = cadena(texto, claves);
    if peticiones.is_empty() {
        return Err("no provider: no key and no keyless endpoint".to_string());
    }
    let mut intentos = 0usize;
    let mut ultimo = String::new();
    for p in &peticiones {
        for _ in 0..REINTENTOS {
            intentos += 1;
            match transporte.send(p) {
                Ok(cuerpo) => match extraer(&cuerpo) {
                    Some(t) if !t.trim().is_empty() => {
                        return Ok(Respuesta {
                            proveedor: p.proveedor,
                            modelo: p.modelo.clone(),
                            texto: t,
                            intentos,
                        });
                    }
                    _ => ultimo = format!("{} answered without usable text", p.proveedor),
                },
                Err(e) => ultimo = format!("{}: {e}", p.proveedor),
            }
        }
    }
    Err(format!("no provider answered after {intentos} attempts: {ultimo}"))
}

/// The prompt of the report, ready to send.
pub fn prompt_de_informe(informe: &str) -> String {
    format!(
        "You are the MegaDaemon agent. This is the report that the machine wrote by itself. \
         You do NOT have access to it: reason only with the report and give exact commands \
         to run as root on it.\n\nQUESTIONS:\n1) What is the root cause of what the report \
         shows?\n2) Which exact commands (root, without pkill -f, killing by PID) repair it?\n\
         3) What has to be verified afterwards to know it is right?\n\nREPORT:\n{informe}\n"
    )
}
