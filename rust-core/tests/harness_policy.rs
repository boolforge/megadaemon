//! MegaDaemon v13.4 — HARNESS POLICY SUITE
//!
//! Each test reproduces a REAL defect of the MCP/device layer.
//! If the defect returns, the test fails.
//!
//! Run:  cargo test --test harness_policy
//!
//! Evidence context:
//! * H-01 (operator precedence): the confirmation condition
//!    `fs_write` was
//!        path.starts_with("/dev/block") || path.starts_with("/system/") && chmod.is_empty()
//!    In Rust `&&` binds tighter than `||`, so that was parsed as
//!    `A || (B && C)`. Consequence: writing to `/system/...` WITH a
//!    `chmod` present bypassed confirmation and reached the system without
//!    `confirm_destructive`. The user lost control of a
//!    `confirm` that the policy itself declared mandatory.
//!  * H-02 (dead contract): the `needs_confirm` error from `fs_write`
//!    said "retry with confirm_destructive=true", but `fs_write`
//!    did not even have that parameter, its MCP schema did not declare it,
//!    nor did dispatch read it. The instruction was IMPOSSIBLE to satisfy: the
//! client was stuck in a dead-end error loop.
//!  * H-03 (path without trailing slash): `starts_with("/system/")` does not match
//!    `/system` exactly, which is also a system write.
//!
//! All tests talk to `android::dispatch` (stable signature) and the
//! published MCP catalog, never with internal functions: this is how the suite
//! compiles and fails red BEFORE the fix, and passes green AFTER.

use megadaemon_core::android;
use megadaemon_core::mcp_server;
use serde_json::{json, Value};
use std::sync::Once;

static ESTADO: Once = Once::new();

/// Redirect the state directory to a temporary path of the process itself
/// of test, so that neither the audit nor the temporary files of
/// `fs_write` touch the real daemon state.
fn estado_de_prueba() {
    ESTADO.call_once(|| {
        let dir = format!("/tmp/megadaemon_harness_policy_{}", std::process::id());
        let _ = std::fs::create_dir_all(&dir);
        std::env::set_var("MEGADAEMON_STATE_DIR", dir);
    });
}

fn fs_write(args: Value) -> Value {
    android::dispatch("fs_write", &args)
}

fn error_es(v: &Value, codigo: &str) -> bool {
    v.get("error").and_then(|e| e.as_str()) == Some(codigo)
}

// ========================================================================= //
// A. Write policy: /system and /dev/block require confirmation
// ========================================================================= //

#[test]
fn h01_escribir_en_system_con_chmod_exige_confirmacion() {
    estado_de_prueba();
    // The defect: with `chmod` present the condition evaluated as
    // `false || (true && false)` and the write went through unconfirmed.
    let r = fs_write(json!({
        "path": "/system/app/megadaemon_harness_probe.apk",
        "content": "no deberia escribirse",
        "chmod": "644",
        "confirm_destructive": false
    }));
    assert!(
        error_es(&r, "needs_confirm"),
        "escribir en /system con chmod debe exigir confirm_destructive, devolvio: {}",
        r
    );
    assert_eq!(r["ok"], json!(false), "{}", r);
}

#[test]
fn h03_escribir_en_system_sin_barra_final_exige_confirmacion() {
    estado_de_prueba();
    let r = fs_write(json!({
        "path": "/system",
        "content": "x",
        "confirm_destructive": false
    }));
    // Defensive cleaning: if the test fails (that is, if the policy does NOT
    // blocks), the writing attempt may have left a file
    // named `/system` at the root. On real Android `/system` is a
    // read-only directory and this does nothing.
    let _ = std::fs::remove_file("/system");
    assert!(
        error_es(&r, "needs_confirm"),
        "`/system` (sin barra) tambien es una escritura de sistema, devolvio: {}",
        r
    );
}

#[test]
fn escribir_en_dev_block_exige_confirmacion() {
    estado_de_prueba();
    let r = fs_write(json!({
        "path": "/dev/block/sda",
        "content": "x",
        "confirm_destructive": false
    }));
    assert!(
        error_es(&r, "needs_confirm"),
        "escribir en /dev/block debe exigir confirm_destructive, devolvio: {}",
        r
    );
}

