//! MegaDaemon v13.4 — Catálogo de modelos de Antigravity y plan del alias `megadaemon`.
//!
//! ## Qué se midió (2026-11-22) en el `liblanguage_server.so` de Antigravity
//!
//! Binario: `liblanguage_server.so`, 181.358.800 B, sha256 `f25135e4…70ff27`
//! (Go 1.28 interno, `google3/third_party/jetski/…`).
//!
//! ### 1. Antigravity trae un **LLM Gateway configurable por entorno**
//!
//! En el binario están los nombres de las variables (con su desplazamiento):
//!
//! | Variable | Offset | Qué hace |
//! |---|---|---|
//! | `AGY_LLM_GATEWAY_URL`         | 70.618.422 | URL del gateway (hay `http://127.0.0.1:%d` al lado) |
//! | `AGY_LLM_GATEWAY_PROXY_URL`   | junto a la anterior | proxy del gateway |
//! | `AGY_LLM_GATEWAY_API_KEY`     | 70.890.773 | clave de la API del gateway |
//! | `AGY_LLM_GATEWAY_HEADERS`     | 70.890.773 | cabeceras extra (formato `k: v` por línea) |
//! | `AGY_LLM_GATEWAY_CA_CERT`     | 70.890.773 | CA propia |
//! | `AGY_LLM_GATEWAY_MODELS`      | 70.794.091 | **los modelos** (cadena separada por comas) |
//! | `AGY_LLM_GATEWAY_WIRE_PROTOCOL` | 71.164.448 | protocolo deversation |
//!
//! Los símbolos Go que lo confirman (nombres de función, recuperables del
//! `pclntab` por `go-retool`):
//!
//! * `gateway.ParseEnvOverrides` — lee esas variables.
//! * `gateway.(*AuthProvider).GetWireProtocol` / `SetWireProtocol`.
//! * `gateway.(*AuthProvider).GetModelCatalog`, `fetchRemoteModelCatalog`,
//!   `fetchGatewayDiscoveredModels`.
//! * `codeassistclient.buildGatewayAvailableModels`, `resolveGatewayModel`,
//!   `isOpenAIGateway`.
//!
//! ⇒ **No hace falta parchear el binario**: basta con exportar las variables
//! antes de que arranque el language server.  Ése es el camino "siempre
//! `megadaemon`".
//!
//! ### 2. El fichero `admin_settings.json` (Tier 1) también fija los modelos
//!
//! * `gateway.ParseAdminSettings`, `gateway.(*AdminSettings).Validate`,
//!   `gateway.(*AdminSettings).AdminFileSetsModels`,
//!   `gateway.buildResponseFromAdminModelList`.
//! * `gateway.defaultAdminSettingsPathForOS` y las rutas literales:
//!   `/etc/antigravity/admin_settings.json` (Linux),
//!   `Antigravity\admin_settings.json` (Windows),
//!   `/Library/Application Support/Antigravity/admin_settings.json` (macOS).
//! * El log del binario: `[ModelConfig] Resolving models from Tier 1 (Inline
//!   admin_settings models.list)` y el error `models.list[%d] has an empty
//!   modelId` ⇒ **cada entrada de `models.list` necesita un `modelId` no vacío**.
//! * Tipos Go: `gateway.AdminSettings`, `gateway.GatewayConfig`
//!   (`Gateway json:"gateway,omitempty"`, `Enabled json:"enabled,omitempty"`),
//!   `gateway.ModelsConfig` (`Models json:"models"`), `gateway.ModelEntry`
//!   (`ModelID json:"modelId"`, `Created json:"created"`).
//!
//! ### 3. El catálogo por defecto (Tier 4) está embebido con los ids REALES
//!
//! `gateway.buildDefaultGatewayCatalog` construye el catálogo de reserva.  Los
//! ids reales (no los placeholders) están en el binario: `gemini-4-argon-medium`,
//! `gemini-3.8-flash-high`, `claude-opus-4-6`, `gpt-oss-120b-maas`… (ver
//! `extract_builtin_catalog`).
//!
//! ### 4. Los ids "ofuscados" son un enum de protobuf
//!
//! Hay 3.440 apariciones de `MODEL_PLACEHOLDER_M<N>`: es el enum `ModelID` del
//! `.proto`, con los ids sustituidos por marcadores.  El id real **no** está en el
//! enum: se resuelve en tiempo de ejecución (catálogo remoto, Tier 2/3) o por el
//! `admin_settings.json` (Tier 1).
//!
//! ### 5. El "registro de modelo custom" (BYOK)
//!
//! `custom_models.json` vive en el sandbox de la app Android
//! (`/data/user/0/com.agy/files/.gemini/antigravity/custom_models.json`) y lo
//! escribe la **app**, no el language server ⇒ su formato NO aparece en el
//! `liblanguage_server.so` (0 apariciones de `custom_models.json` medidas).  El
//! repo ya lo sabe leer (`antigravity_intel::parse_custom_models`); este módulo
//! lo reutiliza y añade la validación.

