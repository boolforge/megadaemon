//! El catalogo de proveedores: una sola fuente de verdad, con su clave y su
//! resolucion por modelo.
//!
//! # ORIGEN (puerto directo, MIT OR Apache-2.0)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `jeremychone/rust-genai` | `src/adapter/adapter_kind.rs` | `AdapterKind / adapter_kind_str_maps / from_model / from_model_namespace` |
//!
//! La atribucion esta en `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
//! # QUE SE TRASPLANTA (la idea, no el fichero)
//!
//! 1. **Un enum es la fuente unica de verdad del catalogo.** El texto que se
//!    muestra y la clave con la que se guarda salen de la MISMA tabla que las
//!    variantes, asi que no pueden desincronizarse: la vuelta (clave ->
//!    proveedor) es exacta por construccion.
//! 2. **El namespace MANDA sobre el nombre del modelo.** `proveedor::modelo`
//!    fuerza el proveedor; sin namespace, el prefijo del nombre decide.
//! 3. **El fallo es explicito y el respaldo es uno solo.** Un modelo que no se
//!    reconoce no se guarda como "desconocido": cae en el proveedor local
//!    (`ollama`), que es el unico que siempre puede responder.
//! 4. **Los endpoints propios se numeran** (`genai_1`, `genai_2`...) y no
//!    ensucian el catalogo: el usuario registra el suyo sin tocar el enum.
//!
//! # ADAPTACIONES (por que no es una copia)
//!
//! * sin `derive_more` ni macro de enum: el mapa es una tabla `const`
//!   escrita a mano (el daemon no depende de macros de terceros);
//! * `ModelName::split_as_namespace_and_name` -> un `split_once` propio;
//! * los 40 adaptadores del upstream se reducen a los que el daemon conoce;
//! * los nombres van en espanol.

/// Un proveedor del catalogo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KindProveedor {
    /// OpenAI Chat Completions (y todo lo compatible con OpenAI).
    OpenAI,
    /// La API de Responses de OpenAI.
    OpenAIRespuestas,
    /// Gemini con su protocolo nativo.
    Gemini,
    /// La API de Interactions de Gemini.
    GeminiIx,
    /// El protocolo nativo de Anthropic.
    Anthropico,
    /// xAI.
    Xai,
    /// Groq.
    Groq,
    /// DeepSeek.
    DeepSeek,
    /// Mistral.
    Mistral,
    /// ZAI (GLM).
    Zai,
    /// Alibaba / Qwen.
    Alibaba,
    /// Qwen Cloud internacional.
    QwenCloud,
    /// Moonshot.
    Moonshot,
    /// minimax.
    MiniMax,
    /// Cohere.
    Cohere,
    /// Baidu.
    Baidu,
    /// Ollama en local.
    Ollama,
    /// Ollama Cloud.
    OllamaNube,
    /// Google Vertex AI.
    Vertex,
    /// GitHub Models (Copilot).
    GithubCopilot,
    /// OpenRouter.
    OpenRouter,
    /// Atlas Cloud.
    AtlasCloud,
    /// Requesty.
    Requesty,
    /// API Route.
    ApiRoute,
    /// Heabsy.
    Heabsy,
    /// Runcrate.
    Runcrate,
    /// CloudGPU.
    CloudGpu,
    /// cheapaimodel.
    Cheapaimodel,
    /// Standard Compute.
    StandardCompute,
    /// UberLLM.
    UberLlm,
    /// LLMTR.
    Llmtr,
    /// Morse.
    Morse,
    /// Un endpoint propio configurado por el usuario (`genai_1`...).
    Personalizado(u8),
}