#[test]
fn una_escritura_normal_no_pide_confirmacion() {
    estado_de_prueba();
    let r = fs_write(json!({
        "path": "/tmp/megadaemon_harness_policy_probe.txt",
        "content": "hola",
        "confirm_destructive": false
    }));
    assert!(
        !error_es(&r, "needs_confirm"),
        "una escritura corriente no debe pedir confirmación, devolvio: {}",
        r
    );
}

#[test]
fn confirmar_habilita_la_escritura_en_system() {
    estado_de_prueba();
    // With `confirm_destructive: true` the policy must allow it. The chosen
    // path (`/system`) is a directory, so the write fails
    // even if it is authorized: the test DOES NOT touch anything on a real device.
    let r = fs_write(json!({
        "path": "/system",
        "content": "x",
        "confirm_destructive": true
    }));
    assert!(
        !error_es(&r, "needs_confirm"),
        "la confirmación explícita debe abrir la política, devolvio: {}",
        r
    );
}

// ========================================================================= //
// B. The contract of the MCP scheme and the dispatch cannot diverge
// ========================================================================= //

#[test]
fn h02_el_esquema_de_fs_write_declara_confirm_destructive() {
    estado_de_prueba();
    let defs = android::tool_definitions();
    let arr = defs.as_array().expect("el catálogo debe ser un array");
    let fs_write = arr
        .iter()
        .find(|d| d["name"].as_str() == Some("fs_write"))
        .expect("fs_write debe estar en el catálogo");
    let props = fs_write["inputSchema"]["properties"]
        .as_object()
        .expect("fs_write debe declarar propiedades");
    assert!(
        props.contains_key("confirm_destructive"),
        "el esquema de fs_write debe declarar `confirm_destructive`: sin él, \
         el error needs_confirm pide un parámetro que el cliente no puede enviar"
    );
    assert_eq!(
        props["confirm_destructive"]["type"].as_str(),
        Some("boolean"),
        "confirm_destructive debe ser booleano"
    );
}

#[test]
fn toda_herramienta_que_pide_confirmacion_la_declara_en_su_esquema() {
    // Generic invariant: if a tool description mentions
    // `confirm_destructive`, the parameter must exist in its schema.
    // Without this check, a `needs_confirm` can become a
    // dead contract (H-02) again in any future tool.
    let mut catálogos = vec![mcp_server::tool_definitions()];
    catálogos.push(android::tool_definitions());
    for cat in catálogos {
        for d in cat.as_array().unwrap() {
            let name = d["name"].as_str().unwrap_or("");
            let descr = d["description"].as_str().unwrap_or("");
            if descr.contains("confirm_destructive") {
                let props = d["inputSchema"]["properties"].as_object();
                assert!(
                    props
                        .map(|p| p.contains_key("confirm_destructive"))
                        .unwrap_or(false),
                    "{}: la descripción menciona confirm_destructive pero el esquema no lo declara",
                    name
                );
            }
        }
    }
}

// ========================================================================= //
// C. The MCP catalog announces exactly what exists
// ========================================================================= //

#[test]
fn el_catalogo_mcp_no_tiene_nombres_duplicados() {
    let defs = mcp_server::tool_definitions();
    let arr = defs.as_array().expect("el catálogo debe ser un array");
    let mut nombres: Vec<&str> = arr.iter().filter_map(|d| d["name"].as_str()).collect();
    let total = nombres.len();
    nombres.sort_unstable();
    nombres.dedup();
    assert_eq!(
        nombres.len(),
        total,
        "hay herramientas MCP con el mismo nombre: un cliente no sabe cuál ejecutar"
    );
}