#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// El alias que debe usar Antigravity **siempre**.
pub const ALIAS: &str = "megadaemon";

/// Variables de entorno del LLM gateway de Antigravity (medidas en el binario).
pub const GATEWAY_ENV_VARS: &[&str] = &[
    "AGY_LLM_GATEWAY_URL",
    "AGY_LLM_GATEWAY_PROXY_URL",
    "AGY_LLM_GATEWAY_API_KEY",
    "AGY_LLM_GATEWAY_HEADERS",
    "AGY_LLM_GATEWAY_CA_CERT",
    "AGY_LLM_GATEWAY_MODELS",
    "AGY_LLM_GATEWAY_WIRE_PROTOCOL",
];

/// Una variable de entorno encontrada en el binario (con su desplazamiento).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EnvVarHit {
    pub name: String,
    pub offset: u64,
}

/// Busca las variables del gateway en un binario y devuelve dónde están.
///
/// Es la **evidencia** de que el gateway es configurable por entorno: sin esto,
/// el plan del alias sería una suposición.
pub fn find_gateway_env_vars(data: &[u8]) -> Vec<EnvVarHit> {
    let mut out = Vec::new();
    for name in GATEWAY_ENV_VARS {
        let pat = name.as_bytes();
        let mut i = 0usize;
        while let Some(pos) = data[i..]
            .windows(pat.len())
            .position(|w| w == pat)
            .map(|p| p + i)
        {
            out.push(EnvVarHit {
                name: (*name).to_string(),
                offset: pos as u64,
            });
            i = pos + pat.len();
        }
    }
    out
}

/// Un id de modelo del enum ofuscado (`MODEL_PLACEHOLDER_M<N>`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModelPlaceholder {
    /// El marcador tal cual (`MODEL_PLACEHOLDER_M319`).
    pub name: String,
    /// El número del marcador (319).
    pub index: u32,
    pub offset: u64,
}

/// Extrae el enum de ids ofuscados (`MODEL_PLACEHOLDER_M<N>`).
pub fn extract_model_enum(data: &[u8]) -> Vec<ModelPlaceholder> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(pos) = data[i..]
        .windows(8)
        .position(|w| w == b"MODEL_PL")
        .map(|p| p + i)
    {
        let mut j = pos + 8;
        while j < data.len() && data[j].is_ascii_alphanumeric() {
            j += 1;
        }
        let s = String::from_utf8_lossy(&data[pos..j]).to_string();
        if let Some(idx) = s.strip_prefix("MODEL_PLACEHOLDER_M").and_then(|n| n.parse::<u32>().ok())
        {
            out.push(ModelPlaceholder {
                name: s,
                index: idx,
                offset: pos as u64,
            });
        }
        i = pos + 8;
    }
    out
}

/// Familias de modelos conocidas (para trocear el rodata, donde los ids van
/// pegados sin separador).
pub const MODEL_FAMILIES: &[&str] = &[
    "gemini",
    "claude",
    "gpt",
    "grok",
    "llama",
    "qwen",
    "deepseek",
    "minimax",
];

/// ¿El byte puede formar parte de un id de modelo?
fn is_byte_id(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-'
}

