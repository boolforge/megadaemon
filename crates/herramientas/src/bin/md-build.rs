// md-build -- build and test with the LOCK and the GUARDIAN: one actor
// compiles at a time.
//
// WHY (measured 2026-11-22/23): the sandbox has ~3 GB of RAM.  The crate has
// ~700 own lines and ~200 dependencies; the LINKED lib or the tests take
// >1.5 GB and die by SIGKILL (OOM).  With three actors compiling at the same
// time all three die, they fight over the same code and they LEAVE DEAD
// Ghidra's workers (measured: 3 OOM in dmesg, all 3 killing a rustc of
// 2.8 GB).
//
// RULE: ONLY root (the main session) compiles, tests and pushes.  Agents
// deliver CODE (branch + commit + note on the bus) and DO NOT compile: to
// check the syntax they use `md-gates sintaxis` (instantaneous, without RAM)
// and `tools/guardia-compilacion.sh` tells them if they can.
//
// USAGE:
//   md-build cargo test --lib          # with the lock + the guardian
//   md-build --libre                   # frees the lock
//   md-build --estado                  # the verdict of the guardian
//
// THE ENVIRONMENTS (the same as the script):
//   MD_BUILD_LOCK   the padlock (default: /workspace/.build-lock)
//   MD_BUILD_LOG    the log of the builds (default: /workspace/.build.log)
//   CARGO_TARGET_DIR where the artifacts go
//
// EXIT: 0 = the command ran (its code is written in the log); 1 = the
// guardian vetoed it, the lock timed out or the guardian could not be run.
//
// MEASURED NOTE: the shell read the code of the build from the LAST command
// of the group that wrote the log (the `echo` of the trailer), so the
// script ALWAYS ended with 0.  This port keeps that behavior on purpose: the
// code of the build is in the log, not in the exit code.

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Where the padlock lives when the caller does not say.
const LOCK_POR_DEFECTO: &str = "/workspace/.build-lock";
/// Where the log of the builds lives when the caller does not say.
const LOG_POR_DEFECTO: &str = "/workspace/.build.log";
/// Where the artifacts go when the caller does not say.
const TARGET_POR_DEFECTO: &str = "/workspace/md-target-rescate";

fn main() {
    process::exit(real_main());
}

fn real_main() -> i32 {
    let args: Vec<String> = env::args().skip(1).collect();
    let lock = entorno("MD_BUILD_LOCK", LOCK_POR_DEFECTO);
    let log = entorno("MD_BUILD_LOG", LOG_POR_DEFECTO);
    let target = entorno("CARGO_TARGET_DIR", TARGET_POR_DEFECTO);

    let guardian = guardian_path();

    if args.first().map(|s| s.as_str()) == Some("--libre") {
        if fs::remove_dir(&lock).is_ok() {
            println!("lock liberado");
        }
        return 0;
    }
    if args.first().map(|s| s.as_str()) == Some("--estado") {
        return guardia(&guardian, false);
    }

    // The guardian (RAM + actors) BEFORE taking the padlock.
    //
    // It is asked with MD_BUILD_IGNORE_LOCK=1 because the padlock is not
    // taken yet: if it were asked later, the guardian would see HIS OWN lock
    // and would always veto (bug measured on 2026-11-23).
    if guardia(&guardian, true) != 0 {
        println!("[build] NO se compila: el guardian lo veta (ver arriba).");
        return 1;
    }

    // The padlock (one actor only).
    let mut t: u32 = 0;
    loop {
        match fs::create_dir(&lock) {
            Ok(()) => break,
            Err(_) => {
                t += 1;
                if t > 180 {
                    println!("timeout esperando el lock de build ({lock})");
                    return 1;
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        }
    }
    let _candado = Candado {
        ruta: PathBuf::from(&lock),
    };

    // The second check: another actor may have started while we waited.
    if guardia(&guardian, true) != 0 {
        println!("[build] NO se compila: aparecio otro actor mientras esperaba el candado.");
        return 1;
    }

    println!("[build] {} {} -> {log}", hora_local(), args.join(" "));

    // The build (its output goes to the log, not to the terminal).
    let rc = ejecutar(&args, &log, &target);
    print!("{}", ultimas_lineas(&log, 30));
    // The shell always exited 0 here: the code of the group was the trailer.
    let _ = rc;
    0
}

/// The environment (an empty value falls back to the default, like the shell).
fn entorno(nombre: &str, defecto: &str) -> String {
    match env::var(nombre) {
        Ok(v) if !v.is_empty() => v,
        _ => defecto.to_string(),
    }
}

/// The guardian of the compilation (the shell script stays in charge of it).
fn guardia(ruta: &Path, ignorar_lock: bool) -> i32 {
    let mut cmd = Command::new(ruta);
    if ignorar_lock {
        cmd.env("MD_BUILD_IGNORE_LOCK", "1");
    }
    match cmd.status() {
        Ok(st) => st.code().unwrap_or(1),
        Err(e) => {
            eprintln!("md-build: no puedo ejecutar el guardian {}: {}", ruta.display(), e);
            127
        }
    }
}

/// Runs the command and writes the log (the header, the output of the
/// command and the trailer with its code).
fn ejecutar(args: &[String], log: &str, target: &str) -> i32 {
    let mut f = match OpenOptions::new().create(true).append(true).open(log) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("[build] no puedo abrir el log {log}: {e}");
            return 1;
        }
    };
    let _ = writeln!(f, "=== {} {} ===", hora_local(), args.join(" "));
    let _ = f.flush();

    if args.is_empty() {
        let _ = writeln!(f, "=== rc=0 {} ===", hora_local());
        return 0;
    }

    let mut cmd = Command::new(&args[0]);
    cmd.args(&args[1..]);
    // The LIGHT profile: no debug info, one codegen unit, low optimization.
    // The link is the part that eats up the RAM.
    cmd.env("CARGO_TARGET_DIR", target);
    cmd.env("CARGO_PROFILE_DEV_DEBUG", "0");
    cmd.env("CARGO_PROFILE_DEV_CODEGEN_UNITS", "16");
    cmd.env("CARGO_PROFILE_DEV_OPT_LEVEL", "1");
    cmd.env("CARGO_PROFILE_TEST_DEBUG", "0");
    cmd.env("CARGO_PROFILE_TEST_CODEGEN_UNITS", "16");
    cmd.env("CARGO_PROFILE_TEST_OPT_LEVEL", "1");
    cmd.env("CARGO_INCREMENTAL", "0");
    // Only one rustc at a time: the real limit is RAM, not CPU.
    cmd.env("CARGO_BUILD_JOBS", "1");
    if let Ok(salida) = f.try_clone() {
        cmd.stdout(Stdio::from(salida));
    }
    if let Ok(salida) = f.try_clone() {
        cmd.stderr(Stdio::from(salida));
    }
    let rc = match cmd.status() {
        Ok(st) => st.code().unwrap_or(1),
        Err(e) => {
            eprintln!("[build] no puedo ejecutar {:?}: {}", args[0], e);
            127
        }
    };
    let _ = writeln!(f, "=== rc={rc} {} ===", hora_local());
    let _ = f.flush();
    rc
}

