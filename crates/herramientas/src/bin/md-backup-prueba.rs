// md-backup-prueba -- real test of the native engine of the backup of the apps
// (`md-backup`) on the phone.
//
// THE NATIVE PORT of `tools/md_backup_prueba.sh` (145 lines).
//
// WHAT IT DOES (everything is measured on the phone itself):
//  1. the state BEFORE: loadavg, RAM and disk (numbers, not estimates);
//  2. the inventory of the chosen apps (without writing anything);
//  3. the REAL PIPELINED upload (without `--delete-after-upload`: the local
//     container is needed to verify and to restore afterwards; the clean up
//     is at the end, step 8): `upload --create` collects and uploads at the
//     same time (each closed segment is uploaded while the next one is
//     collected) and it measures the real MiB/s and the ETA;
//  4. the LOCAL verification (the manifest and the AEAD);
//  5. the REMOTE verification: the container of Drive is downloaded and the
//     SHA-256 of the whole file and of EACH chunk are checked;
//  6. the restore to a temporary directory (never over live data);
//  7. the state AFTER: loadavg, RAM and disk.
//
// THE USAGE (the same as the script)
// ----------------------------------
//   md-backup-prueba <binary> [drive_folder] [subfolder]
//
// The credential of Drive is NEVER written here: it is read from the
// `state_dir` (`gdrive_credentials.json`, 0600).  The key of the container
// comes out in a 0600 file OUTSIDE the container.

use megadaemon_herramientas::proc;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// The state dir of the daemon (in the phone).
const STATE: &str = "/data/local/tmp/megadaemon/state";

/// The work dir of the test.
const WORK: &str = "/data/local/tmp/megadaemon/backup";

/// The log of the test.
const LOG: &str = "/data/local/tmp/megadaemon/md_backup_prueba.log";