/// ¿En la posición `k` empieza un id de modelo?
///
/// La familia tiene que ir seguida de `-` o de un digito: así `geminimodels.map`
/// (un nombre de paquete) no se confunde con `gemini-3.8-flash`.
fn familia_en(run: &[u8], k: usize) -> Option<&'static str> {
    let cand: &[&str] = match run[k] {
        b'g' => &["gemini", "grok", "gpt"],
        b'c' => &["claude"],
        b'l' => &["llama"],
        b'q' => &["qwen"],
        b'd' => &["deepseek"],
        b'm' => &["minimax"],
        _ => return None,
    };
    for f in cand {
        let fb = f.as_bytes();
        if run.len() >= k + fb.len() && &run[k..k + fb.len()] == fb {
            let rest = &run[k + fb.len()..];
            if rest.first().map(|c| *c == b'-' || c.is_ascii_digit()) == Some(true) {
                return Some(f);
            }
        }
    }
    None
}

/// Un modelo del catálogo embebido (Tier 4) con su id real.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CatalogModel {
    /// Id real del modelo (p.ej. `gemini-4-argon-medium`).
    pub model_id: String,
    /// Nombre visible, si se pudo emparejar por proximidad.
    pub display_name: Option<String>,
    /// Desplazamiento del id en el binario.
    pub id_offset: u64,
    /// Desplazamiento del nombre visible (si lo hay).
    pub name_offset: Option<u64>,
    /// Cómo se emparejó id ↔ nombre: `proximidad` (no se reconstruyeron los
    /// punteros de la tabla Go, así que **no** se afirma que sea el par exacto).
    pub pairing: String,
}

/// Extrae el catálogo por defecto (Tier 4) embebido en el binario.
///
/// En el `.rodata` de Go los literales van **pegados** (`gemini-4-argon-medium`
/// seguido de `gemini-3.8-flash-high` sin separador), así que se trocea por
/// prefijo de familia.  El nombre visible se empareja por **proximidad** (el
/// nombre más cercano por delante o por detrás): es una heurística y el informe
/// lo dice.
pub fn extract_builtin_catalog(data: &[u8]) -> Vec<CatalogModel> {
    let mut out: Vec<CatalogModel> = Vec::new();
    let mut i = 0usize;
    while i < data.len() {
        // Trocea la cadena imprimible en curso.
        let inicio = i;
        let mut j = i;
        while j < data.len() && (0x20..=0x7e).contains(&data[j]) {
            j += 1;
        }
        if j == inicio {
            i += 1;
            continue;
        }
        let run = &data[inicio..j];
        // Posiciones donde empieza un id de modelo (familia + '-' o digito).
        let mut inicios: Vec<usize> = Vec::new();
        for k in 0..run.len() {
            if familia_en(run, k).is_some() {
                inicios.push(k);
            }
        }
        for (n, &k) in inicios.iter().enumerate() {
            let fin = inicios.get(n + 1).copied().unwrap_or(run.len());
            // El id acaba en el primer byte que no sea [a-z0-9.-].
            let mut m = k;
            while m < fin && is_byte_id(run[m]) {
                m += 1;
            }
            let id = String::from_utf8_lossy(&run[k..m]).to_string();
            // Un id de modelo tiene al menos un digito (los ids "puros" como
            // `geminimodels.map` son paquetes, no modelos).
            if id.len() >= 4 && id.chars().any(|c| c.is_ascii_digit()) {
                out.push(CatalogModel {
                    model_id: id,
                    display_name: None,
                    id_offset: (inicio + k) as u64,
                    name_offset: None,
                    pairing: "sin-nombre".to_string(),
                });
            }
        }
        i = j;
    }
    // Empareja con el nombre visible mas cercano (por delante o por detras).
    let mut nombres: Vec<(u64, String)> = nombres_visibles(data);
    nombres.sort_by_key(|(o, _)| *o);
    for m in out.iter_mut() {
        if let Some((off, nom, d)) = nombre_mas_cercano(&nombres, m.id_offset) {
            m.display_name = Some(nom);
            m.name_offset = Some(off);
            m.pairing = format!("proximidad({d} bytes)");
        }
    }
    out
}

/// Nombres visibles de modelo (p.ej. `Gemini 4 Argon (High)`).
fn nombres_visibles(data: &[u8]) -> Vec<(u64, String)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < data.len() {
        let inicio = i;
        while i < data.len() && (0x20..=0x7e).contains(&data[i]) {
            i += 1;
        }
        if i == inicio {
            // Byte no imprimible: hay que avanzar o el bucle no termina.
            i += 1;
            continue;
        }
        let s = String::from_utf8_lossy(&data[inicio..i]).to_string();
        if es_nombre_visible(&s) {
            out.push((inicio as u64, s));
        }
    }
    out
}

