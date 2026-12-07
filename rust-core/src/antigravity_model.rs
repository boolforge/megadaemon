// ! **Antigravity ALWAYS uses MegaDaemon**: the custom model (BYOM)
// ! of the agentic IDE points to the daemon's canonical gateway.
//!
// ! WHY THIS MODULE
//! -------------------
//! La GUI de Antigravity (`com.agy`) tiene un catálogo de modelos **cerrado**:
//! sus ids son ofuscados (`MODEL_PLACEHOLDER_M526`, `MODEL_PLACEHOLDER_M402`,
// ! ...) and cannot be pointed to an external provider.  The clean way is
// ! **BYOM** ("Bring Your Own Model"), which the GUI offers in the
// ! model ("Add Custom Model").
//!
//! MEASURED 2026-11-22 (S21 Ultra del usuario, `liblanguage_server.so` de
//! 181.358.800 B y `web/generated/main.js` de 9.902.890 B):
//!
// ! | What | Evidence |
//! |---|---|
//! | El estado de los modelos personalizados es `appState.customModelsConfig.customModels` | `main.js`: `this.customModelsProvider = zi(this.rootProvider, b => ({customModels: b.appState?.customModelsConfig?.customModels ?? {}}))` |
//! | El modelo personalizado se declara con `modelId=GOOGLE_GEMINI_INTERNAL_BYOM` (=326) y `apiProvider=API_PROVIDER_GOOGLE_EVERGREEN` (=30) | `main.js`: `p(I.ModelInfoSchema,{modelId:I.Model.GOOGLE_GEMINI_INTERNAL_BYOM,apiProvider:I.APIProvider.API_PROVIDER_GOOGLE_EVERGREEN,chatModelName:k,modelName:m,maxTokens:...,modelFeatures:L})` |
//! | `chatModelName` es la **etiqueta** y `modelName` la **URL base** del modelo | mismo sitio: `customModelUrl: L.modelName` |
//! | El servidor escribe el estado con `JetboxWriteState` | `main.js`: `this.lsClient.jetboxWriteState(p(mi,{appState:p(Wh,{...})}))` |
//! | Los métodos RPC viven en el MISMO servicio Connect que los demás | `liblanguage_server.so`: `language_server_go_proto._LanguageServerService_JetboxWriteState_Handler` |
//! | El language server habla el **protocolo Gemini** (`genai` SDK), no el de OpenAI | `liblanguage_server.so`: `genai.Models.generateContent` y las rutas `/v1internal:generateContent` / `/v1internal:streamGenerateContent` |
//!
// ! ⇒ The complete chain is:
//! `GUI → JetboxWriteState(appState.customModelsConfig.customModels)` →
//! `language server → POST {base}/v1internal:generateContent` → **el gateway
// ! from MegaDaemon** → the provider that the router chooses.
//!
// ! WHAT THIS MODULE DOES
//! --------------------
//! * Construye **exactamente** el `ModelInfo` que la GUI construye (mismos
// !   field names, same enums) ⇒ what is recorded here is what the
// !   GUI paints.
//! * Lo registra en el language server (`JetboxWriteState`) y lo **lee**
//!   (`JetboxReadAppState`) para poder verificarlo sin JSON de la GUI.
//! * Escribe la **clave** del modelo en `mcp_config.json`
//!   (`providers.<etiqueta>.api_key`), que es donde Antigravity guarda las
// !   provider credentials (MEASURED: that block exists on the mobile).
//!
// ! RULES
//! ------
// ! * No secrets in the repo or logs: the key is **injected** in
// !   When you write the configuration, it is never saved in the code.
// ! * All parsing is **pure and testable**; the network lives on the bridge.

use crate::antigravity_bridge::{AntigravityBridge, BridgeResult};
use serde_json::{json, Map, Value};

/// `Model.GOOGLE_GEMINI_INTERNAL_BYOM` (=326) — el id del modelo propio.
pub const MODEL_ID_BYOM: &str = "GOOGLE_GEMINI_INTERNAL_BYOM";
/// `APIProvider.API_PROVIDER_GOOGLE_EVERGREEN` (=30) — el proveedor del BYOM.
pub const API_PROVIDER_EVERGREEN: &str = "API_PROVIDER_GOOGLE_EVERGREEN";
// / RPC method that writes the state of the IDE.
pub const RPC_WRITE_STATE: &str = "JetboxWriteState";
// / RPC method that reads the state of the IDE.
pub const RPC_READ_APP_STATE: &str = "JetboxReadAppState";
// / RPC method that **streams** the state (used by the GUI to find out).
pub const RPC_SUBSCRIBE_STATE: &str = "JetboxSubscribeToState";
// / IDE state file (proto-text) where it ends up being persisted.
pub const AGY_STATE: &str =
    "/data/user/0/com.agy/files/.gemini/antigravity-app/antigravity_state.pbtxt";
