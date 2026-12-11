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
///
/// MEASURED (2026-12-11): the timeout was a constant of 30 s, but the
/// measured latency of `gemini-4-hydrogen` is 46 s to 120 s on the first
/// call, so a slow answer was cut in half and the leg looked DEAD.  The
/// timeout is now the one of the providers (`proveedores.timeout_s`, 45 s by
/// default), which the engine can raise.
fn timeout_s() -> u64 {
    crate::providers::timeout_efectivo().as_secs().max(30)
}

/// The transport of the daemon: ureq.
pub struct UreqTransport;

impl Transport for UreqTransport {
    fn send(&self, request: &Request) -> Result<String, String> {
        // The Antigravity leg is NOT plain HTTP: it is the Connect RPC of
        // the language server of the phone, with the SELF SIGNED certificate
        // and the CSRF token of its SPA.  The transport owns that secret, so
        // the chain only carries the intent.
        //
        // MEASURED (2026-12-11): the CSRF header is the ONLY one that
        // opens the API (`X-CSRF-Token` and `Authorization` do NOT work), and
        // without it the answer is 401 `unauthenticated`.
        if request.proveedor == "antigravity" {
            // The local leg must FAIL FAST: it is the first one of the
            // chain, so a language server that HANGS (instead of refusing
            // the connection) would stall EVERY question.  MEASURED
            // (2026-12-11): the timeout of the local leg is its own knob
            // (`protocolos.agy_timeout_s`), much shorter than the one of
            // the internet legs.
            let cfg = crate::antigravity_bridge::BridgeConfig {
                model: Some(request.modelo.clone()),
                timeout_secs: crate::antigravity_bridge::timeout_s(),
                ..Default::default()
            };
            return self.enviar_antigravity(request, cfg);
        }
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(timeout_s())))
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

impl UreqTransport {
    /// Asks the Antigravity language server of the phone.
    ///
    /// The protocol is measured (see `antigravity_bridge`): the prompt goes
    /// in TWO calls (`StartCascade` and then `SendUserCascadeMessage`), and
    /// the answer is read from the trajectory of the cascade.
    fn enviar_antigravity(
        &self,
        request: &Request,
        cfg: crate::antigravity_bridge::BridgeConfig,
    ) -> Result<String, String> {
        let prompt = extraer_prompt(&request.cuerpo);
        // The CSRF token of the SPA is a SECRET and it can go STALE (the SPA
        // is refreshed, the session expires).  A 403 therefore means ONE
        // thing only: the token is old, so it is read again and the call is
        // repeated.  MEASURED (2026-12-11): without this the local leg
        // becomes a PERMANENT point of failure after the first expiration.
        let mut ultimo: Option<String> = None;
        for intento in 0..2 {
            let bridge = match crate::antigravity_bridge::AntigravityBridge::new(&cfg) {
                Ok(b) => b,
                Err(e) => return Err(format!("antigravity: {e}")),
            };
            let resultado: Result<String, crate::antigravity_bridge::BridgeError> =
                bridge.enqueue(&prompt, &[]).and_then(|cascade_id| {
                    bridge
                        .conversation(&cascade_id)
                        .map(|trajectory| trajectory.to_string())
                });
            match resultado {
                Ok(t) => return Ok(t),
                Err(e) => {
                    let texto = format!("antigravity: {e}");
                    let caducado = csrf_caducado(&texto);
                    ultimo = Some(texto);
                    if intento == 0 && caducado {
                        // Read the CSRF again and try once more.
                        continue;
                    }
                    return Err(ultimo.unwrap_or_default());
                }
            }
        }
        Err(ultimo.unwrap_or_else(|| "antigravity: sin respuesta".to_string()))
    }
}

/// Does this error of the language server mean that the CSRF token is
/// STALE (so it has to be read again)?
///
/// MEASURED (2026-12-11): the errors of the language server are
/// `HTTP 401 [unauthenticated]: ...` (the CSRF is missing or OLD) and
/// `HTTP 403 [...]` (the CSRF is OLD): both mean the SAME thing.  Any other
/// error (the server is not running, the model is not there) must NOT
/// trigger a refresh, because the refresh would not help.
fn csrf_caducado(error: &str) -> bool {
    error.contains("HTTP 401") || error.contains("HTTP 403") || error.contains("unauthenticated")
}

