// ! The SELF-IMPROVEMENT of the agent: he learns from what he has done and KEEPS it.
//!
// ! MEASURED (2026-12-03, the boss): "does agentic code tasks and
// ! self-improvement."
//!
// ! The agent leaves a trace of EVERYTHING he does (the planner's journal
// ! and the status of the queue), but no one READ it: it was written and forgotten.
// ! This module converts that trace into LEARNING:
//!
// !   1. READ: the journal (what was executed, with what result) and the queue
// !      (what failed and why).
//!   2. APRENDE: agrupa por `kind`, mide cuantos exitieron y cuantos
// !      failed, and look for the REPEATING error.
// !   3. KEEP: write the learning note to disk (markdown 0600 +
// !      NDJSON index + pointer to the last one) with a specific proposal for
// !      each problem detected.
//!
// ! The grade is a measured fact, not an opinion: if there are no errors, the grade
// ! says it ("no failed tasks"), and if there is nothing to learn, it does not invent
// ! nothing.

use serde_json::{json, Value};
use std::collections::BTreeMap;

// / Now (epoch).
fn ahora() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// / Readable date (UTC).
fn fecha(epoch: i64) -> String {
    if epoch <= 0 {
        return "unknown".to_string();
    }
    crate::agent_digest::fecha(epoch)
}

// / What the agent learns from his own trail.
#[derive(Clone, Debug, Default)]
pub struct Aprendizaje {
    // / Number of executions seen.
    pub ejecuciones: usize,
    // / Number of successful executions.
    pub exitos: usize,
    // / Number of executions with failure.
    pub fallos: usize,
    // / By kind: (executions, failures).
    pub por_kind: BTreeMap<String, (usize, usize)>,
    // / The most repeated error (if there is one).
    pub error_mayor: Option<(String, usize)>,
    // / The kinds that fail the most times.
    pub kinds_con_fallo: Vec<(String, usize)>,
}

// / The directory (relative to the state directory) of the learning notes.
///
// / MEASURED (2026-12-04): the place of the notes was a constant; now the
/// knob `auto_mejora.directorio` decides.
fn directorio() -> String {
    crate::effective_config::string_de("auto_mejora.directorio", "agent/learning")
}

// / Analyze the journal and queue: what was executed, what failed and why.
pub fn analizar() -> Aprendizaje {
    let mut a = Aprendizaje::default();
    // MEASURED (2026-12-04): the number of entries of the journal that
    // the agent reads was a constant; now the knob decides.
    let entradas =
        crate::effective_config::u64_de("auto_mejora.journal_entradas", 500).max(1) as usize;
    let journal = crate::task_scheduler::journal_json(entradas);
    if let Some(entries) = journal["entries"].as_array() {
        for e in entries {
            a.ejecuciones += 1;
            let kind = e["kind"].as_str().unwrap_or("?").to_string();
            let ok = e["ok"].as_bool().unwrap_or(false);
            if ok {
                a.exitos += 1;
            } else {
                a.fallos += 1;
            }
            let c = a.por_kind.entry(kind).or_insert((0, 0));
            c.0 += 1;
            if !ok {
                c.1 += 1;
            }
        }
    }
    // The queue has the REASON for the failure (the journal only has the summary).
    let cola = crate::task_scheduler::list_json();
    let tareas = cola["tasks"].as_array().cloned().unwrap_or_default();
    let mut errores: BTreeMap<String, usize> = BTreeMap::new();
    for t in &tareas {
        if let Some(e) = t["error"].as_str() {
            if !e.trim().is_empty() {
                *errores.entry(e.trim().to_string()).or_insert(0) += 1;
            }
        }
    }
    a.error_mayor = errores
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .filter(|(_, n)| *n > 0);
    a.kinds_con_fallo = a
        .por_kind
        .iter()
        .filter(|(_, (_, f))| *f > 0)
        .map(|(k, (_, f))| (k.clone(), *f))
        .collect();
    a.kinds_con_fallo
        .sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    a
}

