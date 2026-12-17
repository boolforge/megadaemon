//! MegaDaemon v13.1 — Catálogo de proveedores (verificado 2026-11-19)
//!
//! WHY THIS FILE CHANGES ENTIRE:
//!
//! The v13.0 catalog listed vendors that **no longer exist**:
//!
//!   * `minimax-m2.7` / `minimax-m2.5` → RETIRADOS el 18-nov-2026.  El
//! MegaDaemon's default model was dead as of yesterday: all
//!     peticiones devolvían error.  Los sustitutos son `MiniMax-M3.1-Flash`
//!     (1M de contexto, multimodal, `reasoning_effort` ajustable) y
//!     `MiniMax-M3`.
//!   * `gh_cli` / GitHub Models → servicio RETIRADO el 30-jul-2026.  El
//! `gh auth token` still works, but there is no longer a model behind it.
//!   * Pollinations, Groq, Cerebras, Google AI Studio, Mistral, OpenRouter:
//! existed, but the daemon's default catalog only contained TWO
//! inputs (local-seere + pollinations), so the UI showed a
//! empty list and the hardcoded "minimax-m2.7" from the HTML.
//!
//! VERIFIED against official documentation (Nov-2026):
//!   * GitHub Models: RETIRADO (30-jul-2026).
//!   * MiniMax M2.5/M2.7: RETIRADOS (18-nov-2026).
//!   * Cerebras: ya no hay plan gratuito permanente ($5 de crédito, con
//! card).  `free_signup_url` is marked but NOT offered as "free".
//!   * Hugging Face Inference:Credits gratuitOS eliminados (15-oct-2026).
//! * Groq: the free plan NO longer includes Llama; gpt-oss and Qwen remain.
//!   * VIVOS con plan gratuito: Google AI Studio, Groq, OpenRouter `:free`,
//!     Cloudflare Workers AI, Z.ai (GLM Flash), Cohere trial, Mistral free
//!     mode, NVIDIA NIM, SambaNova, Pollinations (zero-key) y OVHcloud
//!     (anónimo, sin key).
//!
//! The daemon starts with ALL of these providers already populated: the user sees
//! the actual list in the UI and just paste the keys.

use crate::providers::ProviderEntry;

