//! Secretos del agente: los proveedores (key, endpoint, modelo) viven en
//! Google Drive y el daemon los instala en su vault local (0600).
//!
//! POR QUE EXISTE
//! --------------
//! The boss (2026-12-03): "you can upload the secrets to Google Drive,
//! document them well and explain everything clearly".  The device already
//! has Drive credentials (the bus and the backups use them), so the vault
//! can be provisioned from Drive without ADB and without anybody typing a
//! key on a phone screen.
//!
//! REGLAS (no negociables)
//! -----------------------
//! * the report NEVER carries the key: only its `sha16` (16 hex chars);
//! * the document is validated BEFORE the vault is touched;
//! * an unreadable document is NOT a crash: the daemon keeps running with
//!   the vault it had;
//! * the same validation as the cockpit (`validate_provider_id` and
//!   `validar_endpoint`) is reused, so a secret from Drive cannot open a
//!   door the UI cannot.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::providers::{ProviderEntry, ProviderVault};

/// The name of the secrets document in Drive.
pub const FICHERO_SECRETOS: &str = "megadaemon-secretos.json";

/// Drive API (files).
pub const DRIVE_API: &str = "https://www.googleapis.com/drive/v3/files";

/// A provider declared in the secrets document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SecretoProveedor {
    /// Provider id (the key in the vault): `openrouter`, `groq`, ...
    pub id: String,
    /// Full endpoint of the chat API.
    #[serde(default)]
    pub endpoint: String,
    /// Model to use with that provider.
    #[serde(default)]
    pub model: String,
    /// The API key (never logged, never reported).
    #[serde(default)]
    pub api_key: String,
    /// Whether the provider is enabled after installing it.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Whether it becomes the default model.
    #[serde(default)]
    pub default_model: bool,
}

fn default_true() -> bool {
    true
}

/// The document that lives in Drive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentoSecretos {
    /// Document version (1 = the current one).
    #[serde(default = "uno")]
    pub version: u32,
    /// The providers to install.
    #[serde(default)]
    pub providers: Vec<SecretoProveedor>,
    /// The other secrets (not chat providers): the GitHub token, ...
    ///
    /// MEASURED (2026-12-03, the boss): "not only the OpenRouter key, also
    /// GitHub".  Each one has its own slot in the daemon (0600) and its own
    /// verification.
    #[serde(default)]
    pub tokens: std::collections::BTreeMap<String, String>,
}

fn uno() -> u32 {
    1
}

/// Parses the secrets document.
///
/// The document may be `{"providers": [...]}` or a bare array.  Anything
/// else is an error with a readable reason: a broken document must never
/// be applied half-way.
pub fn parsear(documento: &str) -> Result<DocumentoSecretos, String> {
    let texto = documento.trim();
    if texto.is_empty() {
        return Err("the secrets document is empty".to_string());
    }
    let doc: DocumentoSecretos = match serde_json::from_str(texto) {
        Ok(d) => d,
        Err(_) => {
            // A bare array is also accepted (the simplest possible format).
            let v: Value = serde_json::from_str(texto)
                .map_err(|e| format!("the secrets document is not valid JSON: {e}"))?;
            if !v.is_array() {
                return Err("the secrets document is neither an object nor an array".to_string());
            }
            DocumentoSecretos {
                version: 1,
                providers: serde_json::from_value(v).map_err(|e| {
                    format!("the providers of the secrets document are invalid: {e}")
                })?,
                tokens: std::collections::BTreeMap::new(),
            }
        }
    };
    if doc.providers.is_empty() && doc.tokens.is_empty() {
        return Err("the secrets document has no providers and no tokens".to_string());
    }
    Ok(doc)
}

/// The short fingerprint of a secret: 16 hex chars of its SHA-256.
///
/// It is what the report and the logs carry: enough to tell whether the
/// installed key is the expected one, useless to use it.
pub fn sha16(texto: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(texto.as_bytes());
    let hex = hex(&h.finalize());
    // MEASURED (2026-12-04): the fingerprint was cut at 16 characters, a
    // constant.  Now the knob `proveedores.secretos_sha_chars` decides it
    // (never longer than the digest itself).
    let n = (crate::effective_config::u64_de("proveedores.secretos_sha_chars", 16) as usize)
        .min(hex.len());
    hex[..n].to_string()
}

fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        s.push_str(&format!("{:02x}", x));
    }
    s
}

/// Installs the secrets into a vault (in memory) and returns the report.
///
/// The report NEVER contains a key: only the id, the model and the sha16 of
/// the key that was installed.
pub fn aplicar_en(vault: &mut ProviderVault, secretos: &[SecretoProveedor]) -> Value {
    let mut aplicados: Vec<Value> = Vec::new();
    let mut errores: Vec<Value> = Vec::new();
    for s in secretos {
        let id = match crate::providers::validate_provider_id(&s.id) {
            Ok(v) => v,
            Err(e) => {
                errores.push(json!({ "id": s.id, "error": e }));
                continue;
            }
        };
        let endpoint = match crate::providers::validar_endpoint(&s.endpoint) {
            Ok(v) => v,
            Err(e) => {
                errores.push(json!({ "id": id, "error": e }));
                continue;
            }
        };
        let existente = vault.providers.iter().position(|p| p.id == id);
        let creado = existente.is_none();
        let indice = match existente {
            Some(i) => i,
            None => {
                vault.providers.push(ProviderEntry {
                    id: id.clone(),
                    name: id.clone(),
                    vendor: "Drive".to_string(),
                    endpoint: endpoint.clone(),
                    model: s.model.clone(),
                    api_key: String::new(),
                    auth_type: "bearer".to_string(),
                    tier: "custom".to_string(),
                    free_signup_url: String::new(),
                    enabled: s.enabled,
                    supports_reasoning: true,
                    modo: String::new(),
                });
                vault.providers.len() - 1
            }
        };
        {
            let p = &mut vault.providers[indice];
            // The endpoint goes FIRST: changing it empties the stored key
            // (the rule of the cockpit), so the key of the document has to
            // be written after it or it would be lost.
            p.endpoint = endpoint;
            if !s.model.trim().is_empty() {
                p.model = s.model.trim().to_string();
            }
            if !s.api_key.trim().is_empty() {
                p.api_key = s.api_key.trim().to_string();
                p.auth_type = "bearer".to_string();
            }
            p.enabled = s.enabled;
        }
        if s.default_model {
            vault.default_model = id.clone();
        }
        let key = vault.providers[indice].api_key.clone();
        aplicados.push(json!({
            "id": id,
            "model": vault.providers[indice].model,
            "endpoint": vault.providers[indice].endpoint,
            "enabled": s.enabled,
            "created": creado,
            "default_model": s.default_model,
            "key_sha16": if key.is_empty() { Value::Null } else { json!(sha16(&key)) },
        }));
    }
    json!({
        "ok": errores.is_empty(),
        "applied": aplicados,
        "errors": errores,
        "default_model": vault.default_model,
        "note": "the report never carries a key: only its sha16",
    })
}

/// Installs the OTHER secrets (the ones that are not chat providers).
///
/// Each one goes to its own slot in the daemon (0600) and is verified by
/// the module that owns it: the GitHub token is checked against the GitHub
/// API before it is planted, so a broken token is REPORTED instead of
/// planted.
pub fn aplicar_tokens(tokens: &std::collections::BTreeMap<String, String>) -> Value {
    let mut aplicados: Vec<Value> = Vec::new();
    let mut errores: Vec<Value> = Vec::new();
    for (nombre, valor) in tokens {
        let v = match nombre.as_str() {
            "github" | "github_token" => crate::credenciales::github_token(valor),
            otro => json!({
                "ok": false,
                "motivo": format!("unknown secret slot: {}", otro)
            }),
        };
        if v["ok"] == json!(true) {
            aplicados.push(json!({
                "name": nombre,
                "sha16": v["sha16"].clone(),
                "detail": v["motivo"].clone(),
            }));
        } else {
            errores.push(json!({
                "name": nombre,
                "error": v["motivo"].clone(),
            }));
        }
    }
    json!({ "applied": aplicados, "errors": errores })
}