// / MCP configuration + Antigravity provider credentials.
pub const AGY_MCP_CONFIG: &str = "/data/user/0/com.agy/files/.gemini/config/mcp_config.json";
/// Etiqueta por defecto del modelo: **`megadaemon`**.
pub const DEFAULT_LABEL: &str = "megadaemon";
// / Default base URL: the **canonical gateway** of the daemon on the mobile.
pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:9090";
// / Custom model default token cap.
pub const DEFAULT_MAX_TOKENS: u32 = 32_768;

// ---------------------------------------------------------------------------
// Model Description
// ---------------------------------------------------------------------------

// /How to declare a custom model in Antigravity.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelSpec {
    /// Etiqueta que ve el usuario en el selector (`chatModelName`).
    pub label: String,
    /// URL base del modelo (`modelName`): el gateway de MegaDaemon.
    pub base_url: String,
    /// Tope de tokens (`maxTokens`).
    pub max_tokens: u32,
    // / Does it support images?
    pub supports_images: bool,
    // / Does it support tool calls? (the gateway does: it is what makes Antigravity
    // / can use MegaDaemon tools).
    pub supports_tool_calls: bool,
    // / Return reasoning?
    pub supports_thinking: bool,
}

impl Default for ModelSpec {
    fn default() -> Self {
        Self {
            label: DEFAULT_LABEL.to_string(),
            base_url: DEFAULT_BASE_URL.to_string(),
            max_tokens: DEFAULT_MAX_TOKENS,
            supports_images: false,
            supports_tool_calls: true,
            supports_thinking: false,
        }
    }
}

impl ModelSpec {
    // / Quick builder with tag and base URL.
    pub fn new(label: &str, base_url: &str) -> Self {
        Self {
            label: label.to_string(),
            base_url: base_url.to_string(),
            ..Default::default()
        }
    }
}

/// Construye el `ModelInfo` **exactamente** como lo construye la GUI.
///
/// Los nombres de campo son los de la GUI (`modelId`, `apiProvider`,
/// `chatModelName`, `modelName`, `maxTokens`, `modelFeatures`), porque es el
// / same proto that the language server reads and writes.
pub fn model_info(spec: &ModelSpec) -> Value {
    json!({
        "modelId": MODEL_ID_BYOM,
        "apiProvider": API_PROVIDER_EVERGREEN,
        "chatModelName": spec.label,
        "modelName": spec.base_url,
        "maxTokens": spec.max_tokens,
        "modelFeatures": {
            "zeroShotCapable": true,
            "supportsImages": spec.supports_images,
            "supportsToolCalls": spec.supports_tool_calls,
            "supportsThinking": spec.supports_thinking,
        }
    })
}

/// Construye el cuerpo de `JetboxWriteState` con el mapa de modelos.
///
// / The map is **replaced** completely (the current one is read, modified and
// /write the integer) so as not to leave half-made models.
pub fn app_state_payload(models: &[(String, Value)]) -> Value {
    let mut map = Map::new();
    for (k, v) in models {
        map.insert(k.clone(), v.clone());
    }
    json!({
        "appState": {
            "customModelsConfig": { "customModels": Value::Object(map) }
        }
    })
}

