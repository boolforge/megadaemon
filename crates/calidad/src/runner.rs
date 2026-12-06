// ! The runner of the external commands.
//!
// ! THE ORDER OF THE OUTPUT MATTERS
//! -------------------------------
//! cargo prints the line "Running <file>" on STDERR and the line "test
// ! result: ..." on STDOUT: the gate has to see them in the order they were
// ! written, because it decides which binary the failure belongs to.  The
//! shell did `>"$LOG" 2>&1` (both to the same file).  Here both go to the
// ! same file descriptor too (the same open file description, so the offset
// ! is shared and the order is kept).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

// / The variables that must NOT be exported to the tests.
///
// / MEASURED (2026-11-21): an API key or a token exported in the runner
// / makes the authentication tests fail for the ENVIRONMENT, not for the
// /code (with a stale key exported,
/// `api_key::acunar_y_revocar_una_clave_no_toca_la_principal` failed).
pub const VARIABLES_LIMPIAS: [&str; 3] =
    ["MEGADAEMON_API_KEY", "MEGADAEMON_TOKEN", "SEERE_AUTH_TOKEN"];

// / The result of a command.
#[derive(Debug, Clone)]
pub struct Resultado {
    // / The exit code (127 when the program does not exist).
    pub codigo: i32,
    // / stdout and stderr, in the order they were written.
    pub salida: String,
    // / Where the log was written (the same log the CI could download).
    pub log: PathBuf,
}

impl Resultado {
    // / Did the command succeed?
    pub fn ok(&self) -> bool {
        self.codigo == 0
    }
}

static CONTADOR: AtomicU32 = AtomicU32::new(0);

// / Runs a command and captures everything it writes.
pub fn ejecutar(programa: &str, args: &[String], dir: &Path, entorno_limpio: bool) -> Resultado {
    let log = ruta_log();
    let salida = match fs::File::create(&log) {
        Ok(f) => match f.try_clone() {
            Ok(g) => (Stdio::from(f), Stdio::from(g)),
            Err(e) => {
                return Resultado {
                    codigo: 126,
                    salida: format!("the log file could not be opened: {}\n", e),
                    log,
                }
            }
        },
        Err(e) => {
            return Resultado {
                codigo: 126,
                salida: format!("the log file could not be created: {}\n", e),
                log,
            }
        }
    };
    let mut cmd = Command::new(programa);
    cmd.args(args);
    cmd.current_dir(dir);
    cmd.stdout(salida.0);
    cmd.stderr(salida.1);
    if entorno_limpio {
        for variable in VARIABLES_LIMPIAS {
            cmd.env_remove(variable);
        }
    }
    let codigo = match cmd.status() {
        Ok(estado) => estado.code().unwrap_or(-1),
        Err(e) => {
            let texto = format!("{}: {}\n", programa, e);
            let _ = fs::write(&log, &texto);
            return Resultado {
                codigo: 127,
                salida: texto,
                log,
            };
        }
    };
    let salida = fs::read_to_string(&log).unwrap_or_default();
    Resultado {
        codigo,
        salida,
        log,
    }
}

// / The file of the log of a run.
fn ruta_log() -> PathBuf {
    let n = CONTADOR.fetch_add(1, Ordering::SeqCst);
    let mut ruta = std::env::temp_dir();
    ruta.push(format!("md-calidad-{}-{}.log", std::process::id(), n));
    ruta
}