/// HTTP transport (injectable, so the tests do not need the network).
pub trait Transport: Send + Sync {
    /// GET with a Bearer header.  Returns `(status, body)`.
    fn get(&self, url: &str, bearer: &str) -> Result<(u16, String), String>;
}

/// The real transport (ureq, no fork, no curl).
pub struct UreqTransport;

impl Transport for UreqTransport {
    fn get(&self, url: &str, bearer: &str) -> Result<(u16, String), String> {
        let config = ureq::Agent::config_builder()
            // MEASURED (2026-12-04): the timeouts of the Drive request were
            // constants (30 s and 10 s).  Now they are knobs.
            .timeout_global(Some(std::time::Duration::from_secs(
                crate::effective_config::u64_de("proveedores.secretos_timeout_s", 30),
            )))
            .timeout_connect(Some(std::time::Duration::from_secs(
                crate::effective_config::u64_de("proveedores.secretos_timeout_conexion_s", 10),
            )))
            .http_status_as_error(false)
            .build();
        let agent = ureq::Agent::new_with_config(config);
        let mut r = agent.get(url);
        if !bearer.trim().is_empty() {
            r = r.header("Authorization", &format!("Bearer {}", bearer.trim()));
        }
        match r.call() {
            Ok(resp) => {
                let status = resp.status().as_u16();
                let body = resp.into_body().read_to_string().unwrap_or_default();
                Ok((status, body))
            }
            Err(e) => Err(format!("GET {url}: {e}")),
        }
    }
}