// ─────────────────────────────────────────────────────────────────────────────
// VERIFIED ENDPOINTS AND MODELS (2026-12-17)
// ─────────────────────────────────────────────────────────────────────────────
//
// Every endpoint, model id and signup URL of the free tiers below was read
// from the documentation (or from the public API) of the vendor itself.  The
// URL of each verification is quoted here, so the next session can repeat the
// check without trusting this file:
//
// * Google AI Studio (Gemini 3.8 Flash): the NATIVE API, not the OpenAI
//   compatibility layer (which rejects the tool turns with HTTP 400):
//   "POST https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
//   with the credential as "?key=" (the API reference of Google).
//   Model: https://ai.google.dev/gemini-api/docs/models/gemini-3.8-flash
//   Key: https://aistudio.google.com/apikey
// * Groq (openai/gpt-oss-120b): https://console.groq.com/docs/models
//   Key: https://console.groq.com/keys ("Create API Key")
// * OpenRouter (openrouter/free:free): https://openrouter.ai/openrouter/free:free
//   Key: https://openrouter.ai/keys ("Create an API Key")
// * Mistral (mistral-small-latest): https://docs.mistral.ai/getting-started/models/models_overview/
//   Key: https://console.mistral.ai/
// * Cerebras (llama-3.3-70b): https://inference-docs.cerebras.ai/quickstart
//   ("export CEREBRAS_API_KEY=...", the console is https://cloud.cerebras.ai).
//   The free money is a TRIAL of 5 USD that needs a verified card, so the
//   tier is "trial" and NOT "free".
// * Pollinations, the CLASSIC lane (zero key): the model list of the
//   provider itself, GET https://text.pollinations.ai/models, answers
//   {"name":"openai-fast","tier":"anonymous","aliases":["openai",...]}.
//   Pollinations, the CURRENT lane (it needs a key):
//   https://enter.pollinations.ai/api/docs/llm.txt ("Base URL:
//   https://gen.pollinations.ai", "POST /v1/chat/completions") and the free
//   models of GET https://gen.pollinations.ai/models?free=true.
//   Key: https://enter.pollinations.ai/keys
// * NVIDIA NIM (nvidia/nemotron-3.5-lightning-30b-a3b, "Free Endpoint:
//   Available"): https://build.nvidia.com/nvidia/nemotron-3.5-lightning-30b-a3b
//   Key: https://build.nvidia.com/ ("API Keys")
// * Cloudflare Workers AI: the OpenAI-compatible route of the vendor,
//   https://developers.cloudflare.com/workers-ai/llms-full.txt
//   ("POST https://api.cloudflare.com/client/v4/accounts/{account_id}/ai/v1/chat/completions",
//   with the model "@cf/openai/gpt-oss-120b").  The account id has to be
//   substituted by the user.
// * Cohere (command-a-03-2025): the OpenAI-compatible route of v2,
//   "POST https://api.cohere.com/v2/chat/completions" (the native "/v2/chat"
//   answers with a different envelope).  The trial key gives 1,000 calls a
//   month without a card.
// * Z.ai (glm-4.7-flash): https://docs.z.ai/guides/llm/glm-4.7.md
//   ("Lightweight, Completely Free").
// * Hugging Face: NOT free today (the router of Hugging Face answers with 0
//   free providers), so it is NOT in the catalog.
// * GitHub Models: RETIRED (the service was retired on 2026-07-30), so it is
//   NOT in the catalog either.
/// The endpoint of the local engine (ONE source of truth).
///
/// MEASURED (2026-12-04, the phone SM-G998B): the catalog pointed
/// "local-seere" at 127.0.0.1:8080, which is the API of the DAEMON (the
/// cockpit), not the engine: a request to it answered with the JSON of the
/// auth error of the daemon ("the X-Seere-Auth-Token header is missing").
/// The engine (llama-server) listens on 8081 (SEERE_LLM) and the daemon
/// talks to it there.
///
/// The endpoint is NOT hardcoded here on purpose: it comes from the same
/// place the engine reads (the environment SEERE_LLM), so the catalog and
/// the engine can not diverge again.
pub fn endpoint_del_motor_local() -> String {
    let ep = crate::seere_v11::llm_endpoint();
    let esquema = if ep.tls { "https" } else { "http" };
    format!("{}://{}:{}{}", esquema, ep.host, ep.port, ep.path)
}

/// Nivel de acceso de un proveedor.
pub fn tier_free(t: &str) -> bool {
    matches!(t, "free" | "keyless" | "offline")
}

/// Constructor de entradas del catálogo.
macro_rules! prov {
    ($id:expr, $name:expr, $vendor:expr, $endpoint:expr, $model:expr, $auth:expr, $tier:expr, $signup:expr, $reasoning:expr) => {
        ProviderEntry {
            id: $id.into(),
            name: $name.into(),
            vendor: $vendor.into(),
            endpoint: $endpoint.into(),
            model: $model.into(),
            api_key: String::new(),
            auth_type: $auth.into(),
            tier: $tier.into(),
            free_signup_url: $signup.into(),
            enabled: true,
            supports_reasoning: $reasoning,
            modo: String::new(),
        }
    };
}

