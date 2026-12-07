//! The shared intelligence applied to the diagnosis of the node.
//!
//! WHY: the diagnosis of the node was already measured and published (see
//! the module `diagnostics`), but NOBODY read it: what was missing was the
//! reading of it by a model.  The chain of providers, the retries, the
//! redaction and the prompt are the SHARED ones (the crate
//! `megadaemon-intel`, which has NO dependencies of its own); the HTTP is
//! ours (ureq, the one the daemon already uses).
//!
//! THE KEYS: the environment of the daemon first and, after it, the files of
//! its state dir (`<state>/<provider>.key`).  The VALUE of a key never
//! leaves this process except in the request to its provider: what is
//! printed and journaled is the provider, the model and the attempts.

use megadaemon_intel::{ask, Answer, Keys, Request, Transport};
use std::time::Duration;

/// How long ONE request to a provider may take.
const TIMEOUT_S: u64 = 30;

/// The transport of the daemon: ureq.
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

/// The value of a key: the environment first and, after it, the file of the
/// state dir.
fn key_of(env: &str, file: &str) -> Option<String> {
    if let Ok(value) = std::env::var(env) {
        let value = value.trim().to_string();
        if !value.is_empty() {
            return Some(value);
        }
    }
    let state = crate::cockpit_server::state_dir();
    let value = std::fs::read_to_string(std::path::Path::new(&state).join(file)).ok()?;
    let value = value.trim().to_string();
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

/// The keys of the chain, harvested from the environment and the state dir.
pub fn keys() -> Keys {
    Keys {
        google: key_of("GEMINI_API_KEY", "google.key"),
        openrouter: key_of("OPENROUTER_API_KEY", "openrouter.key"),
        openai: key_of("OPENAI_API_KEY", "openai.key"),
        ..Default::default()
    }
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
    /// How many attempts were made in total.
    pub attempts: usize,
}

/// Asks the shared chain about the text.
///
/// The prompt that TRAVELS is redacted by the shared chain: a secret of the
/// diagnosis never leaves the node.
pub fn ask_about(text: &str, chain_keys: &Keys, transport: &dyn Transport) -> Result<Insight, String> {
    let answer: Answer = ask(text, chain_keys, transport)?;
    Ok(Insight {
        provider: answer.proveedor.to_string(),
        model: answer.modelo,
        text: answer.texto,
        attempts: answer.intentos,
    })
}

/// The reading of the diagnosis of THIS node: the shared chain with the
/// transport of the daemon.
pub fn read_diagnosis() -> Result<Insight, String> {
    let v = crate::diagnostics::recoger();
    let markdown = crate::diagnostics::a_markdown(&v);
    let prompt = megadaemon_intel::prompt_de_informe(&markdown);
    ask_about(&prompt, &keys(), &UreqTransport)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A transport that records what the chain sends and answers what the
    /// test says: it proves that the seam of the daemon really calls the
    /// shared chain.
    struct Falso {
        /// The requests that the chain sent.
        enviadas: Mutex<Vec<Request>>,
        /// What it answers.
        cuerpo: String,
    }

    impl Falso {
        fn nuevo(cuerpo: &str) -> Falso {
            Falso {
                enviadas: Mutex::new(Vec::new()),
                cuerpo: cuerpo.to_string(),
            }
        }
    }

    impl Transport for Falso {
        fn send(&self, request: &Request) -> Result<String, String> {
            self.enviadas.lock().unwrap().push(request.clone());
            Ok(self.cuerpo.clone())
        }
    }

    #[test]
    fn the_diagnosis_reaches_the_chain_redacted() {
        let falso = Falso::nuevo(
            "{\"choices\":[{\"message\":{\"content\":\"kill the stuck daemon by PID\"}}]}",
        );
        let claves = Keys {
            openai: Some("sk-openai-falsa".to_string()),
            ..Default::default()
        };
        let informe = "the daemon is DEAD\nthe key is sk-or-SECRETO-12345678901234567890\n";
        let i = ask_about(informe, &claves, &falso).expect("the chain must answer");
        assert_eq!(i.provider, "openai");
        assert_eq!(i.model, "gpt-4o-mini");
        assert_eq!(i.text, "kill the stuck daemon by PID");
        let enviadas = falso.enviadas.lock().unwrap();
        assert_eq!(enviadas.len(), 1, "the chain must send one request");
        assert!(
            enviadas[0].cuerpo.contains("the daemon is DEAD"),
            "the prompt did not travel: {}",
            enviadas[0].cuerpo
        );
        assert!(
            !enviadas[0].cuerpo.contains("sk-or-SECRETO"),
            "the secret traveled: {}",
            enviadas[0].cuerpo
        );
        assert!(
            enviadas[0].cuerpo.contains("[redacted]"),
            "nothing was redacted: {}",
            enviadas[0].cuerpo
        );
    }

    #[test]
    fn without_keys_there_is_no_chain_to_ask() {
        let falso = Falso::nuevo("{\"response\":\"nope\"}");
        let e = ask_about("the report", &Keys::default(), &falso).expect_err("must fail");
        assert!(e.contains("no provider"), "{e}");
        assert_eq!(falso.enviadas.lock().unwrap().len(), 0);
    }
}
