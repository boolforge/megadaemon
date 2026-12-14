//! The seam of the emergency tool: the shared intelligence and the
//! transport that carries it.
//!
//! WHY A LIBRARY: the binary (src/main.rs) is the tool of the phone, but
//! the chain of providers has to be TESTABLE: the bank (tests/banco.rs)
//! injects a fake transport and checks what the chain sends and what it
//! redacts.
//!
//! WHAT IS SHARED: the chain of providers, the retries, the redaction and
//! the prompts live in `megadaemon-intel`, a crate with NO dependencies.
//! The HTTP is injected by the caller: here it is ureq, the one the phone
//! has.

use megadaemon_intel::{ask, Answer, Keys, Request, Transport};
use std::time::Duration;

/// How long ONE request to a provider may take.
///
/// MEASURED: the emergency path cannot hang the phone.  The chain tries
/// every provider TWICE, so the timeout of one request has to be short:
/// with 30 s the whole chain is bounded by a few minutes.
const TIMEOUT_S: u64 = 30;

/// The transport of the phone: ureq.
pub struct UreqTransport;

impl Transport for UreqTransport {
    fn send(&self, request: &Request) -> Result<String, String> {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(TIMEOUT_S)))
            .http_status_as_error(false)
            .build();
        let agent = ureq::Agent::new_with_config(config);
        let mut call = agent.post(request.url.as_str());
        for (name, value) in &request.cabeceras {
            call = call.header(name.as_str(), value.as_str());
        }
        let response = call
            .send(request.cuerpo.as_bytes())
            .map_err(|e| format!("{e}"))?;
        let status = response.status().as_u16();
        let mut body = response.into_body();
        let text = body.read_to_string().map_err(|e| format!("{e}"))?;
        if status >= 300 {
            return Err(format!(
                "HTTP {status}: {}",
                text.chars().take(200).collect::<String>()
            ));
        }
        Ok(text)
    }
}

/// A keyless endpoint that is already there (the local ones).
#[derive(Debug, Clone)]
pub struct Keyless {
    /// The whole URL of the endpoint (with its path).
    pub url: String,
    /// The model to ask for.
    pub model: String,
    /// The protocol it speaks: "ollama" or "openai".
    pub protocol: &'static str,
}

/// The keys of the chain: the harvested provider keys and the keyless
/// endpoint (when there is one).
///
/// The providers that the chain does not know are ignored: the value of a
/// key never leaves this process except in the request to its provider.
pub fn keys(harvested: &[(String, String)], keyless: Option<&Keyless>) -> Keys {
    let mut out = Keys {
        model_keyless: keyless.map(|k| k.model.clone()),
        // MEASURED (2026-12-11): the Gemini model the chain asks for.  The
        // old hardcoded one (`gemini-2.0-flash`) answers HTTP 404, so the
        // Google leg was dead; the environment can pick the model and the
        // default is one that answers.
        model_google: std::env::var("GEMINI_MODEL")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty()),
        ..Default::default()
    };
    for (provider, value) in harvested {
        match provider.as_str() {
            "google" => out.google = Some(value.clone()),
            "openrouter" => out.openrouter = Some(value.clone()),
            "openai" => out.openai = Some(value.clone()),
            _ => {}
        }
    }
    if let Some(k) = keyless {
        if k.protocol == "openai" {
            out.keyless_openai = Some(k.url.clone());
        } else {
            out.keyless = Some(k.url.clone());
        }
    }
    out
}

/// What the chain answered, and who answered it.
#[derive(Debug, Clone)]
pub struct Insight {
    /// The provider that answered.
    pub provider: String,
    /// The model that answered.
    pub model: String,
    /// The answer.
    pub text: String,
    /// How many attempts were made in total (for the journal).
    pub attempts: usize,
}

/// Asks the chain about the text and returns the answer.
///
/// The prompt that TRAVELS is redacted by the shared chain: a secret of
/// the report never leaves the phone.
pub fn seek(text: &str, chain_keys: &Keys, transport: &dyn Transport) -> Result<Insight, String> {
    let answer: Answer = ask(text, chain_keys, transport)?;
    Ok(Insight {
        provider: answer.proveedor.to_string(),
        model: answer.modelo,
        text: answer.texto,
        attempts: answer.intentos,
    })
}

/// The version of a text that is SAFE to send: the shared redaction.
///
/// The report is written on the phone in full; this is the one that
/// travels (to a provider, to Drive, to the issue of the repository).
pub fn redact(text: &str) -> String {
    megadaemon_intel::redact(text)
}
