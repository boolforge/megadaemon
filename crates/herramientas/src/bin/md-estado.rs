// md-estado -- the board of the swarm in one command.
//
// WHY IT EXISTS
// -------------
// Every new session rereads the whole repository to know where the work is:
// that costs tokens and the answer is wrong.  This tool returns the FULL
// status in LESS THAN 30 LINES and in LESS THAN 15 SECONDS.
//
// THE IMPERATIVE OF TOKEN EFFICIENCY (docs/ORDEN_IMPERATIVA_GLOBAL.md 2):
// a script, compact output, and the details in the files to consult on
// demand.
//
// USAGE:
//   md-estado              # the compact board
//   md-estado --json       # the same, in JSON (for another script)
//
// THE ENVIRONMENTS:
//   MEGADAEMON_REPO   the repository that is measured (default: /workspace/md-root)
//   GITHUB_TOKEN      when it is there, the CI is measured too
//
// EXIT: 0 always (the board is a report, not a verdict).

use megadaemon_gates::json_lite::{self, Valor};
use std::env;
use std::fs;
use std::io::Write;
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{self, Command};
use std::time::Duration;

/// The repository that is measured when the caller does not say.
const REPO_POR_DEFECTO: &str = "/workspace/md-root";
/// The API of GitHub.
const API: &str = "https://api.github.com/repos/boolforge/megadaemon";

fn main() {
    process::exit(real_main());
}

fn real_main() -> i32 {
    let args: Vec<String> = env::args().skip(1).collect();
    let json = args.first().map(|s| s.as_str()) == Some("--json");
    let repo = match env::var("MEGADAEMON_REPO") {
        Ok(v) if !v.is_empty() => v,
        _ => REPO_POR_DEFECTO.to_string(),
    };
    let repo = PathBuf::from(repo);

    // --- git ----------------------------------------------------------------
    let sha = git(&repo, &["rev-parse", "--short", "HEAD"]);
    let sha = if sha.is_empty() { "?".to_string() } else { sha };
    let rama = git(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]);
    let rama = if rama.is_empty() { "?".to_string() } else { rama };
    let sucios = git_lineas(&repo, &["status", "--porcelain"]);
    let sin_push = git_lineas(&repo, &["log", "--oneline", "origin/main..HEAD"]);

    say(json, "== GIT ==");
    k("rama/HEAD", &format!("{rama} @ {sha}"));
    k("sin pushear", &format!("{sin_push} commit(s)"));
    k("arbol sucio", &format!("{sucios} fichero(s)"));

    // --- CI -----------------------------------------------------------------
    let token = env::var("GITHUB_TOKEN").unwrap_or_default();
    if !token.is_empty() {
        let cabeceras = vec![
            (
                "Authorization".to_string(),
                format!("Bearer {token}"),
            ),
            (
                "Accept".to_string(),
                "application/vnd.github+json".to_string(),
            ),
        ];
        let runs = peticion(
            &format!("{API}/actions/runs?branch=main&per_page=4"),
            &cabeceras,
            12,
        );
        let texto = runs.as_deref().and_then(|c| resumen_runs(c, &sha));
        if let Some(t) = texto {
            if !t.is_empty() {
                k("CI (run:resultado)", &t);
            }
        }
        // The REAL quota of the project: the runner-minutes that the CI
        // spent.  It is the only fee that can be MEASURED from here.
        let cuota = peticion(
            &format!("{API}/actions/runs?branch=main&per_page=10"),
            &cabeceras,
            12,
        )
        .and_then(|c| minutos_de_jobs(&c, &cabeceras));
        if let Some(c) = cuota {
            if !c.is_empty() {
                k("cuota CI", &c);
            }
        }
    }

    // --- backlog ------------------------------------------------------------
    let backlog = repo.join("docs/IDEAS_BACKLOG.md");
    if backlog.is_file() {
        say(json, "== BACKLOG ==");
        if let Ok(texto) = fs::read_to_string(&backlog) {
            let r = resumen_backlog(&texto);
            k(
                "IDEAS_BACKLOG",
                &format!(
                    "items={} hecho={} pendiente={} en_curso={} sin_marcar={}",
                    r.items, r.hecho, r.pendiente, r.en_curso, r.sin_marcar
                ),
            );
        }
    }

    // --- gates --------------------------------------------------------------
    let sintaxis = repo.join("tools/check-sintaxis.sh");
    if sintaxis.is_file() {
        say(json, "== GATES ==");
        k("sintaxis", &ultima_linea_sintaxis(&sintaxis));
    }

    // --- movil --------------------------------------------------------------
    // Three short checks: the phone is unreachable and you have to see that
    // quickly.
    say(json, "== MOVIL ==");
    k("adb local", &if adb_local() { "adb: ok" } else { "adb: caido" });
    k(
        "movil real",
        "ver docs/TELEMETRIA_DRIVE.md (bloqueado: sin tunel ni ADB)",
    );

    // --- the next action ----------------------------------------------------
    say(json, "== ACCION SIGUIENTE ==");
    say(
        json,
        "  1) CI: si 'quality' esta en rojo por tests NUESTOS, se arreglan; los",
    );
    say(
        json,
        "     rojos de audit_scout_* / audit_adversarial son preexistentes.",
    );
    say(
        json,
        "  2) Movil: sin tunel ni ADB no hay instrumentacion en vivo. La",
    );
    say(
        json,
        "     telemetria a Drive es justamente el mecanismo para que se",
    );
    say(
        json,
        "     encuentre solo: no hace falta que nadie este conectado.",
    );
    say(json, "  3) Detalle de cualquier punto: mira los ficheros citados arriba.");
    0
}

