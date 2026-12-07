// ! The steps of the quality check: what runs, where and whether it
//! blocks.
//!
// ! THE LIST IS THE JOB
//! -------------------
//! Every step here is a step of the `quality` job of the CI, with the same
// ! command, the same directory and the same blocking.  The mapping is in
//! `docs/CI.md` and the test `las_ordenes_son_las_del_job` checks that
// ! This list does not drift away from the job.

use std::fs;
use std::path::{Path, PathBuf};

// / What a step does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Accion {
    // / A command of cargo, in a directory.
    Cargo {
        dir: PathBuf,
        args: Vec<String>,
        // / The environment without the API key and the tokens.
        limpio: bool,
    },
    // / The whole suite of tests (the known networks included).
    Suite { dir: PathBuf },
    /// A gate of the repository (`md-gates <nombre> <args>`).
    Gate { nombre: String, args: Vec<String> },
}

// / One step of the quality check.
#[derive(Debug, Clone)]
pub struct Paso {
    pub id: String,
    pub titulo: String,
    // / Whether a failure of this step fails the job.
    pub bloquea: bool,
    pub accion: Accion,
}

impl Paso {
    // / The command of the step, as the CI writes it.
    pub fn comando(&self) -> String {
        match &self.accion {
            Accion::Cargo { dir, args, .. } => {
                format!("cargo {}  (in {})", args.join(" "), dir.display())
            }
            Accion::Suite { dir } => {
                format!(
                    "cargo test --lib --tests --no-fail-fast  (in {})",
                    dir.display()
                )
            }
            Accion::Gate { nombre, args } => {
                if args.is_empty() {
                    format!("md-gates {}", nombre)
                } else {
                    format!("md-gates {} {}", nombre, args.join(" "))
                }
            }
        }
    }
}