/// Catálogo por defecto de MegaDaemon v13.1.
///
/// Order matters: `execute_chat` builds the cascade of candidates in the
/// order of the vault (the first is the one requested).  That is why the supplier
/// default is LOCAL (offline, free, no network latency) and cloud
/// entra como failover.
pub fn catalog_v13_1() -> Vec<ProviderEntry> {
    vec![
        // ---------------- OFFLINE (siempre disponible) ---------------- //
        prov!(
            "local-seere",
            "SEERE v13.1 Local (Qwen/SmolLM2 + GBNF, offline)",
            "Local-Exynos",
            endpoint_del_motor_local(),
            "local",
            "local",
            "offline",
            "",
            false
        ),
        prov!(
            "local-seere-vllm",
            "SEERE v13.3 Local (Lemonade / vLLM / LM Studio / Ollama)",
            "Local-Exynos",
            "http://127.0.0.1:8000/v1/chat/completions",
            "local",
            "local",
            "offline",
            "",
            false
        ),
        prov!(
            "lemonade-local",
            "Lemonade Server Local (GGUF/ONNX/Hybrid Local Companion)",
            "Lemonade",
            "http://127.0.0.1:8000/api/v0/chat/completions",
            "local",
            "local",
            "offline",
            "https://lemonade-server.ai/",
            false
        ),
        // ---------------- ZERO-KEY (sin cuenta, sin key) ---------------- //
        prov!(
            "pollinations-free",
            "Pollinations AI (zero-key, no signup)",
            "Pollinations",
            "https://text.pollinations.ai/openai",
            "openai-fast",
            "none",
            "keyless",
            "https://pollinations.ai/",
            false
        ),
        prov!(
            "pollinations-gen",
            "Pollinations AI (the current API, key from the dashboard)",
            "Pollinations",
            "https://gen.pollinations.ai/v1/chat/completions",
            "community/scriptsnsenses-sys/gpt-6-luna:free",
            "bearer",
            "free",
            "https://enter.pollinations.ai/keys",
            false
        ),
        prov!(
            "ovhcloud-free",
            "OVHcloud AI Endpoints (Qwen3.6-35B-A3B anónimo, zero-key verificado)",
            "OVHcloud",
            "https://oai.endpoints.kepler.ai.cloud.ovh.net/v1/chat/completions",
            "qwen3.6-35b-a3b",
            "none",
            "keyless",
            "https://endpoints.ai.cloud.ovh.net/",
            true
        ),
        prov!(
            "ovhcloud-gpt-oss-120b",
            "OVHcloud AI Endpoints (GPT-OSS-120B anónimo, zero-key verificado)",
            "OVHcloud",
            "https://oai.endpoints.kepler.ai.cloud.ovh.net/v1/chat/completions",
            "gpt-oss-120b",
            "none",
            "keyless",
            "https://endpoints.ai.cloud.ovh.net/",
            true
        ),
        // ---------------- FREE WITH KEY (without card) ---------------- //
        prov!(
            "google-ai-studio",
            "Google AI Studio (Gemini 3.8 Flash, free tier without a card)",
            "Google",
            "https://generativelanguage.googleapis.com/v1beta",
            "gemini-3.8-flash",
            "goog_key",
            "free",
            "https://aistudio.google.com/apikey",
            false
        ),
        prov!(
            "groq-free",
            "Groq (gpt-oss-120b / Qwen3.8-27B, gratis)",
            "Groq",
            "https://api.groq.com/openai/v1/chat/completions",
            "openai/gpt-oss-120b",
            "bearer",
            "free",
            "https://console.groq.com/keys",
            true
        ),
        prov!(
            "openrouter-free",
            "OpenRouter (the :free router, 20 RPM / 50 RPD)",
            "OpenRouter",
            "https://openrouter.ai/api/v1/chat/completions",
            "openrouter/free:free",
            "bearer",
            "free",
            "https://openrouter.ai/keys",
            true
        ),
        prov!(
            "cloudflare-workers-ai",
            "Cloudflare Workers AI (10,000 neurons/day free)",
            "Cloudflare",
            "https://api.cloudflare.com/client/v4/accounts/{account_id}/ai/v1/chat/completions",
            "@cf/openai/gpt-oss-120b",
            "bearer",
            "free",
            "https://dash.cloudflare.com/",
            true
        ),
        prov!(
            "zai-glm-free",
            "Z.ai (GLM-4.7-Flash / GLM-4.6V-Flash, gratis)",
            "Z.ai",
            "https://api.z.ai/api/paas/v4/chat/completions",
            "glm-4.7-flash",
            "bearer",
            "free",
            "https://z.ai/",
            true
        ),
        prov!(
            "mistral-free",
            "Mistral AI (free mode, sin tarjeta)",
            "Mistral",
            "https://api.mistral.ai/v1/chat/completions",
            "mistral-small-latest",
            "bearer",
            "free",
            "https://console.mistral.ai/",
            false
        ),
        prov!(
            "cohere-trial",
            "Cohere (trial key, 1,000 calls/month)",
            "Cohere",
            "https://api.cohere.com/v2/chat/completions",
            "command-a-03-2025",
            "bearer",
            "free",
            "https://dashboard.cohere.com/",
            false
        ),
        prov!(
            "nvidia-nim",
            "NVIDIA NIM (build credits, free)",
            "NVIDIA",
            "https://integrate.api.nvidia.com/v1/chat/completions",
            "nvidia/nemotron-3.5-lightning-30b-a3b",
            "bearer",
            "free",
            "https://build.nvidia.com/",
            true
        ),
        prov!(
            "sambanova-free",
            "SambaNova Cloud (Llama 4 Scout)",
            "SambaNova",
            "https://api.sambanova.ai/v1/chat/completions",
            "Llama-4-Scout-17B-16E-Instruct",
            "bearer",
            "free",
            "https://cloud.sambanova.ai/",
            false
        ),
        // ---------------- PAGOS / CON CRÉDITO ---------------- //
        prov!(
            "minimax-m3.1-flash",
            "MiniMax M3.1-Flash (1M ctx, multimodal, thinking ajustable)",
            "MiniMax",
            "https://api.minimax.io/v1/chat/completions",
            "MiniMax-M3.1-Flash",
            "bearer",
            "paid",
            "https://platform.minimax.io/",
            true
        ),
        prov!(
            "minimax-m3",
            "MiniMax M3 (1M ctx, multimodal)",
            "MiniMax",
            "https://api.minimax.io/v1/chat/completions",
            "MiniMax-M3",
            "bearer",
            "paid",
            "https://platform.minimax.io/",
            true
        ),
        prov!(
            "cerebras",
            "Cerebras (crédito de prueba $5, requiere tarjeta)",
            "Cerebras",
            "https://api.cerebras.ai/v1/chat/completions",
            "llama-3.3-70b",
            "bearer",
            "trial",
            "https://cloud.cerebras.ai/",
            false
        ),
        prov!(
            "deepseek",
            "DeepSeek (prepagado, sin free)",
            "DeepSeek",
            "https://api.deepseek.com/chat/completions",
            "deepseek-chat",
            "bearer",
            "paid",
            "https://platform.deepseek.com/",
            true
        ),
        prov!(
            "anthropic",
            "Anthropic Claude (API oficial)",
            "Anthropic",
            "https://api.anthropic.com/v1/messages",
            "claude-sonnet-5",
            "anthropic",
            "paid",
            "https://console.anthropic.com/",
            true
        ),
    ]
}

