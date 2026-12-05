//! The AUTO-IMPROVEMENT THAT CREATES CONFIGURATION: the system learns from
//! FOUR sources and writes the configuration that suits it.
//!
//! MEASURED (2026-12-03, the boss): "I want ... the system to improve and
//! adapt by itself and create configurations according to use, experience,
//! errors and research".
//!
//! MEASURED (2026-12-03): the delegation engine (delegate.rs) already learned
//! from the history of the accounts (usage), but (a) three sources were
//! missing and (b) what it learned did NOT become configuration: it only
//! moved priorities and budgets inside its own state file.
//!
//! MEASURED (2026-12-03): of the 61 knobs that the configuration engine
//! documents (config_efectiva.rs) only 5 were read by the code.  A knob that
//! nobody reads is decoration: that is why this module writes ONLY in knobs
//! that are really used, and it says which one.
//!
//! THE FOUR SOURCES (each one measured, not supposed):
//!   * usage      - the journal of the planner (executions, failures) and the
//!                   real spend of the day.
//!   * experience - what the USER corrected by hand (the manual changes of
//!                   the journal, the keys they edited).  The experience of
//!                   the boss RULES: if a key was edited by hand, the engine
//!                   proposes it but does not apply it.
//!   * error      - the error that repeats the most and the live alerts.
//!   * research   - the live catalog of models (what there is, what is
//!                   free, at what price).
//!
//! Every proposal comes from a MEASURED fact, carries its reason and the
//! source it comes from, and is bounded to a safe range.  What is applied is
//! written down in the auto-improvement journal (the one the boss sees in
//! the UI).

use serde::Serialize;
use serde_json::{json, Value};

/// The source of a proposal: how the system is used.
pub const USO: &str = "usage";
/// The source of a proposal: what the user corrected by hand.
pub const EXPERIENCIA: &str = "experience";
/// The source of a proposal: the errors that repeat.
pub const ERRORES: &str = "error";
/// The source of a proposal: what the research (the live catalog) says.
pub const INVESTIGACION: &str = "research";

/// The evidence of the four sources.
#[derive(Clone, Debug, Default)]
pub struct Evidencia {
    /// Use: executions, failures and the real spend of the day.
    pub uso: Value,
    /// Experience: the manual corrections of the user.
    pub experiencia: Value,
    /// Errors: the error that repeats and the live alerts.
    pub errores: Value,
    /// Research: the live catalog of models and the price in use.
    pub investigacion: Value,
}

/// A change of configuration that the engine proposes.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Propuesta {
    /// The dotted key of the knob (for example `proveedores.timeout_s`).
    pub key: String,
    /// The new value.
    pub value: Value,
    /// Why (the measured fact that leads to it).
    pub reason: String,
    /// Where it comes from (`usage`, `experience`, `error`, `research`).
    pub source: String,
    /// The PROOF of the fact: the file and the line that hold it, plus the
    /// SHA-256 of that file.
    ///
    /// MEASURED (2026-12-04, the RE campaign): 45 of the 286 dossiers bring
    /// the same idea: what the system asserts has to carry the proof of
    /// where it comes from.  A proposal without evidence is an opinion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<EvidenciaFichero>,
}

/// The PROOF of a fact: the file and the line that hold it, plus the
/// SHA-256 of that file.
#[derive(Clone, Debug, Serialize)]
pub struct EvidenciaFichero {
    /// The file of the repository (relative to its root).
    pub file: String,
    /// The line that holds the fact (0 when the symbol was not found).
    pub line: u64,
    /// The SHA-256 of the file: the proof cannot be faked.
    pub sha256: String,
}

/// The root of the repository (the directory that holds `rust-core/`).
///
/// The daemon does not always run from the root (the tests run from the
/// crate), so the root is LOOKED FOR instead of assumed.
fn raiz_del_repo() -> Option<std::path::PathBuf> {
    let mut dir = std::env::current_dir().ok()?;
    for _ in 0..5 {
        if dir.join("rust-core/src/auto_config.rs").is_file() {
            return Some(dir);
        }
        dir = dir.parent()?.to_path_buf();
    }
    None
}