/// El nombre visible más cercano a un desplazamiento (búsqueda binaria).
///
/// Ventana de ±400 bytes: es una heurística de proximidad, no un dato del
/// binario.
fn nombre_mas_cercano(nombres: &[(u64, String)], offset: u64) -> Option<(u64, String, i64)> {
    if nombres.is_empty() {
        return None;
    }
    let idx = nombres.partition_point(|(o, _)| *o < offset);
    let mut mejor: Option<(u64, String, i64)> = None;
    for cand in [idx.checked_sub(1), Some(idx)].into_iter().flatten() {
        if cand >= nombres.len() {
            continue;
        }
        let (o, n) = &nombres[cand];
        let d = *o as i64 - offset as i64;
        if d.abs() > 400 {
            continue;
        }
        if mejor.as_ref().map(|b| d.abs() < b.2).unwrap_or(true) {
            mejor = Some((*o, n.clone(), d));
        }
    }
    mejor
}

/// ¿El texto parece un nombre visible de modelo?
///
/// Empieza por mayúscula, tiene al menos dos palabras y termina en letra o
/// paréntesis.  Es una heurística: el informe lo declara.
fn es_nombre_visible(s: &str) -> bool {
    if s.len() < 5 || s.len() > 60 {
        return false;
    }
    let mut cs = s.chars();
    let Some(primero) = cs.next() else {
        return false;
    };
    if !primero.is_ascii_uppercase() {
        return false;
    }
    if !s.contains(' ') {
        return false;
    }
    // Que no sea todo mayusculas tipo screaming (p.ej. "LANGUAGE_PBTXT").
    if s.chars().filter(|c| c.is_ascii_alphabetic()).all(|c| c.is_ascii_uppercase()) {
        return false;
    }
    // Que tenga al menos una palabra de 3+ letras.
    s.split(|c: char| !c.is_ascii_alphabetic())
        .any(|w| w.len() >= 3)
}

/// Configuracion del gateway (`gateway.GatewayConfig`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct GatewayConfig {
    pub enabled: Option<bool>,
    pub url: Option<String>,
    pub proxy_url: Option<String>,
    pub api_key: Option<String>,
    pub ca_cert: Option<String>,
    pub wire_protocol: Option<String>,
    pub headers: BTreeMap<String, String>,
    /// Campos extra que no se conocían (se conservan tal cual).
    pub extra: Map<String, Value>,
}

/// Una entrada del catalogo (`gateway.ModelEntry`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModelEntry {
    /// Id del modelo.  **Nunca vacío**: el binario rechaza los vacíos
    /// (`models.list[%d] has an empty modelId`).
    pub model_id: String,
    pub display_name: Option<String>,
    pub created: Option<String>,
    pub extra: Map<String, Value>,
}

/// `admin_settings.json` de Antigravity (Tier 1).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AdminSettings {
    pub gateway: GatewayConfig,
    /// `models.list` (la forma que usa el binario).
    pub models: Vec<ModelEntry>,
    /// Lo que no se entendió del JSON original (se conserva al regenerar).
    pub extra: Map<String, Value>,
}