/// Extrae el mapa de modelos personalizados de un `appState`.
pub fn custom_models_from_app_state(state: &Value) -> Vec<(String, Value)> {
    // MEASURED (2026-11-23): LS returns status in JSON with names
    // EN SNAKE_CASE (`custom_models_config.custom_models`), pero el lector
    // miraba `customModelsConfig.customModels` ⇒ salía SIEMPRE vacío y la
    // UI said “0 models” with the model actually registered.  are accepted
    // las dos grafías (y las dos variantes con `appState`).
    let src = state
        .pointer("/customModelsConfig/customModels")
        .or_else(|| state.pointer("/custom_models_config/custom_models"))
        .or_else(|| state.pointer("/appState/customModelsConfig/customModels"))
        .or_else(|| state.pointer("/appState/custom_models_config/custom_models"));
    let mut out = Vec::new();
    if let Some(Value::Object(m)) = src {
        for (k, v) in m {
            out.push((k.clone(), v.clone()));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// Resumen legible (sin secretos) de un `ModelInfo`.
pub fn summary(info: &Value) -> Value {
    json!({
        "label": info.get("chatModelName").and_then(|v| v.as_str()).unwrap_or(""),
        "model_id": info.get("modelId").and_then(|v| v.as_str()).unwrap_or(""),
        "api_provider": info.get("apiProvider").and_then(|v| v.as_str()).unwrap_or(""),
        "base_url": info.get("modelName").and_then(|v| v.as_str()).unwrap_or(""),
        "max_tokens": info.get("maxTokens").and_then(|v| v.as_u64()).unwrap_or(0),
        "supports_tool_calls": info
            .pointer("/modelFeatures/supportsToolCalls")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        "supports_images": info
            .pointer("/modelFeatures/supportsImages")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    })
}

// ---------------------------------------------------------------------------
// IO against the language server
// ---------------------------------------------------------------------------

// / Register (or replace) a custom model in Antigravity.
///
// / It is idempotent: if the tag already exists, its definition is replaced.
pub fn register(bridge: &AntigravityBridge, spec: &ModelSpec) -> BridgeResult<Value> {
    let mut modelos = current_models(bridge)?;
    let info = model_info(spec);
    modelos.retain(|(k, _)| k != &spec.label);
    modelos.push((spec.label.clone(), info));
    modelos.sort_by(|a, b| a.0.cmp(&b.0));
    bridge.rpc(RPC_WRITE_STATE, &app_state_payload(&modelos))
}

// / The custom models that are **right now** in the IDE.
pub fn current_models(bridge: &AntigravityBridge) -> BridgeResult<Vec<(String, Value)>> {
    let state = bridge.rpc(RPC_READ_APP_STATE, &json!({}))?;
    Ok(custom_models_from_app_state(&state))
}

// / Removes a custom model by its label.
pub fn remove(bridge: &AntigravityBridge, label: &str) -> BridgeResult<Value> {
    let mut modelos = current_models(bridge)?;
    modelos.retain(|(k, _)| k != label);
    bridge.rpc(RPC_WRITE_STATE, &app_state_payload(&modelos))
}

/// ¿Está el modelo `label` registrado con la URL base `base_url`?
pub fn is_registered(bridge: &AntigravityBridge, label: &str, base_url: &str) -> bool {
    current_models(bridge)
        .map(|ms| {
            ms.iter().any(|(k, v)| {
                k == label && v.get("modelName").and_then(|x| x.as_str()).unwrap_or("") == base_url
            })
        })
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Provider credentials (mcp_config.json)
// ---------------------------------------------------------------------------

/// Devuelve la clave del proveedor `label` del `mcp_config.json` de Antigravity.
pub fn provider_key(config_raw: &str, label: &str) -> Option<String> {
    let v: Value = serde_json::from_str(config_raw).ok()?;
    v.get("providers")?
        .get(label)?
        .get("api_key")
        .or_else(|| v.get("providers")?.get(label)?.get("apiKey"))?
        .as_str()
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
}

/// Escribe la clave del proveedor `label` en el `mcp_config.json` de Antigravity.
///
// / Returns the new JSON (the original is preserved in its entirety: the rest of
// / MCP and provider servers do not touch).
pub fn patch_provider_key(config_raw: &str, label: &str, api_key: &str) -> Result<String, String> {
    let mut v: Value = serde_json::from_str(config_raw)
        .map_err(|e| format!("mcp_config.json is not valid JSON: {e}"))?;
    if !v.is_object() {
        return Err("mcp_config.json is not an object".to_string());
    }
    let root = v.as_object_mut().expect("comprobado arriba");
    let providers = root
        .entry("providers".to_string())
        .or_insert_with(|| json!({}));
    if !providers.is_object() {
        *providers = json!({});
    }
    providers
        .as_object_mut()
        .expect("objecto")
        .insert(label.to_string(), json!({ "api_key": api_key }));
    serde_json::to_string_pretty(&v).map_err(|e| format!("it cannot be serialized: {e}"))
}

/// Pide a la GUI el "modelo actual" y lo deja como `megadaemon`.
///
// / **Does not reset anything**: only writes the state.  If the language server does not
// / is alive, the error says it clearly (the process is not touched).
pub fn select_as_default(bridge: &AntigravityBridge, model: &str) -> BridgeResult<Value> {
    bridge.rpc(
        "SetUserSettings",
        &json!({ "lastSelectedAgentModel": model }),
    )
}

// ---------------------------------------------------------------------------
// FUSION: Antigravity GUI ACTUALLY uses MegaDaemon
// ---------------------------------------------------------------------------
//
// MEASURED (2026-11-22) + what was missing:
//
// * El modelo `megadaemon` **ya estaba registrado** en el estado de la IDE
//   (`JetboxWriteState` ⇒ `customModelsConfig.customModels`), MEASURED.
// * BUT the GUI did not show it: the web bundle has the gate
//   `osName==="linux"&&k.isGoogleInternal` (MEASURED en `main.js`) ⇒ en
//   Android **todos** los modelos personalizados salen `disabled`.
//   El parche de ese gate ya existe (`antigravity_endpoint::aplicar_gate`).
// * And the language server had to point to the gateway
//   (`antigravity_endpoint::aplicar_endpoint`).
//
// ⇒ The action that chains EVERYTHING and says what has been ready and what
// no.  Eso es `integrar` (y `integracion_estado` para auditarlo).
//
// HONESTY NOTE: the gate is patched in the web bundle
// (`web/generated/main.js`); si la app regenera ese bundle, el parche se
// pierde ⇒ `integracion_estado` lo comprueba y lo dice.

// / The 4 points of fusion and their status.
pub fn integracion_estado() -> Value {
    let ae = crate::antigravity_endpoint::estado();
    let gate = crate::antigravity_endpoint::plan_gate();
    let cfg = crate::antigravity_bridge::BridgeConfig::default();
    let (registrado, error_bridge) = match crate::antigravity_bridge::AntigravityBridge::new(&cfg) {
        Err(e) => (
            json!({ "ok": false, "modelos": [] }),
            json!({ "error": format!("the bridge could not be opened: {e}") }),
        ),
        Ok(bridge) => match current_models(&bridge) {
            Ok(ms) => {
                let m = ms.iter().find(|(k, _)| k == DEFAULT_LABEL);
                (
                    json!({
                        "ok": true,
                        "etiqueta": DEFAULT_LABEL,
                        "base_url": m
                            .and_then(|(_, v)| v.get("modelName").and_then(|x| x.as_str()).map(|s| s.to_string()))
                            .unwrap_or_default(),
                        "api_provider": m
                            .and_then(|(_, v)| v.get("apiProvider").and_then(|x| x.as_str()).map(|s| s.to_string()))
                            .unwrap_or_default(),
                    }),
                    Value::Null,
                )
            }
            Err(e) => (
                json!({ "ok": false, "modelos": [] }),
                json!({ "error": e.to_string() }),
            ),
        },
    };
    json!({
        "ok": true,
        "endpoint_ls": ae,
        "gate_gui": gate,
        "modelo_registrado": registrado,
        "bridge_error": error_bridge,
        "resumen": {
            // MEASURED (2026-11-23): `gate.get(..)` devuelve Option<Option<&Value>>
            // en este modulo => E0599 con `.is_string()`.  Se comprueba el
            // valor a traves de `as_str()`.
            "gate_parcheado": gate
                .get("de")
                .and_then(|v| v.as_str())
                .is_some()
                && gate
                    .get("de")
                    .and_then(|v| v.as_str())
                    .map(|d| d == crate::antigravity_endpoint::GATE_CONDICION)
                    .unwrap_or(false)
                && gate.get("ocurrencias").and_then(|v| v.as_u64()).unwrap_or(0) == 0,
            "nota": "the gate is considered patched if the original condition does NOT appear in the bundle any more",
        },
    })
}

// / **Merges** the MegaDaemon with the Antigravity GUI (write action).
///
// / Does all four things, **without aborting on the first failure** (each step
// / is independent and the report says what has remained and what has not):
///
/// 1. Parchea el **gate de la GUI** (`main.js`) ⇒ los modelos personalizados
///    se habilitan en Android.
// / 2. Patch the **language server endpoint** ⇒ the LS talks to the
///    gateway canónico.
/// 3. **Registra** el modelo `megadaemon` en el estado de la IDE.
// / 4. Leave it as **selected model**.
///
/// Exige `confirm=true`: modifica ficheros y el estado de la IDE.
pub fn integrar(confirmar: bool) -> Result<Value, String> {
    if !confirmar {
        return Err("confirm_required".to_string());
    }
    let mut pasos: Vec<Value> = Vec::new();

    // 1) GUI Gate
    match crate::antigravity_endpoint::aplicar_gate(true) {
        Ok(v) => pasos.push(json!({ "paso": "gate_gui", "ok": true, "detalle": v })),
        Err(e) => {
            let ya = e.starts_with("sin_cambios");
            pasos.push(json!({
                "paso": "gate_gui",
                "ok": ya,
                "detalle": e,
                "nota": if ya { "it was already patched (the original condition does not appear any more)" } else { "" },
            }));
        }
    }

    // 2) Language server endpoint
    match crate::antigravity_endpoint::aplicar_endpoint(
        crate::antigravity_endpoint::PUERTO_GATEWAY,
        true,
    ) {
        Ok(v) => pasos.push(json!({ "paso": "endpoint_ls", "ok": true, "detalle": v })),
        Err(e) => pasos.push(json!({ "paso": "endpoint_ls", "ok": false, "detalle": e })),
    }

    // 3) Registration of the model in the IDE state
    let cfg = crate::antigravity_bridge::BridgeConfig::default();
    let bridge = match crate::antigravity_bridge::AntigravityBridge::new(&cfg) {
        Ok(b) => b,
        Err(e) => {
            return Err(format!(
                "the bridge with the language server could not be opened: {e} (start Antigravity: am start -n com.agy)"
            ))
        }
    };
    let spec = ModelSpec::new(DEFAULT_LABEL, DEFAULT_BASE_URL);
    match register(&bridge, &spec) {
        Ok(v) => pasos.push(json!({ "paso": "registro_modelo", "ok": true, "detalle": v })),
        Err(e) => pasos.push(json!({
            "paso": "registro_modelo",
            "ok": false,
            "detalle": e.to_string(),
            "nota": "the language server has to be alive (am force-stop com.agy restarts it)",
        })),
    }

    // 4) Leave it as selected model
    match select_as_default(&bridge, DEFAULT_LABEL) {
        Ok(v) => pasos.push(json!({ "paso": "modelo_seleccionado", "ok": true, "detalle": v })),
        Err(e) => pasos.push(json!({
            "paso": "modelo_seleccionado",
            "ok": false,
            "detalle": e.to_string(),
        })),
    }

    let completos = pasos
        .iter()
        .filter(|p| p.get("ok").and_then(|v| v.as_bool()).unwrap_or(false))
        .count();
    Ok(json!({
        "ok": completos == pasos.len(),
        "pasos_ok": completos,
        "pasos_total": pasos.len(),
        "pasos": pasos,
        "estado": integracion_estado(),
        "efecto": "the Antigravity GUI uses the MegaDaemon gateway as the model (megadaemon) and its tools (the live catalog of MegaDaemon).",
        "aviso": "the gate lives in the web bundle: if the app regenerates it, it has to be applied again (the 'integrar' action again).",
    }))
}

// ---------------------------------------------------------------------------
// Tool MCP (CLI parity)
// ---------------------------------------------------------------------------

/// Definición de la tool MCP.
pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "antigravity_model",
            "description": "Custom models (BYOM) of Antigravity: the 'model' of the IDE is ALWAYS the canonical MegaDaemon gateway. Actions: list (the ones there are now), register (registers 'megadaemon' -> http://127.0.0.1:9090), remove (removes one), provider_key (writes the provider credential in mcp_config.json), INTEGRAR (merge: patches the GUI gate so that the custom models are enabled in Android + patches the endpoint of the language server + registers the model + leaves it selected) and integracion_estado (audits the 4 points). Registering, removing or integrating MODIFIES the state of the IDE: it requires confirm=true.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["list", "register", "remove", "provider_key", "integrar", "integracion_estado"], "default": "list" },
                    "label": { "type": "string", "default": "megadaemon", "description": "Label of the model (chatModelName)." },
                    "base_url": { "type": "string", "default": "http://127.0.0.1:9090", "description": "Base URL of the model (modelName): the MegaDaemon gateway." },
                    "api_key": { "type": "string", "description": "Provider credential (only for provider_key)." },
                    "config_path": { "type": "string", "description": "Path of mcp_config.json (by default the Antigravity one on the phone)." },
                    "confirm": { "type": "boolean", "default": false }
                }
            }
        }
    ])
}

