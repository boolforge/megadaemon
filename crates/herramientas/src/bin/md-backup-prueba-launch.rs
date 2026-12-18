// md-backup-prueba-launch -- launch the real test of the backup in the
// background (so it survives the `root_exec`, which is capped at 300 s and
// the test takes half an hour).
//
// THE NATIVE PORT of `tools/md_backup_prueba_launch.sh` (22 lines).
//
// THE USAGE (the same as the script)
// ----------------------------------
//   md-backup-prueba-launch [binary] [drive_folder] [subfolder]
//
// The launcher prefers the NATIVE test (`md-backup-prueba`, in the prefix
// of the phone) and falls back to the shell script when the binary is not
// installed there yet.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

/// The prefix of the daemon in the phone.
const PREFIX: &str = "/data/local/tmp/megadaemon";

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

    let prefix = PathBuf::from(PREFIX);
    if !prefix.is_dir() {
        // The shell ran `cd "$PREFIX" || exit 1`: bash prints the reason in
        // the stderr and the script ends with 1.  The message is the one of
        // bash so that the differential can compare it byte by byte.
        let motivo = if prefix.exists() {
            "Not a directory"
        } else {
            "No such file or directory"
        };
        eprintln!("cd: {PREFIX}: {motivo}");
        std::process::exit(1);
    }

    let _ = fs::remove_dir_all(prefix.join("backup/prueba_p0"));
    let _ = fs::remove_dir_all(prefix.join("backup/restore_prueba"));
    let _ = fs::remove_dir_all(prefix.join("backup/fetch_p0"));
    let log = prefix.join("nohup_prueba.log");
    let _ = fs::write(&log, "");

    // The native test when it is installed, the shell script otherwise.
    let nativo = prefix.join("md-backup-prueba");
    let (programa, argumentos): (String, Vec<String>) = if nativo.is_file() {
        (
            nativo.to_string_lossy().to_string(),
            vec![bin.clone(), folder.clone(), subfolder.clone()],
        )
    } else {
        (
            "sh".to_string(),
            vec![
                prefix.join("md_backup_prueba.sh").to_string_lossy().to_string(),
                bin.clone(),
                folder.clone(),
                subfolder.clone(),
            ],
        )
    };

    let salida = match fs::File::create(&log) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("md-backup-prueba-launch: cannot create {}: {e}", log.display());
            std::process::exit(1);
        }
    };
    let salida_err = match salida.try_clone() {
        Ok(f) => f,
        Err(e) => {
            eprintln!("md-backup-prueba-launch: cannot write {}: {e}", log.display());
            std::process::exit(1);
        }
    };
    // `setsid nohup ... &`: the test survives the shell of the root_exec.
    let hijo = Command::new("setsid")
        .arg("nohup")
        .arg(&programa)
        .args(&argumentos)
        .current_dir(&prefix)
        .stdin(Stdio::null())
        .stdout(Stdio::from(salida))
        .stderr(Stdio::from(salida_err))
        .spawn();
    if let Err(e) = &hijo {
        eprintln!("md-backup-prueba-launch: cannot launch the test: {e}");
        std::process::exit(1);
    }

    println!("lanzado");
    std::thread::sleep(Duration::from_secs(2));
    println!("md-backup en marcha: {}", pids_de("md-backup").join(" "));
    if let Ok(carga) = fs::read_to_string("/proc/loadavg") {
        print!("{carga}");
    }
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
        if let Ok(comm) = fs::read_to_string(entrada.path().join("comm")) {
            if comm.trim() == nombre {
                out.push(nombre_dir);
            }
        }
    }
    out.sort();
    out
}
