// ! The gates INSIDE MegaDaemon: the same code, integrated.
//!
//! MEASURED (2026-12-03): the gates lived ONLY in the binary `md-gates`, so
// ! the daemon could not check itself, and every consumer (the CI, a
// ! developer, the daemon) needed its own copy of the logic.  now
//! `crates/gates` is a LIBRARY and the binary is a thin wrapper: the same
// ! code, two builds.  This module is the door from the daemon to that
// ! library: the self-test of the gates runs IN-PROCESS, on the phone too.
//!
// ! MEASURED (2026-12-03): a gate that always passes is a broken gate: the
// ! self-test is the proof that each gate still sees its own problem.

use serde_json::{json, Value};

// / Where the repository could be (the daemon usually does not carry it).
fn raiz_repo() -> Option<std::path::PathBuf> {
    if let Ok(dir) = std::env::var("MEGADAEMON_REPO") {
        let p = std::path::PathBuf::from(dir);
        if p.is_dir() {
            return Some(p);
        }
    }
    let mut dir = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    loop {
        if dir.join(".git").exists() {
            return Some(dir);
        }
        match dir.parent() {
            Some(p) => dir = p.to_path_buf(),
            None => break,
        }
    }
    None
}

// / The constants of the code that could become knobs: the generator of
// / candidates of the knobs gate, run INSIDE the daemon.
///
// / MEASURED (2026-12-04, the boss): "integrate the generator of candidates
// / in the knobs gate, all in Rust and also integrated in MegaDaemon". It
/// needs the source tree: with `MEGADAEMON_REPO` (or running from a
// /checkout) it scans it; on the phone, without the sources, it says so.
pub fn candidatos_knobs() -> Value {
    let Some(raiz) = raiz_repo() else {
        return json!({
            "ok": false,
            "repo": false,
            "reason": "the daemon does not carry the repository: set MEGADAEMON_REPO to a checkout",
            "total": 0,
            "candidates": [],
        });
    };
    let lista = megadaemon_gates::knobs::candidatos(&raiz);
    let total = lista.len();
    let items: Vec<Value> = lista
        .iter()
        .take(500)
        .map(|(f, l, n, t, v)| {
            json!({
                "file": f,
                "line": l,
                "name": n,
                "type": t,
                "value": v,
            })
        })
        .collect();
    json!({
        "ok": true,
        "repo": true,
        "repo_path": raiz.to_string_lossy(),
        "total": total,
        "returned": items.len(),
        "candidates": items,
    })
}

// / The self-test of the gates, run inside the daemon.
///
// / The gates that need the repository (the type bank) cannot run where there
// / is no repository: they are reported as skipped, NOT as passed.
pub fn self_test() -> Value {
    let repo = raiz_repo();
    let todos = megadaemon_gates::autotest::todos(
        repo.as_deref()
            .unwrap_or(&std::env::current_dir().unwrap_or_default()),
    );
    let gates: Vec<Value> = todos
        .iter()
        .map(|(nombre, ok)| json!({ "gate": nombre, "ok": ok }))
        .collect();
    let con_repo = repo.is_some();
    json!({
        "ok": todos.iter().all(|(_, ok)| *ok),
        "gates": gates,
        "count": todos.len(),
        "repo": con_repo,
        "repo_path": repo.map(|p| p.to_string_lossy().to_string()),
        "note": if con_repo {
            "the gates run in-process, inside MegaDaemon, with the repository at hand"
        } else {
            "the daemon does not carry the repository: the gates that need it are skipped"
        },
        "version": env!("CARGO_PKG_VERSION"),
        "knobs_candidates": candidatos_knobs(),
    })
}
