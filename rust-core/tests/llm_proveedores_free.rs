//! The free tiers of the provider vault, proven against a LOCAL server.
//!
//! MEASURED (2026-12-17): every request shape of the daemon is proven here
//! WITHOUT touching the network: a `TcpListener` of the loopback answers one
//! request and the test asserts the exact URL, the method, the headers and
//! the body that the daemon sent.
//!
//! WHAT IS PROVEN:
//! * Google AI Studio speaks its NATIVE shape (`contents`, NOT `messages`)
//!   and the credential travels in the query string (`?key=`);
//! * the OpenAI-compatible providers post to `/chat/completions` with the
//!   bearer header;
//! * Pollinations posts to its ZERO-KEY URL (no header, no key);
//! * the credential of the environment fills the vault IN MEMORY and the
//!   trace of the cascade never shows it;
//! * every free tier of the catalog is cost-free for the router and a paid
//!   provider is never free.
//!
//! Run (the CI compiles and runs it, see docs/PROTOCOLO_FLOCKA.md):
//!   cd rust-core && cargo test --test llm_proveedores_free -- --nocapture

use megadaemon_core::provider_catalog::{aplicar_claves_de_entorno, catalog_v13_1};
use megadaemon_core::providers::{
    execute_chat_with, ChatDeps, ChatResult, ProviderEntry, ProviderVault, UreqTransport,
};
use megadaemon_core::smart_router::{cost_class_of, CostClass};
use serde_json::Value;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use std::time::Duration;

/// A credential that is NOT a credential (it never leaves the loopback).
const CLAVE: &str = "CLAVE-DE-PRUEBA-NO-ES-REAL";
/// The credential of the test of Google AI Studio.
const CLAVE_GEMINI: &str = "CLAVE-GEMINI-DE-PRUEBA-NO-ES-REAL";

/// The answer of a provider that speaks OpenAI.
const RESPUESTA_OPENAI: &str = r#"{"id":"x","object":"chat.completion","created":1,"model":"m","choices":[{"index":0,"message":{"role":"assistant","content":"PONG"},"finish_reason":"stop"}],"usage":{"prompt_tokens":3,"completion_tokens":2,"total_tokens":5}}"#;

/// The answer of Google AI Studio (the native shape).
const RESPUESTA_GEMINI: &str = r#"{"candidates":[{"content":{"role":"model","parts":[{"text":"PONG"}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":3,"candidatesTokenCount":2,"totalTokenCount":5}}"#;

/// What the server saw when the request arrived.
struct Capturada {
    /// The request line: `POST /path HTTP/1.1`.
    linea: String,
    /// The headers (one per line).
    cabeceras: String,
    /// The body.
    cuerpo: String,
}

/// Reads the request that arrived (head + body).
fn leer_peticion(stream: &mut TcpStream) -> Capturada {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 1024];
    let fin_cabecera = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        let n = stream.read(&mut chunk).expect("the request must arrive");
        if n == 0 {
            break buf.len();
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let cabeza = String::from_utf8_lossy(&buf[..fin_cabecera]).into_owned();
    let linea = cabeza.lines().next().unwrap_or_default().to_string();
    let cabeceras = cabeza.lines().skip(1).collect::<Vec<&str>>().join("\n");
    let mut resto = buf[fin_cabecera + 4..].to_vec();
    let wanted = cabeceras
        .lines()
        .find_map(|l| {
            let lower = l.to_ascii_lowercase();
            if lower.starts_with("content-length:") {
                lower.split(':').nth(1)?.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0);
    while resto.len() < wanted {
        let n = stream.read(&mut chunk).expect("the body must arrive");
        if n == 0 {
            break;
        }
        resto.extend_from_slice(&chunk[..n]);
    }
    Capturada {
        linea,
        cabeceras,
        cuerpo: String::from_utf8_lossy(&resto).into_owned(),
    }
}

/// A server that answers ONE request with the given body.
fn servidor(respuesta: &'static str) -> (String, Receiver<Capturada>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("the local server must bind");
    let addr = listener
        .local_addr()
        .expect("the local server must have an address");
    let (tx, rx) = channel();
    thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let capturada = leer_peticion(&mut stream);
            let _ = tx.send(capturada);
            let answer = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                respuesta.len(),
                respuesta
            );
            let _ = stream.write_all(answer.as_bytes());
            let _ = stream.flush();
        }
    });
    (format!("http://{}", addr), rx)
}