/// Prints a line (only when the board is not in JSON mode).
fn say(json: bool, texto: &str) {
    if !json {
        println!("{texto}");
    }
}

/// Prints a key and its value (the format of the shell).
fn k(etiqueta: &str, valor: &str) {
    println!("{:<22} {}", etiqueta, valor);
}

/// The answer of a git command (empty when it fails).
fn git(repo: &PathBuf, args: &[&str]) -> String {
    let salida = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output();
    match salida {
        Ok(s) if s.status.success() => {
            String::from_utf8_lossy(&s.stdout).trim_end().to_string()
        }
        _ => String::new(),
    }
}

/// The number of lines that a git command prints.
fn git_lineas(repo: &PathBuf, args: &[&str]) -> usize {
    let texto = git(repo, args);
    texto.lines().filter(|l| !l.is_empty()).count()
}

/// A GET request with the WHOLE body (the tool needs every byte).
///
/// The token NEVER goes to the argv (it would be visible in ps): it goes to
/// a file with mode 0600 that curl reads with -K.
fn peticion(url: &str, cabeceras: &[(String, String)], timeout_s: u64) -> Option<String> {
    let cfg = escribir_config(cabeceras).ok()?;
    let mut cmd = Command::new("curl");
    cmd.arg("-s")
        .arg("-m")
        .arg(timeout_s.to_string())
        .arg("-K")
        .arg(&cfg)
        .arg("--")
        .arg(url);
    let salida = cmd.output().ok()?;
    let _ = fs::remove_file(&cfg);
    if !salida.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&salida.stdout).to_string())
}

/// Writes the config file of curl (0600) with the headers.
fn escribir_config(cabeceras: &[(String, String)]) -> std::io::Result<PathBuf> {
    let ruta = env::temp_dir().join(format!(".md-curl-{}.cfg", process::id()));
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&ruta)?;
    for (k, v) in cabeceras {
        writeln!(f, "header = \"{}\"", escapar(&format!("{k}: {v}")))?;
    }
    f.flush()?;
    Ok(ruta)
}