/// Lee un `admin_settings.json`.
///
/// Acepta las **tres** formas que se han visto para la lista de modelos
/// (`models.list`, `models` como array, y `list` en la raíz) porque el
/// `admin_settings.json` de Android no se ha podido leer todavía: el binario
/// sólo documenta `models.list`.
pub fn parse_admin_settings(raw: &str) -> Result<AdminSettings, String> {
    let v: Value = serde_json::from_str(raw).map_err(|e| format!("admin_settings no es JSON: {e}"))?;
    let mut out = AdminSettings::default();

    // `gateway` (objeto) o los campos del gateway en la raíz.
    let g = v.get("gateway").cloned().unwrap_or_else(|| v.clone());
    if let Some(b) = g.get("enabled").and_then(|x| x.as_bool()) {
        out.gateway.enabled = Some(b);
    }
    if let Some(s) = g.get("url").and_then(|x| x.as_str()) {
        out.gateway.url = Some(s.to_string());
    }
    if let Some(s) = g.get("proxyUrl").and_then(|x| x.as_str()) {
        out.gateway.proxy_url = Some(s.to_string());
    }
    if let Some(s) = g.get("apiKey").and_then(|x| x.as_str()) {
        out.gateway.api_key = Some(s.to_string());
    }
    if let Some(s) = g.get("caCert").and_then(|x| x.as_str()) {
        out.gateway.ca_cert = Some(s.to_string());
    }
    if let Some(s) = g.get("wireProtocol").and_then(|x| x.as_str()) {
        out.gateway.wire_protocol = Some(s.to_string());
    }
    if let Some(Value::Object(h)) = g.get("headers") {
        for (k, val) in h {
            if let Some(s) = val.as_str() {
                out.gateway.headers.insert(k.clone(), s.to_string());
            }
        }
    }
    // Conserva lo que no se entendió.
    if let Value::Object(m) = &g {
        for (k, val) in m {
            if !matches!(
                k.as_str(),
                "enabled" | "url" | "proxyUrl" | "apiKey" | "caCert" | "wireProtocol" | "headers"
            ) {
                out.gateway.extra.insert(k.clone(), val.clone());
            }
        }
    }
    if let Value::Object(m) = &v {
        for (k, val) in m {
            if k != "gateway" && k != "models" && k != "list" {
                out.extra.insert(k.clone(), val.clone());
            }
        }
    }

    // La lista de modelos.
    let lista = v
        .get("models")
        .and_then(|m| m.get("list"))
        .or_else(|| v.get("models").filter(|m| m.is_array()))
        .or_else(|| v.get("list"))
        .and_then(|x| x.as_array());
    if let Some(arr) = lista {
        for item in arr {
            if let Some(e) = parse_model_entry(item) {
                out.models.push(e);
            }
        }
    }
    Ok(out)
}

fn parse_model_entry(item: &Value) -> Option<ModelEntry> {
    let obj = item.as_object()?;
    let model_id = obj
        .get("modelId")
        .or_else(|| obj.get("model_id"))
        .or_else(|| obj.get("id"))
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let display_name = obj
        .get("displayName")
        .or_else(|| obj.get("display_name"))
        .or_else(|| obj.get("name"))
        .and_then(|x| x.as_str())
        .map(|s| s.to_string());
    let created = obj
        .get("created")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string());
    let mut extra = obj.clone();
    for k in ["modelId", "model_id", "id", "displayName", "display_name", "name", "created"] {
        extra.remove(k);
    }
    Some(ModelEntry {
        model_id,
        display_name,
        created,
        extra,
    })
}

/// Vuelca unos `admin_settings` a JSON (forma canónica `models.list`).
pub fn admin_settings_to_json(s: &AdminSettings) -> String {
    let mut gateway = Map::new();
    if let Some(b) = s.gateway.enabled {
        gateway.insert("enabled".into(), json!(b));
    }
    if let Some(u) = &s.gateway.url {
        gateway.insert("url".into(), json!(u));
    }
    if let Some(u) = &s.gateway.proxy_url {
        gateway.insert("proxyUrl".into(), json!(u));
    }
    if let Some(u) = &s.gateway.api_key {
        gateway.insert("apiKey".into(), json!(u));
    }
    if let Some(u) = &s.gateway.ca_cert {
        gateway.insert("caCert".into(), json!(u));
    }
    if let Some(u) = &s.gateway.wire_protocol {
        gateway.insert("wireProtocol".into(), json!(u));
    }
    if !s.gateway.headers.is_empty() {
        let mut h = Map::new();
        for (k, v) in &s.gateway.headers {
            h.insert(k.clone(), json!(v));
        }
        gateway.insert("headers".into(), Value::Object(h));
    }
    for (k, v) in &s.gateway.extra {
        gateway.entry(k.clone()).or_insert(v.clone());
    }

    let modelos: Vec<Value> = s
        .models
        .iter()
        .map(|m| {
            let mut o = m.extra.clone();
            o.insert("modelId".into(), json!(m.model_id));
            if let Some(d) = &m.display_name {
                o.insert("displayName".into(), json!(d));
            }
            if let Some(c) = &m.created {
                o.insert("created".into(), json!(c));
            }
            Value::Object(o)
        })
        .collect();

    let mut raiz = Map::new();
    for (k, v) in &s.extra {
        raiz.insert(k.clone(), v.clone());
    }
    raiz.insert("gateway".into(), Value::Object(gateway));
    raiz.insert("models".into(), json!({ "list": modelos }));
    serde_json::to_string_pretty(&Value::Object(raiz)).unwrap_or_default()
}