/// The prompt of a body of the chain (the chain writes it as JSON).
fn extraer_prompt(cuerpo: &str) -> String {
    let Some(i) = cuerpo.find("\"prompt\"") else {
        return cuerpo.to_string();
    };
    let resto = &cuerpo[i + "\"prompt\"".len()..];
    let Some(dos) = resto.find(':') else {
        return cuerpo.to_string();
    };
    let resto = resto[dos + 1..].trim_start();
    let Some(comilla) = resto.find('"') else {
        return cuerpo.to_string();
    };
    let resto = &resto[comilla + 1..];
    let mut o = String::new();
    let mut chars = resto.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                // The ESCAPED quote is part of the text: a prompt that
                // says `dice "hola"` must arrive whole.
                if let Some(n) = chars.next() {
                    match n {
                        'n' => o.push('\n'),
                        't' => o.push('\t'),
                        'r' => o.push('\r'),
                        '"' => o.push('"'),
                        '\\' => o.push('\\'),
                        otro => o.push(otro),
                    }
                }
            }
            '"' => return o,
            c => o.push(c),
        }
    }
    o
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
///
/// MEASURED (2026-12-11): the Google leg asked for `gemini-2.0-flash`, which
/// the API answers with **HTTP 404** (the model is gone): the leg was DEAD.
/// The model is now read from the environment (`GEMINI_MODEL`) and the
/// default is one that answers.
pub fn keys() -> Keys {
    Keys {
        google: key_of("GEMINI_API_KEY", "google.key"),
        openrouter: key_of("OPENROUTER_API_KEY", "openrouter.key"),
        openai: key_of("OPENAI_API_KEY", "openai.key"),
        model_google: model_google(),
        antigravity_base: antigravity_base(),
        model_antigravity: antigravity_model(),
        ..Default::default()
    }
}

/// The Gemini model to ask for (the environment wins over the default).
fn model_google() -> Option<String> {
    let value = std::env::var("GEMINI_MODEL").ok()?;
    let value = value.trim().to_string();
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

/// The base of the Antigravity language server, when it is listening.
///
/// MEASURED (2026-12-11): the language server listens on loopback with a
/// SELF SIGNED certificate and wants the CSRF token of its SPA in the
/// `x-codeium-csrf-token` header; without it the answer is 401.  The token
/// is a SECRET of the transport (it reads it from the SPA), so it never
/// travels in the chain nor in this struct.
fn antigravity_base() -> Option<String> {
    if crate::antigravity_endpoint::puerto_con_listener(crate::antigravity_bridge::puerto()) {
        Some(crate::antigravity_bridge::BridgeConfig::default().base())
    } else {
        None
    }
}

/// The model to ask the Antigravity language server.
fn antigravity_model() -> Option<String> {
    Some(crate::antigravity_bridge::modelo())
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
    fn un_csrf_caducado_se_reintenta_y_uno_que_no_no() {
        // MEASURED (2026-12-11): a 401 `unauthenticated` and a 403 mean the
        // SAME thing: the CSRF token of the SPA is OLD and has to be read
        // again.  Any other error must NOT trigger the refresh.
        assert!(csrf_caducado(
            "HTTP 401 [unauthenticated]: missing CSRF token"
        ));
        assert!(csrf_caducado("HTTP 403 [permission_denied]: stale"));
        assert!(csrf_caducado("unauthenticated: missing CSRF token"));
        // These ones do NOT go away with a new token.
        assert!(!csrf_caducado("transporte: connection refused"));
        assert!(!csrf_caducado("HTTP 500 [internal]: boom"));
        assert!(!csrf_caducado(
            "el SPA no trae __APP_CONFIG__.csrfToken (¿el language server no está arrancado?)"
        ));
        assert!(!csrf_caducado(""));
    }

    #[test]
    fn the_prompt_of_the_antigravity_leg_is_read_from_the_body() {
        // The chain writes the prompt as JSON; the transport has to read it
        // back to send it to the language server.
        assert_eq!(
            extraer_prompt("{\"prompt\":\"hola\"}"),
            "hola"
        );
        assert_eq!(
            extraer_prompt("{\"prompt\":\"dice \\\"hola\\\"\"}"),
            "dice \"hola\""
        );
        assert_eq!(extraer_prompt("{\"prompt\":\"a\\nb\"}"), "a\nb");
    }

    #[test]
    fn a_body_without_prompt_is_returned_whole() {
        // Better to send the body as it is than to send nothing.
        assert_eq!(extraer_prompt("no json here"), "no json here");
    }

    #[test]
    fn the_timeout_of_the_chain_is_the_one_of_the_providers() {
        // MEASURED (2026-12-11): the timeout was 30 s and the measured
        // latency of the big Gemini is 46 s to 120 s, so a slow answer was
        // cut and the leg looked dead.
        assert!(timeout_s() >= 30, "{}", timeout_s());
        assert_eq!(
            timeout_s(),
            crate::providers::timeout_efectivo().as_secs().max(30)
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