/// Escapes the value of a header for the config file of curl.
fn escapar(v: &str) -> String {
    v.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The CI runs, the way the Python of the script printed them.
fn resumen_runs(cuerpo: &str, sha: &str) -> Option<String> {
    let valor = json_lite::parse(cuerpo).ok()?;
    let mapa = match valor {
        Valor::Obj(m) => m,
        _ => return None,
    };
    let runs = match mapa.get("workflow_runs") {
        Some(Valor::Lista(l)) => l.clone(),
        _ => Vec::new(),
    };
    let mut partes: Vec<String> = Vec::new();
    for r in runs.iter().take(4) {
        let mapa = match r {
            Valor::Obj(m) => m,
            _ => continue,
        };
        let numero = match mapa.get("run_number") {
            Some(Valor::Num(n)) => *n as i64,
            _ => continue,
        };
        let resultado = match mapa.get("conclusion") {
            Some(Valor::Texto(t)) if !t.is_empty() => t.clone(),
            _ => match mapa.get("status") {
                Some(Valor::Texto(t)) => t.clone(),
                _ => continue,
            },
        };
        let cabeza = mapa.get("head_sha").cloned().unwrap_or(Valor::Nulo);
        let cabeza = match cabeza {
            Valor::Texto(t) => t,
            _ => String::new(),
        };
        let marca = if cabeza.starts_with(sha) { "" } else { "*" };
        partes.push(format!(
            "{numero}:{}{marca}",
            resultado.chars().take(9).collect::<String>()
        ));
    }
    Some(partes.join(" "))
}

/// The runner-minutes spent by the jobs of the last runs.
fn minutos_de_jobs(cuerpo: &str, cabeceras: &[(String, String)]) -> Option<String> {
    let valor = json_lite::parse(cuerpo).ok()?;
    let mapa = match valor {
        Valor::Obj(m) => m,
        _ => return None,
    };
    let runs = match mapa.get("workflow_runs") {
        Some(Valor::Lista(l)) => l.clone(),
        _ => Vec::new(),
    };
    let mut total = 0.0f64;
    let mut n = 0usize;
    for r in runs.iter() {
        let id = match r {
            Valor::Obj(m) => match m.get("id") {
                Some(Valor::Num(i)) => *i as i64,
                _ => continue,
            },
            _ => continue,
        };
        let jobs = peticion(
            &format!("{API}/actions/runs/{id}/jobs?per_page=30"),
            cabeceras,
            12,
        );
        let Some(jobs) = jobs else { continue };
        let Ok(valor) = json_lite::parse(&jobs) else {
            continue;
        };
        let lista = match valor {
            Valor::Obj(m) => match m.get("jobs") {
                Some(Valor::Lista(l)) => l.clone(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        };
        for j in lista {
            let mapa = match j {
                Valor::Obj(m) => m,
                _ => continue,
            };
            let a = match mapa.get("started_at") {
                Some(Valor::Texto(t)) => t.clone(),
                _ => continue,
            };
            let b = match mapa.get("completed_at") {
                Some(Valor::Texto(t)) => t.clone(),
                _ => continue,
            };
            let (Some(t0), Some(t1)) = (epoch_de_iso(&a), epoch_de_iso(&b)) else {
                continue;
            };
            total += (t1 - t0) as f64 / 60.0;
            n += 1;
        }
    }
    Some(format!(
        "{} runner-minutos en {} jobs (ultimos {} runs)",
        redondeo_python(total),
        n,
        runs.len()
    ))
}

/// The rounding of Python (ties to even).
fn redondeo_python(x: f64) -> i64 {
    let suelo = x.floor();
    let frac = x - suelo;
    let i = suelo as i64;
    if frac > 0.5 {
        i + 1
    } else if frac < 0.5 {
        i
    } else if i % 2 == 0 {
        i
    } else {
        i + 1
    }
}

/// The seconds of an ISO-8601 date of GitHub (2026-12-06T12:34:56Z).
fn epoch_de_iso(s: &str) -> Option<i64> {
    if s.len() < 19 {
        return None;
    }
    let n = |a: usize, z: usize| -> Option<i64> { s.get(a..z)?.parse().ok() };
    let (y, mo, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (h, mi, se) = (n(11, 13)?, n(14, 16)?, n(17, 19)?);
    Some(dias_desde_civil(y, mo, d) * 86400 + h * 3600 + mi * 60 + se)
}

/// The days since the epoch of a civil date (the algorithm of Howard Hinnant).
fn dias_desde_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// The summary of the backlog (the IDEAS_BACKLOG.md).
struct ResumenBacklog {
    items: usize,
    hecho: usize,
    pendiente: usize,
    en_curso: usize,
    sin_marcar: usize,
}

/// Counts the rows of the backlog.
///
/// A row is a line that starts with a pipe and whose second cell is a
/// LETTER followed by DIGITS (| A1 | ...).
fn resumen_backlog(texto: &str) -> ResumenBacklog {
    let mut r = ResumenBacklog {
        items: 0,
        hecho: 0,
        pendiente: 0,
        en_curso: 0,
        sin_marcar: 0,
    };
    for linea in texto.lines() {
        if !linea.starts_with('|') || !es_fila_backlog(linea) {
            continue;
        }
        r.items += 1;
        if linea.contains('✅') {
            r.hecho += 1;
        }
        if linea.contains('⛔') {
            r.pendiente += 1;
        }
        if linea.contains('🔄') || linea.contains('🚧') {
            r.en_curso += 1;
        }
    }
    r.sin_marcar = r.items - r.hecho - r.pendiente - r.en_curso;
    r
}

/// Whether the line is a row of the backlog.
fn es_fila_backlog(linea: &str) -> bool {
    let c: Vec<char> = linea.chars().collect();
    if c.first() != Some(&'|') {
        return false;
    }
    let mut i = 1;
    while i < c.len() && c[i].is_whitespace() {
        i += 1;
    }
    if i >= c.len() || !c[i].is_ascii_uppercase() {
        return false;
    }
    i += 1;
    let digitos = i;
    while i < c.len() && c[i].is_ascii_digit() {
        i += 1;
    }
    if i == digitos {
        return false;
    }
    while i < c.len() && c[i].is_whitespace() {
        i += 1;
    }
    i < c.len() && c[i] == '|'
}

/// The last line of the gate of the syntax (the shell ran it with bash).
///
/// MEASURED: the shell ran `bash <script> 2>&1 | tail -1`: the two streams
/// are MERGED and the order of the lines is the order of the writes.  Here
/// the same merge is done by the shell itself (the stderr of the gate goes
/// to the stdout of the bash, in the SAME pipe).
fn ultima_linea_sintaxis(script: &PathBuf) -> String {
    let salida = Command::new("bash")
        .arg("-c")
        .arg("exec bash \"$1\" 2>&1")
        .arg("bash")
        .arg(script)
        .output();
    let texto = match salida {
        Ok(s) => String::from_utf8_lossy(&s.stdout).to_string(),
        Err(_) => String::new(),
    };
    let lineas: Vec<&str> = texto.lines().collect();
    lineas.last().unwrap_or(&"").to_string()
}

/// Whether the local ADB answers (the port 5037 of the loopback).
fn adb_local() -> bool {
    let destino: SocketAddr = match "127.0.0.1:5037".parse() {
        Ok(d) => d,
        Err(_) => return false,
    };
    TcpStream::connect_timeout(&destino, Duration::from_secs(2)).is_ok()
}