/// The path of a URL (without the host).
fn ruta(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    match rest.find('/') {
        Some(i) => rest[i..].to_string(),
        None => "/".to_string(),
    }
}

/// The local endpoint that keeps the PATH of the real one.
///
/// The account id of Cloudflare is substituted (the user has to do it too).
fn local(real: &str, base: &str) -> String {
    format!(
        "{}{}",
        base,
        ruta(real).replace("{account_id}", "ACCT-DE-PRUEBA")
    )
}

/// The entry of the catalog with the given id.
fn del_catalogo(id: &str) -> ProviderEntry {
    match catalog_v13_1().into_iter().find(|p| p.id == id) {
        Some(p) => p,
        None => panic!("the catalog must have the provider {}", id),
    }
}

/// Runs one provider of the catalog against the local server.
///
/// The vault holds ONLY that provider (with the local endpoint) and the real
/// transport (`UreqTransport`), so the request that leaves the daemon is the
/// request that the server sees.
fn pedir(id: &str, respuesta: &'static str, clave: &str) -> (Capturada, ChatResult) {
    let (base, rx) = servidor(respuesta);
    let mut p = del_catalogo(id);
    let endpoint_local = local(&p.endpoint, &base);
    p.endpoint = endpoint_local;
    p.api_key = clave.to_string();
    let vault = ProviderVault {
        default_model: p.id.clone(),
        providers: vec![p],
    };
    let transport = UreqTransport::default();
    let mut deps = ChatDeps::new(&vault, &transport);
    deps.quota_paused = |_| false;
    deps.retries = 0;
    deps.backoff_ms = 0;
    deps.timeout = Duration::from_secs(10);
    let permite: &dyn Fn(&ProviderEntry, u32) -> bool = &|_p, _n| true;
    deps.budget_permite = Some(permite);
    let res = execute_chat_with("hola", Some(id), None, None, 128, &deps);
    let capturada = rx
        .recv()
        .expect("the local server must have received the request");
    (capturada, res)
}

/// Asserts the shape of a provider that speaks OpenAI.
fn afirmar_openai(id: &str, ruta_esperada: &str) {
    let (cap, res) = pedir(id, RESPUESTA_OPENAI, CLAVE);
    assert_eq!(
        res.model_id, id,
        "the provider must answer: {:?}",
        res.provider_trace
    );
    assert!(
        cap.linea.starts_with(&format!("POST {}", ruta_esperada)),
        "the URL must be {}: {}",
        ruta_esperada,
        cap.linea
    );
    let cabeceras = cap.cabeceras.to_lowercase();
    assert!(
        cabeceras.contains(&format!("authorization: bearer {}", CLAVE.to_lowercase())),
        "the bearer header must travel: {}",
        cap.cabeceras
    );
    let cuerpo: Value = serde_json::from_str(&cap.cuerpo).expect("the body must be JSON");
    assert!(
        cuerpo.get("messages").is_some(),
        "the OpenAI body has messages: {}",
        cap.cuerpo
    );
    assert_eq!(cuerpo["messages"][0]["role"], "system");
    assert_eq!(cuerpo["messages"][1]["role"], "user");
    assert!(
        cuerpo.get("max_tokens").is_some(),
        "the body has max_tokens: {}",
        cap.cuerpo
    );
}