/// The proof of a fact: the file and the line that hold it.
///
/// The repository is not everywhere (the phone has the binary, not the
/// sources): without it there is NO proof, and the proposal simply does not
/// carry one.  The engine still works: it just says less.
pub fn evidencia_de(fichero: &str, simbolo: &str) -> Option<EvidenciaFichero> {
    let raiz = raiz_del_repo()?;
    let texto = std::fs::read_to_string(raiz.join(fichero)).ok()?;
    let line = texto
        .lines()
        .position(|l| l.contains(simbolo))
        .map(|i| i as u64 + 1)
        .unwrap_or(0);
    Some(EvidenciaFichero {
        file: fichero.to_string(),
        line,
        sha256: crate::self_update::sha256_hex(texto.as_bytes()),
    })
}

/// The proof of each source: the file and the line where the fact lives.
fn evidencia_de_fuente(source: &str) -> Option<EvidenciaFichero> {
    match source {
        USO => evidencia_de("rust-core/src/agent_mejora.rs", "pub fn analizar"),
        EXPERIENCIA => evidencia_de("rust-core/src/webui.rs", "pub fn diario_de_automejora"),
        ERRORES => evidencia_de("rust-core/src/alerts.rs", "pub fn list("),
        INVESTIGACION => evidencia_de("rust-core/src/price_table.rs", "pub fn fleet_cost"),
        _ => None,
    }
}

/// The keys that the user edited by hand (the experience of the boss).
///
/// MEASURED (2026-12-03): a knob that the user edited is a DECISION: the
/// engine proposes it but does not apply it.
pub fn claves_editadas() -> Vec<String> {
    let todas: Vec<String> = crate::effective_config::informe()
        .get("editado")
        .and_then(|e| e.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    // MEASURED (2026-12-03): the keys that the ENGINE wrote are NOT the
    // experience of the user: if they were, the engine could set a key only
    // once and never adapt it again.  The journal says who wrote what: only
    // the changes that are NOT from the engine count as the user.
    let del_motor: std::collections::BTreeSet<String> = crate::webui::diario_de_automejora()
        .get("entries")
        .and_then(|e| e.as_array())
        .map(|a| {
            a.iter()
                .filter(|e| {
                    let manual = e.get("source").and_then(|s| s.as_str()) == Some("manual");
                    let con_punto = e
                        .get("account")
                        .and_then(|a| a.as_str())
                        .map(|a| a.contains('.'))
                        .unwrap_or(false);
                    con_punto && !manual
                })
                .filter_map(|e| {
                    e.get("account")
                        .and_then(|a| a.as_str())
                        .map(|s| s.to_string())
                })
                .collect()
        })
        .unwrap_or_default();
    todas
        .into_iter()
        .filter(|k| !del_motor.contains(k))
        .collect()
}

/// The model that is being used right now (the one with the most spend).
fn modelo_en_uso() -> String {
    crate::providers::spend_report()
        .get("por_proveedor")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|p| p.get("modelo"))
        .and_then(|m| m.as_str())
        .unwrap_or("")
        .to_string()
}