/// El catalogo: cada proveedor con su texto y su clave.
///
/// Es la fuente unica: el texto, la clave y la vuelta salen de aqui.
const MAPA: &[(KindProveedor, &str, &str)] = &[
    (KindProveedor::OpenAI, "OpenAI", "openai"),
    (
        KindProveedor::OpenAIRespuestas,
        "OpenAI Responses",
        "openai_resp",
    ),
    (KindProveedor::Gemini, "Gemini", "gemini"),
    (KindProveedor::GeminiIx, "Gemini Interactions", "gemini_ix"),
    (KindProveedor::Anthropico, "Anthropic", "anthropic"),
    (KindProveedor::Xai, "xAI", "xai"),
    (KindProveedor::Groq, "Groq", "groq"),
    (KindProveedor::DeepSeek, "DeepSeek", "deepseek"),
    (KindProveedor::Mistral, "Mistral", "mistral"),
    (KindProveedor::Zai, "ZAI", "zai"),
    (KindProveedor::Alibaba, "Alibaba", "aliyun"),
    (KindProveedor::QwenCloud, "Qwen Cloud", "qwen_cloud"),
    (KindProveedor::Moonshot, "Moonshot", "moonshot"),
    (KindProveedor::MiniMax, "minimax", "minimax"),
    (KindProveedor::Cohere, "Cohere", "cohere"),
    (KindProveedor::Baidu, "Baidu", "baidu"),
    (KindProveedor::Ollama, "Ollama", "ollama"),
    (KindProveedor::OllamaNube, "Ollama Cloud", "ollama_cloud"),
    (KindProveedor::Vertex, "Vertex", "vertex"),
    (
        KindProveedor::GithubCopilot,
        "GitHub Copilot",
        "github_copilot",
    ),
    (KindProveedor::OpenRouter, "OpenRouter", "open_router"),
    (KindProveedor::AtlasCloud, "Atlas Cloud", "atlascloud"),
    (KindProveedor::Requesty, "Requesty", "requesty"),
    (KindProveedor::ApiRoute, "API Route", "api_route"),
    (KindProveedor::Heabsy, "Heabsy", "heabsy"),
    (KindProveedor::Runcrate, "Runcrate", "runcrate"),
    (KindProveedor::CloudGpu, "CloudGPU", "cloudgpu"),
    (KindProveedor::Cheapaimodel, "cheapaimodel", "cheapaimodel"),
    (
        KindProveedor::StandardCompute,
        "Standard Compute",
        "standardcompute",
    ),
    (KindProveedor::UberLlm, "UberLLM", "uberllm"),
    (KindProveedor::Llmtr, "LLMTR", "llmtr"),
    (KindProveedor::Morse, "Morse", "morse"),
];

/// El proveedor al que cae un modelo que no se reconoce.
///
/// Es el unico que siempre puede responder (esta en local), asi que un
/// nombre desconocido no se guarda como "desconocido": se guarda como local.
pub const RESPALDO: KindProveedor = KindProveedor::Ollama;

impl KindProveedor {
    /// Todos los proveedores del catalogo (los propios no: se numeran).
    pub fn todos() -> impl Iterator<Item = KindProveedor> {
        MAPA.iter().map(|(k, _, _)| *k)
    }

    /// El texto que se muestra.
    #[must_use]
    pub fn como_texto(self) -> String {
        match self {
            Self::Personalizado(n) => format!("genai_{n}"),
            otro => MAPA
                .iter()
                .find(|(k, _, _)| *k == otro)
                .map_or_else(|| "desconocido".to_string(), |(_, t, _)| (*t).to_string()),
        }
    }

    /// La clave con la que se guarda en configuracion.
    #[must_use]
    pub fn como_clave(self) -> String {
        match self {
            Self::Personalizado(n) => format!("genai_{n}"),
            otro => MAPA
                .iter()
                .find(|(k, _, _)| *k == otro)
                .map_or_else(String::new, |(_, _, c)| (*c).to_string()),
        }
    }

    /// La vuelta: de clave a proveedor.
    #[must_use]
    pub fn desde_clave(clave: &str) -> Option<Self> {
        let clave = clave.trim().to_ascii_lowercase();
        if let Some((k, _, _)) = MAPA.iter().find(|(_, _, c)| *c == clave) {
            return Some(*k);
        }
        // Los endpoints propios: genai_1, genai_2...
        let numero = clave.strip_prefix("genai_")?;
        let n: u8 = numero.parse().ok()?;
        Some(Self::Personalizado(n))
    }

    /// Divide `proveedor::modelo` en sus dos partes.
    ///
    /// `None` si no hay namespace o si alguna de las dos partes esta vacia.
    #[must_use]
    pub fn divide_namespace(modelo: &str) -> Option<(&str, &str)> {
        let (namespace, nombre) = modelo.split_once("::")?;
        if namespace.is_empty() || nombre.is_empty() {
            return None;
        }
        Some((namespace, nombre))
    }

    /// El proveedor que pide un namespace concreto.
    #[must_use]
    pub fn desde_namespace(namespace: &str) -> Option<Self> {
        Self::desde_clave(namespace)
    }

    /// El proveedor de un modelo.
    ///
    /// Primero el namespace (si lo hay, MANDA), luego el prefijo del nombre y,
    /// si no se reconoce, el proveedor local.
    #[must_use]
    pub fn desde_modelo(modelo: &str) -> Self {
        if let Some((namespace, _)) = Self::divide_namespace(modelo) {
            if let Some(kind) = Self::desde_namespace(namespace) {
                return kind;
            }
        }
        Self::por_prefijo(modelo).unwrap_or(RESPALDO)
    }

