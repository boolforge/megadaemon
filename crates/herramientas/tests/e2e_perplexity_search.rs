//! E2E tests of the native tool of the web search of Perplexity.
//!
//! They do NOT touch the network: the tool has to say what it needs (the
//! query and the key) BEFORE it asks anything, and the answer has to be
//! stable.
//!
//! MEASURED (2026-12-18): the key lives in the environment variable
//! PERPLEXITY_API_KEY and NEVER in the arguments of the process (the
//! arguments of a process are visible to every user of the machine).

use std::path::PathBuf;
use std::process::{Command, Output};

/// The binary of the tool.
fn locate_bin() -> PathBuf {
    let env_u = "CARGO_BIN_EXE_md_perplexity_search";
    for k in [env_u, "CARGO_BIN_EXE_md-perplexity-search"] {
        if let Ok(v) = std::env::var(k) {
            let p = PathBuf::from(v);
            if p.is_file() {
                return p;
            }
        }
    }
    let mut cands = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(dir.join("md-perplexity-search"));
            if let Some(parent) = dir.parent() {
                cands.push(parent.join("md-perplexity-search"));
            }
        }
    }
    for base in [
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap_or(std::path::Path::new("."))
            .join("herramientas/target"),
    ] {
        cands.push(base.join("release").join("md-perplexity-search"));
        cands.push(base.join("debug").join("md-perplexity-search"));
    }
    cands
        .into_iter()
        .find(|p| p.is_file())
        .expect("missing native binary md-perplexity-search")
}

/// Runs the tool without the key of the environment.
fn sin_clave(args: &[&str]) -> Output {
    Command::new(locate_bin())
        .args(args)
        .env_remove("PERPLEXITY_API_KEY")
        .output()
        .expect("run md-perplexity-search")
}

/// The help says what the tool does and how it is used.
#[test]
fn la_ayuda_explica_el_uso_y_el_exito() {
    let salida = sin_clave(&["--help"]);
    assert_eq!(salida.status.code(), Some(0));
    let texto = String::from_utf8_lossy(&salida.stdout).to_string();
    assert!(texto.contains("md-perplexity-search"), "{texto}");
    assert!(texto.contains("PERPLEXITY_API_KEY"), "{texto}");
    assert!(texto.contains("EXIT"), "{texto}");
}

/// Without a query the tool says so and exits with 2 (it does not ask
/// anything).
#[test]
fn sin_consulta_dice_el_uso_y_sale_con_2() {
    let salida = sin_clave(&[]);
    assert_eq!(salida.status.code(), Some(2));
    let texto = String::from_utf8_lossy(&salida.stderr).to_string();
    assert!(texto.contains("the query is missing"), "{texto}");
}

/// Without the key in the environment the tool says where the key is
/// created and exits with 2: it NEVER goes to the network to find out.
#[test]
fn sin_llave_donde_crearla_y_sale_con_2() {
    let salida = sin_clave(&["a query"]);
    assert_eq!(salida.status.code(), Some(2));
    let texto = String::from_utf8_lossy(&salida.stderr).to_string();
    assert!(texto.contains("PERPLEXITY_API_KEY"), "{texto}");
    assert!(
        texto.contains("https://console.perplexity.ai"),
        "the tool does not say where the key is created: {texto}"
    );
    // The key is NEVER in the arguments of the process.
    assert!(
        !texto.contains("pplx-"),
        "the text carries something that looks like a key: {texto}"
    );
}