/// The environment variables that can carry the credential of a provider.
///
/// MEASURED (2026-12-17): the vault only knew the key that the user typed
/// in the UI, so a deployment (the installer, the CI, a phone that boots
/// with an environment) had to write the key to the disk to use it.  Now
/// the daemon reads the credential from the environment too.
///
/// RULES:
/// * the vault WINS: a key typed in the UI is an explicit decision of the
///   user, an environment variable only fills the gap;
/// * a key that comes from the environment is injected IN MEMORY: it is
///   never written to the vault of the disk, the state file or a log;
/// * a provider that needs no credential (the keyless lane of Pollinations,
///   the local engine) never reads the environment.
pub const CLAVES_DE_ENTORNO: &[(&str, &[&str])] = &[
    (
        "google-ai-studio",
        &["GEMINI_API_KEY", "GOOGLE_API_KEY", "GOOGLE_GENAI_API_KEY"],
    ),
    ("groq-free", &["GROQ_API_KEY"]),
    ("openrouter-free", &["OPENROUTER_API_KEY"]),
    ("cerebras", &["CEREBRAS_API_KEY"]),
    ("mistral-free", &["MISTRAL_API_KEY"]),
    ("nvidia-nim", &["NVIDIA_API_KEY"]),
    ("zai-glm-free", &["ZAI_API_KEY"]),
    ("cohere-trial", &["COHERE_API_KEY", "CO_API_KEY"]),
    ("sambanova-free", &["SAMBANOVA_API_KEY"]),
    ("pollinations-gen", &["POLLINATIONS_API_KEY"]),
    (
        "cloudflare-workers-ai",
        &["CLOUDFLARE_API_KEY", "CLOUDFLARE_API_TOKEN"],
    ),
];