#[test]
fn el_catalogo_mcp_es_la_union_de_los_subcatalogos() {
    // MCP merges FIVE groups (`mcp_server::tool_definitions`):
    //   core (10) + android + sync + adb_tool + mcp_ext.
    // This test lists the five: the invariant that protects is that the
    // published catalog is EXACTLY the union of its groups (a tool
    // that is lost when merging, or a tool invented outside of a group,
    // they fail the test).  Previously only three groups were listed
    // (partial core + android + sync) and fixed count "26": when adding
    // the voice (megadaemon_voice/catalog), the unified catalog (R-47) and
    // v14 modules (adb_tool, mcp_ext) the test was obsolete and
    // It blocked the IC gate with a fault that was not due to any defect.
    let nucleo = [
        "minimax_chat",
        // MEASURED (2026-11-28): `megadaemon_chat` has been in the core catalog
        // (`mcp_server.rs`) for a while, but the test list became
        // stale => the CI gate failed without any actual
        // defect (same case as the comment above).
        "megadaemon_chat",
        "megadaemon_voice",
        "megadaemon_catalog",
        "swarm_chat",
        "megadaemon_die_binwalk",
        "megadaemon_rizin",
        "megadaemon_cirx_analyze",
        "megadaemon_mba_simplify",
        "megadaemon_npu_cv",
        "signing_vault",
    ];
    let mut esperado: Vec<String> = nucleo.iter().map(|s| s.to_string()).collect();
    for sub in [
        android::tool_definitions(),
        megadaemon_core::sync::tool_definitions(),
        // MEASURED (2026-12-04, CI run 47441694754): the lane of Gmail added its
        // sub-catalog to the merged one and the list of the test was one behind.
        megadaemon_core::gmail::tool_definitions(),
        megadaemon_core::adb_tool::tool_definitions(),
        megadaemon_core::mcp_ext::tool_definitions(),
        megadaemon_core::antigravity_model::tool_definitions(),
        megadaemon_core::antigravity_env::tool_definitions(),
        // v16 (2026-11-23, MITM branch): the FAKE language FILE
        // server also contributes its tool to the merged catalog.  The test
        // listed six groups and fell ONE behind => the CI
        // gate failed without any actual defect.
        megadaemon_core::antigravity_fake_so::tool_definitions(),
    ] {
        for d in sub.as_array().unwrap() {
            esperado.push(d["name"].as_str().unwrap().to_string());
        }
    }
    esperado.sort();
    let mut real: Vec<String> = mcp_server::tool_definitions()
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["name"].as_str().map(|s| s.to_string()))
        .collect();
    real.sort();
    assert_eq!(
        real, esperado,
        "el catálogo fusionado debe ser exactamente la unión de sus subcatálogos"
    );
    // Floor (not an exact number): the exact count was broken with each
    // new tool; What cannot happen is that the catalog loses
    // tools along the way.
    assert!(
        real.len() >= 45,
        "el catálogo MCP ha perdido herramientas: {} (esperado >= 45)",
        real.len()
    );
}

#[test]
fn toda_herramienta_anunciada_tiene_su_brazo_en_el_despacho() {
    // It is checked against the source code: every tool that the
    // catalog announces must have its arm in `android::dispatch`.
    // This is the guard that would have caught `repo_updates` being advertised
    // without being wired up, or vice versa.
    let src = include_str!("../src/android.rs");
    let ini = src
        .find("pub fn dispatch(name: &str, args: &Value) -> Value {")
        .expect("no se encuentra android::dispatch");
    let resto = &src[ini..];
    let fin = resto.find("\n}\n").map(|p| p + 3).unwrap_or(resto.len());
    let cuerpo = &resto[..fin];
    let mut brazos: Vec<String> = Vec::new();
    for linea in cuerpo.lines() {
        let l = linea.trim();
        if let Some(cola) = l.strip_prefix('"') {
            if let Some(p) = cola.find("\" =>") {
                brazos.push(cola[..p].to_string());
            }
        }
    }
    for d in android::tool_definitions().as_array().unwrap() {
        let name = d["name"].as_str().unwrap();
        assert!(
            brazos.iter().any(|b| b == name),
            "{} se anuncia en el catálogo pero android::dispatch no lo atiende",
            name
        );
    }
}
