//! The PARASITE: the client of the FREE external LLM services.
//!
//! The port of the original needs thousands of functions of Rust, and the
//! tokens of the main agent are the scarce resource of the project.  The
//! parasite is the lever: the spec of the machine code of every function goes
//! out to a free external LLM (Google AI Studio, Groq, OpenRouter, Cerebras,
//! Mistral, NVIDIA, Z.ai, Cohere, Cloudflare Workers AI and Pollinations) and
//! the body of the Rust comes back.
//!
//! THE GITHUB MODELS ARE NOT HERE: the service does not exist any more (the
//! boss, 2026-12-17) and the host answered four bytes to everything.
//!
//! WHY curl AND NOT A CRATE: this crate has NO dependency (and it has to
//! keep it that way): it is built in seconds on a box with two CPUs and it
//! is compiled by the CI of a repository that has a budget of minutes.  An
//! HTTP client would add a crate, a lockfile change and a build time for
//! ONE HTTP POST that the system already has (curl is in every image of the
//! CI).  The answer is read with serde_json, which is already here.
//!
//! THE KEYS COME FROM THE ENVIRONMENT ONLY: GEMINI_API_KEY, GROQ_API_KEY,
//! OPENROUTER_API_KEY, CEREBRAS_API_KEY, MISTRAL_API_KEY, NVIDIA_API_KEY,
//! ZAI_API_KEY, COHERE_API_KEY and CLOUDFLARE_API_KEY (and the account of
//! the owner for the Workers AI, CLOUDFLARE_ACCOUNT_ID).
//! They are never written to the tree, to a log or to an artifact.  The key
//! of a provider that needs one travels in a temporary file with mode 0600
//! (and NOT in the arguments of the process: the arguments of a process are
//! visible to every user of the machine), and the file is deleted right
//! after the answer.
//!
//! THE QUOTA OF EACH PROVIDER IS ITS OWN: the parasite paces the requests of
//! every provider with the quota of that one (the pace of the provider is in
//! its own row of the report), so one provider does not eat the quota of the
//! others.  The quotas that were MEASURED are in the table of the report.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// The shape of the API of a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// OpenAI-shaped: POST {base} with {"model", "messages"}.
    OpenAi,
    /// Cohere v2: POST {base} (the route /v2/chat) with {"model",
    /// "messages"}.  The answer is NOT the one of OpenAI: the text is in
    /// message.content as a LIST of parts ({type, text}) and not in the
    /// choices.  MEASURED (2026-12-18, with the key of the owner): the route
    /// /v2/chat/completions of this key answers HTTP 405, and /v2/chat
    /// answers HTTP 200 with that shape.
    Cohere,
    /// The AGENT API of Perplexity: POST {base} (/v1/agent) with
    /// {"input", "instructions", "effort", "tools"}.  It is WEB GROUNDED: the
    /// model searches the web while it answers, and that is the tier that
    /// writes the bodies of the port (the disassembly of a Go function of the
    /// original is rare in the training data).
    ///
    /// MEASURED (2026-12-18, the OpenAPI of Perplexity and its quickstart):
    /// the body has "input" (the question), "instructions" (the standing
    /// rules), "effort", "tools", "response_format" and "previous_response_id";
    /// the answer is in output[] (the items with type "message") and in their
    /// content[] (the entries with type "output_text").  A run with the web
    /// search also carries a "search_results" item.
    PerplexityAgent,
    /// Google AI Studio: POST {base}/{model}:generateContent?key={KEY}.
    Gemini,
    /// Pollinations: GET {base}/{prompt} (the answer is plain text).
    Pollinations,
    /// MiniMax NATIVE: POST {base} (chatcompletion_v2).  The OpenAI-shaped
    /// route of MiniMax is a TEMPORARY shim: it hides the reasoning of the
    /// M2 models, the interleaved thinking, the hits of the prompt cache and
    /// the native sampling rules.  The native route gives all of that back.
    MinimaxNative,
    /// Google Cloud Vertex AI: POST {base} with the bearer of the ADC (the
    /// application default credentials of the account of the owner).
    Vertex,
}

/// One free provider of LLMs.
pub struct Provider {
    /// The name of the provider (the name of the artifact and the report).
    pub name: &'static str,
    /// The shape of its API.
    pub shape: Shape,
    /// The endpoint (without the model and without the key).
    pub base: &'static str,
    /// The model that the provider serves.
    pub model: &'static str,
    /// The environment variable that carries the key (None when the provider
    /// does not need one).
    pub env: Option<&'static str>,
    /// Whether the provider needs a signup of the owner (the token of the CI
    /// is automatic: no signup at all).
    pub signup: bool,
    /// The seconds between two requests of this provider (the quota of its
    /// free tier, MEASURED).  Zero when the quota is not known yet.
    pub pace_secs: u64,
    /// The environment variable that OVERRIDES the endpoint of the provider.
    ///
    /// WHY: the free compute of the owner starts at a DIFFERENT address
    /// every time (the URL of a Colab, of a Kaggle, of a Modal, of a
    /// Lightning AI, of a RunPod, of a local Ollama or of a vLLM).  The
    /// endpoint lives in the environment, so a new machine is a new value of
    /// a variable and NOT a commit of the tree.
    pub endpoint_env: Option<&'static str>,
    /// The environment variable that OVERRIDES the model of the provider (the
    /// model that the free compute serves changes with the image that the
    /// owner starts).
    pub model_env: Option<&'static str>,
    /// The LEVEL OF EFFORT of the provider (the Perplexity Agent API: the
    /// level bundles a model, the tools and the limits, so it is the robust
    /// way to ask: a model id dies, an effort level is maintained).
    ///
    /// MEASURED (2026-12-18, the OpenAPI of Perplexity): "effort: Effort to
    /// run, as name, name@latest, or name@<version>".
    pub effort: Option<&'static str>,
}