/// The last n lines of a file (the tail of the log).
fn ultimas_lineas(ruta: &str, n: usize) -> String {
    let mut texto = String::new();
    if let Ok(mut f) = File::open(ruta) {
        let mut buf = Vec::new();
        if f.read_to_end(&mut buf).is_ok() {
            texto = String::from_utf8_lossy(&buf).to_string();
        }
    }
    let (cuerpo, termina_en_nueva_linea) = match texto.strip_suffix('\n') {
        Some(sin) => (sin.to_string(), true),
        None => (texto.clone(), false),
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
        out.pop();
    }
    out
}

/// The local time as `date +%T` prints it (HH:MM:SS).
fn hora_local() -> String {
    if let Ok(salida) = Command::new("date").arg("+%T").output() {
        let texto = String::from_utf8_lossy(&salida.stdout).trim().to_string();
        if !texto.is_empty() {
            return texto;
        }
    }
    hms_utc()
}

/// The UTC time as HH:MM:SS (the fallback when `date` is not there).
fn hms_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let dia = secs % 86400;
    format!("{:02}:{:02}:{:02}", dia / 3600, (dia % 3600) / 60, dia % 60)
}

/// The padlock: it is released when the tool ends (whatever the reason).
struct Candado {
    ruta: PathBuf,
}

impl Drop for Candado {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.ruta);
    }
}

/// The guardian of the compilation (the file of the repository).
fn guardian_path() -> PathBuf {
    match repo_root("tools/guardia-compilacion.sh") {
        Some(r) => r.join("tools/guardia-compilacion.sh"),
        None => PathBuf::from("tools/guardia-compilacion.sh"),
    }
}

/// The root of the repository: the ancestor that holds the marker.
fn repo_root(marcador: &str) -> Option<PathBuf> {
    let mut inicios: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            inicios.push(dir.to_path_buf());
        }
    }
    if let Ok(cwd) = env::current_dir() {
        inicios.push(cwd);
    }
    for inicio in inicios {
        let mut dir: &Path = inicio.as_path();
        for _ in 0..8 {
            if dir.join(marcador).exists() {
                return Some(dir.to_path_buf());
            }
            match dir.parent() {
                Some(p) => dir = p,
                None => break,
            }
        }
    }
    None
}