/// Comprueba un `admin_settings` contra lo que el binario exige.
///
/// Reglas medidas en el binario:
/// * `models.list[%d] has an empty modelId` ⇒ ningún `modelId` puede estar vacío.
/// * El gateway necesita `url` cuando `enabled` es true (si no,
///   `gateway URL %q is invalid: %w`).
pub fn validate_admin_settings(s: &AdminSettings) -> Vec<(String, bool, String)> {
    let mut out = Vec::new();
    for (i, m) in s.models.iter().enumerate() {
        out.push((
            format!("models.list[{i}].modelId no vacío"),
            !m.model_id.trim().is_empty(),
            if m.model_id.trim().is_empty() {
                "VACÍO: el binario lo rechaza con `models.list[%d] has an empty modelId`".into()
            } else {
                format!("modelId = {:?}", m.model_id)
            },
        ));
    }
    if s.gateway.enabled == Some(true) {
        out.push((
            "gateway.url presente si el gateway está habilitado".into(),
            s.gateway.url.is_some(),
            match &s.gateway.url {
                Some(u) => format!("url = {u}"),
                None => "FALTA: el binario da `gateway URL %q is invalid`".into(),
            },
        ));
    }
    out
}

/// Un modelo BYOK del `custom_models.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CustomModel {
    pub provider: String,
    pub model_id: String,
    pub display_name: Option<String>,
    /// Clave de la API **redactada** (nunca se publica en claro).
    pub api_key_redacted: Option<String>,
}