/// Percent-encodes the characters that break a query string.
fn url_encode(texto: &str) -> String {
    let mut out = String::new();
    for b in texto.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// The URL that finds the secrets document by name.
pub fn url_buscar(nombre: &str) -> String {
    format!(
        "{DRIVE_API}?q=name%3D%27{}%27&fields=files(id,name,modifiedTime,size)&pageSize=10&supportsAllDrives=true",
        url_encode(nombre)
    )
}

/// The URL that downloads a Drive file.
pub fn url_descargar(file_id: &str) -> String {
    format!(
        "{DRIVE_API}/{}?alt=media&supportsAllDrives=true",
        url_encode(file_id)
    )
}

/// Extracts the id of the document from the answer of the search.
pub fn id_del_documento(cuerpo: &str) -> Option<String> {
    let v: Value = serde_json::from_str(cuerpo).ok()?;
    let files = v.get("files")?.as_array()?;
    let mut mejor: Option<(String, String)> = None;
    for f in files {
        let id = f.get("id")?.as_str()?.to_string();
        let nombre = f
            .get("name")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let ts = f
            .get("modifiedTime")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        match &mejor {
            Some((_, t)) if t >= &ts => {}
            _ => mejor = Some((id, ts)),
        }
        let _ = nombre;
    }
    mejor.map(|(id, _)| id)
}

/// Installs the secrets that live in Drive (the real path).
pub fn aplicar_desde_drive(state_dir: &str) -> Result<Value, String> {
    aplicar_desde_drive_con(state_dir, &UreqTransport)
}

/// Installs the secrets that live in Drive, with an injectable transport.
pub fn aplicar_desde_drive_con(state_dir: &str, t: &dyn Transport) -> Result<Value, String> {
    let token =
        crate::google_auth::token(Some(state_dir)).map_err(|e| format!("no Drive token: {e}"))?;
    let (status, cuerpo) = t.get(&url_buscar(FICHERO_SECRETOS), &token.access_token)?;
    if status != 200 {
        return Err(format!("Drive answered {} to the search", status));
    }
    let id =
        id_del_documento(&cuerpo).ok_or_else(|| format!("no '{}' in Drive", FICHERO_SECRETOS))?;
    let (status, cuerpo) = t.get(&url_descargar(&id), &token.access_token)?;
    if status != 200 {
        return Err(format!("Drive answered {} to the download", status));
    }
    let secretos = parsear(&cuerpo)?;
    let mut vault = crate::providers::load_vault();
    let informe = aplicar_en(&mut vault, &secretos.providers);
    crate::providers::save_vault_at(&crate::providers::providers_path(), &vault)
        .map_err(|e| format!("the vault could not be saved: {e}"))?;
    let tokens = aplicar_tokens(&secretos.tokens);
    Ok(json!({
        "ok": informe["ok"] == json!(true)
            && tokens["errors"].as_array().map(|a| a.is_empty()).unwrap_or(true),
        "source": "drive",
        "file": FICHERO_SECRETOS,
        "applied": informe["applied"].clone(),
        "errors": informe["errors"].clone(),
        "tokens": tokens,
        "default_model": informe["default_model"].clone(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secreto(id: &str, key: &str) -> SecretoProveedor {
        SecretoProveedor {
            id: id.to_string(),
            endpoint: "https://openrouter.ai/api/v1/chat/completions".to_string(),
            model: "openai/gpt-4o-mini".to_string(),
            api_key: key.to_string(),
            enabled: true,
            default_model: true,
        }
    }

    #[test]
    fn el_documento_se_parsea() {
        let d = r#"{"version":1,"providers":[{"id":"openrouter","endpoint":"https://openrouter.ai/api/v1/chat/completions","model":"openai/gpt-4o-mini","api_key":"sk-or-v1-x"}]}"#;
        let s = parsear(d).unwrap();
        assert_eq!(s.providers.len(), 1);
        assert_eq!(s.providers[0].id, "openrouter");
        assert_eq!(s.providers[0].model, "openai/gpt-4o-mini");
    }

    #[test]
    fn un_documento_roto_no_se_aplica() {
        assert!(parsear("").is_err());
        assert!(parsear("{").is_err());
        assert!(parsear(r#"{"providers":[]}"#).is_err());
        assert!(parsear(r#"{"providers":[],"tokens":{}}"#).is_err());
    }

    #[test]
    fn el_informe_nunca_lleva_la_key() {
        let mut v = ProviderVault {
            default_model: String::new(),
            providers: Vec::new(),
        };
        let r = aplicar_en(&mut v, &[secreto("openrouter", "sk-or-v1-secreto")]);
        let texto = r.to_string();
        assert!(
            !texto.contains("sk-or-v1-secreto"),
            "the key leaked: {}",
            texto
        );
        assert!(
            texto.contains(&sha16("sk-or-v1-secreto")),
            "the sha16 must travel"
        );
    }

    #[test]
    fn la_key_se_instala_en_el_vault() {
        let mut v = ProviderVault {
            default_model: String::new(),
            providers: Vec::new(),
        };
        aplicar_en(&mut v, &[secreto("openrouter", "sk-or-v1-secreto")]);
        assert_eq!(v.providers.len(), 1);
        assert_eq!(v.providers[0].api_key, "sk-or-v1-secreto");
        assert_eq!(
            v.providers[0].endpoint,
            "https://openrouter.ai/api/v1/chat/completions"
        );
        assert_eq!(v.default_model, "openrouter");
    }

    #[test]
    fn un_id_invalido_no_entra_al_vault() {
        let mut v = ProviderVault {
            default_model: String::new(),
            providers: Vec::new(),
        };
        let r = aplicar_en(&mut v, &[secreto("Open Router!/..", "k")]);
        assert!(v.providers.is_empty(), "the vault must stay clean");
        assert_eq!(r["ok"], json!(false));
    }

    #[test]
    fn el_buscador_de_drive_elige_el_fichero_mas_nuevo() {
        let cuerpo = r#"{"files":[{"id":"viejo","name":"megadaemon-secretos.json","modifiedTime":"2026-12-01T00:00:00Z"},{"id":"nuevo","name":"megadaemon-secretos.json","modifiedTime":"2026-12-03T00:00:00Z"}]}"#;
        assert_eq!(id_del_documento(cuerpo).as_deref(), Some("nuevo"));
        assert_eq!(id_del_documento(r#"{"files":[]}"#), None);
    }

    #[test]
    fn la_url_de_busqueda_va_codificada() {
        let u = url_buscar(FICHERO_SECRETOS);
        assert!(u.contains("name%3D%27megadaemon-secretos.json%27"), "{}", u);
        assert!(u.starts_with(DRIVE_API));
    }
}