    /// El proveedor segun el prefijo del nombre del modelo.
    #[must_use]
    pub fn por_prefijo(modelo: &str) -> Option<Self> {
        let m = modelo.to_ascii_lowercase();
        if m.starts_with("gpt-oss") {
            return Some(Self::Ollama);
        }
        if m.starts_with("o1")
            || m.starts_with("o3")
            || m.starts_with("o4")
            || m.starts_with("chatgpt")
            || m.starts_with("codex")
            || (m.starts_with("gpt") && !m.starts_with("gpt-oss"))
            || m.starts_with("text-embedding")
        {
            return Some(Self::OpenAI);
        }
        if m.starts_with("gemini-4") {
            return Some(Self::GeminiIx);
        }
        if m.starts_with("gemini") {
            return Some(Self::Gemini);
        }
        if m.starts_with("claude") {
            return Some(Self::Anthropico);
        }
        if m.starts_with("grok") {
            return Some(Self::Xai);
        }
        if m.starts_with("glm") {
            return Some(Self::Zai);
        }
        if m.starts_with("deepseek") {
            return Some(Self::DeepSeek);
        }
        if m.starts_with("moonshot") {
            return Some(Self::Moonshot);
        }
        if m.starts_with("minimax") {
            return Some(Self::MiniMax);
        }
        if m.starts_with("mistral") {
            return Some(Self::Mistral);
        }
        if m.starts_with("qwen") {
            return Some(Self::Alibaba);
        }
        if m.starts_with("command") || m.starts_with("embed") {
            return Some(Self::Cohere);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_clave_y_el_texto_van_y_vienen_para_todo_el_catalogo() {
        let mut cuantos = 0;
        for kind in KindProveedor::todos() {
            let clave = kind.como_clave();
            assert_eq!(KindProveedor::desde_clave(&clave), Some(kind), "{clave}");
            assert!(!kind.como_texto().is_empty(), "{clave}");
            cuantos += 1;
        }
        assert!(cuantos > 20, "el catalogo esta vacio: {cuantos}");
    }

    #[test]
    fn un_endpoint_propio_se_nombra_genai_n() {
        let propio = KindProveedor::Personalizado(3);
        assert_eq!(propio.como_clave(), "genai_3");
        assert_eq!(KindProveedor::desde_clave("genai_3"), Some(propio));
        assert_eq!(KindProveedor::desde_clave("genai_300"), None);
        assert_eq!(KindProveedor::desde_clave("genai_"), None);
    }

    #[test]
    fn el_namespace_manda_sobre_el_prefijo_del_nombre() {
        assert_eq!(
            KindProveedor::desde_modelo("anthropic::gpt-4o-mini"),
            KindProveedor::Anthropico
        );
        assert_eq!(
            KindProveedor::desde_modelo("openai::claude-sonnet-4-5"),
            KindProveedor::OpenAI
        );
        assert_eq!(
            KindProveedor::desde_modelo("gemini_ix::gpt-4o-mini"),
            KindProveedor::GeminiIx
        );
        // Un namespace vacio no es un namespace.
        assert_eq!(KindProveedor::divide_namespace("::modelo"), None);
        assert_eq!(KindProveedor::divide_namespace("proveedor::"), None);
    }

    #[test]
    fn el_prefijo_del_nombre_elige_proveedor() {
        assert_eq!(
            KindProveedor::desde_modelo("gpt-4o-mini"),
            KindProveedor::OpenAI
        );
        assert_eq!(
            KindProveedor::desde_modelo("claude-sonnet-4-5"),
            KindProveedor::Anthropico
        );
        assert_eq!(
            KindProveedor::desde_modelo("gemini-4-argon"),
            KindProveedor::GeminiIx
        );
        assert_eq!(
            KindProveedor::desde_modelo("gemini-2.5-pro"),
            KindProveedor::Gemini
        );
        assert_eq!(KindProveedor::desde_modelo("grok-4"), KindProveedor::Xai);
        assert_eq!(KindProveedor::desde_modelo("glm-5.2"), KindProveedor::Zai);
        assert_eq!(
            KindProveedor::desde_modelo("deepseek-v3"),
            KindProveedor::DeepSeek
        );
        assert_eq!(
            KindProveedor::desde_modelo("minimax-m2"),
            KindProveedor::MiniMax
        );
        assert_eq!(
            KindProveedor::desde_modelo("gpt-oss-120b"),
            KindProveedor::Ollama
        );
    }

    #[test]
    fn un_modelo_desconocido_cae_en_el_proveedor_local() {
        assert_eq!(
            KindProveedor::desde_modelo("modelo-inventado"),
            KindProveedor::Ollama
        );
        assert_eq!(KindProveedor::desde_modelo(""), KindProveedor::Ollama);
    }

    #[test]
    fn una_clave_desconocida_no_se_inventa() {
        assert_eq!(KindProveedor::desde_clave("no-existe"), None);
        assert_eq!(KindProveedor::desde_clave(""), None);
    }
}
