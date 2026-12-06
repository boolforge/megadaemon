// ! The processes of the tools: run a command and read its answer.
//!
// ! It is the piece the doctor and the bootstrap of the channel use to talk
// ! to adb, to git and to the tools of the system.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

// / The answer of a process.
#[derive(Clone, Debug, Default)]
pub struct Output {
    // / The exit code (the negative signal when the process was killed).
    pub code: i32,
    // / What the process wrote to stdout.
    pub stdout: String,
    // / What the process wrote to stderr.
    pub stderr: String,
}

impl Output {
    // /Whether the process finished with 0.
    pub fn ok(&self) -> bool {
        self.code == 0
    }
}

// / The path of a command of the PATH (the "which" of the shell).
pub fn which(cmd: &str) -> Option<String> {
    let path = std::env::var("PATH").ok()?;
    for dir in path.split(':') {
        if dir.is_empty() {
            continue;
        }
        let p = Path::new(dir).join(cmd);
        if p.is_file() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Ok(md) = p.metadata() {
                    if md.permissions().mode() & 0o111 != 0 {
                        return Some(p.to_string_lossy().to_string());
                    }
                }
            }
            # [cfg(not(unix))]
            {
                return Some(p.to_string_lossy().to_string());
            }
        }
    }
    None
}

// / Runs a command (the PATH is searched) and reads its answer.
pub fn run(cmd: &str, args: &[&str]) -> Option<Output> {
    run_in(Path::new("."), cmd, args)
}

// / Runs a command in a directory and reads its answer.
pub fn run_in(dir: &Path, cmd: &str, args: &[&str]) -> Option<Output> {
    let salida = Command::new(cmd).args(args).current_dir(dir).output().ok()?;
    Some(Output {
        code: salida.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&salida.stdout).to_string(),
        stderr: String::from_utf8_lossy(&salida.stderr).to_string(),
    })
}

// / Runs a command with a timeout (in milliseconds) and reads its answer.
///
// / A process that does not finish in time is killed: the tool does not hang
// / waiting for a device that is not there.
pub fn run_timeout(dir: &Path, cmd: &str, args: &[&str], timeout_ms: u64) -> Option<Output> {
    let mut hijo = Command::new(cmd)
        .args(args)
        .current_dir(dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let limite = std::time::Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        match hijo.try_wait().ok()? {
            Some(st) => {
                use std::io::Read;
                let mut so = String::new();
                let mut se = String::new();
                if let Some(mut out) = hijo.stdout.take() {
                    let _ = out.read_to_string(&mut so);
                }
                if let Some(mut err) = hijo.stderr.take() {
                    let _ = err.read_to_string(&mut se);
                }
                return Some(Output {
                    code: st.code().unwrap_or(-1),
                    stdout: so,
                    stderr: se,
                });
            }
            None => {
                if std::time::Instant::now() > limite {
                    let _ = hijo.kill();
                    let _ = hijo.wait();
                    return Some(Output {
                        code: -1,
                        stdout: String::new(),
                        stderr: String::new(),
                    });
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn el_which_encuentra_el_shell() {
        assert!(which("sh").is_some());
    }

    # [test]
    fn un_comando_inexistente_no_esta() {
        assert!(which("md-no-existe-nunca-12345").is_none());
    }

    # [test]
    fn un_proceso_devuelve_su_codigo() {
        let o = run("sh", &["-c", "exit 3"]).unwrap();
        assert_eq!(o.code, 3);
        assert!(!o.ok());
        let o = run("sh", &["-c", "echo hola"]).unwrap();
        assert_eq!(o.code, 0);
        assert!(o.stdout.contains("hola"));
    }

    # [test]
    fn un_proceso_lento_muerre() {
        let o = run_timeout(Path::new("."), "sh", &["-c", "sleep 5"], 300).unwrap();
        assert_eq!(o.code, -1);
    }
}