/// El `dispatch` devuelve el **valor crudo** (`{"ok":…}`): el envoltorio MCP
/// (`content` + `structuredContent` + `isError`) lo pone la capa que despacha
/// (`mcp_server::dispatch_tool` / `mcp_ext`), igual que con el resto de tools.
fn wrap(v: Value) -> Value {
    v
}

/// Despacha la tool MCP.  `None` = el nombre no es de este módulo.
pub fn dispatch(name: &str, args: &Value) -> Option<Value> {
    if name != "antigravity_model" {
        return None;
    }
    let s = |k: &str| {
        args.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let accion = {
        let a = s("action");
        if a.trim().is_empty() {
            "list".to_string()
        } else {
            a
        }
    };
    let confirm = args
        .get("confirm")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let label = {
        let l = s("label");
        if l.trim().is_empty() {
            DEFAULT_LABEL.to_string()
        } else {
            l
        }
    };
    let base_url = {
        let u = s("base_url");
        if u.trim().is_empty() {
            DEFAULT_BASE_URL.to_string()
        } else {
            u
        }
    };

    // The writes modify the state of the IDE: they require confirmation.
    if matches!(
        accion.as_str(),
        "register" | "remove" | "provider_key" | "integrar"
    ) && !confirm
    {
        return Some(wrap(json!({
            "ok": false,
            "error": "confirm_required",
            "hint": "this action modifies the Antigravity state: repeat it with confirm=true",
        })));
    }

    match accion.as_str() {
        "register" => {
            let cfg = crate::antigravity_bridge::BridgeConfig::default();
            let b = match AntigravityBridge::new(&cfg) {
                Ok(b) => b,
                Err(e) => return Some(wrap(json!({ "ok": false, "error": e.to_string() }))),
            };
            let spec = ModelSpec::new(&label, &base_url);
            match register(&b, &spec) {
                Ok(_) => {
                    let modelos = current_models(&b).unwrap_or_default();
                    Some(wrap(json!({
                        "ok": true,
                        "registrado": summary(&model_info(&spec)),
                        "modelos": modelos.iter().map(|(k, i)| json!({"label": k, "info": summary(i)})).collect::<Vec<_>>(),
                    })))
                }
                Err(e) => Some(wrap(json!({ "ok": false, "error": e.to_string() }))),
            }
        }
        "integrar" => {
            // The FUSION: patches the GUI gate, the LS endpoint,
            // registers the model and leaves it selected.  Without aborting in
            // First failure: the report says what happened and what didn't.
            match integrar(confirm) {
                Ok(v) => Some(wrap(v)),
                Err(e) => Some(wrap(json!({ "ok": false, "error": e }))),
            }
        }
        "integracion_estado" | "integracion" => Some(wrap(integracion_estado())),
        "remove" => {
            let cfg = crate::antigravity_bridge::BridgeConfig::default();
            let b = match AntigravityBridge::new(&cfg) {
                Ok(b) => b,
                Err(e) => return Some(wrap(json!({ "ok": false, "error": e.to_string() }))),
            };
            match remove(&b, &label) {
                Ok(_) => Some(wrap(json!({ "ok": true, "quitado": label }))),
                Err(e) => Some(wrap(json!({ "ok": false, "error": e.to_string() }))),
            }
        }
        "provider_key" => {
            let ruta = {
                let p = s("config_path");
                if p.trim().is_empty() {
                    AGY_MCP_CONFIG.to_string()
                } else {
                    p
                }
            };
            let key = s("api_key");
            if key.trim().is_empty() {
                return Some(wrap(json!({
                    "ok": false,
                    "error": "api_key is missing",
                    "hint": "the credential is injected here: it is never saved in the repo",
                })));
            }
            let crudo = match std::fs::read_to_string(&ruta) {
                Ok(c) => c,
                Err(e) => {
                    return Some(wrap(
                        json!({ "ok": false, "error": format!("{ruta} could not be read: {e}") }),
                    ))
                }
            };
            let nuevo = match patch_provider_key(&crudo, &label, &key) {
                Ok(n) => n,
                Err(e) => return Some(wrap(json!({ "ok": false, "error": e }))),
            };
            // Backup before writing (the file is from the app).
            let bak = format!("{ruta}.bak-megadaemon");
            let _ = std::fs::write(&bak, &crudo);
            match std::fs::write(&ruta, &nuevo) {
                Ok(()) => Some(wrap(json!({
                    "ok": true,
                    "ruta": ruta,
                    "respaldo": bak,
                    "proveedor": label,
                    "clave_escrita": true,
                }))),
                Err(e) => Some(wrap(
                    json!({ "ok": false, "error": format!("escribir {ruta}: {e}") }),
                )),
            }
        }
        _ => {
            let cfg = crate::antigravity_bridge::BridgeConfig::default();
            let b = match AntigravityBridge::new(&cfg) {
                Ok(b) => b,
                Err(e) => return Some(wrap(json!({ "ok": false, "error": e.to_string() }))),
            };
            match current_models(&b) {
                Ok(modelos) => Some(wrap(json!({
                    "ok": true,
                    "n": modelos.len(),
                    "modelos": modelos.iter().map(|(k, i)| json!({"label": k, "info": summary(i)})).collect::<Vec<_>>(),
                }))),
                Err(e) => Some(wrap(json!({ "ok": false, "error": e.to_string() }))),
            }
        }
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn el_model_info_usa_los_mismos_campos_que_la_gui() {
        let spec = ModelSpec::new("megadaemon", "http://127.0.0.1:9090");
        let v = model_info(&spec);
        assert_eq!(v["modelId"], MODEL_ID_BYOM);
        assert_eq!(v["apiProvider"], API_PROVIDER_EVERGREEN);
        assert_eq!(v["chatModelName"], "megadaemon");
        assert_eq!(v["modelName"], "http://127.0.0.1:9090");
        assert_eq!(v["maxTokens"], DEFAULT_MAX_TOKENS);
        assert_eq!(v["modelFeatures"]["supportsToolCalls"], true);
        assert_eq!(v["modelFeatures"]["supportsImages"], false);
        assert_eq!(v["modelFeatures"]["zeroShotCapable"], true);
    }

    # [test]
    fn el_payload_lleva_el_mapa_bajo_custom_models_config() {
        let modelos = vec![("megadaemon".to_string(), model_info(&ModelSpec::default()))];
        let p = app_state_payload(&modelos);
        assert!(p["appState"]["customModelsConfig"]["customModels"]["megadaemon"].is_object());
    }

    # [test]
    fn lee_los_modelos_del_app_state() {
        let state = json!({
            "customModelsConfig": {"customModels": {
                "megadaemon": {"chatModelName": "megadaemon", "modelName": "http://x"},
                "otro": {"chatModelName": "otro"}
            }}
        });
        let ms = custom_models_from_app_state(&state);
        assert_eq!(ms.len(), 2);
        assert_eq!(ms[0].0, "megadaemon");
        // Also with the "appState" wrapper (what the RPC returns).
        let envuelto = json!({"appState": state});
        assert_eq!(custom_models_from_app_state(&envuelto).len(), 2);
    }

    # [test]
    fn app_state_vacio_no_peta() {
        assert!(custom_models_from_app_state(&json!({})).is_empty());
        assert!(custom_models_from_app_state(&Value::Null).is_empty());
    }

    # [test]
    fn el_resumen_no_trae_secretos() {
        let s = summary(&model_info(&ModelSpec::default()));
        assert_eq!(s["label"], "megadaemon");
        assert_eq!(s["base_url"], DEFAULT_BASE_URL);
        assert!(s.get("api_key").is_none());
    }

    # [test]
    fn la_clave_de_proveedor_se_lee_y_se_escribe() {
        let crudo = r#"{"mcpServers":{"x":{"url":"u"}},"providers":{"minimax":{"api_key":"K"}}}"#;
        assert_eq!(provider_key(crudo, "minimax").as_deref(), Some("K"));
        assert!(provider_key(crudo, "otro").is_none());
        let nuevo = patch_provider_key(crudo, "megadaemon", "NUEVA").unwrap();
        assert_eq!(provider_key(&nuevo, "megadaemon").as_deref(), Some("NUEVA"));
        // What was there is not broken.
        assert_eq!(provider_key(&nuevo, "minimax").as_deref(), Some("K"));
        assert!(nuevo.contains("\"mcpServers\""));
    }

    # [test]
    fn un_mcp_config_roto_no_peta() {
        assert!(patch_provider_key("{no es json", "x", "y").is_err());
    }
}