// / The steps of the quality check, in the order of the job.
pub fn pasos(raiz: &Path) -> Vec<Paso> {
    let rust_core = raiz.join("rust-core");
    vec![
        Paso {
            id: "fmt".to_string(),
            titulo: "the format (cargo fmt --check, rust-core)".to_string(),
            bloquea: false,
            accion: Accion::Cargo {
                dir: rust_core.clone(),
                args: vec!["fmt".to_string(), "--check".to_string()],
                limpio: false,
            },
        },
        Paso {
            id: "clippy".to_string(),
            titulo: "the clippy (cargo clippy --release --all-targets, rust-core)".to_string(),
            bloquea: false,
            accion: Accion::Cargo {
                dir: rust_core.clone(),
                args: vec![
                    "clippy".to_string(),
                    "--release".to_string(),
                    "--all-targets".to_string(),
                    "--".to_string(),
                    "-D".to_string(),
                    "warnings".to_string(),
                ],
                limpio: false,
            },
        },
        Paso {
            id: "redact".to_string(),
            titulo: "the tests of the shared redaction crate (crates/redact)".to_string(),
            bloquea: true,
            accion: Accion::Cargo {
                dir: raiz.to_path_buf(),
                args: vec![
                    "test".to_string(),
                    "--manifest-path".to_string(),
                    "crates/redact/Cargo.toml".to_string(),
                    "--lib".to_string(),
                ],
                limpio: false,
            },
        },
        Paso {
            id: "webcdp".to_string(),
            titulo: "the tests of the CDP client of the web versions (crates/webcdp)".to_string(),
            bloquea: true,
            accion: Accion::Cargo {
                dir: raiz.to_path_buf(),
                args: vec![
                    "test".to_string(),
                    "--manifest-path".to_string(),
                    "crates/webcdp/Cargo.toml".to_string(),
                    "--lib".to_string(),
                    "--tests".to_string(),
                ],
                limpio: false,
            },
        },
        Paso {
            id: "herramientas".to_string(),
            titulo: "the tests of the native tools of the flow (crates/herramientas)".to_string(),
            bloquea: true,
            accion: Accion::Cargo {
                dir: raiz.to_path_buf(),
                args: vec![
                    "test".to_string(),
                    "--manifest-path".to_string(),
                    "crates/herramientas/Cargo.toml".to_string(),
                ],
                limpio: false,
            },
        },
        // The bank of the emergency tool of the phone: it runs the REAL
        // binary against a simulated phone (a fake release server, a fake
        // /health, planted keys, stale locks, broken downloads and checksums)
        // and covers the best and the worst case of every use.
        Paso {
            id: "oneliner".to_string(),
            titulo: "the bank of the emergency tool of the phone (crates/oneliner)".to_string(),
            bloquea: true,
            accion: Accion::Cargo {
                dir: raiz.to_path_buf(),
                args: vec![
                    "test".to_string(),
                    "--manifest-path".to_string(),
                    "crates/oneliner/Cargo.toml".to_string(),
                    "--test".to_string(),
                    "banco".to_string(),
                ],
                limpio: false,
            },
        },
        // The bank of the SHARED intelligence: the chain of providers, the
        // retries and the redaction that the emergency tool of the phone and
        // the daemon use.  It is a blocking step because the crate is now a
        // REAL dependency: if its bank rots, the intelligence rots with it.
        Paso {
            id: "intel".to_string(),
            titulo: "the bank of the shared intelligence (crates/intel)".to_string(),
            bloquea: true,
            accion: Accion::Cargo {
                dir: raiz.to_path_buf(),
                args: vec![
                    "test".to_string(),
                    "--manifest-path".to_string(),
                    "crates/intel/Cargo.toml".to_string(),
                    "--test".to_string(),
                    "banco".to_string(),
                ],
                limpio: false,
            },
        },
        // The bank of the linter of the workflows (megalint): it is a
        // BLOCKING gate of the CI, so its bank runs here too (the same
        // model as the bank of the emergency tool of the phone).
        Paso {
            id: "megalint".to_string(),
            titulo: "the bank of the linter of the workflows (crates/megalint)".to_string(),
            bloquea: true,
            accion: Accion::Cargo {
                dir: raiz.to_path_buf(),
                args: vec![
                    "test".to_string(),
                    "--manifest-path".to_string(),
                    "crates/megalint/Cargo.toml".to_string(),
                    "--test".to_string(),
                    "banco".to_string(),
                ],
                limpio: false,
            },
        },
        Paso {
            id: "suite".to_string(),
            titulo: "the whole test suite (rust-core)".to_string(),
            bloquea: true,
            accion: Accion::Suite {
                dir: rust_core.clone(),
            },
        },
        Paso {
            id: "api_key".to_string(),
            titulo: "the gate of the access (api_key::, rust-core)".to_string(),
            bloquea: true,
            accion: Accion::Cargo {
                dir: rust_core.clone(),
                args: vec![
                    "test".to_string(),
                    "--release".to_string(),
                    "--lib".to_string(),
                    "api_key::".to_string(),
                ],
                limpio: true,
            },
        },
        Paso {
            id: "harness_policy".to_string(),
            titulo: "the policy of the harness (harness_policy, rust-core)".to_string(),
            bloquea: true,
            accion: Accion::Cargo {
                dir: rust_core.clone(),
                args: vec![
                    "test".to_string(),
                    "--release".to_string(),
                    "--test".to_string(),
                    "harness_policy".to_string(),
                ],
                limpio: true,
            },
        },
        Paso {
            id: "higiene".to_string(),
            titulo: "the gate of hygiene (the modules of rust-core)".to_string(),
            bloquea: true,
            accion: Accion::Gate {
                nombre: "higiene".to_string(),
                args: vec!["rust-core/src".to_string()],
            },
        },
        Paso {
            id: "yaml".to_string(),
            titulo: "the gate of YAML (the workflows of the CI)".to_string(),
            bloquea: true,
            accion: Accion::Gate {
                nombre: "yaml".to_string(),
                args: workflows(raiz),
            },
        },
        Paso {
            id: "lang".to_string(),
            titulo: "the gate of language (the catalogs of i18n)".to_string(),
            bloquea: true,
            accion: Accion::Gate {
                nombre: "lang".to_string(),
                args: vec!["--catalogo".to_string()],
            },
        },
        Paso {
            id: "estado_state".to_string(),
            titulo: "the inventory of state/ (no credential, versioned)".to_string(),
            bloquea: true,
            accion: Accion::Gate {
                nombre: "estado".to_string(),
                args: vec!["state".to_string()],
            },
        },
        Paso {
            id: "estado_reference".to_string(),
            titulo: "the inventory of reference/ (no credential, versioned)".to_string(),
            bloquea: true,
            accion: Accion::Gate {
                nombre: "estado".to_string(),
                args: vec!["reference".to_string()],
            },
        },
    ]
}