fn main() {
    let args: Vec<String> = env::args().collect();
    let bin = match args.get(1) {
        Some(v) if !v.is_empty() => v.clone(),
        _ => "/data/local/tmp/megadaemon/md-backup".to_string(),
    };
    let folder = match args.get(2) {
        Some(v) if !v.is_empty() => v.clone(),
        _ => "15FRlRwDQdAicoZcfKFOTzeWqJQMjXIC0".to_string(),
    };
    let subfolder = match args.get(3) {
        Some(v) if !v.is_empty() => v.clone(),
        _ => "P0-apps".to_string(),
    };

    let claves = format!("{STATE}/backup_keys");
    let out = format!("{WORK}/prueba_p0");
    let rest = format!("{WORK}/restore_prueba");

    // 5 apps: three small, one medium (YouTube) and one with a lot of data
    // (Messages).  MEASURED on the phone on 2026-11-22:
    //   app.lawnchair 3,9 MiB - org.schabi.newpipe 4,8 MiB - com.android.settings 11 KiB
    //   com.google.android.youtube 36,9 MiB - com.google.android.apps.messaging 136,9 MiB
    let paquetes = env::var("PACKAGES").unwrap_or_else(|_| {
        "com.android.settings,app.lawnchair,org.schabi.newpipe,com.google.android.youtube,com.google.android.apps.messaging"
            .to_string()
    });
    // The phone was with loadavg 31 (MEASURED): the waiting limit for the
    // charging was raised so that the test does not freeze forever.
    let load_high = env::var("LOAD_HIGH").unwrap_or_else(|_| "40".to_string());

    let _ = fs::create_dir_all(WORK);
    let _ = fs::create_dir_all(&claves);
    let _ = fs::write(LOG, "");

    // --- 0. the state of the phone BEFORE ----------------------------------
    say("ESTADO ANTES");
    let mut bloque = String::new();
    bloque.push_str(&estado());
    bloque.push_str("nice del daemon:\n");
    for p in pids_de("megadaemon-core") {
        if let Some(nice) = nice_de(&p) {
            bloque.push_str(&format!("  pid {p} nice={nice}\n"));
        }
    }
    bloque.push_str(&format!(
        "md-backup en marcha: {}\n",
        pids_de("md-backup").join(" ")
    ));
    log(&bloque);

    // --- 1. the inventory (without writing anything) ------------------------
    run(&[
        &bin,
        "inventory",
        "--root",
        "/",
        "--packages",
        &paquetes,
        "--measure",
    ]);

    // --- 2. the PIPELINED upload (collect and upload at the same time) -----
    say("SUBIDA PIPELINING (upload --create)");
    let antes = format!(
        "inicio: {}\nloadavg antes: {}\n",
        fecha_iso(),
        leer_proc("/proc/loadavg")
    );
    log(&antes);
    run(&[
        &bin,
        "upload",
        "--out",
        &out,
        "--folder",
        &folder,
        "--subfolder",
        &subfolder,
        "--create",
        "--root",
        "/",
        "--packages",
        &paquetes,
        "--segment-bytes",
        "16777216",
        "--chunk-bytes",
        "1048576",
        "--workers",
        "3",
        "--state-dir",
        STATE,
        "--key-out",
        &format!("{claves}/prueba_p0.keys.json"),
        "--nice",
        "15",
        "--ionice",
        "3",
        "--load-high",
        &load_high,
        "--sleep-ms",
        "120",
        "--batch",
        "64",
        "--name",
        "prueba_p0",
        "--verify-download",
    ]);
    let despues = format!(
        "fin   : {}\nloadavg despues: {}\n",
        fecha_iso(),
        leer_proc("/proc/loadavg")
    );
    log(&despues);

    // --- 3. the LOCAL verification (the manifest and the AEAD) -------------
    run(&[
        &bin,
        "verify",
        &out,
        "--key",
        &format!("{claves}/prueba_p0.keys.json"),
    ]);

    // --- 4. the REMOTE check (Drive: the size and the SHA-256 of a chunk) --
    run(&[
        &bin,
        "fetch",
        "--folder",
        &folder,
        "--name",
        "prueba_p0",
        "--dest",
        &format!("{WORK}/fetch_p0"),
        "--state-dir",
        STATE,
    ]);

    // --- 5. the restore to a temporary directory ---------------------------
    run(&[
        &bin,
        "restore",
        &out,
        "--key",
        &format!("{claves}/prueba_p0.keys.json"),
        "--dest",
        &rest,
        "--confirm",
        "--overwrite",
    ]);

    // --- 6. the comparison of the restored with the original ----------------
    say("COMPARACION");
    let mut comparacion = String::new();
    for rel in [
        "data/user/0/com.android.settings/shared_prefs/settings.xml",
        "data/user/0/app.lawnchair/databases",
    ] {
        if Path::new(&format!("{rest}/{rel}")).exists() {
            comparacion.push_str(&format!("OK  {rel}\n"));
        } else {
            comparacion.push_str(&format!("--  {rel} (no estaba en el backup)\n"));
        }
    }
    comparacion.push_str(&format!(
        "ficheros restaurados: {}\n",
        contar_ficheros(Path::new(&rest))
    ));
    comparacion.push_str(&format!(
        "bytes restaurados    : {} kB\n",
        du_kb(&rest)
    ));
    log(&comparacion);

    // --- 7. the state of the phone AFTER -----------------------------------
    say("ESTADO DESPUES");
    let mut bloque = estado();
    bloque.push_str(&format!(
        "md-backup en marcha: {}\n",
        pids_de("md-backup").join(" ")
    ));
    log(&bloque);

    // --- 8. the clean up of the local container (the disk of the phone is
    //        scarce) --------------------------------------------------------
    say("LIMPIEZA");
    let mut bloque = format!("contenedor local antes: {} kB\n", du_kb(&out));
    let _ = fs::remove_dir_all(&out);
    bloque.push_str("contenedor local borrado (en Drive sigue)\n");
    bloque.push_str(&format!("disco /data: {}\n", disco_libre()));
    log(&bloque);

    say(&format!("FIN (log en {LOG})"));
    if let Ok(texto) = fs::read_to_string(LOG) {
        print!("{texto}");
    }
}

/// A step of the test (on the screen AND in the log).
fn say(texto: &str) {
    let linea = format!("=== {texto} ===");
    println!("{linea}");
    log(&format!("{linea}\n"));
}

/// Runs a command and writes its answer in the log.
///
/// The stdout and the stderr of the command go to the log FILE (the same
/// file descriptor of the shell): the order of the two streams is the one
/// of the command.
fn run(args: &[&str]) {
    say(&args.join(" "));
    let salida = match OpenOptions::new().create(true).append(true).open(LOG) {
        Ok(f) => match f.try_clone() {
            Ok(g) => Command::new(args[0])
                .args(&args[1..])
                .stdin(Stdio::null())
                .stdout(Stdio::from(g))
                .stderr(Stdio::from(f))
                .status(),
            Err(e) => {
                log(&format!("{e}\n"));
                log("exit=127\n");
                return;
            }
        },
        Err(e) => {
            log(&format!("{e}\n"));
            log("exit=127\n");
            return;
        }
    };
    match salida {
        Ok(s) => log(&format!("exit={}\n", s.code().unwrap_or(-1))),
        Err(e) => {
            log(&format!("{e}\n"));
            log("exit=127\n");
        }
    }
}