/// The environment variables of one provider (empty when it has none).
pub fn variables_de_entorno(id: &str) -> &'static [&'static str] {
    const SIN_VARIABLES: &[&str] = &[];
    CLAVES_DE_ENTORNO
        .iter()
        .find(|(provider, _)| *provider == id)
        .map(|(_, variables)| *variables)
        .unwrap_or(SIN_VARIABLES)
}

/// Fills the missing credentials of the vault with the ones of the environment.
///
/// The credential of the environment NEVER reaches the disk: this function
/// only changes the vault in memory (the caller does not save it).
///
/// Returns the ids of the providers whose credential was filled.
pub fn aplicar_claves_de_entorno(vault: &mut crate::providers::ProviderVault) -> Vec<String> {
    let mut rellenados: Vec<String> = Vec::new();
    for provider in vault.providers.iter_mut() {
        if !provider.api_key.trim().is_empty() {
            continue;
        }
        for variable in variables_de_entorno(&provider.id) {
            let valor = match std::env::var(*variable) {
                Ok(v) => v.trim().to_string(),
                Err(_) => continue,
            };
            if !valor.is_empty() {
                provider.api_key = valor;
                rellenados.push(provider.id.clone());
                break;
            }
        }
    }
    rellenados
}

/// Names of WITHDRAWN suppliers, to notify the user instead of
/// fallar en silencio.  M2.5/M2.7 (18-nov-2026) y GitHub Models (30-jul-2026).
pub fn retired_models() -> &'static [(&'static str, &'static str, &'static str)] {
    &[
        (
            "minimax-m2.7",
            "MiniMax-M2.7",
            "RETIRADO el 2026-11-18 -> usa MiniMax-M3.1-Flash",
        ),
        (
            "minimax-m2.7-fast",
            "MiniMax-M2.7-highspeed",
            "RETIRADO el 2026-11-18 -> usa MiniMax-M3.1-Flash",
        ),
        (
            "minimax-m2.7-highspeed",
            "MiniMax-M2.7-highspeed",
            "RETIRADO el 2026-11-18 -> usa MiniMax-M3.1-Flash",
        ),
        (
            "minimax-m2.5",
            "MiniMax-M2.5",
            "RETIRADO el 2026-11-18 -> usa MiniMax-M3",
        ),
        (
            "minimax-m2.5-fast",
            "MiniMax-M2.5-highspeed",
            "RETIRADO el 2026-11-18 -> usa MiniMax-M3",
        ),
        (
            "minimax-m2.5-highspeed",
            "MiniMax-M2.5-highspeed",
            "RETIRADO el 2026-11-18 -> usa MiniMax-M3",
        ),
        (
            "github-models",
            "GitHub Models",
            "SERVICIO RETIRADO el 2026-07-30 -> no hay modelo detrás",
        ),
        (
            "gh-cli",
            "GitHub Models (gh CLI)",
            "SERVICIO RETIRADO el 2026-07-30 -> usa OpenRouter o Groq",
        ),
    ]
}

/// Does this id/model correspond to something already retired?
pub fn is_retired(id: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    retired_models()
        .iter()
        .find(|(i, m, _)| *i == id || *m == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_catalogo_apunta_al_motor_local_y_no_a_la_api_del_daemon() {
        // MEASURED (2026-12-04, the phone SM-G998B): the catalog pointed
        // "local-seere" at 127.0.0.1:8080, which is the API of the DAEMON
        // (the cockpit): a request to it answered with the JSON of the auth
        // error of the daemon.  The engine (llama-server) listens on 8081.
        let c = catalog_v13_1();
        let local = c
            .iter()
            .find(|p| p.id == "local-seere")
            .expect("the local provider is in the catalog");
        assert!(
            local.endpoint.contains(":8081/"),
            "the endpoint of the local provider must be the engine: {}",
            local.endpoint
        );
        assert!(
            !local.endpoint.contains(":8080/"),
            "the endpoint of the local provider must not be the API of the daemon: {}",
            local.endpoint
        );
    }

    #[test]
    fn el_endpoint_del_motor_local_es_el_del_motor() {
        let e = endpoint_del_motor_local();
        let motor = crate::seere_v11::llm_endpoint();
        assert_eq!(
            e,
            format!("http://{}:{}{}", motor.host, motor.port, motor.path)
        );
    }
}