/// The workflows of the CI: the shell expanded `.github/workflows/*.yml`.
pub fn workflows(raiz: &Path) -> Vec<String> {
    let dir = raiz.join(".github").join("workflows");
    let mut out = Vec::new();
    if let Ok(entradas) = fs::read_dir(&dir) {
        for e in entradas.flatten() {
            let ruta = e.path();
            if ruta.extension().and_then(|x| x.to_str()) != Some("yml") {
                continue;
            }
            if let Ok(rel) = ruta.strip_prefix(raiz) {
                out.push(rel.to_string_lossy().to_string());
            }
        }
    }
    out.sort();
    out
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn las_ordenes_son_las_del_job() {
        let raiz = repo_de_prueba();
        let pasos = pasos(&raiz);
        let comandos: Vec<String> = pasos.iter().map(|p| p.comando()).collect();
        let esperado = vec![
            format!("cargo fmt --check  (in {}/rust-core)", raiz.display()),
            format!(
                "cargo clippy --release --all-targets -- -D warnings  (in {}/rust-core)",
                raiz.display()
            ),
            format!(
                "cargo test --manifest-path crates/redact/Cargo.toml --lib  (in {})",
                raiz.display()
            ),
            format!(
                "cargo test --manifest-path crates/webcdp/Cargo.toml --lib --tests  (in {})",
                raiz.display()
            ),
            format!(
                "cargo test --manifest-path crates/herramientas/Cargo.toml  (in {})",
                raiz.display()
            ),
            format!(
                "cargo test --manifest-path crates/oneliner/Cargo.toml --test banco  (in {})",
                raiz.display()
            ),
            format!(
                "cargo test --manifest-path crates/intel/Cargo.toml --test banco  (in {})",
                raiz.display()
            ),
            format!(
                "cargo test --manifest-path crates/megalint/Cargo.toml --test banco  (in {})",
                raiz.display()
            ),
            format!(
                "cargo test --lib --tests --no-fail-fast  (in {}/rust-core)",
                raiz.display()
            ),
            format!(
                "cargo test --release --lib api_key::  (in {}/rust-core)",
                raiz.display()
            ),
            format!(
                "cargo test --release --test harness_policy  (in {}/rust-core)",
                raiz.display()
            ),
            "md-gates higiene rust-core/src".to_string(),
            "md-gates yaml .github/workflows/build.yml".to_string(),
            "md-gates lang --catalogo".to_string(),
            "md-gates estado state".to_string(),
            "md-gates estado reference".to_string(),
        ];
        assert_eq!(comandos, esperado);
    }

    // / A fake repository with one workflow: the shell expanded
    /// `.github/workflows/*.yml` and the gate receives the files.
    fn repo_de_prueba() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("md-quality-pasos-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let workflows = dir.join(".github").join("workflows");
        fs::create_dir_all(&workflows).unwrap();
        fs::write(workflows.join("build.yml"), "name: x\n").unwrap();
        fs::create_dir_all(dir.join("rust-core")).unwrap();
        dir
    }

    # [test]
    fn solo_el_formato_y_el_clippy_no_bloquean() {
        let raiz = Path::new("/repo");
        let no_bloquean: Vec<String> = pasos(raiz)
            .iter()
            .filter(|p| !p.bloquea)
            .map(|p| p.id.clone())
            .collect();
        assert_eq!(no_bloquean, vec!["fmt".to_string(), "clippy".to_string()]);
    }

    # [test]
    fn los_pasos_de_cargo_de_las_pruebas_de_autenticacion_no_ven_las_claves() {
        let raiz = Path::new("/repo");
        for paso in pasos(raiz) {
            if let Accion::Cargo { limpio, .. } = &paso.accion {
                let es_de_autenticacion = paso.id == "api_key" || paso.id == "harness_policy";
                assert_eq!(
                    *limpio, es_de_autenticacion,
                    "the step {} has the wrong environment",
                    paso.id
                );
            }
        }
    }
}