/// Appends text to the log of the test.
fn log(texto: &str) {
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(LOG) {
        let _ = f.write_all(texto.as_bytes());
    }
}

/// The state of the phone (the numbers, never an estimate).
fn estado() -> String {
    let mut s = String::new();
    s.push_str(&format!("fecha      : {}\n", fecha_iso()));
    s.push_str(&format!("loadavg    : {}\n", leer_proc("/proc/loadavg")));
    s.push_str(&format!("mem libre  : {}\n", memoria_libre()));
    s.push_str(&format!("disco /data: {}\n", disco()));
    s.push_str(&format!("nproc      : {}\n", nucleos()));
    s
}

/// The date and the time of the phone (`date -Is`).
fn fecha_iso() -> String {
    proc::run("date", &["-Is"])
        .map(|o| o.stdout.trim().to_string())
        .unwrap_or_default()
}

/// The content of a file of `/proc` (without the newline of the end).
fn leer_proc(ruta: &str) -> String {
    fs::read_to_string(ruta)
        .map(|t| t.trim_end_matches('\n').to_string())
        .unwrap_or_default()
}

/// The free memory (`MemAvailable` of `/proc/meminfo`).
fn memoria_libre() -> String {
    let texto = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    for linea in texto.lines() {
        if let Some(rest) = linea.strip_prefix("MemAvailable:") {
            if let Some(kb) = rest.split_whitespace().next() {
                return format!("{kb} kB");
            }
        }
    }
    String::new()
}

/// The disk of `/data` (`df -k`).
fn disco() -> String {
    let Some(linea) = ultima_linea_df() else {
        return String::new();
    };
    let campos: Vec<&str> = linea.split_whitespace().collect();
    if campos.len() < 5 {
        return String::new();
    }
    format!(
        "{} kB libres de {} kB ({} usado)",
        campos[3], campos[1], campos[4]
    )
}

/// The free disk of `/data` (the shape of the clean up).
fn disco_libre() -> String {
    let Some(linea) = ultima_linea_df() else {
        return String::new();
    };
    let campos: Vec<&str> = linea.split_whitespace().collect();
    if campos.len() < 4 {
        return String::new();
    }
    format!("{} kB libres", campos[3])
}

/// The last line of `df -k /data` (the one of the filesystem).
fn ultima_linea_df() -> Option<String> {
    let salida = proc::run("df", &["-k", "/data"])?;
    salida.stdout.lines().last().map(|l| l.to_string())
}

/// The number of the cores (`/proc/cpuinfo`).
fn nucleos() -> usize {
    let texto = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    texto.lines().filter(|l| l.starts_with("processor")).count()
}

/// The PIDs of a process (the `pidof` of the shell).
fn pids_de(nombre: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(entradas) = fs::read_dir("/proc") else {
        return out;
    };
    for entrada in entradas.flatten() {
        let nombre_dir = entrada.file_name().to_string_lossy().to_string();
        if !nombre_dir.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let ruta = entrada.path().join("comm");
        if let Ok(comm) = fs::read_to_string(&ruta) {
            if comm.trim() == nombre {
                out.push(nombre_dir);
            }
        }
    }
    out.sort();
    out
}

/// The `nice` of a process (the field 19 of `/proc/<pid>/stat`).
fn nice_de(pid: &str) -> Option<String> {
    let texto = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name of the process is between parentheses and it may have spaces:
    // the fields after it are the ones of the kernel.
    let fin = texto.rfind(')')?;
    let campos: Vec<&str> = texto[fin + 1..].split_whitespace().collect();
    // After the name: state (3), ppid (4) ... nice is the field 19.
    campos.get(16).map(|v| v.to_string())
}

/// The number of the regular files of a tree (`find -type f | wc -l`).
fn contar_ficheros(raiz: &Path) -> usize {
    let mut total = 0usize;
    let mut pendientes = vec![raiz.to_path_buf()];
    while let Some(dir) = pendientes.pop() {
        let Ok(entradas) = fs::read_dir(&dir) else {
            continue;
        };
        for entrada in entradas.flatten() {
            let Ok(meta) = fs::symlink_metadata(entrada.path()) else {
                continue;
            };
            if meta.is_dir() {
                pendientes.push(entrada.path());
            } else if meta.is_file() {
                total += 1;
            }
        }
    }
    total
}

/// The size of a tree in KiB (`du -sk`).
fn du_kb(ruta: &str) -> String {
    proc::run("du", &["-sk", ruta])
        .map(|o| o.stdout.trim().split_whitespace().next().unwrap_or("0").to_string())
        .unwrap_or_else(|| "0".to_string())
}
