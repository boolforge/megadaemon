//! The harness of MegaDaemon: the daemon runs the banks with its OWN command
//! line, its own deadlines and its own report.
//!
//! WHY (the boss, 2026-12-07): "MegaDaemon must be king and eat its own dog
//! food": the banks are run BY the daemon, so every improvement of the harness
//! improves MegaDaemon and the other way around.  What the daemon adds over a
//! script is the DEADLINE of every step (a hung bank is killed and reported,
//! it does not hang the harness) and the report in JSON, ready for the gateway
//! of the daemon.

use serde_json::{json, Value};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// One step of a bank.
pub struct Paso {
    /// What it is (for the report and for the human).
    pub nombre: &'static str,
    /// The program.
    pub programa: &'static str,
    /// Its arguments.
    pub args: &'static [&'static str],
    /// The deadline: a step that does not finish is killed and reported.
    pub timeout_s: u64,
}

/// The banks that the daemon knows how to run.
pub fn bancos() -> Vec<(&'static str, Vec<Paso>)> {
    vec![
        (
            "oneliner",
            vec![Paso {
                nombre: "the bank of the emergency tool of the phone (the real binary against a simulated phone)",
                programa: "cargo",
                args: &[
                    "test",
                    "--manifest-path",
                    "crates/oneliner/Cargo.toml",
                    "--test",
                    "banco",
                    "--",
                    "--test-threads=1",
                ],
                timeout_s: 900,
            }],
        ),
        (
            "shell",
            vec![
                Paso {
                    nombre: "the bank of the installer (one-liner)",
                    programa: "bash",
                    args: &["tools/test-oneliner.sh"],
                    timeout_s: 900,
                },
                Paso {
                    nombre: "the bank of the rescue",
                    programa: "bash",
                    args: &["tools/test-md-rescate.sh"],
                    timeout_s: 600,
                },
                // MEASURED (2026-12-18): the bank of the energy policy
                // is NATIVE now (`md-test-energia`, crates/herramientas): the
                // same scenarios, the same text and the same exit codes.
                Paso {
                    nombre: "the bank of the energy policy (native: md-test-energia)",
                    programa: "crates/herramientas/target/release/md-test-energia",
                    args: &[],
                    timeout_s: 300,
                },
            ],
        ),
        (
            "gates",
            vec![
                Paso {
                    nombre: "the gate of the language",
                    programa: "crates/gates/target/release/md-gates",
                    args: &["lang"],
                    timeout_s: 600,
                },
                Paso {
                    nombre: "the gate of the syntax",
                    programa: "crates/gates/target/release/md-gates",
                    args: &["sintaxis"],
                    timeout_s: 600,
                },
                Paso {
                    nombre: "the gate of the nativization",
                    programa: "crates/gates/target/release/md-gates",
                    args: &["nativo"],
                    timeout_s: 300,
                },
                Paso {
                    nombre: "the gate of the knobs",
                    programa: "crates/gates/target/release/md-gates",
                    args: &["knobs"],
                    timeout_s: 300,
                },
                // The linter of the workflows of the repository (the Truss
                // engine, 41 rules, plus the semantics of the repository:
                // the graph of the jobs, the triggers and the runners).  It
                // is OURS and it is green on the tree, so it BLOCKS: the two
                // linters below are third-party and advisory, this one is
                // ours (the bank of crates/megalint proves it).
                Paso {
                    nombre: "the linter of the workflows (megalint, Truss + the semantics)",
                    programa: "crates/megalint/target/release/md-megalint",
                    args: &[".github/workflows/"],
                    timeout_s: 300,
                },
                // The linters of the workflows in Rust, ADVISORY inside the
                // daemon: they report and never make the bank red, because a
                // tool that is not installed must not stop the harness.  They
                // become blockers after the first green runs (MEASURED
                // 2026-12-07: an untested blocking step stops every release).
                Paso {
                    nombre: "the linter of the workflows (workflint, Rust, actionlint-compatible) [advisory]",
                    programa: "sh",
                    args: &[
                        "-c",
                        "command -v workflint >/dev/null 2>&1 && workflint .github/workflows/ || echo 'workflint is not installed (advisory)'",
                    ],
                    timeout_s: 300,
                },
                Paso {
                    nombre: "the security audit of the workflows (zizmor, Rust) [advisory]",
                    programa: "sh",
                    args: &[
                        "-c",
                        "command -v zizmor >/dev/null 2>&1 && zizmor .github/workflows/ || echo 'zizmor is not installed (advisory)'",
                    ],
                    timeout_s: 300,
                },
            ],
        ),
    ]
}

/// The names of the banks (for the command line).
pub fn nombres() -> Vec<&'static str> {
    bancos().into_iter().map(|(n, _)| n).collect()
}

/// Runs one step with its deadline.  Returns (ok, code, seconds, the tail).
fn correr(paso: &Paso, raiz: &str) -> (bool, i32, u64, String) {
    let inicio = Instant::now();
    let mut hijo = match Command::new(paso.programa)
        .args(paso.args)
        .current_dir(raiz)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(h) => h,
        Err(e) => return (false, -1, 0, format!("could not be launched: {e}")),
    };
    let limite = Duration::from_secs(paso.timeout_s);
    loop {
        if let Ok(Some(estado)) = hijo.try_wait() {
            let salida = hijo.wait_with_output().ok();
            let texto = salida
                .map(|s| {
                    format!(
                        "{}{}",
                        String::from_utf8_lossy(&s.stdout),
                        String::from_utf8_lossy(&s.stderr)
                    )
                })
                .unwrap_or_default();
            let cola: String = texto.lines().rev().take(25).collect::<Vec<_>>().join("\n");
            return (
                estado.success(),
                estado.code().unwrap_or(-1),
                inicio.elapsed().as_secs(),
                cola,
            );
        }
        if inicio.elapsed() > limite {
            let _ = hijo.kill();
            return (
                false,
                -2,
                inicio.elapsed().as_secs(),
                format!("it did not finish in {} s: killed by the harness", paso.timeout_s),
            );
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Runs a bank and returns its report: one entry per step.
pub fn ejecutar(banco: &str, raiz: &str) -> Value {
    let tabla = bancos();
    let pasos = match tabla.iter().find(|(n, _)| *n == banco) {
        Some((_, p)) => p,
        None => {
            return json!({
                "ok": false,
                "banco": banco,
                "motivo": format!("the bank does not exist '{banco}': there are {}", nombres().join(", ")),
            })
        }
    };
    let mut entradas = Vec::new();
    let mut todo_ok = true;
    for paso in pasos {
        let (ok, codigo, segundos, cola) = correr(paso, raiz);
        if !ok {
            todo_ok = false;
        }
        entradas.push(json!({
            "paso": paso.nombre,
            "programa": paso.programa,
            "args": paso.args,
            "ok": ok,
            "codigo": codigo,
            "segundos": segundos,
            "cola": cola,
        }));
    }
    json!({
        "ok": todo_ok,
        "banco": banco,
        "pasos": entradas,
    })
}

/// The prompt for the LLM of the daemon: the report, ready to send.
pub fn prompt(reporte: &Value) -> String {
    format!(
        "You are the MegaDaemon agent. Este es el informe de un banco ejecutado por el \
         daemon itself (megadaemon-core harness). Reason only with the report and say: the root \
         cause of every red step, the exact fix and how it is verified afterwards.\n\n\
         REPORT:\n{}\n",
        serde_json::to_string_pretty(reporte).unwrap_or_default()
    )
}