/// The evidence of the four sources (each one measured).
pub fn evidencia() -> Evidencia {
    let a = crate::agent_mejora::analizar();
    let gasto = crate::providers::spend_report();
    let hoy = gasto.get("hoy").cloned().unwrap_or(Value::Null);

    // --- usage -----------------------------------------------------------
    let uso = json!({
        "executions": a.ejecuciones,
        "succeeded": a.exitos,
        "failed": a.fallos,
        "kinds": a.por_kind.len(),
        "kinds_with_failures": a.kinds_con_fallo.len(),
        "calls_today": hoy.get("calls_total").and_then(|v| v.as_u64()).unwrap_or(0),
        "tokens_today": hoy.get("tokens_total").and_then(|v| v.as_u64()).unwrap_or(0),
        "spend_today_usd": hoy.get("spend_usd").and_then(|v| v.as_f64()).unwrap_or(0.0),
        "budget_usd": hoy.get("limit_usd").and_then(|v| v.as_f64()).unwrap_or(0.0),
    });

    // --- experience ------------------------------------------------------
    let diario = crate::webui::diario_de_automejora();
    let manuales: Vec<Value> = diario
        .get("entries")
        .and_then(|e| e.as_array())
        .map(|a| {
            a.iter()
                .filter(|e| e.get("source").and_then(|s| s.as_str()) == Some("manual"))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let editadas = claves_editadas();
    let experiencia = json!({
        "manual_changes": manuales.len(),
        "last_manual": manuales.iter().rev().take(5).cloned().collect::<Vec<Value>>(),
        "edited_keys": editadas.len(),
        "edited": editadas,
    });

    // --- errors ----------------------------------------------------------
    let alertas = crate::alerts::list(None, false, 20);
    let errores = json!({
        "top_error": a.error_mayor.as_ref().map(|(e, n)| json!({ "error": e, "times": n })),
        "kinds_with_failures": a.kinds_con_fallo
            .iter()
            .map(|(k, n)| json!({ "kind": k, "failures": n }))
            .collect::<Vec<Value>>(),
        "alerts": alertas.get("total").and_then(|v| v.as_u64()).unwrap_or(0),
        "top_alerts": alertas.get("alerts").cloned().unwrap_or(json!([])),
    });

    // --- research --------------------------------------------------------
    let catalogo = crate::live_catalog::cargar();
    let total = catalogo
        .as_ref()
        .and_then(|c| c.get("total"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let libres = match catalogo.as_ref().and_then(|c| c.get("free")) {
        Some(v) if v.is_array() => v.as_array().map(|a| a.len() as u64).unwrap_or(0),
        Some(v) => v.as_u64().unwrap_or(0),
        None => 0,
    };
    let capturado = catalogo
        .as_ref()
        .and_then(|c| c.get("captured_at_iso"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let modelo = modelo_en_uso();
    // MEASURED (2026-12-03): with NO model in use the search would return
    // the first models of the catalog and the price would be attributed to
    // the wrong model: without a model there is no price.
    let en_catalogo = if modelo.trim().is_empty() {
        Vec::new()
    } else {
        catalogo
            .as_ref()
            .map(|c| crate::live_catalog::buscar(c, &modelo, 5))
            .unwrap_or_default()
    };
    let precio_in = en_catalogo
        .first()
        .and_then(|m| m.get("usd_per_1m_input"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let precio_out = en_catalogo
        .first()
        .and_then(|m| m.get("usd_per_1m_output"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let investigacion = json!({
        "catalogue_available": catalogo.is_some(),
        "captured_at": capturado,
        "models": total,
        "free_models": libres,
        "model_in_use": modelo,
        "model_in_catalogue": !en_catalogo.is_empty(),
        "price_input_per_1m": precio_in,
        "price_output_per_1m": precio_out,
    });

    Evidencia {
        uso,
        experiencia,
        errores,
        investigacion,
    }
}

/// The changes of configuration that the evidence proposes.
///
/// Every proposal comes from a measured fact, is bounded, and never touches a
/// key that the user edited by hand.
pub fn propuestas(ev: &Evidencia, editado: &[String]) -> Vec<Propuesta> {
    // MEASURED (2026-12-03): without evidence there is NO proposal: the engine
    // does not invent changes.
    if !ev.uso.is_object() {
        return Vec::new();
    }
    let mut out: Vec<Propuesta> = Vec::new();
    let bloqueado = |k: &str| editado.iter().any(|e| e == k);

    // 1) ERRORS: the timeout that repeats.
    let timeout_actual = crate::effective_config::u64_de("proveedores.timeout_s", 45);
    let top = ev
        .errores
        .get("top_error")
        .and_then(|t| t.get("error"))
        .and_then(|e| e.as_str())
        .unwrap_or("")
        .to_lowercase();
    if top.contains("timeout") || top.contains("timed out") {
        if timeout_actual < 300 && !bloqueado("proveedores.timeout_s") {
            let nuevo = ((timeout_actual * 3) / 2).clamp(10, 300);
            if nuevo != timeout_actual {
                out.push(Propuesta {
                    key: "proveedores.timeout_s".to_string(),
                    value: json!(nuevo),
                    reason: format!(
                        "the error that repeats is a timeout: raise the provider timeout from {}s to {}s",
                        timeout_actual, nuevo
                    ),
                    source: ERRORES.to_string(),
                    evidence: None,
                });
            }
        }
    } else if ev.uso.get("failed").and_then(|v| v.as_u64()).unwrap_or(0) == 0
        && timeout_actual > 45
        && !bloqueado("proveedores.timeout_s")
    {
        // Nothing failed: come back slowly to the default.
        let nuevo = timeout_actual.saturating_sub(15).max(45);
        out.push(Propuesta {
            key: "proveedores.timeout_s".to_string(),
            value: json!(nuevo),
            reason: format!(
                "nothing failed today: bring the provider timeout back from {}s to {}s",
                timeout_actual, nuevo
            ),
            source: USO.to_string(),
            evidence: None,
        });
    }

    // 2) USAGE: the daily budget against the real spend of the day.
    let gasto = ev
        .uso
        .get("spend_today_usd")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let presupuesto = crate::effective_config::f64_de("cuota.presupuesto_diario_usd", 5.0);
    if !bloqueado("cuota.presupuesto_diario_usd") && presupuesto > 0.0 {
        if gasto > presupuesto {
            let nuevo = (presupuesto * 0.5).max(0.1);
            out.push(Propuesta {
                key: "cuota.presupuesto_diario_usd".to_string(),
                value: json!(nuevo),
                reason: format!(
                    "the spend of today (${:.4}) is over the daily budget (${:.4}): lower it to ${:.4}",
                    gasto, presupuesto, nuevo
                ),
                source: USO.to_string(),
                evidence: None,
            });
        } else if gasto > 0.0 && gasto * 2.0 < presupuesto {
            // The budget is far above the real spend: tighten it.
            let nuevo = (gasto * 2.0).max(0.1);
            out.push(Propuesta {
                key: "cuota.presupuesto_diario_usd".to_string(),
                value: json!(nuevo),
                reason: format!(
                    "the real spend of today is ${:.4} and the budget is ${:.4}: tighten it to ${:.4}",
                    gasto, presupuesto, nuevo
                ),
                source: USO.to_string(),
                evidence: None,
            });
        }
    }

    // 3) RESEARCH: the budget that the real price of the model in use needs.
    let tokens = ev
        .uso
        .get("tokens_today")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let precio_in = ev
        .investigacion
        .get("price_input_per_1m")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let precio_out = ev
        .investigacion
        .get("price_output_per_1m")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let estimado = if precio_in > 0.0 || precio_out > 0.0 {
        (tokens as f64) * ((precio_in + precio_out) / 2.0) / 1_000_000.0
    } else {
        0.0
    };
    if !bloqueado("cuota.presupuesto_diario_usd")
        && gasto <= presupuesto
        && estimado > 0.0
        && (estimado - presupuesto).abs() > presupuesto * 0.2
    {
        let nuevo = (estimado * 1.25).clamp(0.1, 50.0);
        out.push(Propuesta {
            key: "cuota.presupuesto_diario_usd".to_string(),
            value: json!(nuevo),
            reason: format!(
                "the catalog prices the model in use and {} token(s) today cost about ${:.4}: set the daily budget to ${:.4}",
                tokens, estimado, nuevo
            ),
            source: INVESTIGACION.to_string(),
            evidence: None,
        });
    }

    // 4) EXPERIENCE / USAGE: the cadence of the learning cycle.
    let intervalo = crate::effective_config::u64_de("auto_mejora.intervalo_min", 60);
    let manuales = ev
        .experiencia
        .get("manual_changes")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let ejecuciones = ev
        .uso
        .get("executions")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let clave_ciclo = "auto_mejora.intervalo_min";
    if !bloqueado(clave_ciclo) {
        if manuales > 0 && intervalo > 5 {
            // The user is working with the system: look more often.
            let nuevo = (intervalo / 2).max(5);
            out.push(Propuesta {
                key: clave_ciclo.to_string(),
                value: json!(nuevo),
                reason: format!(
                    "{} manual change(s) by the user: check the system every {} min instead of {} min",
                    manuales, nuevo, intervalo
                ),
                source: EXPERIENCIA.to_string(),
                evidence: None,
            });
        } else if ejecuciones == 0 && intervalo < 360 {
            // There is nothing to learn: look less often.
            let nuevo = (intervalo * 2).min(360);
            out.push(Propuesta {
                key: clave_ciclo.to_string(),
                value: json!(nuevo),
                reason: format!(
                    "nothing has been executed: check the system every {} min instead of {} min",
                    nuevo, intervalo
                ),
                source: USO.to_string(),
                evidence: None,
            });
        }
    }

    // The PROOF of every proposal: the file and the line that hold the fact
    // it comes from, and the SHA-256 of that file.  It is filled here, in ONE
    // place, so that no proposal can forget it.
    for p in out.iter_mut() {
        p.evidence = evidencia_de_fuente(&p.source);
    }

    out
}

/// Builds the nested JSON of a dotted key.
fn anida(clave: &str, valor: Value) -> Value {
    let mut raiz = json!({});
    let partes: Vec<&str> = clave.split('.').collect();
    let mut cur: &mut serde_json::Map<String, Value> =
        raiz.as_object_mut().expect("an empty object is an object");
    for (i, p) in partes.iter().enumerate() {
        if i + 1 == partes.len() {
            cur.insert((*p).to_string(), valor.clone());
        } else {
            cur.insert((*p).to_string(), json!({}));
            cur = cur
                .get_mut(*p)
                .and_then(|v| v.as_object_mut())
                .expect("the key was just inserted");
        }
    }
    raiz
}

/// Applies the proposals and writes them down in the journal.
pub fn aplicar() -> Value {
    if !crate::effective_config::bool_de("auto_mejora.crear_config", true) {
        return json!({
            "ok": true,
            "applied": 0,
            "skipped": true,
            "reason": "the creation of configurations is disabled (auto_mejora.crear_config)",
        });
    }
    let ev = evidencia();
    let props = propuestas(&ev, &claves_editadas());
    let max = crate::effective_config::u64_de("auto_mejora.max_cambios", 5).max(1) as usize;
    let mut aplicadas: Vec<Value> = Vec::new();
    let mut errores: Vec<Value> = Vec::new();
    for p in props.iter().take(max) {
        let cambios = anida(&p.key, p.value.clone());
        if let Err(e) = crate::effective_config::validar(&cambios) {
            errores.push(json!({ "key": p.key, "error": e }));
            continue;
        }
        let antes = crate::effective_config::valor(&p.key).unwrap_or(Value::Null);
        match crate::effective_config::escribir(&cambios) {
            Ok(_) => {
                crate::webui::anotar_cambio(
                    &p.key,
                    &format!("{} -> {}", antes, p.value),
                    &p.reason,
                    &p.source,
                );
                aplicadas.push(json!({
                    "key": p.key,
                    "from": antes,
                    "to": p.value,
                    "reason": p.reason,
                    "source": p.source,
                }));
            }
            Err(e) => errores.push(json!({ "key": p.key, "error": e })),
        }
    }
    json!({
        "ok": true,
        "proposals": props.len(),
        "applied": aplicadas.len(),
        "changes": aplicadas,
        "errors": errores,
        "config_path": crate::effective_config::ruta().to_string_lossy(),
    })
}

/// The thread that lets the system RECONFIGURE itself.
///
/// MEASURED (2026-12-05): the engine that writes the configuration existed
/// but NOTHING called it in a cycle: the configuration was only written when
/// a person opened the panel of the settings.  Now the system reconfigures
/// itself every `auto_mejora.intervalo_min` minutes, from its own evidence
/// (usage, experience, errors and research).
pub fn ciclo(min: u64) -> Result<std::thread::JoinHandle<()>, String> {
    std::thread::Builder::new()
        .name("mejora".to_string())
        .spawn(move || loop {
            let espera = if crate::battery_advanced::modo_ahorro_activo() {
                min.max(1) * 4
            } else {
                min.max(1)
            };
            std::thread::sleep(std::time::Duration::from_secs(espera * 60));
            let r = aplicar();
            if let Some(n) = r.get("applied").and_then(|n| n.as_u64()) {
                if n > 0 {
                    eprintln!("mejora: {n} knob(s) reconfigurado(s) solo");
                }
            }
        })
        .map_err(|e| format!("the thread of the auto-improvement could not be started: {e}"))
}

/// What the system learned and what it proposes (the UI reads this).
pub fn informe() -> Value {
    let ev = evidencia();
    let props = propuestas(&ev, &claves_editadas());
    let diario = crate::webui::diario_de_automejora();
    let entradas = diario
        .get("entries")
        .and_then(|e| e.as_array())
        .cloned()
        .unwrap_or_default();
    // The changes of configuration are the journal entries whose account is
    // a dotted key (the adjustments of accounts have a plain name).
    let cambios: Vec<Value> = entradas
        .iter()
        .filter(|e| {
            e.get("account")
                .and_then(|a| a.as_str())
                .map(|a| a.contains('.'))
                .unwrap_or(false)
        })
        .cloned()
        .collect();
    json!({
        "ok": true,
        "evidence": {
            "usage": ev.uso,
            "experience": ev.experiencia,
            "error": ev.errores,
            "research": ev.investigacion,
        },
        "proposals": props,
        "changes": cambios,
        "edited_keys": claves_editadas(),
        "config_path": crate::effective_config::ruta().to_string_lossy(),
        "sources": [USO, EXPERIENCIA, ERRORES, INVESTIGACION],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evidencia_pruebas() -> Evidencia {
        Evidencia {
            uso: json!({
                "executions": 10,
                "succeeded": 8,
                "failed": 2,
                "kinds": 1,
                "kinds_with_failures": 1,
                "calls_today": 10,
                "tokens_today": 1000,
                "spend_today_usd": 0.0,
                "budget_usd": 5.0,
            }),
            experiencia: json!({ "manual_changes": 0, "edited_keys": 0 }),
            errores: json!({ "top_error": null, "kinds_with_failures": [], "alerts": 0 }),
            investigacion: json!({
                "catalogue_available": true,
                "models": 10,
                "free_models": 2,
                "model_in_use": "m",
                "price_input_per_1m": 0.0,
                "price_output_per_1m": 0.0,
            }),
        }
    }

    #[test]
    fn sin_datos_no_se_inventa_nada() {
        let ev = Evidencia::default();
        let p = propuestas(&ev, &[]);
        assert!(p.is_empty(), "without evidence there is no proposal");
    }

    /// MEASURED (2026-12-04, the RE campaign): the proof has to point at a
    /// file that is REALLY there, with the hash of THAT file.
    #[test]
    fn la_prueba_apunta_a_un_fichero_real_con_su_hash() {
        // Without the repository there is no proof (the phone has the binary,
        // not the sources): the engine still works, it just says less.
        let Some(raiz) = raiz_del_repo() else {
            return;
        };
        let e = evidencia_de("rust-core/src/agent_mejora.rs", "pub fn analizar")
            .expect("the proof of the usage has to be there");
        assert!(e.line > 0, "the proof must point at a line: {e:?}");
        assert_eq!(e.sha256.len(), 64, "the proof must carry the hash");
        let texto = std::fs::read(raiz.join(&e.file)).expect("the file of the proof");
        assert_eq!(
            e.sha256,
            crate::self_update::sha256_hex(&texto),
            "the hash must be of the file that is really there"
        );
    }

    /// Every proposal carries the proof of ITS source.
    #[test]
    fn cada_propuesta_lleva_la_prueba_de_su_fuente() {
        if raiz_del_repo().is_none() {
            return;
        }
        let mut ev = evidencia_pruebas();
        ev.errores = json!({ "top_error": { "error": "HTTP 408 request timeout", "times": 4 } });
        for p in propuestas(&ev, &[]) {
            let e = p
                .evidence
                .as_ref()
                .expect("every proposal carries its proof");
            assert!(e.line > 0, "the proof must point at a line: {p:?}");
            assert_eq!(e.sha256.len(), 64, "the proof must carry the hash: {p:?}");
        }
    }

    #[test]
    fn los_timeouts_suben_el_timeout() {
        let mut ev = evidencia_pruebas();
        ev.errores = json!({ "top_error": { "error": "HTTP 408 request timeout", "times": 4 } });
        let p = propuestas(&ev, &[]);
        let t = p
            .iter()
            .find(|x| x.key == "proveedores.timeout_s")
            .expect("the timeout must be proposed");
        assert_eq!(t.source, ERRORES);
        assert!(t.value.as_u64().unwrap_or(0) > 45);
    }

    #[test]
    fn la_experiencia_del_usuario_manda() {
        let mut ev = evidencia_pruebas();
        ev.errores = json!({ "top_error": { "error": "request timeout", "times": 4 } });
        let p = propuestas(&ev, &["proveedores.timeout_s".to_string()]);
        assert!(
            p.iter().all(|x| x.key != "proveedores.timeout_s"),
            "the engine does not touch a key that the user edited by hand"
        );
    }

    #[test]
    fn el_gasto_excedido_baja_el_presupuesto() {
        let mut ev = evidencia_pruebas();
        ev.uso = json!({
            "executions": 10, "succeeded": 8, "failed": 2,
            "calls_today": 10, "tokens_today": 1000,
            "spend_today_usd": 9.0, "budget_usd": 5.0,
        });
        let p = propuestas(&ev, &[]);
        let b = p
            .iter()
            .find(|x| x.key == "cuota.presupuesto_diario_usd")
            .expect("the budget must be proposed");
        assert_eq!(b.source, USO);
        assert!(b.value.as_f64().unwrap_or(99.0) < 5.0);
    }

    #[test]
    fn la_investigacion_precios_el_presupuesto() {
        let mut ev = evidencia_pruebas();
        ev.uso = json!({
            "executions": 10, "succeeded": 10, "failed": 0,
            "calls_today": 10, "tokens_today": 4000000,
            "spend_today_usd": 0.0, "budget_usd": 5.0,
        });
        ev.investigacion = json!({
            "catalogue_available": true, "models": 10, "free_models": 2,
            "model_in_use": "m", "price_input_per_1m": 3.0, "price_output_per_1m": 3.0,
        });
        let p = propuestas(&ev, &[]);
        let b = p
            .iter()
            .find(|x| x.key == "cuota.presupuesto_diario_usd")
            .expect("the budget must be proposed");
        assert_eq!(b.source, INVESTIGACION);
        assert!(b.value.as_f64().unwrap_or(0.0) > 5.0);
    }

    #[test]
    fn la_experiencia_acerca_el_ciclo() {
        let mut ev = evidencia_pruebas();
        ev.experiencia = json!({ "manual_changes": 3, "edited_keys": 0 });
        let p = propuestas(&ev, &[]);
        let c = p
            .iter()
            .find(|x| x.key == "auto_mejora.intervalo_min")
            .expect("the cadence must be proposed");
        assert_eq!(c.source, EXPERIENCIA);
    }

    #[test]
    fn anida_construye_el_json_anidado() {
        let v = anida("proveedores.timeout_s", json!(90));
        assert_eq!(v["proveedores"]["timeout_s"], json!(90));
    }
}