/// Google AI Studio speaks its NATIVE shape and the key travels in the URL.
#[test]
fn google_ai_studio_habla_el_idioma_nativo() {
    let (cap, res) = pedir("google-ai-studio", RESPUESTA_GEMINI, CLAVE_GEMINI);
    assert_eq!(
        res.model_id, "google-ai-studio",
        "the provider must answer: {:?}",
        res.provider_trace
    );
    assert!(
        cap.linea
            .starts_with("POST /v1beta/models/gemini-3.8-flash:generateContent?key="),
        "the native URL is the one of the API reference of Google: {}",
        cap.linea
    );
    assert!(
        cap.linea.contains(CLAVE_GEMINI),
        "the credential travels in the query string: {}",
        cap.linea
    );
    let cuerpo: Value = serde_json::from_str(&cap.cuerpo).expect("the body must be JSON");
    assert!(
        cuerpo.get("contents").is_some(),
        "the native body has contents: {}",
        cap.cuerpo
    );
    assert!(
        cuerpo.get("messages").is_none(),
        "the native body has NO messages (the API rejects them): {}",
        cap.cuerpo
    );
    assert_eq!(cuerpo["contents"][0]["role"], "user");
    let texto = cuerpo["contents"][0]["parts"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(texto.contains("hola"), "the prompt must travel: {}", texto);
    assert!(
        cuerpo.get("systemInstruction").is_some(),
        "the system prompt travels apart: {}",
        cap.cuerpo
    );
    assert!(
        cuerpo.get("generationConfig").is_some(),
        "the native body has generationConfig: {}",
        cap.cuerpo
    );
    assert!(
        !cap.cabeceras.to_lowercase().contains("authorization"),
        "the credential travels in the URL, not in a header: {}",
        cap.cabeceras
    );
}

/// The trace of the cascade never shows the credential.
#[test]
fn el_trazado_no_muestra_la_credencial() {
    let (_cap, res) = pedir("google-ai-studio", RESPUESTA_GEMINI, CLAVE_GEMINI);
    assert_eq!(res.model_id, "google-ai-studio");
    let traza = res.provider_trace.join(" | ");
    assert!(
        !traza.contains(CLAVE_GEMINI),
        "the trace must not show the credential: {}",
        traza
    );
    assert!(
        traza.contains("key=***"),
        "the trace shows the redacted URL: {}",
        traza
    );
}

/// Groq posts to the OpenAI route with the bearer header.
#[test]
fn groq_envia_el_idioma_de_openai() {
    afirmar_openai("groq-free", "/openai/v1/chat/completions");
}

/// OpenRouter posts to the OpenAI route with the bearer header.
#[test]
fn openrouter_envia_el_idioma_de_openai() {
    afirmar_openai("openrouter-free", "/api/v1/chat/completions");
}

/// Mistral posts to the OpenAI route with the bearer header.
#[test]
fn mistral_envia_el_idioma_de_openai() {
    afirmar_openai("mistral-free", "/v1/chat/completions");
}

/// Cerebras posts to the OpenAI route with the bearer header.
#[test]
fn cerebras_envia_el_idioma_de_openai() {
    afirmar_openai("cerebras", "/v1/chat/completions");
}

/// NVIDIA NIM posts to the OpenAI route with the bearer header.
#[test]
fn nvidia_envia_el_idioma_de_openai() {
    afirmar_openai("nvidia-nim", "/v1/chat/completions");
}

/// Cohere posts to its OpenAI-compatible route of v2.
#[test]
fn cohere_envia_el_idioma_de_openai() {
    afirmar_openai("cohere-trial", "/v2/chat/completions");
}

/// Z.ai posts to the OpenAI route with the bearer header.
#[test]
fn zai_envia_el_idioma_de_openai() {
    afirmar_openai("zai-glm-free", "/api/paas/v4/chat/completions");
}

/// Cloudflare posts to its OpenAI-compatible route (the account id travels).
#[test]
fn cloudflare_envia_el_idioma_de_openai() {
    let (cap, res) = pedir("cloudflare-workers-ai", RESPUESTA_OPENAI, CLAVE);
    assert_eq!(
        res.model_id, "cloudflare-workers-ai",
        "the provider must answer: {:?}",
        res.provider_trace
    );
    assert!(
        cap.linea
            .starts_with("POST /client/v4/accounts/ACCT-DE-PRUEBA/ai/v1/chat/completions"),
        "the URL of Workers AI: {}",
        cap.linea
    );
    let cuerpo: Value = serde_json::from_str(&cap.cuerpo).expect("the body must be JSON");
    assert_eq!(cuerpo["model"], "@cf/openai/gpt-oss-120b");
}

/// Pollinations posts to its ZERO-KEY URL (no header, no key in the URL).
#[test]
fn pollinations_va_sin_credencial() {
    let (cap, res) = pedir("pollinations-free", RESPUESTA_OPENAI, "");
    assert_eq!(
        res.model_id, "pollinations-free",
        "the provider must answer: {:?}",
        res.provider_trace
    );
    assert!(
        cap.linea.starts_with("POST /openai"),
        "the zero-key URL of Pollinations: {}",
        cap.linea
    );
    assert!(
        !cap.cabeceras.to_lowercase().contains("authorization"),
        "no credential travels: {}",
        cap.cabeceras
    );
    assert!(
        !cap.linea.contains("key="),
        "no key in the URL: {}",
        cap.linea
    );
    let cuerpo: Value = serde_json::from_str(&cap.cuerpo).expect("the body must be JSON");
    assert_eq!(cuerpo["model"], "openai-fast");
}

/// The current lane of Pollinations (it needs a key) posts to /v1/chat/completions.
#[test]
fn pollinations_con_clave_va_a_su_api_actual() {
    let (cap, res) = pedir("pollinations-gen", RESPUESTA_OPENAI, CLAVE);
    assert_eq!(
        res.model_id, "pollinations-gen",
        "the provider must answer: {:?}",
        res.provider_trace
    );
    assert!(
        cap.linea.starts_with("POST /v1/chat/completions"),
        "the URL of the current API: {}",
        cap.linea
    );
    assert!(
        cap.cabeceras
            .to_lowercase()
            .contains(&format!("authorization: bearer {}", CLAVE.to_lowercase())),
        "the bearer header must travel: {}",
        cap.cabeceras
    );
}

/// OVHcloud is another zero-key lane.
#[test]
fn ovhcloud_va_sin_credencial() {
    let (cap, res) = pedir("ovhcloud-free", RESPUESTA_OPENAI, "");
    assert_eq!(
        res.model_id, "ovhcloud-free",
        "the provider must answer: {:?}",
        res.provider_trace
    );
    assert!(
        cap.linea.starts_with("POST /v1/chat/completions"),
        "the URL of OVHcloud: {}",
        cap.linea
    );
    assert!(
        !cap.cabeceras.to_lowercase().contains("authorization"),
        "no credential travels: {}",
        cap.cabeceras
    );
}

/// The catalog declares the verified endpoint, model, auth and tier of every
/// free provider (the values that the documentation of the vendor says).
#[test]
fn el_catalogo_declara_los_proveedores_gratis() {
    let esperados: &[(&str, &str, &str, &str, &str)] = &[
        (
            "google-ai-studio",
            "https://generativelanguage.googleapis.com/v1beta",
            "gemini-3.8-flash",
            "goog_key",
            "free",
        ),
        (
            "groq-free",
            "https://api.groq.com/openai/v1/chat/completions",
            "openai/gpt-oss-120b",
            "bearer",
            "free",
        ),
        (
            "openrouter-free",
            "https://openrouter.ai/api/v1/chat/completions",
            "openrouter/free:free",
            "bearer",
            "free",
        ),
        (
            "mistral-free",
            "https://api.mistral.ai/v1/chat/completions",
            "mistral-small-latest",
            "bearer",
            "free",
        ),
        (
            "cerebras",
            "https://api.cerebras.ai/v1/chat/completions",
            "llama-3.3-70b",
            "bearer",
            "trial",
        ),
        (
            "pollinations-free",
            "https://text.pollinations.ai/openai",
            "openai-fast",
            "none",
            "keyless",
        ),
        (
            "pollinations-gen",
            "https://gen.pollinations.ai/v1/chat/completions",
            "community/scriptsnsenses-sys/gpt-6-luna:free",
            "bearer",
            "free",
        ),
        (
            "nvidia-nim",
            "https://integrate.api.nvidia.com/v1/chat/completions",
            "nvidia/nemotron-3.5-lightning-30b-a3b",
            "bearer",
            "free",
        ),
        (
            "cloudflare-workers-ai",
            "https://api.cloudflare.com/client/v4/accounts/{account_id}/ai/v1/chat/completions",
            "@cf/openai/gpt-oss-120b",
            "bearer",
            "free",
        ),
        (
            "cohere-trial",
            "https://api.cohere.com/v2/chat/completions",
            "command-a-03-2025",
            "bearer",
            "free",
        ),
        (
            "zai-glm-free",
            "https://api.z.ai/api/paas/v4/chat/completions",
            "glm-4.7-flash",
            "bearer",
            "free",
        ),
    ];
    for esperado in esperados {
        let (id, endpoint, model, auth, tier) = *esperado;
        let p = del_catalogo(id);
        assert_eq!(p.endpoint, endpoint, "the endpoint of {}", id);
        assert_eq!(p.model, model, "the model of {}", id);
        assert_eq!(p.auth_type, auth, "the auth of {}", id);
        assert_eq!(p.tier, tier, "the tier of {}", id);
        assert!(
            !p.free_signup_url.trim().is_empty(),
            "the signup URL of {} must be known",
            id
        );
    }
}

/// Every free tier is cost-free for the router and a paid one never is.
#[test]
fn los_proveedores_gratis_no_cuestan_dinero() {
    for p in catalog_v13_1() {
        let clase = cost_class_of(&p);
        match p.tier.as_str() {
            "free" | "keyless" => assert_eq!(
                clase,
                CostClass::Free,
                "the free tier of {} must be cost-free",
                p.id
            ),
            "offline" | "local" => assert_eq!(
                clase,
                CostClass::Local,
                "the local engine of {} must be local",
                p.id
            ),
            "paid" => assert_eq!(
                clase,
                CostClass::Paid,
                "a paid provider must never be free: {}",
                p.id
            ),
            "trial" => assert_eq!(
                clase,
                CostClass::Paid,
                "a trial that needs a card is not a free tier: {}",
                p.id
            ),
            _ => {}
        }
    }
}

/// The credential of the environment fills the vault IN MEMORY (the vault of
/// the disk wins when it has one).
#[test]
fn la_credencial_del_entorno_rellena_el_boveda() {
    let valor = "CLAVE-DE-ENTORNO-DE-PRUEBA";
    std::env::set_var("GEMINI_API_KEY", valor);
    let mut p = del_catalogo("google-ai-studio");
    p.api_key = String::new();
    let mut vault = ProviderVault {
        default_model: p.id.clone(),
        providers: vec![p],
    };
    let rellenados = aplicar_claves_de_entorno(&mut vault);
    assert_eq!(
        vault.providers[0].api_key, valor,
        "the environment fills the empty credential"
    );
    assert_eq!(rellenados, vec!["google-ai-studio".to_string()]);

    // The vault wins: a key typed in the UI is an explicit decision.
    let mut p2 = del_catalogo("google-ai-studio");
    p2.api_key = "CLAVE-DEL-BOVEDA".to_string();
    let mut vault2 = ProviderVault {
        default_model: p2.id.clone(),
        providers: vec![p2],
    };
    let rellenados2 = aplicar_claves_de_entorno(&mut vault2);
    assert_eq!(vault2.providers[0].api_key, "CLAVE-DEL-BOVEDA");
    assert!(
        rellenados2.is_empty(),
        "the vault wins over the environment"
    );
}