// / The improvement proposal for a kind that fails.
///
// / It is not guessing: the error pattern decides the proposal.
fn propuesta(kind: &str, error: &str) -> String {
    let e = error.to_lowercase();
    if e.contains("timeout") || e.contains("timed out") {
        format!(
            "{}: the provider did not answer in time - raise the timeout or use a closer provider",
            kind
        )
    } else if e.contains("quota") || e.contains("429") || e.contains("pago") {
        format!(
            "{}: the provider is out of quota - the fallback should be a FREE one (or the job waits)",
            kind
        )
    } else if e.contains("no se") || e.contains("not found") || e.contains("missing") {
        format!(
            "{}: the input was incomplete - the job should carry the missing field instead of failing",
            kind
        )
    } else if e.contains("permiso") || e.contains("permission") || e.contains("denied") {
        format!(
            "{}: it needs a permission the device does not have - the job must ask for it explicitly",
            kind
        )
    } else if e.is_empty() {
        format!(
            "{}: it failed without saying why - the executor should report the reason",
            kind
        )
    } else {
        format!(
            "{}: it failed with the same error {} times - it needs a fix, not a retry",
            kind, "several"
        )
    }
}

// / The markdown of the learning grade (what is KEPT).
fn markdown(a: &Aprendizaje) -> String {
    let mut out = String::new();
    out.push_str("# Learning note\n\n");
    out.push_str(&format!("- generated: {}\n", fecha(ahora())));
    out.push_str(&format!("- executions read: {}\n", a.ejecuciones));
    out.push_str(&format!("- succeeded: {}\n", a.exitos));
    out.push_str(&format!("- failed: {}\n", a.fallos));
    out.push_str("\n## By kind\n\n");
    if a.por_kind.is_empty() {
        out.push_str("- (nothing has been executed yet)\n");
    }
    for (kind, (n, f)) in &a.por_kind {
        out.push_str(&format!("- {}: {} executions, {} failed\n", kind, n, f));
    }
    if !a.kinds_con_fallo.is_empty() {
        out.push_str("\n## What to improve\n\n");
        for (kind, n) in &a.kinds_con_fallo {
            let err = a
                .error_mayor
                .as_ref()
                .map(|(e, _)| e.clone())
                .unwrap_or_default();
            out.push_str(&format!(
                "- {}\n  - why: {} failed {} time(s) {}\n  - proposal: {}\n",
                kind,
                kind,
                n,
                if err.is_empty() {
                    String::new()
                } else {
                    format!("(last error: {})", err)
                },
                propuesta(kind, &err)
            ));
        }
    } else if a.ejecuciones > 0 {
        out.push_str("\n## What to improve\n\n- nothing failed: there is nothing to fix\n");
    }
    out
}

/// Whether the auto-improvement is enabled (`auto_mejora.activo`).
///
// / MEASURED (2026-12-04): the self-improvement ALWAYS ran (the background
/// cycle of main.rs and the `self.improve` task), so the knob was
// / decoration: the UI showed it and switching it off did NOTHING.  Now the
// / engine reads it: with the knob off the agent does not read its own
// /trace and does not write a learning note.
pub fn activo() -> bool {
    crate::effective_config::bool_de("auto_mejora.activo", true)
}

