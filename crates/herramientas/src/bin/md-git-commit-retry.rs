// md-git-commit-retry -- commit with retries when the index.lock is held.
//
// WHY: several workers commit to the SAME worktree, so `git commit` fails
// with "index.lock exists" and the work of the agent is lost.  The script
// retried twelve times with a short random wait between the attempts.
//
// USAGE:
//   md-git-commit-retry "<message>" <path> [path...]
//
// EXIT: 0 = the commit was made (or there was nothing to commit); 1 = it
// failed after the twelve attempts.

use std::env;
use std::fs::{self, File};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How many times the commit is attempted.
const INTENTOS: u32 = 12;
/// Where the errors of `git add` go (the script wrote them there).
const ADD_ERR: &str = "/tmp/git-add.err";
/// Where the errors of `git commit` go.
const COMMIT_ERR: &str = "/tmp/git-commit.err";
/// The trailer of every commit of the fleet.
const TRAILER: &str = "Co-Authored-By: Mavis <mavis@agy.internal>";

fn main() {
    let codigo = real_main();
    std::process::exit(codigo);
}

fn real_main() -> i32 {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        // The shell had `set -u`: an unset `$1` was a fatal error.
        //
        // The message is the one of bash (the path of the program and the
        // line of the script), so the differential can compare it byte by
        // byte: the line 5 of `tools/git-commit-retry.sh` is the `MSG="$1"`.
        let programa = env::args().next().unwrap_or_default();
        eprintln!("{programa}: line 5: $1: unbound variable");
        return 1;
    }
    let mensaje = args[0].clone();
    let rutas = &args[1..];

    let mut rng = Rng::new();
    for intento in 1..=INTENTOS {
        let add = Command::new("git")
            .arg("add")
            .arg("--")
            .args(rutas)
            .stderr(Stdio::from(File::create(ADD_ERR).unwrap()))
            .status();
        if let Ok(st) = add {
            if st.success() {
                let commit = Command::new("git")
                    .arg("commit")
                    .arg("-m")
                    .arg(&mensaje)
                    .arg("-m")
                    .arg(TRAILER)
                    .stderr(Stdio::from(File::create(COMMIT_ERR).unwrap()))
                    .status();
                if let Ok(st) = commit {
                    if st.success() {
                        println!("COMMIT OK (intento {intento})");
                        return 0;
                    }
                }
                let err = fs::read_to_string(COMMIT_ERR).unwrap_or_default();
                if err.contains("nothing to commit") {
                    println!("nada que commitear");
                    return 0;
                }
            }
        }
        // The sleep of the shell happened after EVERY failed attempt.
        esperar(&mut rng);
    }

    println!("FALLO tras {INTENTOS} intentos");
    print!("{}", ultimas_lineas(&[ADD_ERR, COMMIT_ERR], 5));
    1
}

/// The wait between the attempts.
///
/// MEASURED: the shell slept `3 + RANDOM % 7` seconds after EVERY failed
/// attempt (also after the last one).  The wait is NOT observable in the
/// answer (the shell only sleeps), so the tests shorten it with
/// MD_GIT_COMMIT_RETRY_ESPERA_MS; the default is the shell's wait.
fn esperar(rng: &mut Rng) {
    if let Ok(v) = env::var("MD_GIT_COMMIT_RETRY_ESPERA_MS") {
        if let Ok(ms) = v.parse::<u64>() {
            std::thread::sleep(Duration::from_millis(ms));
            return;
        }
    }
    std::thread::sleep(Duration::from_secs((3 + rng.next() % 7) as u64));
}

/// The last `n` lines of the files, concatenated the way `cat` does.
fn ultimas_lineas(rutas: &[&str], n: usize) -> String {
    let mut todo = String::new();
    for r in rutas {
        if let Ok(t) = fs::read_to_string(r) {
            todo.push_str(&t);
        }
    }
    let (cuerpo, termina_en_nueva_linea) = match todo.strip_suffix('\n') {
        Some(sin) => (sin.to_string(), true),
        None => (todo.clone(), false),
    };
    let lineas: Vec<&str> = cuerpo.lines().collect();
    if lineas.is_empty() {
        return String::new();
    }
    let inicio = lineas.len().saturating_sub(n);
    let mut out = String::new();
    for l in &lineas[inicio..] {
        out.push_str(l);
        out.push('\n');
    }
    if !termina_en_nueva_linea {
        // The last line had no newline: `tail` does not add one.
        out.pop();
    }
    out
}

/// A tiny xorshift: the shell used `$RANDOM` (0..32767).
struct Rng {
    estado: u64,
}

impl Rng {
    fn new() -> Rng {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E3779B97F4A7C15);
        let semilla = nanos ^ (std::process::id() as u64).wrapping_mul(0x9E3779B97F4A7C15);
        Rng {
            estado: if semilla == 0 { 0x2545F4914F6CDD1D } else { semilla },
        }
    }

    fn next(&mut self) -> u32 {
        let mut x = self.estado;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.estado = x;
        (x >> 33) as u32
    }}
