//! The LIVE model catalog: the real prices, fetched from the API.
//!
//! MEASURED (2026-12-03): the canonical table (`price_table`) has 60 models
//! and is a SNAPSHOT: it has to be updated by hand.  The real catalog of
//! OpenRouter has **468 models** (measured) and **15 of them are FREE**
//! (measured): the boss asked for the list to update ITSELF and for the
//! free models to be found and registered automatically.
//!
//! This module fetches the real API, saves the snapshot in the state dir
//! (so it also works offline, and so the numbers can be compared with the
//! table), and serves it: the counts, the free ones, the search and the
//! subscription plans.
//!
//! NOTHING IS INVENTED: every number comes from the API response; if the
//! fetch fails, the previous snapshot is served with the reason.

use serde_json::{json, Value};

/// The public catalog API (no key needed).
pub const OPENROUTER_MODELS: &str = "https://openrouter.ai/api/v1/models";

/// Where the snapshot lives.
pub fn ruta() -> String {
    format!("{}/models-live.json", crate::cockpit_server::state_dir())
}

/// Seconds since the epoch.
fn ahora() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Fetches the REAL catalog and normalizes it.
pub fn fetch() -> Result<Value, String> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(30)))
        .timeout_connect(Some(std::time::Duration::from_secs(8)))
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let resp = agent
        .get(OPENROUTER_MODELS)
        .call()
        .map_err(|e| e.to_string())?;
    let code = resp.status().as_u16();
    if code >= 400 {
        return Err(format!("the catalog answered HTTP {}", code));
    }
    let texto = resp
        .into_body()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let body: Value = serde_json::from_str(&texto).map_err(|e| e.to_string())?;
    Ok(normaliza(&body))
}

/// Normalizes the raw API into the shape the daemon uses.
fn normaliza(body: &Value) -> Value {
    let mut modelos: Vec<Value> = Vec::new();
    let data = body
        .get("data")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    for m in data {
        let id = m
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if id.is_empty() {
            continue;
        }
        let precio = m.get("pricing").cloned().unwrap_or(json!({}));
        // MEASURED (2026-12-03): a model WITHOUT published price is not
        // free: it is UNKNOWN.  Before it was counted as free (0
        // "there is no data" and the 0 of "it is free" are the same number) and the
        // router could be believed that a payment model costs nothing.
        let prompt_txt = precio.get("prompt").and_then(|v| v.as_str());
        let completion_txt = precio.get("completion").and_then(|v| v.as_str());
        let prompt = prompt_txt.and_then(|s| s.parse::<f64>().ok());
        let completion = completion_txt.and_then(|s| s.parse::<f64>().ok());
        // The API publishes USD per TOKEN; the daemon works per 1M.
        let ent = prompt.map(|p| p * 1_000_000.0);
        let sal = completion.map(|c| c * 1_000_000.0);
        let gratis = matches!((ent, sal), (Some(e), Some(s)) if e <= 0.0 && s <= 0.0);
        let (vendor, modelo) = match id.split_once('/') {
            Some((v, m)) => (v.to_string(), m.to_string()),
            None => (String::new(), id.clone()),
        };
        modelos.push(json!({
            "id": id,
            "vendor": vendor,
            "model": modelo,
            "name": m.get("name").and_then(|v| v.as_str()).unwrap_or(&id),
            "context_length": m.get("context_length").and_then(|v| v.as_u64()).unwrap_or(0),
            "usd_per_1m_input": ent,
            "usd_per_1m_output": sal,
            "priced": ent.is_some() && sal.is_some(),
            "free": gratis,
            "created": m.get("created").and_then(|v| v.as_u64()).unwrap_or(0),
        }));
    }
    let total = modelos.len();
    let libres = modelos.iter().filter(|m| m["free"] == json!(true)).count();
    let mut proveedores: Vec<String> = modelos
        .iter()
        .filter_map(|m| m.get("vendor").and_then(|v| v.as_str()))
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect();
    proveedores.sort();
    proveedores.dedup();
    json!({
        "ok": true,
        "source": "openrouter",
        "source_url": OPENROUTER_MODELS,
        "captured_at": ahora(),
        "captured_at_iso": crate::delegate::iso_from_epoch(ahora()),
        "total": total,
        "free": libres,
        "providers": proveedores.len(),
        "models": modelos,
    })
}

/// The saved snapshot (None if it was never fetched).
pub fn cargar() -> Option<Value> {
    let raw = std::fs::read_to_string(ruta()).ok()?;
    serde_json::from_str::<Value>(&raw).ok()
}

/// Fetches, saves and returns the catalog.
pub fn refrescar() -> Result<Value, String> {
    let v = fetch()?;
    let dir = crate::cockpit_server::state_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("mkdir {}: {}", dir, e))?;
    let body = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    std::fs::write(ruta(), body).map_err(|e| format!("write {}: {}", ruta(), e))?;
    Ok(v)
}

/// The free models of the saved snapshot.
pub fn libres(cat: &Value) -> Vec<Value> {
    cat.get("models")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter(|m| m["free"] == json!(true))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

/// Searches the saved snapshot (the id, the name and the vendor).
pub fn buscar(cat: &Value, q: &str, limite: usize) -> Vec<Value> {
    let q = q.trim().to_ascii_lowercase();
    let Some(arr) = cat.get("models").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut out: Vec<Value> = Vec::new();
    for m in arr {
        if !q.is_empty() {
            let id = m
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let nombre = m
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let vendor = m
                .get("vendor")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !id.contains(&q) && !nombre.contains(&q) && !vendor.contains(&q) {
                continue;
            }
        }
        out.push(m.clone());
        if out.len() >= limite {
            break;
        }
    }
    out
}

/// The view for the UI: the snapshot (or the reason why there is none),
/// the free models and the subscription plans.
pub fn vista(q: &str) -> Value {
    let cat = match cargar() {
        Some(c) => c,
        None => json!({
            "ok": false,
            "source": "openrouter",
            "source_url": OPENROUTER_MODELS,
            "total": 0,
            "free": 0,
            "models": [],
            "error": "the live catalog has never been fetched (press Refresh)",
        }),
    };
    let limite = 200usize;
    let resultados = buscar(&cat, q, limite);
    json!({
        "ok": cat.get("ok").cloned().unwrap_or(json!(true)),
        "generated_at": crate::delegate::iso_from_epoch(ahora()),
        "catalog": {
            "source": cat.get("source").cloned().unwrap_or(json!("openrouter")),
            "source_url": cat.get("source_url").cloned().unwrap_or(json!(OPENROUTER_MODELS)),
            "captured_at": cat.get("captured_at").cloned().unwrap_or(Value::Null),
            "captured_at_iso": cat.get("captured_at_iso").cloned().unwrap_or(Value::Null),
            "total": cat.get("total").cloned().unwrap_or(json!(0)),
            "free": cat.get("free").cloned().unwrap_or(json!(0)),
            "providers": cat.get("providers").cloned().unwrap_or(json!(0)),
            "error": cat.get("error").cloned().unwrap_or(Value::Null),
        },
        "query": q,
        "models": resultados,
        "free_models": libres(&cat),
        "subscriptions": crate::price_table::subscription_book(),
    })
}