// / Analyze, learn and KEEP the note.
pub fn aprender() -> Value {
    // MEASURED (2026-12-04): the knob is read HERE (and not only in the
    // caller): with it off the agent does NOT read its own trace and does
    // NOT write a note; it says so and stops (the cycle keeps calling, the
    // work is not done).
    if !activo() {
        return json!({
            "ok": false,
            "skipped": true,
            "reason": "the auto-improvement is off (auto_mejora.activo)",
        });
    }
    let a = analizar();
    let md = markdown(&a);
    let dir = format!("{}/{}", crate::cockpit_server::state_dir(), directorio());
    let ts = ahora();
    let ruta = format!("{}/{}.md", dir, ts);
    let idx = format!("{}/index.ndjson", dir);
    let ultimo = format!("{}/latest.json", dir);
    let mut error: Option<String> = None;
    let resumen = json!({
        "executions": a.ejecuciones,
        "succeeded": a.exitos,
        "failed": a.fallos,
        "kinds": a.por_kind.len(),
        "kinds_with_failures": a.kinds_con_fallo.len(),
        "top_error": a.error_mayor.as_ref().map(|(e, n)| json!({ "error": e, "times": n })),
    });
    if let Err(e) = std::fs::create_dir_all(&dir) {
        error = Some(format!("could not create the learning directory: {}", e));
    } else {
        match std::fs::File::create(&ruta) {
            Ok(mut f) => {
                use std::io::Write;
                if let Err(e) = f.write_all(md.as_bytes()) {
                    error = Some(format!("could not write the learning note: {}", e));
                }
            }
            Err(e) => error = Some(format!("could not write the learning note: {}", e)),
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o600));
        }
        let linea = json!({
            "ts": ts,
            "path": ruta,
            "sha16": crate::secretos::sha16(&md),
            "bytes": md.len(),
            "summary": resumen,
        });
        if error.is_none() {
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&idx)
            {
                use std::io::Write;
                let _ = writeln!(f, "{}", linea);
            }
            let _ = std::fs::write(&ultimo, linea.to_string());
        }
    }
    // MEASURED (2026-12-04, the boss): "apply the improvement adjustments
    // yourself instead of me doing it by hand". The note is not the end: the
    // adjustments that a knob can really fix are applied (bounded and
    // reversible) and the result travels with the note.
    let tuning = crate::agent_ajustes::ciclo();
    json!({
        "ok": true,
        "kind": "self.improve",
        "learned": resumen,
        "proposals": a.kinds_con_fallo.iter().map(|(k, n)| json!({
            "kind": k,
            "failures": n,
            "proposal": propuesta(k, &a.error_mayor.as_ref().map(|(e, _)| e.clone()).unwrap_or_default()),
        })).collect::<Vec<Value>>(),
        "saved": {
            "ok": error.is_none(),
            "path": ruta,
            "index": idx,
            "latest": ultimo,
            "sha16": crate::secretos::sha16(&md),
            "error": error,
        },
        "markdown": md,
        "tuning": tuning,
    })
}

// / The last learning note.
pub fn ultima_nota() -> Value {
    let ruta = format!(
        "{}/{}/latest.json",
        crate::cockpit_server::state_dir(),
        directorio()
    );
    match std::fs::read_to_string(&ruta) {
        Ok(txt) => serde_json::from_str(&txt).unwrap_or_else(
            |_| json!({ "ok": false, "error": "the last learning note is corrupt" }),
        ),
        Err(_) => json!({ "ok": false, "error": "there is no learning note yet" }),
    }
}

// / The index of learning notes.
pub fn indice() -> Value {
    let ruta = format!(
        "{}/{}/index.ndjson",
        crate::cockpit_server::state_dir(),
        directorio()
    );
    match std::fs::read_to_string(&ruta) {
        Ok(txt) => {
            let items: Vec<Value> = txt
                .lines()
                .filter(|l| !l.trim().is_empty())
                .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                .collect();
            json!({ "ok": true, "count": items.len(), "items": items })
        }
        Err(_) => json!({ "ok": true, "count": 0, "items": [] }),
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn la_propuesta_sale_del_error() {
        assert!(propuesta("x", "HTTP 429 quota").contains("quota"));
        assert!(propuesta("x", "request timeout").contains("timeout"));
        assert!(propuesta("x", "permission denied").contains("permission"));
        assert!(!propuesta("x", "").is_empty());
    }

    # [test]
    fn sin_historial_no_hay_inventado() {
        let a = Aprendizaje::default();
        let md = markdown(&a);
        assert!(md.contains("nothing has been executed yet"));
        assert!(md.contains("0"));
    }
}