/// Lee el `custom_models.json` del sandbox de Antigravity.
///
/// Lo escribe la **app** de Android (no el language server), asi que su formato
/// no esta en el binario: se acepta la forma medida en el movil
/// (`{"models":[{"provider":…,"modelId":…,"displayName":…,"apiKey":…}]}`) y se
/// tolera tambien el array pelado.
pub fn parse_custom_models(raw: &str) -> Result<Vec<CustomModel>, String> {
    let v: Value = serde_json::from_str(raw).map_err(|e| format!("custom_models no es JSON: {e}"))?;
    let arr = match &v {
        Value::Array(a) => a.clone(),
        Value::Object(o) => o
            .get("models")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let mut out = Vec::new();
    for item in arr {
        let Some(o) = item.as_object() else { continue };
        let provider = o
            .get("provider")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let model_id = o
            .get("modelId")
            .or_else(|| o.get("model_id"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let display_name = o
            .get("displayName")
            .or_else(|| o.get("display_name"))
            .and_then(|x| x.as_str())
            .map(|s| s.to_string());
        let api_key_redacted = o
            .get("apiKey")
            .or_else(|| o.get("api_key"))
            .and_then(|x| x.as_str())
            .map(redact);
        if provider.is_empty() && model_id.is_empty() {
            continue;
        }
        out.push(CustomModel {
            provider,
            model_id,
            display_name,
            api_key_redacted,
        });
    }
    Ok(out)
}

/// Redacta un secreto dejando sólo la cola (para poder reconocerlo sin
/// publicarlo).
pub fn redact(secret: &str) -> String {
    let s = secret.trim();
    if s.is_empty() {
        return String::new();
    }
    let n = s.chars().count();
    if n <= 8 {
        return format!("<{n} chars>");
    }
    let cola: String = s.chars().skip(n - 4).collect();
    format!("<redacted:{cola}>")
}

/// El plan para que Antigravity use **siempre** el alias `megadaemon`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MegadaemonPlan {
    /// Alias elegido.
    pub alias: String,
    /// Endpoint local OpenAI-compatible (`POST /v1/chat/completions`).
    pub endpoint: String,
    /// Variables de entorno a exportar antes de arrancar el language server.
    pub env: Vec<(String, String)>,
    /// `admin_settings.json` equivalente (Tier 1), por si se usa ese camino.
    pub admin_settings_json: String,
    /// Comprobaciones (nombre, ok, detalle).
    pub checks: Vec<(String, bool, String)>,
    /// Lo que **NO** está verificado.
    pub not_verified: Vec<String>,
}

/// Construye el plan para forzar el alias `megadaemon`.
///
/// Dos caminos, ambos con el mismo alias:
/// 1. **Entorno** (preferido): `AGY_LLM_GATEWAY_URL` + `AGY_LLM_GATEWAY_MODELS`
///    + `AGY_LLM_GATEWAY_WIRE_PROTOCOL` + `AGY_LLM_GATEWAY_API_KEY`.
/// 2. **Fichero** (Tier 1): `admin_settings.json` con `gateway` y `models.list`.
pub fn plan_megadaemon_always(
    endpoint: &str,
    wire_protocol: &str,
    api_key: Option<&str>,
) -> MegadaemonPlan {
    let env = vec![
        (
            "AGY_LLM_GATEWAY_URL".to_string(),
            endpoint.to_string(),
        ),
        (
            "AGY_LLM_GATEWAY_MODELS".to_string(),
            ALIAS.to_string(),
        ),
        (
            "AGY_LLM_GATEWAY_WIRE_PROTOCOL".to_string(),
            wire_protocol.to_string(),
        ),
        (
            "AGY_LLM_GATEWAY_API_KEY".to_string(),
            api_key.unwrap_or("megadaemon-local").to_string(),
        ),
    ];

    let settings = AdminSettings {
        gateway: GatewayConfig {
            enabled: Some(true),
            url: Some(endpoint.to_string()),
            proxy_url: None,
            api_key: Some(api_key.unwrap_or("megadaemon-local").to_string()),
            ca_cert: None,
            wire_protocol: Some(wire_protocol.to_string()),
            headers: BTreeMap::new(),
            extra: Map::new(),
        },
        models: vec![ModelEntry {
            model_id: ALIAS.to_string(),
            display_name: Some("MegaDaemon (local)".to_string()),
            created: None,
            extra: Map::new(),
        }],
        extra: Map::new(),
    };

    let mut checks: Vec<(String, bool, String)> = Vec::new();
    checks.push((
        "el endpoint es una URL local".into(),
        endpoint.starts_with("http://127.0.0.1")
            || endpoint.starts_with("http://localhost")
            || endpoint.starts_with("http://[::1]"),
        format!("endpoint = {endpoint}"),
    ));
    checks.push((
        "la lista de modelos no tiene modelId vacío".into(),
        settings.models.iter().all(|m| !m.model_id.trim().is_empty()),
        format!("models.list[0].modelId = {}", ALIAS),
    ));
    checks.push((
        "AGY_LLM_GATEWAY_MODELS lleva sólo el alias".into(),
        env.iter()
            .any(|(k, v)| k == "AGY_LLM_GATEWAY_MODELS" && v == ALIAS),
        format!("AGY_LLM_GATEWAY_MODELS={ALIAS}"),
    ));
    checks.push((
        "el gateway está habilitado".into(),
        settings.gateway.enabled == Some(true),
        "gateway.enabled = true".into(),
    ));

    let not_verified = vec![
        "Que `AGY_LLM_GATEWAY_WIRE_PROTOCOL` acepte exactamente el valor indicado \
         (los nombres de la variable están medidos en el binario, pero los VALORES \
         admitidos no se han reconstruido: el enum de protocolo no aparece como \
         literal suelto en el binario)."
            .to_string(),
        "Que el language server de Android herede esas variables del entorno (en \
         Android el language server lo lanza la app; hay que confirmar que \
         propaga el entorno del proceso)."
            .to_string(),
        "Que `models.list` en el `admin_settings.json` de Android tenga exactamente \
         esa forma (sólo se ha medido la ruta en Linux/macOS/Windows)."
            .to_string(),
        "Que la ruta de `admin_settings.json` en Android sea escribible por la app \
         (el sandbox lo es, pero la ruta del binario es de escritorio)."
            .to_string(),
    ];

    MegadaemonPlan {
        alias: ALIAS.to_string(),
        endpoint: endpoint.to_string(),
        env,
        admin_settings_json: admin_settings_to_json(&settings),
        checks,
        not_verified,
    }
}