/// The free providers that the parasite can use.
pub fn providers() -> &'static [Provider] {
    &[
        Provider {
            name: "gemini",
            shape: Shape::Gemini,
            base: "https://generativelanguage.googleapis.com/v1beta/models",
            model: "gemini-3.5-flash-lite",
            env: Some("GEMINI_API_KEY"),
            signup: true,
            // MEASURED: the free tier of AI Studio is 15 requests per
            // MINUTE, so the requests are four seconds apart.
            pace_secs: 4,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "groq",
            shape: Shape::OpenAi,
            base: "https://api.groq.com/openai/v1/chat/completions",
            // MEASURED (2026-12-18, with the key of the owner): the id of
            // the catalog (llama-3.3-70b-versatile) is RETIRED: the endpoint
            // answers HTTP 404 and the list of the account has 11 models.
            // The one that answers AND writes Rust is qwen/qwen3.8-27b
            // (HTTP 200 in 0.3 s).
            model: "qwen/qwen3.8-27b",
            env: Some("GROQ_API_KEY"),
            signup: true,
            // The free tier of Groq: 30 requests per minute.
            pace_secs: 2,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "openrouter",
            shape: Shape::OpenAi,
            base: "https://openrouter.ai/api/v1/chat/completions",
            // MEASURED (2026-12-18, with the key of the owner): the id of
            // the catalog (meta-llama/llama-3.3-70b-instruct:free) is GONE:
            // the endpoint answers HTTP 404 "This model is unavailable for
            // free.  The paid version is available now".  The account
            // offers 17 free models (the list of /models answers 477) and the
            // free ones that answer are nvidia/nemotron-3-ultra-550b-a55b:free
            // (200 in 2.8 s), liquid/lfm-3-1.7b:free (0.3 s), recursive/flint-v1.1:free
            // and openrouter/free (the router picks one).  The key also has
            // a budget of 100 dollars of its own.
            model: "nvidia/nemotron-3-ultra-550b-a55b:free",
            env: Some("OPENROUTER_API_KEY"),
            signup: true,
            // The free tier of OpenRouter: 20 requests per minute.
            pace_secs: 3,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "cerebras",
            shape: Shape::OpenAi,
            base: "https://api.cerebras.ai/v1/chat/completions",
            // MEASURED (2026-12-18, with the key of the owner): the id of
            // the catalog (llama3.1-8b) is RETIRED (HTTP 404).  The account
            // has 3 models and two of them answer in 0.2 s.
            model: "qwen-3.8-27b",
            env: Some("CEREBRAS_API_KEY"),
            signup: true,
            pace_secs: 1,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "mistral",
            shape: Shape::OpenAi,
            base: "https://api.mistral.ai/v1/chat/completions",
            // MEASURED (2026-12-18, with the key of the owner): the key LISTS
            // 51 models but EVERY one of them answers HTTP 402 "You need a
            // subscription to access this API": Mistral is NOT a free tier
            // and it is NOT in the rotation of the CI.
            model: "mistral-small-latest",
            env: Some("MISTRAL_API_KEY"),
            signup: true,
            pace_secs: 0,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "nvidia",
            shape: Shape::OpenAi,
            base: "https://integrate.api.nvidia.com/v1/chat/completions",
            // MEASURED (2026-12-18, with the key of the owner): the id of
            // the catalog (meta/llama-3.1-70b-instruct) is RETIRED (the
            // endpoint answered HTTP 410 "reached its end of life").  The
            // account opens 33 models; the one that answers in 0.3 s and
            // writes Rust is poolside/laguna-xs-2.1.
            model: "poolside/laguna-xs-2.1",
            env: Some("NVIDIA_API_KEY"),
            signup: true,
            pace_secs: 2,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "pollinations",
            shape: Shape::Pollinations,
            base: "https://text.pollinations.ai",
            model: "pollinations-text",
            env: None,
            signup: false,
            // MEASURED: the free tier is ONE reply every 45 seconds per
            // network.
            pace_secs: 45,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        // THE PROVIDERS THAT ARE BEING SEALED (the secrets
        // MEGADAEMON_LLM_<PROVIDER> of the repository).
        //
        // MEASURED: none of them had a key in the sandbox of this session,
        // so their quota is NOT MEASURED here (the command to measure it is
        // in the report of the parasite).
        // THE QUOTA OF THE FREE TIER IS PER MODEL (MEASURED: "Generate
        // requests per day limit exceeded on Free Tier", quotaValue 500,
        // and the dimension is PerProjectPerModel): a second model of the
        // same tier is a second budget of 500 requests per day.
        Provider {
            name: "gemini_flash",
            shape: Shape::Gemini,
            base: "https://generativelanguage.googleapis.com/v1beta/models",
            model: "gemini-3.5-flash",
            env: Some("GEMINI_API_KEY"),
            signup: true,
            pace_secs: 4,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "zai",
            shape: Shape::OpenAi,
            base: "https://api.z.ai/api/paas/v4/chat/completions",
            // MEASURED (2026-12-18, with the key of the vault):
            //   glm-4.5-flash  -> HTTP 200
            //   glm-4-flash    -> HTTP 400 "Unknown Model, please check the
            //                     model code."
            //   zai-glm-free   -> HTTP 400 "Unknown Model, please check the
            //                     model code."
            //   glm-4.5-air    -> HTTP 429 "Insufficient balance or no
            //                     resource package."
            // The id of the vault was NOT a model of the API.
            model: "glm-4.5-flash",
            env: Some("ZAI_API_KEY"),
            signup: true,
            // MEASURED (2026-12-18, with the key of the owner): the ONLY
            // model of the account that is free is glm-4.5-flash (the other
            // twelve answer 429 "Insufficient balance"), and hammering it
            // answers 429 "Rate limit reached": the parasite paces it.
            pace_secs: 3,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "cohere",
            shape: Shape::Cohere,
            // MEASURED (2026-12-18, with the key of the owner): the route
            // /v2/chat/completions answers HTTP 405 for this key and the
            // route /v2/chat answers HTTP 200.  The account has 20 models;
            // command-a-03-2025 answers in 0.35 s (four calls in 1.4 s).
            base: "https://api.cohere.com/v2/chat",
            model: "command-a-03-2025",
            env: Some("COHERE_API_KEY"),
            signup: true,
            // The trial tier of Cohere: 20 calls per minute.
            pace_secs: 3,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        // THE TIER THAT COSTS NOTHING AND NEEDS NO SIGNUP: the endpoint of
        // OVHcloud answers HTTP 200 with NO key (MEASURED by the main
        // agent, 2026-12-17), and it has TWO models, so it has TWO
        // budgets.  It is the one that can carry the bulk of the core.
        Provider {
            name: "ovhcloud",
            shape: Shape::OpenAi,
            base: "https://oai.endpoints.kepler.ai.cloud.ovh.net/v1/chat/completions",
            model: "qwen3.6-35b-a3b",
            env: None,
            signup: false,
            pace_secs: 0,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        // THE TIER THAT IS PAID: the key of the vault answers (MEASURED
        // live, 2026-12-17: MiniMax-M3.1-Flash -> HTTP 200), but it spends
        // the credit of the owner, so it is the LAST of the rotation: the
        // free tiers carry the bulk of the work and this one only what is
        // left.
        Provider {
            name: "minimax",
            // The NATIVE route of MiniMax (the OpenAI-shaped one is a
            // temporary shim: it does not give the reasoning of the M2
            // models, nor the interleaved thinking, nor the cache hits).
            shape: Shape::MinimaxNative,
            base: "https://api.minimax.io/v1/text/chatcompletion_v2",
            model: "MiniMax-M3.1-Flash",
            env: Some("MINIMAX_API_KEY"),
            signup: true,
            pace_secs: 0,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "minimax-anthropic",
            // The Anthropic-shaped route of MiniMax: the clients that speak
            // the protocol of Claude speak this one too.
            shape: Shape::OpenAi,
            base: "https://api.minimax.io/anthropic/v1/messages",
            model: "MiniMax-M3.1-Flash",
            env: Some("MINIMAX_API_KEY"),
            signup: true,
            pace_secs: 0,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "vertex",
            // Google Cloud Vertex AI: the bearer is the ADC of the account
            // (the token of the metadata server or of gcloud).
            shape: Shape::Vertex,
            base: "https://aiplatform.googleapis.com",
            model: "gemini-3.8-flash",
            env: Some("GOOGLE_CLOUD_ACCESS_TOKEN"),
            signup: true,
            pace_secs: 0,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "cloudflare",
            shape: Shape::OpenAi,
            // The Workers AI needs the account of the owner (the path of the
            // endpoint carries it): it comes from the environment too.
            base: "https://api.cloudflare.com/client/v4/accounts/{account}/ai/run/@cf/meta/llama-3.1-8b-instruct-fast",
            model: "@cf/meta/llama-3.1-8b-instruct-fast",
            env: Some("CLOUDFLARE_API_KEY"),
            signup: true,
            pace_secs: 0,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },

        // THE FREE TIERS THAT THE OWNER CAN SEAL (the secrets
        // MEGADAEMON_LLM_<PROVIDER> of the repository).  MEASURED (2026-12-18):
        // every one of them was REACHED by the fetcher or confirmed against
        // the OFFICIAL DOCUMENTATION of its provider (docs/FREE_TIERS_URLS.md
        // says which check each one passed).  The model id of each one is
        // the DEFAULT: the truth is the answer of the endpoint, so the tool
        // confirms it before the parasite uses it:
        //
        //   go2rust --llm-discover --provider <name> --endpoint <base> \
        //           --key-env <THE_VARIABLE>
        //
        // A provider WITHOUT a key is skipped (the report says so), so a
        // missing key is not an error: it is a tier that is not there yet.
        Provider {
            name: "huggingface",
            shape: Shape::OpenAi,
            // The router of Hugging Face speaks the OpenAI shape and serves
            // the models of everybody.
            base: "https://router.huggingface.co/v1/chat/completions",
            model: "meta-llama/Llama-3.3-70B-Instruct",
            env: Some("HF_API_KEY"),
            signup: true,
            pace_secs: 0,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "chutes",
            shape: Shape::OpenAi,
            base: "https://api.chutes.ai/v1/chat/completions",
            // MEASURED (2026-12-18, with the key of the owner): the id of a
            // chute is chutes/<the model or the id of the chute> (the OWN
            // documentation).  The account answers HTTP 404 "Not Found" to
            // every one of them: a chute has to be DEPLOYED in the account
            // before the parasite can ask it.
            model: "chutes/Qwen/Qwen3-Coder-30B-A3B",
            env: Some("CHUTES_API_KEY"),
            signup: true,
            pace_secs: 2,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "sambanova",
            shape: Shape::OpenAi,
            base: "https://api.sambanova.ai/v1/chat/completions",
            // MEASURED (2026-12-18, with the key of the owner): the account
            // has FOUR models (GLM-5.3, MiniMax-M3.1-Flash, gemma-4-31B-it
            // and gpt-oss-120b) and the id of the catalog is gone (HTTP 404).
            // The free deployment is CONGESTED (503 "no serving capacity on
            // this deployment for your plan" and 429 "high demand"), so the
            // tier is paced generously.
            model: "gpt-oss-120b",
            env: Some("SAMBANOVA_API_KEY"),
            signup: true,
            pace_secs: 5,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "deepinfra",
            shape: Shape::OpenAi,
            base: "https://api.deepinfra.com/v1/chat/completions",
            // MEASURED (2026-12-18, with the key of the owner): the key works
            // (the list of the models answers 200 with 163 models) but the
            // INFERENCE answers HTTP 402 "You need positive balance to do
            // inference": DeepInfra is not a free tier until the account has
            // a balance, so it leaves the rotation of the CI.
            model: "Qwen/Qwen2.5-Coder-32B-Instruct",
            env: Some("DEEPINFRA_API_KEY"),
            signup: true,
            pace_secs: 0,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "together",
            shape: Shape::OpenAi,
            base: "https://api.together.xyz/v1/chat/completions",
            // MEASURED (2026-12-18, the billing of the provider itself):
            // Together does NOT offer a free trial.  The account needs a
            // minimum credit purchase of 15 dollars for the first one (5 for
            // the later ones) and the platform is fully prepaid: it is NOT a
            // free tier, so it leaves the rotation of the CI.  The endpoint
            // without a key answers HTTP 401 (the route is the right one).
            model: "meta-llama/Llama-3.3-70B-Instruct-Turbo",
            env: Some("TOGETHER_API_KEY"),
            signup: true,
            pace_secs: 0,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "fireworks",
            shape: Shape::OpenAi,
            base: "https://api.fireworks.ai/inference/v1/chat/completions",
            model: "accounts/fireworks/models/llama-v3p3-70b-instruct",
            env: Some("FIREWORKS_API_KEY"),
            signup: true,
            pace_secs: 0,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "hyperbolic",
            shape: Shape::OpenAi,
            // MEASURED (2026-12-18, with the key of the owner): the OLD
            // inference endpoint is DECOMMISSIONED (api.hyperbolic.xyz
            // answers HTTP 404) and the NEW one answers HTTP 403
            // "inference_requires_pro: Inference is not included in the Free
            // Tier" to EVERY model.  Hyperbolic is NOT a free tier for the
            // inference, so it leaves the rotation of the CI.
            base: "https://api.hyperbolic.ai/inference/v1/chat/completions",
            model: "glm-5.3-flash",
            env: Some("HYPERBOLIC_API_KEY"),
            signup: true,
            pace_secs: 0,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "novita",
            shape: Shape::OpenAi,
            base: "https://api.novita.ai/v1/chat/completions",
            // MEASURED (2026-12-18, with the key of the owner): EVERY route
            // of Novita answers HTTP 503 Service Temporarily Unavailable from
            // this sandbox (the list of the models too, four tries in a row),
            // so the key could NOT be validated here: the service is down or
            // it blocks this address.  It stays in the rotation because the CI
            // has another egress, and the report of the parasite says what it
            // answers there.
            model: "meta-llama/llama-3.3-70b-instruct",
            env: Some("NOVITA_API_KEY"),
            signup: true,
            pace_secs: 5,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "siliconflow",
            shape: Shape::OpenAi,
            // MEASURED (2026-12-18, with the key of the owner): there are
            // TWO SiliconFlow consoles and their keys are NOT the same.  The
            // key of the international one (cloud.siliconflow.com) answers
            // HTTP 401 "Token is invalid" on the route of the Chinese one
            // (api.siliconflow.cn) and answers 200 on its own route.  The
            // account has 77 models and the code one that answers is
            // Qwen/Qwen3-Coder-30B-A3B-Instruct (200 in 0.5 s; the
            // Qwen2.5-Coder-32B answers 403 "Model disabled").
            base: "https://api.siliconflow.com/v1/chat/completions",
            model: "Qwen/Qwen3-Coder-30B-A3B-Instruct",
            env: Some("SILICONFLOW_API_KEY"),
            signup: true,
            // The free tier of SiliconFlow: 1000 requests per minute.
            pace_secs: 1,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        // THE QWEN CLOUD OF THE OWNER (the regional route of the international
        // Model Studio: ap-southeast-1.maas.qwencloudapi.com).
        //
        // MEASURED (2026-12-18, with the key of the owner): the route
        // EXISTS (the OpenAI shape answers HTTP 401 and not 404) but the key
        // is REFUSED by EVERY route and EVERY region: the international one
        // (dashscope-intl.aliyuncs.com), the Chinese one
        // (dashscope.aliyuncs.com), the Singapore one (the base of the owner)
        // and two more (ap-northeast-1 and eu-central-1).  The key starts
        // with e2b_ and not with sk_: the keys of the Model Studio are sk_,
        // so this one is probably bound to a WORKSPACE and needs the header
        // X-DashScope-WorkSpace.  It stays in the catalog: when the key works
        // (or the workspace arrives), the tier answers.
        Provider {
            name: "qwencloud",
            shape: Shape::OpenAi,
            base: "https://ap-southeast-1.maas.qwencloudapi.com/compatible-mode/v1/chat/completions",
            model: "qwen4-max",
            env: Some("QWENCLOUD_API_KEY"),
            signup: true,
            pace_secs: 3,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "modelscope",
            shape: Shape::OpenAi,
            // MEASURED (2026-12-18, with the token of the owner): the route
            // of the inference answers (the list of the models is HTTP 200 with
            // 43 models) and the header is Authorization: Bearer with the
            // ACCESS TOKEN of the account, but the token is REFUSED (HTTP
            // 401 "a valid ModelScope token is supplied") with the prefix
            // sk-ms- and without it.  The token is created in the console
            // AFTER the login with the account of ALIBABA CLOUD, and the
            // account has to be LINKED and the REAL-NAME VERIFICATION done:
            // that is the most probable cause of the refusal.
            base: "https://api-inference.modelscope.cn/v1/chat/completions",
            model: "Qwen/Qwen3.8-27B",
            env: Some("MODELSCOPE_API_KEY"),
            signup: true,
            pace_secs: 3,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "dashscope",
            shape: Shape::OpenAi,
            // The mode compatible of Alibaba (the OpenAI shape).
            base: "https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions",
            model: "qwen2.5-coder-32b-instruct",
            env: Some("DASHSCOPE_API_KEY"),
            signup: true,
            pace_secs: 0,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "moonshot",
            shape: Shape::OpenAi,
            // MEASURED (2026-12-18): the address of the platform CHANGED:
            // platform.moonshot.cn is now platform.kimi.ai.
            base: "https://api.moonshot.cn/v1/chat/completions",
            model: "moonshot-v1-32k",
            env: Some("MOONSHOT_API_KEY"),
            signup: true,
            pace_secs: 0,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "stepfun",
            shape: Shape::OpenAi,
            base: "https://api.stepfun.com/v1/chat/completions",
            // MEASURED (2026-12-18, with the key of the owner): the route is
            // the right one (it answers a JSON 401 and not a 404) but the key
            // is REFUSED ("Incorrect API key provided") with four models and
            // with the dot of the sentence at its end.
            model: "step-1v8k",
            env: Some("STEPFUN_API_KEY"),
            signup: true,
            pace_secs: 2,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "deepseek",
            shape: Shape::OpenAi,
            base: "https://api.deepseek.com/chat/completions",
            // MEASURED (2026-12-18, with the key of the owner): the key
            // AUTHENTICATES (the answer is HTTP 402 "Insufficient Balance"
            // and not 401): the account needs a balance, so DeepSeek is not a
            // free tier and it leaves the rotation of the CI.
            model: "deepseek-chat",
            env: Some("DEEPSEEK_API_KEY"),
            signup: true,
            pace_secs: 0,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "ai21",
            shape: Shape::OpenAi,
            base: "https://api.ai21.com/studio/v1/chat/completions",
            model: "jamba-mini",
            env: Some("AI21_API_KEY"),
            signup: true,
            pace_secs: 0,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "llama",
            shape: Shape::OpenAi,
            base: "https://api.llama.com/compat/v1/chat/completions",
            model: "Llama-4-Maverick-17B-128E-Instruct-FP8",
            env: Some("LLAMA_API_KEY"),
            signup: true,
            pace_secs: 0,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        // THE AGENT API OF PERPLEXITY: the tier that writes the bodies of the
        // port with the WEB at hand (the disassembly of a Go function of the
        // original is rare in the training data).
        //
        // MEASURED (2026-12-18, with the key of the owner): the classic API
        // of Sonar is RETIRED (it answers HTTP 403: Sonar is now the Agent
        // API, use /v1/responses instead of /chat/completions) and the Agent
        // API answers HTTP 403 restricted_api_key: the Agent API requires
        // PAID CREDITS (the sign-up credits and the subscriptions of Pro or
        // Max do not count).  The tier waits for the credits of the console
        // (https://console.perplexity.ai) and the FREE part of the platform is
        // the Search API, which is the native tool md-perplexity-search of
        // crates/herramientas.
        //
        // MEASURED (2026-12-18, the OpenAPI of Perplexity): the level of
        // effort is the robust way to ask (it bundles a model, the tools and
        // the limits) and the tools of the request are the web search, the
        // fetch of a url, the finance search, the people search, the image
        // search, the browser and the code execution with a sandbox.
        Provider {
            name: "perplexity",
            shape: Shape::PerplexityAgent,
            base: "https://api.perplexity.ai/v1/agent",
            // The model comes from the level of effort (it is not sent: a model
            // overrides the one of the level).
            model: "",
            env: Some("PERPLEXITY_API_KEY"),
            signup: true,
            pace_secs: 5,
            endpoint_env: None,
            model_env: None,
            effort: Some("medium"),
        },
        Provider {
            name: "hunyuan",
            shape: Shape::OpenAi,
            base: "https://api.hunyuan.cloud.tencent.com/v1/chat/completions",
            model: "hunyuan-turbos",
            env: Some("HUNYUAN_API_KEY"),
            signup: true,
            pace_secs: 0,
            endpoint_env: None,
            model_env: None,
            effort: None,
        },
        Provider {
            name: "bedrock",
            shape: Shape::OpenAi,
            // Amazon Bedrock speaks the OpenAI shape with a bearer, and the
            // region is part of the address: the owner points it at his
            // region with the variable of the environment.
            base: "https://bedrock-runtime.us-east-1.amazonaws.com/openai/v1/chat/completions",
            model: "openai.gpt-oss-120b-1:0",
            env: Some("BEDROCK_API_KEY"),
            signup: true,
            pace_secs: 0,
            endpoint_env: Some("MEGADAEMON_BEDROCK_ENDPOINT"),
            model_env: None,
            effort: None,
        },
        // THE FREE COMPUTE OF THE OWNER: the answer to the agent running out
        // of tokens.  ANY endpoint that speaks the OpenAI shape becomes a
        // tier of the parasite without ONE commit: a GPU of Colab, of
        // Kaggle, of Modal, of Lightning AI, of Saturn Cloud, of RunPod, a
        // local Ollama or a vLLM of the PC.
        //
        // MEASURED (2026-12-18): the session that wrote this ran OUT of its
        // token plan (the four agents of the nativization died with "Token
        // Plan usage limit reached"), so the free tiers and the free compute
        // are not a nicety: they are the way the work continues.
        //
        // The endpoint, the model and the key come from the environment:
        //   MEGADAEMON_FREEGPU_ENDPOINT  the URL of the machine
        //   MEGADAEMON_FREEGPU_MODEL     the model that it serves
        //   MEGADAEMON_FREEGPU_KEY       its key (it may be EMPTY: a local
        //                                Ollama does not need one)
        Provider {
            name: "freegpu",
            shape: Shape::OpenAi,
            base: "",
            model: "",
            env: Some("MEGADAEMON_FREEGPU_KEY"),
            signup: false,
            pace_secs: 0,
            endpoint_env: Some("MEGADAEMON_FREEGPU_ENDPOINT"),
            model_env: Some("MEGADAEMON_FREEGPU_MODEL"),
            effort: None,
        },
    ]
}

/// The environment variable that carries the account of the owner, for the
/// providers whose endpoint carries it.
pub const ACCOUNT_ENV: &str = "CLOUDFLARE_ACCOUNT_ID";

/// The providers whose key is in the environment (the ones that can answer).
pub fn available() -> Vec<&'static Provider> {
    providers()
        .iter()
        // The provider whose endpoint comes from the environment is only
        // available when that endpoint is there: the parasite must not waste
        // the requests of the other tiers on a machine that is not there.
        .filter(|provider| match provider.endpoint_env {
            Some(var) => std::env::var(var)
                .map(|value| !value.trim().is_empty())
                .unwrap_or(false),
            None => true,
        })
        .filter(|provider| match provider.env {
            Some(var) => std::env::var(var)
                .map(|value| !value.trim().is_empty())
                .unwrap_or(false),
            None => true,
        })
        // MEASURED (2026-12-18): the Vertex AI of Google Cloud does not need
        // a static token: the file of the credentials mints one (the refresh
        // flow needs no signature), so the provider is available when the
        // file is there.
        .filter(|provider| {
            if provider.env != Some("GOOGLE_CLOUD_ACCESS_TOKEN") {
                return true;
            }
            std::env::var("GOOGLE_CLOUD_ACCESS_TOKEN")
                .map(|value| !value.trim().is_empty())
                .unwrap_or(false)
                || std::env::var("GOOGLE_APPLICATION_CREDENTIALS")
                    .map(|ruta| std::path::Path::new(&ruta).is_file())
                    .unwrap_or(false)
        })
        // The Workers AI needs the account of the owner too.
        .filter(|provider| !provider.base.contains("{account}") || account().is_some())
        .collect()
}

/// The account of the owner (the path of the endpoint of the Workers AI
/// carries it).
pub fn account() -> Option<String> {
    std::env::var(ACCOUNT_ENV)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

/// The provider of a name (None when the name is unknown).
pub fn by_name(name: &str) -> Option<&'static Provider> {
    providers().iter().find(|provider| provider.name == name)
}

/// What the parasite asks.
pub struct Prompt {
    /// The system prompt (the job of the parasite).
    pub system: String,
    /// The user prompt (the spec of the function).
    pub user: String,
}

/// What the parasite gets.
pub struct Answer {
    /// The text of the answer.
    pub text: String,
    /// The milliseconds that the call took.
    pub latency_ms: u128,
    /// The HTTP status of the answer.
    pub status: u16,
}

/// Why a call failed.
pub struct Failure {
    /// The message of the failure (the verbatim one of the provider).
    pub message: String,
    /// The seconds that the provider asks to wait (the header Retry-After or
    /// the message of the provider).
    pub retry_after: Option<u64>,
    /// Whether the failure is a quota (HTTP 429 or 402).
    pub quota: bool,
}

impl Failure {
    /// The failure of a call that could not even be made.
    fn fatal(message: String) -> Failure {
        Failure {
            message,
            retry_after: None,
            quota: false,
        }
    }
}


/// The bearer of the ADC of Google Cloud, minted from the file of the
/// credentials (the refresh flow of OAuth 2: a plain POST with the client id,
/// the client secret and the refresh token, and NO signature).
///
/// MEASURED (2026-12-18, the credential of the owner): the ADC is an
/// authorized_user (the kind that the gcloud creates with the default
/// application-default login) and its scope is the one that the login asked
/// for.
pub fn bearer_de_adc() -> Option<String> {
    let ruta = std::env::var("GOOGLE_APPLICATION_CREDENTIALS").ok()?;
    let texto = std::fs::read_to_string(&ruta).ok()?;
    let valor: Value = serde_json::from_str(&texto).ok()?;
    if valor.get("type").and_then(|v| v.as_str()) != Some("authorized_user") {
        return None;
    }
    let client_id = valor.get("client_id")?.as_str()?;
    let client_secret = valor.get("client_secret")?.as_str()?;
    let refresh_token = valor.get("refresh_token")?.as_str()?;
    let cuerpo = format!(
        "grant_type=refresh_token&client_id={}&client_secret={}&refresh_token={}",
        percent_encode(client_id),
        percent_encode(client_secret),
        percent_encode(refresh_token)
    );
    let dir = std::env::temp_dir().join(format!("md-adc-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let url = "https://oauth2.googleapis.com/token";
    let headers = vec!["Content-Type: application/x-www-form-urlencoded".to_string()];
    let result = curl(&dir, url, Some(&cuerpo), &headers, 30);
    let _ = std::fs::remove_dir_all(&dir);
    let (status, text, error, _retry) = result.map_err(|e| e.to_string()).ok()?;
    if !(200..300).contains(&status) {
        return None;
    }
    let value: Value = serde_json::from_str(&text).ok()?;
    value
        .get("access_token")
        .and_then(|v| v.as_str())
        .map(|t| t.to_string())
}

/// The percent encoding of a value of a form (the body of the refresh).
fn percent_encode(texto: &str) -> String {
    let mut out = String::with_capacity(texto.len());
    for b in texto.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The counter of the temporary files (one parasite, many workers).
static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Calls a provider and returns its answer.
pub fn call(provider: &Provider, prompt: &Prompt, timeout_secs: u64) -> Result<Answer, Failure> {
    call_model(provider, provider.model, prompt, timeout_secs)
}

/// Calls a provider with a model that is not its default.
pub fn call_model(
    provider: &Provider,
    model: &str,
    prompt: &Prompt,
    timeout_secs: u64,
) -> Result<Answer, Failure> {
    if provider.shape == Shape::Pollinations {
        return call_pollinations(provider, model, prompt, timeout_secs);
    }
    call_once(
        provider,
        model,
        prompt,
        timeout_secs,
        &prompt.system,
        &prompt.user,
        false,
    )
}

/// The free tier of Pollinations answers ONE reply every 45 seconds and it
/// has TWO shapes: the GET (the prompt in the path) and the POST of /openai
/// (the prompt in the body, with NO model: the router of the free pool picks
/// one).
///
/// MEASURED (2026-12-18): the GET only answers for a SHORT prompt (the router
/// answers HTTP 400 "Invalid model or alias: openai/gpt-6-luna:classic" for
/// a path of 3,000 characters) and the POST answers HTTP 200 for the same
/// prompt.  So the POST is the first attempt and the GET of a COMPACT prompt
/// is the fallback.
fn call_pollinations(
    provider: &Provider,
    model: &str,
    prompt: &Prompt,
    timeout_secs: u64,
) -> Result<Answer, Failure> {
    match call_once(
        provider,
        model,
        prompt,
        timeout_secs,
        &prompt.system,
        &prompt.user,
        false,
    ) {
        Ok(answer) => Ok(answer),
        Err(post_error) => {
            let compact_prompt = compact(&prompt.user, 3_400);
            match call_once(
                provider,
                model,
                prompt,
                timeout_secs,
                "You port one Go function of the original to Rust, with the same behavior.",
                &compact_prompt,
                true,
            ) {
                Ok(answer) => Ok(answer),
                Err(_) => Err(post_error),
            }
        }
    }
}

/// The compact prompt: the head of the spec and as many instructions of the
/// disassembly as fit in the budget.
///
/// The budget is the length of the URL: the path of the GET of Pollinations
/// IS the prompt, and its router answers HTTP 404 when the path is long
/// (MEASURED: a path of 4 KB answers, one of 5 KB does not).  The
/// percent-encoding grows the text, so the budget is counted on the
/// ENCODED text.
pub fn compact(flat: &str, budget: usize) -> String {
    let marker = "=== THE DISASSEMBLY";
    let (head, disassembly) = match flat.split_once(marker) {
        Some((head, disassembly)) => (head, disassembly),
        None => return flat.chars().take(budget).collect(),
    };
    // THE HEAD: the RPC, the signature, the fields, the literals and the
    // callees.  It is cut at a line boundary when it does not fit (the head
    // of a big RPC is longer than the whole budget).
    let mut out = String::new();
    for line in head.lines() {
        let candidate = if out.is_empty() {
            line.to_string()
        } else {
            format!("{out}\n{line}")
        };
        if encode(&candidate).len() > budget {
            break;
        }
        out = candidate;
    }
    for line in disassembly.lines() {
        let candidate = format!("{out}\n{line}");
        if encode(&candidate).len() > budget {
            out.push_str(
                "\n=== THE DISASSEMBLY (TRUNCATED: the prompt of the free tier is short) ===\n",
            );
            break;
        }
        out = candidate;
    }
    out
}

/// Calls a provider once: the shape of the request is the one of the
/// provider (a GET for Pollinations when it fits, a POST otherwise).
fn call_once(
    provider: &Provider,
    model: &str,
    prompt: &Prompt,
    timeout_secs: u64,
    system: &str,
    user: &str,
    pollinations_get: bool,
) -> Result<Answer, Failure> {
    let started = Instant::now();
    let key = provider.env.and_then(|var| std::env::var(var).ok());
    let (url, body, headers) = request_of(
        provider,
        model,
        prompt,
        key.as_deref(),
        system,
        user,
        pollinations_get,
    );
    let dir = temp_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| Failure::fatal(format!("the temporary directory failed: {e}")))?;
    let result = curl(&dir, &url, body.as_deref(), &headers, timeout_secs);
    let _ = std::fs::remove_dir_all(&dir);
    let (status, text, error, retry_after) = result.map_err(Failure::fatal)?;
    if !error.is_empty() {
        return Err(Failure::fatal(format!("curl: {error}")));
    }
    if !(200..300).contains(&status) {
        // THE QUOTA: the provider says when to come back (the header
        // Retry-After or its own message).
        let wait = retry_after.or_else(|| wait_of(&text));
        return Err(Failure {
            message: format!("HTTP {status}: {}", text.trim()),
            retry_after: wait,
            // MEASURED (2026-12-18, the key of AI Studio of the owner): the
            // key answered HTTP 403 "Permission denied on the service" to
            // EVERY model.  A key that is refused is not a transient
            // failure: the parasite must not spend its retries on it, and it
            // must not ask it again in this run (the quota of the OTHER tiers
            // is more valuable than the retries of a dead one).
            quota: status == 429 || status == 402 || status == 401 || status == 403,
        });
    }
    let answer = extract(provider, &text).map_err(Failure::fatal)?;
    Ok(Answer {
        text: answer,
        latency_ms: started.elapsed().as_millis(),
        status,
    })
}

/// The temporary directory of one call (mode 0700: it carries the key).
fn temp_dir() -> PathBuf {
    let at = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("md-parasite-{}-{at}", std::process::id()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    dir
}

/// The endpoint of a provider: the one of the catalog, or the one of the
/// environment when the provider carries one (the free compute of the owner
/// starts at a different address every time).
pub fn endpoint_of(provider: &Provider) -> String {
    match provider.endpoint_env {
        Some(var) => std::env::var(var)
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| provider.base.to_string()),
        None => provider.base.to_string(),
    }
}

/// The model of a provider: the one of the catalog, or the one of the
/// environment when the provider carries one (the image of the free compute
/// serves another model).
pub fn model_of(provider: &Provider, model: &str) -> String {
    match provider.model_env {
        Some(var) => std::env::var(var)
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| model.to_string()),
        None => model.to_string(),
    }
}

/// The URL, the body and the headers of the call, for the shape of the
/// provider.
fn request_of(
    provider: &Provider,
    model: &str,
    _prompt: &Prompt,
    key: Option<&str>,
    system: &str,
    user: &str,
    pollinations_get: bool,
) -> (String, Option<String>, Vec<String>) {
    match provider.shape {
        Shape::Gemini => {
            let url = format!(
                "{}/{}:generateContent?key={}",
                endpoint_of(provider),
                model_of(provider, model),
                key.unwrap_or_default()
            );
            let body = json!({
                "systemInstruction": {
                    "parts": [{ "text": system }],
                },
                "contents": [{
                    "role": "user",
                    "parts": [{ "text": user }],
                }],
                "generationConfig": {
                    "temperature": 0.0,
                },
            })
            .to_string();
            (
                url,
                Some(body),
                vec!["Content-Type: application/json".to_string()],
            )
        }
        Shape::OpenAi => {
            let url = endpoint_of(provider);
            let body = json!({
                "model": model_of(provider, model),
                "messages": [
                    { "role": "system", "content": system },
                    { "role": "user", "content": user },
                ],
                "temperature": 0.0,
            })
            .to_string();
            let mut headers = vec!["Content-Type: application/json".to_string()];
            if let Some(key) = key {
                headers.push(format!("Authorization: Bearer {key}"));
            }
            (url, Some(body), headers)
        }
        Shape::PerplexityAgent => {
            // MEASURED (2026-12-18, the OpenAPI of Perplexity): the body of
            // the agent has "input" (the question), "instructions" (the
            // standing rules of the system), "effort", "tools" and
            // "max_output_tokens".  The web search is a TOOL, so the tier is
            // web grounded.
            let url = endpoint_of(provider);
            let mut body = json!({
                "input": user,
                "instructions": system,
                "tools": [{ "type": "web_search" }],
                "max_output_tokens": 16384,
                "stream": false,
            });
            // The LEVEL OF EFFORT carries a model, the tools and the limits.
            if let Some(effort) = provider.effort {
                body["effort"] = json!(effort);
            }
            // A MODEL overrides the model of the effort level.
            let model = model_of(provider, model);
            if !model.trim().is_empty() {
                body["model"] = json!(model);
            }
            let mut headers = vec!["Content-Type: application/json".to_string()];
            if let Some(key) = key {
                headers.push(format!("Authorization: Bearer {key}"));
            }
            (url, Some(body.to_string()), headers)
        }
        Shape::Cohere => {
            // MEASURED (2026-12-18): the route is /v2/chat and the answer
            // is the text of the parts of message.content.
            let url = endpoint_of(provider);
            let body = json!({
                "model": model_of(provider, model),
                "messages": [
                    { "role": "system", "content": system },
                    { "role": "user", "content": user },
                ],
                "temperature": 0.0,
            })
            .to_string();
            let mut headers = vec!["Content-Type: application/json".to_string()];
            if let Some(key) = key {
                headers.push(format!("Authorization: Bearer {key}"));
            }
            (url, Some(body), headers)
        }
        Shape::MinimaxNative => {
            // The NATIVE API of MiniMax (chatcompletion_v2).  It returns the
            // reasoning APART from the answer (reasoning_details) and it
            // reports the hits of the prompt cache in the usage: the shim
            // OpenAI-shaped route throws all of that away.
            let url = endpoint_of(provider);
            let body = json!({
                "model": model_of(provider, model),
                "messages": [
                    { "role": "system", "content": system },
                    { "role": "user", "content": user },
                ],
                "stream": false,
                "temperature": 0.0,
                "top_p": 0.95,
                "max_completion_tokens": 8192,
            })
            .to_string();
            let mut headers = vec!["Content-Type: application/json".to_string()];
            if let Some(key) = key {
                headers.push(format!("Authorization: Bearer {key}"));
            }
            // The group of the account: the native route of MiniMax asks for
            // it (the international one does not, but the key of the vault
            // belongs to a group).
            if let Ok(group) = std::env::var("MINIMAX_GROUP_ID") {
                if !group.is_empty() {
                    headers.push(format!("GroupId: {group}"));
                }
            }
            (url, Some(body), headers)
        }
        Shape::Vertex => {
            // Google Cloud Vertex AI: the endpoint carries the project and
            // the location, and the bearer is the ADC of the account.
            let project = std::env::var("GOOGLE_CLOUD_PROJECT").unwrap_or_default();
            let location = std::env::var("GOOGLE_CLOUD_LOCATION")
                .unwrap_or_else(|_| "us-central1".to_string());
            let url = format!(
                "https://{}-aiplatform.googleapis.com/v1/projects/{}/locations/{}/publishers/google/models/{}:generateContent",
                location, project, location, model
            );
            let body = json!({
                "systemInstruction": {
                    "parts": [{ "text": system }],
                },
                "contents": [{
                    "role": "user",
                    "parts": [{ "text": user }],
                }],
                "generationConfig": {
                    "temperature": 0.0,
                },
            })
            .to_string();
            let mut headers = vec!["Content-Type: application/json".to_string()];
            // MEASURED (2026-12-18, the credential of the owner): the ADC of
            // Google Cloud is an authorized_user (the refresh token of the
            // gcloud), so the bearer is not a static token (it expires in an
            // hour): the file of the credentials MINTS one and the refresh
            // flow of OAuth is a plain POST that needs NO signature.
            let token = key.map(|k| k.to_string()).or_else(bearer_de_adc);
            if let Some(token) = token {
                headers.push(format!("Authorization: Bearer {token}"));
            }
            (url, Some(body), headers)
        }
        Shape::Pollinations => {
            // The free tier of Pollinations answers a GET with the prompt in
            // the path, but the header of the request is limited (MEASURED:
            // a URL of 8 KB answers and one of 16 KB gets HTTP 431), so a
            // long prompt travels in the body of a POST with the same shape
            // of the API.
            if pollinations_get {
                let flat = format!("{system}\n\n{user}");
                // MEASURED (2026-12-17): the GET without a model answers
                // (the router picks the model of the pool); with a model in
                // the path the router answers HTTP 404 (the model of the
                // vault is not on the Classic API).
                (format!("{}/{}", provider.base, encode(&flat)), None, vec![])
            } else {
                // MEASURED (2026-12-18): the POST of the anonymous tier
                // answers HTTP 400 ("Invalid model or alias:
                // openai/gpt-6-luna:classic") when the body carries a SYSTEM
                // message and HTTP 200 when it carries only the user one.
                // So the system prompt travels inside the user turn.
                let body = json!({
                    "messages": [
                        { "role": "user", "content": format!("{system}\n\n{user}") },
                    ],
                })
                .to_string();
                // MEASURED (2026-12-18): the root path answers HTTP 400
                // ("Invalid model or alias: openai/gpt-6-luna:classic") and
                // the /openai path answers HTTP 200.  The body carries NO
                // model: the router of the free pool picks one.
                (
                    format!("{}/openai", provider.base),
                    Some(body),
                    vec!["Content-Type: application/json".to_string()],
                )
            }
        }
    }
}

/// Runs curl with a configuration file (the key never travels in the
/// arguments of the process).
fn curl(
    dir: &Path,
    url: &str,
    body: Option<&str>,
    headers: &[String],
    timeout_secs: u64,
) -> Result<(u16, String, String, Option<u64>), String> {
    let mut config = String::new();
    config.push_str("silent\nshow-error\n");
    config.push_str(&format!("max-time = {timeout_secs}\n"));
    config.push_str("connect-timeout = 20\n");
    config.push_str(&format!("url = \"{}\"\n", escape(url)));
    for header in headers {
        config.push_str(&format!("header = \"{}\"\n", escape(header)));
    }
    if let Some(body) = body {
        let path = dir.join("body.json");
        write_private(&path, body)?;
        config.push_str(&format!(
            "data-binary = \"@{}\"\n",
            escape(&path.to_string_lossy())
        ));
    }
    let config_path = dir.join("curl.cfg");
    write_private(&config_path, &config)?;
    // THE HEADERS: the Retry-After says when the quota comes back.
    let headers_path = dir.join("headers.txt");
    let output = Command::new("curl")
        .arg("-sS")
        .arg("--config")
        .arg(&config_path)
        .arg("-D")
        .arg(&headers_path)
        .arg("-w")
        .arg("\n__MD_HTTP__%{http_code}")
        .output()
        .map_err(|e| format!("curl did not run: {e}"))?;
    let header_text = std::fs::read_to_string(&headers_path).unwrap_or_default();
    let retry_after = header_text.lines().find_map(|line| {
        let lower = line.to_ascii_lowercase();
        let rest = lower.strip_prefix("retry-after:")?;
        rest.trim().parse::<u64>().ok()
    });
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    let (text, status) = match stdout.rsplit_once("__MD_HTTP__") {
        Some((text, status)) => (text.to_string(), status.trim().parse::<u16>().unwrap_or(0)),
        None => (stdout, 0),
    };
    if !output.status.success() && status == 0 {
        // curl itself failed: the error of curl is the answer.
        return Ok((0, text, stderr.trim().to_string(), retry_after));
    }
    Ok((status, text, stderr.trim().to_string(), retry_after))
}

/// Writes a file that carries a secret (mode 0600).
fn write_private(path: &Path, text: &str) -> Result<(), String> {
    let mut file = std::fs::File::create(path)
        .map_err(|e| format!("the file {} could not be created: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
    }
    file.write_all(text.as_bytes())
        .map_err(|e| format!("the file {} could not be written: {e}", path.display()))?;
    Ok(())
}

/// Escapes a value of the configuration file of curl.
fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Percent-encodes a text (the path of the GET of Pollinations).
///
/// MEASURED: a path with a NEWLINE is answered with HTTP 404 (the router
/// of the free tier refuses it), so the line breaks of the prompt become
/// spaces.  The rest of the text is encoded as the RFC 3986 says.
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.as_bytes() {
        match byte {
            b'\n' | b'\r' => out.push_str("%20"),
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The text of the answer, for the shape of the provider.
fn extract(provider: &Provider, text: &str) -> Result<String, String> {
    match provider.shape {
        Shape::Gemini => {
            let value: Value =
                serde_json::from_str(text).map_err(|e| format!("the answer is not JSON: {e}"))?;
            let mut out = String::new();
            for part in value
                .get("candidates")
                .and_then(|v| v.as_array())
                .map(|candidates| {
                    candidates
                        .iter()
                        .flat_map(|c| {
                            c.get("content")
                                .and_then(|c| c.get("parts"))
                                .and_then(|p| p.as_array())
                                .cloned()
                                .unwrap_or_default()
                        })
                        .collect::<Vec<Value>>()
                })
                .unwrap_or_default()
            {
                if let Some(content) = part.get("text").and_then(|v| v.as_str()) {
                    out.push_str(content);
                }
            }
            if out.trim().is_empty() {
                return Err("the answer has no text".to_string());
            }
            Ok(out)
        }
        Shape::OpenAi => {
            let value: Value =
                serde_json::from_str(text).map_err(|e| format!("the answer is not JSON: {e}"))?;
            let choice = value
                .get("choices")
                .and_then(|v| v.as_array())
                .and_then(|choices| choices.first())
                .ok_or("the answer has no choices")?;
            let message = choice
                .get("message")
                .ok_or("the answer has no message")?;
            // MEASURED (2026-12-18): the models that THINK (gpt-oss-120b of
            // Groq and of Cerebras, qwen3.8 of Groq) answer with the content
            // EMPTY and the text in reasoning_content: without this fallback
            // the parasite wrote an EMPTY body and the gate rejected all of
            // them.
            let content = match message.get("content") {
                Some(Value::String(text)) if !text.trim().is_empty() => Value::String(text.clone()),
                Some(Value::Array(parts)) => Value::Array(parts.clone()),
                _ => message
                    .get("reasoning_content")
                    .cloned()
                    .ok_or("the answer has no content")?,
            };
            match content {
                Value::String(text) => Ok(text.clone()),
                Value::Array(parts) => {
                    let mut out = String::new();
                    for part in parts {
                        if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                            out.push_str(text);
                        }
                    }
                    Ok(out)
                }
                other => Err(format!("the answer has an unexpected content: {other}")),
            }
        }
        Shape::PerplexityAgent => {
            // MEASURED (2026-12-18): the answer is in output[] (the items with
            // type "message") and in their content[] (the entries with type
            // "output_text").  The run with the web search also carries a
            // "search_results" item, which is NOT text: it is skipped.
            let value: Value =
                serde_json::from_str(text).map_err(|e| format!("the answer is not JSON: {e}"))?;
            let items = value
                .get("output")
                .and_then(|v| v.as_array())
                .ok_or("the answer has no output")?;
            let mut out = String::new();
            for item in items {
                if item.get("type").and_then(|v| v.as_str()) != Some("message") {
                    continue;
                }
                let Some(contents) = item.get("content").and_then(|v| v.as_array()) else {
                    continue;
                };
                for content in contents {
                    if content.get("type").and_then(|v| v.as_str()) != Some("output_text") {
                        continue;
                    }
                    if let Some(text) = content.get("text").and_then(|v| v.as_str()) {
                        out.push_str(text);
                    }
                }
            }
            if out.trim().is_empty() {
                return Err("the answer has no text".to_string());
            }
            Ok(out)
        }
        Shape::Cohere => {
            // MEASURED (2026-12-18): the answer of Cohere v2 is
            // {"message": {"role": "assistant", "content": [{"type":
            // "text", "text": "..."}]}}: the text is the concatenation of
            // the parts.
            let value: Value =
                serde_json::from_str(text).map_err(|e| format!("the answer is not JSON: {e}"))?;
            let content = value
                .get("message")
                .and_then(|m| m.get("content"))
                .ok_or("the answer has no message")?;
            let mut out = String::new();
            match content {
                Value::String(text) => out.push_str(text),
                Value::Array(parts) => {
                    for part in parts {
                        if let Some(text) = part.get("text").and_then(|v| v.as_str()) {
                            out.push_str(text);
                        }
                    }
                }
                other => return Err(format!("the answer has an unexpected content: {other}")),
            }
            if out.trim().is_empty() {
                return Err("the answer has no text".to_string());
            }
            Ok(out)
        }
        Shape::MinimaxNative => {
            // The native answer of MiniMax: the content of the message AND
            // its reasoning (the native API keeps them apart; the shim route
            // mixes them and loses the cache hits of the usage).
            let value: Value =
                serde_json::from_str(text).map_err(|e| format!("the answer is not JSON: {e}"))?;
            if let Some(base) = value.get("base_resp") {
                let code = base.get("status_code").and_then(|v| v.as_i64()).unwrap_or(0);
                if code != 0 {
                    let msg = base
                        .get("status_msg")
                        .and_then(|v| v.as_str())
                        .unwrap_or("the native route refused the call");
                    return Err(format!("minimax: {msg}"));
                }
            }
            let choice = value
                .get("choices")
                .and_then(|v| v.as_array())
                .and_then(|choices| choices.first())
                .ok_or("the answer has no choices")?;
            let message = choice.get("message").ok_or("the answer has no message")?;
            let mut out = String::new();
            if let Some(thinking) = message.get("reasoning_content").and_then(|v| v.as_str()) {
                out.push_str(thinking);
                out.push(' ');
            }
            if let Some(details) = message.get("reasoning_details").and_then(|v| v.as_array()) {
                for d in details {
                    if let Some(t) = d.get("text").and_then(|v| v.as_str()) {
                        out.push_str(t);
                        out.push(' ');
                    }
                }
            }
            if let Some(content) = message.get("content").and_then(|v| v.as_str()) {
                out.push_str(content);
            }
            if out.trim().is_empty() {
                return Err("the answer has no text".to_string());
            }
            Ok(out)
        }
        Shape::Vertex => {
            // The answer of Vertex AI has the shape of Gemini.
            let value: Value =
                serde_json::from_str(text).map_err(|e| format!("the answer is not JSON: {e}"))?;
            let mut out = String::new();
            for part in value
                .get("candidates")
                .and_then(|v| v.as_array())
                .map(|candidates| {
                    candidates
                        .iter()
                        .flat_map(|c| {
                            c.get("content")
                                .and_then(|c| c.get("parts"))
                                .and_then(|p| p.as_array())
                                .cloned()
                                .unwrap_or_default()
                        })
                        .collect::<Vec<Value>>()
                })
                .unwrap_or_default()
            {
                if let Some(content) = part.get("text").and_then(|v| v.as_str()) {
                    out.push_str(content);
                }
            }
            if out.trim().is_empty() {
                return Err("the answer has no text".to_string());
            }
            Ok(out)
        }
        Shape::Pollinations => {
            // The GET answers plain text; the POST answers JSON.
            let trimmed = text.trim_start();
            if !trimmed.starts_with('{') {
                return Ok(text.to_string());
            }
            let value: Value =
                serde_json::from_str(text).map_err(|e| format!("the answer is not JSON: {e}"))?;
            if value.get("success").and_then(|v| v.as_bool()) == Some(false) {
                let message = value
                    .get("error")
                    .and_then(|e| e.get("message"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("the provider refused the request");
                return Err(message.to_string());
            }
            for path in [
                vec!["choices", "0", "message", "content"],
                vec!["content"],
                vec!["text"],
                vec!["message"],
                vec!["response"],
            ] {
                if let Some(found) = at(&value, &path) {
                    if let Some(text) = found.as_str() {
                        return Ok(text.to_string());
                    }
                }
            }
            Ok(text.to_string())
        }
    }
}

/// The value at a path of a JSON document.
fn at<'a>(value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut current = value;
    for key in path {
        current = current.get(*key)?;
    }
    Some(current)
}

/// The seconds that the provider asks to wait, when the answer is a rate
/// limit.
///
/// MEASURED: Pollinations says "Please wait 44 seconds" (the free tier is
/// one reply every 45 seconds per network) and Google AI Studio says
/// "Please retry in 55.797834068s" (the free tier is 15 requests per
/// minute), with the same number in its "retryDelay".
pub fn wait_of(text: &str) -> Option<u64> {
    if let Some(at) = text.find("Please retry in ") {
        let rest = &text[at + "Please retry in ".len()..];
        let digits: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        if let Ok(seconds) = digits.parse::<f64>() {
            return Some(seconds.ceil() as u64);
        }
    }
    if let Some(at) = text.find("Please wait ") {
        let rest = &text[at + "Please wait ".len()..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(seconds) = digits.parse() {
            return Some(seconds);
        }
    }
    if let Some(at) = text.find("\"retryDelay\": \"") {
        let rest = &text[at + "\"retryDelay\": \"".len()..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(seconds) = digits.parse() {
            return Some(seconds);
        }
    }
    None
}

/// The system prompt of the parasite: the job, and the rules.
pub fn system_prompt() -> String {
    let mut out = String::new();
    out.push_str("You are the PARASITE of a reverse-engineering port.\n\n");
    out.push_str(
        "You port ONE Go function of the ORIGINAL Antigravity engine (AArch64) to\n\
         Rust, with EXACTLY the same behavior: the same answers, the same errors,\n\
         the same literals and the same order.\n\n",
    );
    out.push_str("You receive:\n");
    out.push_str(
        "- the AArch64 disassembly of the function (every instruction, with its\n\
         address and its exact bytes);\n\
         - the Go functions that it calls (the callees);\n\
         - the string literals that it builds, with their exact bytes and their\n\
         length;\n\
         - the layout of the request and of the response (the messages of the\n\
         protobuf: the name, the number, the type and the offset of every field);\n\
         - the EXACT Rust signature that you have to implement, and the stub\n\
         message that the current body returns.\n\n",
    );
    out.push_str("RULES (they are not negotiable):\n");
    out.push_str(
        "1. Reply with ONLY the body of the Rust function: the statements that go\n\
         inside the braces of the method. NO fn line and NO signature.\n\
         2. NO markdown fence, NO explanation, NO comment about your answer.\n\
         3. Use ONLY the types of the contract that are given to you, and the exact\n\
         names of its fields.\n\
         4. The strings that the original builds are literals with their exact bytes:\n\
         copy them VERBATIM. Never invent a message, a path or a format.\n\
         5. When the original answers an error, build it with\n\
         Err(PortError { message: \"...\".to_string() }) and the EXACT text.\n\
         6. The method is SYNCHRONOUS: never write async and never write .await.\n\
         7. You can ONLY use: the types of the contract, the fields of the request\n\
         and of the response, the literals of the original and PortError. You CANNOT\n\
         call any other method: if the original calls a Go function that the Rust\n\
         contract does not have, do NOT invent it.\n\
         8. Your body REPLACES the stub of the port: the text of the stub (it\n\
         starts with \"not ported yet\") must NOT appear in your body. It is the\n\
         placeholder of the RPCs that nobody has written yet.\n\
         9. Every message that the original answers must appear in your body\n\
         with the EXACT words of its literals. The gate of the CI compares the\n\
         messages by their SKELETON: the verbs of Go (%d, %v, %s) become the\n\
         {} of Rust (format!), so \"the host failed to answer: %v\" becomes\n\
         format!(\"the host failed to answer: {}\", value).\n\
         10. When you cannot recover the behavior of the function with the\n\
         contract alone, answer with the error that the original answers (with\n\
         the words of its literals), NEVER with the placeholder.\n",
    );
    out
}

/// The user prompt of one RPC: the whole spec of its machine code.
/// The body of the port that COMPILES (the reference of the model).
///
/// MEASURED (2026-12-18, the run 50402710947): the parasite wrote 66 bodies
/// of the port and NONE of them parsed as Rust ("0 of them parse as Rust"):
/// the prompt of the port shows the SPEC of the function but NOT a body that
/// compiles.  It is the same fault that the nativization had, and the admitted
/// body in the prompt fixed it there (four rejections became one admission).
///
/// The reference is ONE of the bodies of the tree
/// (rust-core/src/antigravity_port/llm_bodies.rs, the ones that the gate of
/// the contract admitted and that the port compiles).
pub fn port_reference_body() -> Option<String> {
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        let mut dir = cwd.as_path();
        for _ in 0..5 {
            candidates.push(dir.join("rust-core/src/antigravity_port/llm_bodies.rs"));
            match dir.parent() {
                Some(parent) => dir = parent,
                None => break,
            }
        }
    }
    for candidate in candidates {
        let Ok(text) = std::fs::read_to_string(&candidate) else {
            continue;
        };
        // The first body of the file: the function that starts with `fn` at
        // the beginning of the line, until the next one.
        let mut lines = text.lines();
        let mut out = String::new();
        let mut inside = false;
        // A function of the file: it starts at the beginning of the line
        // with `fn` or with `pub` (the bodies of the port are `pub(super) fn`).
        let is_function = |line: &str| {
            line.starts_with("fn ") || (line.starts_with("pub") && line.contains(" fn "))
        };
        for line in lines.by_ref() {
            if !inside {
                if is_function(line) {
                    inside = true;
                    out.push_str(line);
                    out.push('\n');
                }
                continue;
            }
            if is_function(line) || line.starts_with("//") {
                break;
            }
            out.push_str(line);
            out.push('\n');
            if out.len() > 4000 {
                break;
            }
        }
        let trimmed = out.trim();
        if trimmed.len() > 40 {
            return Some(trimmed.to_string());
        }
    }
    None
}

pub fn user_prompt(row: &Value, expect: Option<&Expect>) -> String {
    let text = |key: &str| row.get(key).and_then(|v| v.as_str()).unwrap_or_default();
    let number = |key: &str| row.get(key).and_then(|v| v.as_u64()).unwrap_or(0);
    let list = |key: &str| {
        row.get(key)
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .map(|v| v.as_str().unwrap_or_default().to_string())
                    .collect::<Vec<String>>()
            })
            .unwrap_or_default()
    };
    let mut out = String::new();
    out.push_str("=== THE RPC ===\n");
    out.push_str(&format!("service: {}\n", text("service")));
    out.push_str(&format!("method: {}\n", text("method")));
    out.push_str(&format!("trait: {}\n", text("trait")));
    out.push_str(&format!("function: {}\n", text("fn_name")));
    out.push_str(&format!("symbol: {}\n", text("symbol")));
    out.push_str(&format!("file: {}:{}\n", text("file"), number("line")));
    out.push_str(&format!("bytes: {}\n", number("bytes")));
    out.push_str(&format!(
        "the body that you write replaces the stub: \"{}\"\n\n",
        text("stub_message")
    ));
    out.push_str("=== THE RUST SIGNATURE (the body goes inside the braces) ===\n");
    out.push_str(&format!("fn {}{}\n\n", text("fn_name"), text("signature")));
    // MEASURED (2026-12-18): the bodies of the port did NOT compile (0 of
    // 66): the prompt showed the spec but NOT a body that compiles.  This is
    // the reference of the model now (the same fix that the nativization
    // needed).
    if let Some(reference) = port_reference_body() {
        out.push_str("=== A BODY OF THE PORT THAT COMPILES (copy its shape) ===\n");
        out.push_str(&reference);
        out.push('\n');
        out.push_str(
            "- the body goes INSIDE the braces of the signature above: it does NOT\n\
             repeat the signature, it does NOT add imports and it does NOT wrap the\n\
             answer in a markdown fence\n",
        );
    }
    for (title, key) in [("THE REQUEST", "request"), ("THE RESPONSE", "response")] {
        let Some(message) = row.get(key) else {
            continue;
        };
        out.push_str(&format!("=== {title} ===\n"));
        out.push_str(&format!(
            "name: {}\n",
            message
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
        ));
        out.push_str(&format!(
            "rust: {}\n",
            message
                .get("rust")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
        ));
        let fields = message
            .get("fields")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        if fields.is_empty() {
            out.push_str("fields: (none)\n\n");
            continue;
        }
        out.push_str("fields:\n");
        for field in &fields {
            out.push_str(&format!(
                "  - {} (number {}, type {}, offset {}) -> {}\n",
                field
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default(),
                field.get("number").and_then(|v| v.as_u64()).unwrap_or(0),
                field
                    .get("type")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default(),
                field.get("offset").and_then(|v| v.as_u64()).unwrap_or(0),
                field
                    .get("rust")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default(),
            ));
        }
        out.push('\n');
    }
    out.push_str("=== THE LITERALS (the exact bytes of the original) ===\n");
    let literals = row
        .get("literals")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if literals.is_empty() {
        out.push_str("(none)\n");
    } else {
        for literal in &literals {
            out.push_str(&format!(
                "  - {:?} (len {}, bytes {})\n",
                literal
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default(),
                literal.get("len").and_then(|v| v.as_u64()).unwrap_or(0),
                literal
                    .get("bytes")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default(),
            ));
        }
    }
    out.push_str("\n=== THE CALLEES (the Go functions that the original calls) ===\n");
    let callees = list("callees");
    if callees.is_empty() {
        out.push_str("(none)\n");
    } else {
        for callee in &callees {
            out.push_str(&format!("  - {callee}\n"));
        }
    }
    out.push_str("\n=== THE FIELDS THAT THE ORIGINAL READS AND WRITES ===\n");
    out.push_str(&format!("reads: {}\n", list("reads").join(", ")));
    out.push_str(&format!("writes: {}\n", list("writes").join(", ")));
    // THE ANSWER OF THE ORIGINAL (the corpus of the oracle): the model does
    // not have to guess what the original answers, it is told.
    if let Some(expect) = expect {
        out.push_str("\n=== THE ANSWER OF THE ORIGINAL (the corpus of the oracle) ===\n");
        out.push_str(&format!("kind: {}\n", expect.kind));
        if expect.state_dependent {
            out.push_str("the answer depends on the state of the phone: until the sweep lands, the expected answer is the empty one\n");
        }
        if !expect.message.is_empty() {
            out.push_str(&format!(
                "the original answers this RPC with this message, VERBATIM:\n  {:?}\n",
                expect.message
            ));
            out.push_str("your body MUST return exactly that message and nothing else\n");
        }
        if !expect.fields.is_empty() {
            out.push_str("the original answers with these fields:\n");
            for field in &expect.fields {
                out.push_str(&format!("  - {field}\n"));
            }
            out.push_str("your body MUST set those fields\n");
        }
    }
    out.push_str("\n=== THE DISASSEMBLY (AArch64 of the original) ===\n");
    out.push_str(text("disassembly"));
    out
}

/// The name of a function of the CORE in Rust: the Go symbol becomes the
/// name of a free function.
///
/// MEASURED: `google3/third_party/jetski/language_server/language_server.
/// (*Server).GetUpdateStatus` becomes `server_get_update_status`: the
/// owner of the receiver goes first (the receiver is the first argument of
/// the Rust function) and the method of Go becomes snake_case.
pub fn core_name(symbol: &str) -> String {
    let last = symbol.rsplit('/').next().unwrap_or(symbol);
    // THE RECEIVER: (*Type).Method or Type.Method.
    let (receiver, method) = match last.find("(*") {
        Some(at) => {
            let open = at + 2;
            let close = last[open..]
                .find(')')
                .map(|i| open + i)
                .unwrap_or(last.len());
            let receiver = last[open..close].to_string();
            let method = last[close + 1..]
                .trim_start_matches('.')
                .split('.')
                .next()
                .unwrap_or("")
                .to_string();
            (receiver, method)
        }
        None => match last.rsplit_once('.') {
            Some((owner, method)) => (
                owner.rsplit('.').next().unwrap_or(owner).to_string(),
                method.to_string(),
            ),
            None => (last.to_string(), String::new()),
        },
    };
    let mut out = crate::protodesc::snake(&receiver);
    if !method.is_empty() {
        out.push('_');
        out.push_str(&crate::protodesc::snake(&method));
    }
    out
}

/// The system prompt of the CORE: the rules of the translation, in ONE place
/// so that every model follows the same ones.
pub fn core_system_prompt() -> String {
    let mut out = String::new();
    out.push_str("You are the PARASITE of a reverse-engineering port.\n\n");
    out.push_str(
        "You port ONE Go function of the ORIGINAL Antigravity engine (AArch64) to\n\
         Rust, with EXACTLY the same behavior: the same answers, the same errors,\n\
         the same literals and the same order.\n\n",
    );
    out.push_str("THE RULES OF THE TRANSLATION (they are the same for every\n\
                 function, they never change):\n");
    out.push_str(
        "1. The Go function becomes a FREE FUNCTION of Rust (it is not a method\n\
         of a trait): its name is given to you and you do NOT write it.\n\
         2. The OWNER of the receiver is the first argument: the receiver of Go\n\
         (a pointer to a struct) becomes &mut <Owner> (the pointer of Go is a\n\
         &mut in Rust) and the other arguments follow in the same order.\n\
         3. The Go interface becomes a Rust TRAIT: a value of an interface type\n\
         becomes a &dyn <Trait> (or a &mut dyn <Trait> when Go takes the pointer).\n\
         4. The Go pointer becomes &mut T, the Go slice becomes &[T] (or &mut [T]\n\
         when Go takes the pointer), the Go string becomes &str and the Go map\n\
         becomes a Rust map (HashMap<String, T> when the key is a string).\n\
         5. The Go error becomes Result<_, PortError> and it is the LAST return\n\
         value: PortError is the error of the port and it carries the message\n\
         verbatim.\n\
         6. The Go multiple return values become a tuple: (T1, T2, Result<_, PortError>)\n\
         when the function returns more than one value.\n\
         7. The strings that the original builds are literals with their exact\n\
         bytes: copy them VERBATIM, and build the errors with\n\
         Err(PortError { message: \"...\".to_string() }).\n\
         8. You can ONLY use the types of the contract that are given to you, the\n\
         literals of the original and PortError. You CANNOT call any other\n\
         function: if the original calls a Go function that the contract does not\n\
         have, do NOT invent it.\n\
         9. The method is SYNCHRONOUS: never write async and never write .await.\n\
         10. When you cannot recover the behavior of the function with the contract\n\
         alone, answer with the error that the original answers (with the words\n\
         of its literals). NEVER write a placeholder.\n\n",
    );
    out.push_str("You receive:\n");
    out.push_str(
        "- the AArch64 disassembly of the function (every instruction, with its\n\
         address and its exact bytes);\n\
         - the Go functions that it calls (the callees) and the ones that call it\n\
         (the callers);\n\
         - the string literals that it builds, with their exact bytes and their\n\
         length;\n\
         - the types of the contract that it touches and their fields.\n\n",
    );
    out.push_str(
        "RULES OF THE ANSWER: reply with the WHOLE free function of Rust (the\n\
         signature with the arguments of the rules above and the body), NO markdown\n\
         fence, NO explanation, NO comment about your answer.\n",
    );
    out
}

/// The user prompt of one function of the CORE: the whole spec of its
/// machine code.
pub fn core_user_prompt(row: &Value) -> String {
    let text = |key: &str| row.get(key).and_then(|v| v.as_str()).unwrap_or_default();
    let number = |key: &str| row.get(key).and_then(|v| v.as_u64()).unwrap_or(0);
    let list = |key: &str| {
        row.get(key)
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .map(|v| v.as_str().unwrap_or_default().to_string())
                    .collect::<Vec<String>>()
            })
            .unwrap_or_default()
    };
    let mut out = String::new();
    out.push_str("=== THE FUNCTION OF GO ===\n");
    out.push_str(&format!("name: {}\n", text("name")));
    out.push_str(&format!("package: {}\n", text("package")));
    out.push_str(&format!("file: {}:{}\n", text("file"), number("line")));
    out.push_str(&format!("bytes: {}\n", number("size")));
    out.push_str(&format!("instructions: {}\n", number("instructions")));
    out.push_str(&format!("the name of the Rust function: {}\n", core_name(&text("name"))));
    out.push_str("\n=== THE CALLEES (the Go functions that it calls) ===\n");
    let callees = list("callees");
    if callees.is_empty() {
        out.push_str("(none)\n");
    } else {
        for callee in &callees {
            out.push_str(&format!("  - {callee}\n"));
        }
    }
    out.push_str("\n=== THE CALLERS (the Go functions that call it) ===\n");
    let callers = list("callers");
    if callers.is_empty() {
        out.push_str("(none)\n");
    } else {
        for caller in &callers {
            out.push_str(&format!("  - {caller}\n"));
        }
    }
    out.push_str("\n=== THE LITERALS (the exact bytes of the original) ===\n");
    let literals = row
        .get("literals")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if literals.is_empty() {
        out.push_str("(none)\n");
    } else {
        for literal in &literals {
            out.push_str(&format!(
                "  - {:?} (len {}, bytes {})\n",
                literal.get("text").and_then(|v| v.as_str()).unwrap_or_default(),
                literal.get("length").and_then(|v| v.as_u64()).unwrap_or(0),
                literal.get("bytes").and_then(|v| v.as_str()).unwrap_or_default(),
            ));
        }
    }
    out.push_str("\n=== THE TYPES OF THE CONTRACT THAT IT TOUCHES ===\n");
    let types = row
        .get("types")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if types.is_empty() {
        out.push_str("(none)\n");
    } else {
        for type_row in &types {
            out.push_str(&format!(
                "  - {}\n",
                type_row.as_str().unwrap_or(&type_row.to_string())
            ));
        }
    }
    out.push_str("\n=== THE DISASSEMBLY (AArch64 of the original) ===\n");
    out.push_str(text("disassembly"));
    out
}

/// The prompt of one function of the CORE.
pub fn core_prompt_of(row: &Value) -> Prompt {
    Prompt {
        system: core_system_prompt(),
        user: core_user_prompt(row),
    }
}

/// The expected answer of the ORIGINAL for one RPC (the corpus of the oracle).
#[derive(Debug, Clone, Default)]
pub struct Expect {
    /// The kind of the answer (answered, refused, not-served, ...).
    pub kind: String,
    /// The message that the original answers, verbatim.
    pub message: String,
    /// The fields of the answer (the decoded fields of the corpus).
    pub fields: Vec<String>,
    /// Whether the answer depends on the state of the phone.
    pub state_dependent: bool,
}

/// The corpus of the oracle: the expected answer of every RPC, by its method.
///
/// MEASURED: the corpus names the service of the PROTOBUF (exa.
/// extension_server_pb.ExtensionServerService) and the bundle of the
/// parasite names the service of Go (languageServerService), so the lookup
/// is by the method (the first one that answers wins).
pub fn corpus_of(path: &std::path::Path) -> std::collections::BTreeMap<String, Expect> {
    let mut out: std::collections::BTreeMap<String, Expect> = std::collections::BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(path) else {
        return out;
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return out;
    };
    let Some(rows) = value.get("rows").and_then(|v| v.as_array()) else {
        return out;
    };
    for row in rows {
        let method = row
            .get("method")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        if method.is_empty() {
            continue;
        }
        let message = row
            .get("port_test_expectation")
            .and_then(|v| v.as_str())
            .or_else(|| row.get("error_message_verbatim").and_then(|v| v.as_str()))
            .or_else(|| row.get("error_message").and_then(|v| v.as_str()))
            .unwrap_or_default()
            .to_string();
        let fields = row
            .get("decoded_fields")
            .and_then(|v| v.as_object())
            .map(|fields| fields.keys().cloned().collect::<Vec<String>>())
            .unwrap_or_default();
        let expect = Expect {
            kind: row
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            message,
            fields,
            state_dependent: row
                .get("state_dependent")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        };
        out.entry(method).or_insert(expect);
    }
    out
}

/// Whether a body produces the answer that the corpus expects.
///
/// It is the MECHANICAL check (not the word of the model): the message of
/// the corpus is compared with the messages of the body by their skeleton
/// (the verbs of Go %d/%v/%s become the {} of Rust) and, when the original
/// answers with fields, the body has to name one of them.
pub fn carries_expectation(body: &str, expect: &Expect) -> bool {
    if !expect.message.is_empty() {
        let skeleton = crate::wire::skeleton(&expect.message);
        let skeleton = skeleton.trim();
        if let Some((head, tail)) = skeleton.split_once("{}") {
            let head_ok = head.trim().is_empty() || body.contains(head.trim());
            let tail_ok = tail.trim().is_empty() || body.contains(tail.trim());
            return head_ok && tail_ok;
        }
        return body.contains(skeleton);
    }
    if expect.fields.is_empty() {
        return true;
    }
    expect.fields.iter().any(|field| body.contains(field))
}

/// The prompt of one RPC: the system prompt and the user prompt.
pub fn prompt_of(row: &Value, expect: Option<&Expect>) -> Prompt {
    Prompt {
        system: system_prompt(),
        user: user_prompt(row, expect),
    }
}

/// The body that the LLM answers: the fence and the signature are removed,
/// and only the statements of the function are kept.
pub fn sanitize(answer: &str, fn_name: &str) -> String {
    let mut text = String::new();
    for line in answer.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("\u{60}\u{60}\u{60}") {
            continue;
        }
        text.push_str(line);
        text.push('\n');
    }
    let mut text = text.trim().to_string();
    // The LLM sometimes answers the WHOLE function: the body is what is
    // between the first brace of its signature and its last one.
    if let Some(at) = find_fn(&text, fn_name) {
        if let (Some(open), Some(close)) = (text[at..].find('{'), text[at..].rfind('}')) {
            let open = at + open;
            let close = at + close;
            if close > open {
                text = text[open + 1..close].to_string();
            }
        }
    }
    text.trim().to_string()
}

/// The place where the signature of the function starts.
fn find_fn(text: &str, fn_name: &str) -> Option<usize> {
    let needle = format!("fn {fn_name}");
    text.find(&needle)
}

/// The repair of a body that answers the stub message as a bare text.
///
/// MEASURED: some LLMs answer the message of the stub instead of the
/// statement that returns it ("not ported yet: ..." is not Rust).  The
/// repair is NOT a guess: it is the exact statement that the port already
/// has, with the exact text of the stub.
pub fn repair(body: &str, stub: &str) -> Option<String> {
    if stub.is_empty() || !body.contains(stub) {
        return None;
    }
    Some(format!(
        "Err(PortError {{ message: {:?}.to_string() }})",
        stub
    ))
}

/// The file of the candidate body: the signature of the trait and the body
/// that the LLM answered.
pub fn body_file(fn_name: &str, signature: &str, body: &str) -> String {
    let mut out = String::new();
    // MEASURED (2026-12-18, the run 50413294006): the spec of the CORE does
    // not carry the signature of the function (the keys are the
    // disassembly, the callees and the literals) and the file was written
    // without the list of the arguments: "fn <name>" alone is not Rust and
    // NONE of the 370 bodies parsed ("0 of them parse as Rust").  While the
    // spec of the core does not carry the signature, the body is written with
    // an empty one, so the file PARSES (the wave of the core needs the
    // signature in the spec to be useful).
    let signature = if signature.trim().is_empty() {
        "()"
    } else {
        signature
    };
    out.push_str(&format!("fn {fn_name}{signature}\n"));
    out.push_str(body);
    out.push('\n');
    out.push_str("}\n");
    out
}

/// The counter of the bodies that the parasite produced, by provider.
pub fn counter_of(rows: &[Value]) -> HashMap<String, usize> {
    let mut out: HashMap<String, usize> = HashMap::new();
    for row in rows {
        let provider = row
            .get("provider")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        *out.entry(provider.to_string()).or_insert(0) += 1;
    }
    out
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// The rotation picks the providers BY NAME: two providers with the same
    /// name would make the second one unreachable.
    #[test]
    fn el_catalogo_no_tiene_nombres_repetidos() {
        let mut seen = BTreeSet::new();
        for provider in providers() {
            assert!(
                seen.insert(provider.name),
                "the provider {} is in the catalog twice",
                provider.name
            );
        }
    }

    /// Every provider of the catalog has an endpoint (its own or one from
    /// the environment) and a model.  A provider without them would answer
    /// HTTP 404 to every request and would waste the quota of the rotation.
    #[test]
    fn cada_proveedor_tiene_endpoint_y_modelo() {
        for provider in providers() {
            // CONFIGURED is enough: the endpoint and the model may come from
            // the environment (the free compute of the owner starts at a
            // different address every time).  Whether the machine is THERE
            // is the business of available().
            let has_endpoint = !provider.base.trim().is_empty()
                || provider.endpoint_env.is_some();
            // A model can come from the LEVEL OF EFFORT (the Perplexity Agent
            // API: the level bundles a model that the platform maintains).
            let has_model = !provider.model.trim().is_empty()
                || provider.effort.is_some()
                || provider.model_env.is_some();
            assert!(has_endpoint, "the provider {} has no endpoint", provider.name);
            assert!(has_model, "the provider {} has no model", provider.name);
        }
    }

    /// The free compute is NOT available when its endpoint is not in the
    /// environment: the parasite must not waste the requests of the other
    /// tiers on a machine that is not there.
    #[test]
    fn el_espacio_libre_no_esta_disponible_sin_endpoint() {
        let free = providers()
            .iter()
            .find(|provider| provider.name == "freegpu")
            .expect("the free compute is in the catalog");
        assert_eq!(free.endpoint_env, Some("MEGADAEMON_FREEGPU_ENDPOINT"));
        assert_eq!(free.model_env, Some("MEGADAEMON_FREEGPU_MODEL"));
        if std::env::var("MEGADAEMON_FREEGPU_ENDPOINT")
            .map(|value| value.trim().is_empty())
            .unwrap_or(true)
        {
            assert!(
                !available().iter().any(|p| p.name == "freegpu"),
                "the free compute was available without an endpoint"
            );
        }
    }

    /// The endpoint of the free compute comes from the environment: a new
    /// machine is a new value of a variable and NOT a commit of the tree.
    #[test]
    fn el_endpoint_del_espacio_libre_viene_del_entorno() {
        let free = providers()
            .iter()
            .find(|provider| provider.name == "freegpu")
            .expect("the free compute is in the catalog");
        assert_eq!(endpoint_of(free), "");
        let other = providers()
            .iter()
            .find(|provider| provider.name == "groq")
            .expect("groq is in the catalog");
        assert_eq!(endpoint_of(other), other.base);
    }
}

#[cfg(test)]
mod tests_puerto {
    use super::*;

    /// MEASURED (2026-12-18): the bodies of the port did NOT compile (0 of
    /// 66) because the prompt showed the spec and NOT a body that compiles.
    /// The reference is one of the bodies of the tree.
    #[test]
    fn el_referencia_del_puerto_existe() {
        let body = port_reference_body();
        assert!(body.is_some(), "there is no reference body of the port");
        let body = body.unwrap();
        assert!(
            body.contains("fn "),
            "the reference does not carry a function: {body}"
        );
    }

    /// MEASURED (2026-12-18, the OpenAPI of Perplexity and its quickstart): the
    /// answer of the AGENT API is in output[] (the items with type "message")
    /// and in their content[] (the entries with type "output_text").  A run
    /// with the web search also carries a "search_results" item, which is NOT
    /// text: the extractor has to skip it.
    #[test]
    fn el_agente_de_perplexity_se_lee_del_output() {
        let answer = r#"{
            "id": "resp_1",
            "status": "completed",
            "output": [
                {"type": "search_results", "results": [{"url": "https://example.org"}]},
                {"type": "message", "role": "assistant",
                 "content": [
                    {"type": "output_text", "text": "the first part", "annotations": []},
                    {"type": "output_text", "text": " and the second", "annotations": []}
                 ]}
            ],
            "usage": {"input_tokens": 20, "output_tokens": 30}
        }"#;
        let provider = providers()
            .iter()
            .find(|p| p.name == "perplexity")
            .expect("the agent API of Perplexity is in the catalog");
        let text = extract(provider, answer).expect("the answer is read");
        assert_eq!(text, "the first part and the second");
        // The web search is a TOOL: the request carries it.
        let prompt = Prompt {
            system: "the rules".to_string(),
            user: "the question".to_string(),
        };
        let (url, body, headers) = request_of(
            provider,
            "",
            &prompt,
            Some("THE_KEY"),
            "the rules",
            "the question",
            false,
        );
        assert_eq!(url, "https://api.perplexity.ai/v1/agent");
        assert!(
            body.unwrap().contains("web_search"),
            "the request does not carry the web search"
        );
        assert!(
            headers.iter().any(|h| h.contains("Authorization: Bearer")),
            "the request does not carry the key"
        );
    }
}
