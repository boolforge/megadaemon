// md-nh-backup-phone -- 100 % STREAM backup of the S21 Ultra to Google
// Drive with rclone (from the phone itself).
//
// THE NATIVE PORT of `tools/nh_backup_phone.sh` (85 lines).
//
// THE USAGE (the same as the script)
// ----------------------------------
//   su u0_a622 -c 'md-nh-backup-phone <phase>'
//
// THE PHASES: media | estado | userdata | apps | parts | manifest
// * it NEVER writes a local copy: rclone uploads each file as it reads it;
// * the token of Drive lives in `$HOME/.config/rclone/rclone.conf` (0600);
// * the partitions are streamed with dd | rclone rcat (zero staging).

use megadaemon_herramientas::{para, proc};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

/// The prefix of Termux (the PATH of the phone).
const PREFIX: &str = "/data/data/com.termux/files/usr";

/// The HOME of Termux.
const HOME_TERMUX: &str = "/data/data/com.termux/files/home";

/// The partitions that are streamed in the phase `parts`.
const PARTICIONES: [&str; 14] = [
    "super",
    "system",
    "vendor",
    "product",
    "odm",
    "prism",
    "optics",
    "boot",
    "init_boot",
    "vendor_boot",
    "vbmeta",
    "vbmeta_system",
    "vbmeta_vendor",
    "efs",
];

fn main() {
    let args: Vec<String> = env::args().collect();
    let fase = match args.get(1) {
        Some(v) if !v.is_empty() => v.clone(),
        _ => "media".to_string(),
    };
    let remoto = env::var("REMOTE").unwrap_or_else(|_| "gdrive:Backup-S21Ultra-20261120".to_string());
    let log = PathBuf::from(format!("/data/local/tmp/nh_backup_{fase}.log"));
    let rclone_config = format!("{HOME_TERMUX}/.config/rclone/rclone.conf");

    // The options of rclone (the same of the shell).
    let opciones: Vec<String> = vec![
        "--transfers".to_string(),
        "4".to_string(),
        "--checksum".to_string(),
        "--no-traverse".to_string(),
        "--stats".to_string(),
        "30s".to_string(),
        "--stats-one-line".to_string(),
        "--log-file".to_string(),
        log.to_string_lossy().to_string(),
        "--log-level".to_string(),
        "INFO".to_string(),
        "--retries".to_string(),
        "10".to_string(),
        "--low-level-retries".to_string(),
        "20".to_string(),
        "--order-by".to_string(),
        "size,desc".to_string(),
    ];

    match fase.as_str() {
        "media" => {
            check(&rclone_config, &remoto, &log);
            say(&log, &format!("fase media: /data/media/0 -> {remoto}/data/media"));
            rclone(&[
                "copy".to_string(),
                "/data/media/0".to_string(),
                format!("{remoto}/data/media"),
            ], &opciones, &log);
        }
        "estado" => {
            check(&rclone_config, &remoto, &log);
            for d in ["adb", "system", "local", "per_boot"] {
                say(&log, &format!("fase estado: /data/{d}"));
                rclone(
                    &[
                        "copy".to_string(),
                        format!("/data/{d}"),
                        format!("{remoto}/data/{d}"),
                    ],
                    &opciones,
                    &log,
                );
            }
        }
        "userdata" => {
            check(&rclone_config, &remoto, &log);
            say(&log, &format!("fase userdata: /data/user"));
            rclone(
                &[
                    "copy".to_string(),
                    "/data/user".to_string(),
                    format!("{remoto}/data/user"),
                ],
                &opciones,
                &log,
            );
        }
        "apps" => {
            check(&rclone_config, &remoto, &log);
            say(&log, &format!("fase apps: /data/app"));
            rclone(
                &[
                    "copy".to_string(),
                    "/data/app".to_string(),
                    format!("{remoto}/data/app"),
                ],
                &opciones,
                &log,
            );
        }
        "parts" => {
            check(&rclone_config, &remoto, &log);
            let _ = fs::create_dir_all("/data/local/tmp/parts");
            for p in PARTICIONES {
                let Some(blk) = bloque_de(p) else {
                    say(&log, &format!("skip {p} (no existe)"));
                    continue;
                };
                let sz = tamano_del_bloque(&blk);
                say(
                    &log,
                    &format!("particion {p} ({blk}, {sz} bytes) -> stream"),
                );
                let _ = rclone_rcat(&blk, &format!("{remoto}/partitions/{p}.img"));
                say(&log, &format!("particion {p} subida"));
            }
        }
        "manifest" => {
            check(&rclone_config, &remoto, &log);
            say(&log, "generando manifiesto");
            let listado = rclone_lsf(&remoto);
            let mut manifiesto = String::new();
            manifiesto.push_str(&format!(
                "# Backup S21 Ultra - {}\n",
                para::ahora_utc()
            ));
            manifiesto.push_str("# origen: dispositivo /data + particiones\n");
            let mut al_log = String::new();
            for linea in listado.lines() {
                let fila = awk_tercero_primero(linea);
                manifiesto.push_str(&fila);
                manifiesto.push('\n');
                al_log.push_str(&fila);
                al_log.push('\n');
            }
            let ruta = PathBuf::from("/data/local/tmp/parts/MANIFEST.txt");
            let _ = fs::write(&ruta, manifiesto);
            append_log(&log, &al_log);
            rclone(
                &[
                    "copy".to_string(),
                    ruta.to_string_lossy().to_string(),
                    format!("{remoto}/MANIFEST.txt"),
                ],
                &[],
                &log,
            );
            say(&log, "manifiesto subido");
        }
        _ => {
            say(&log, &format!("fase desconocida: {fase}"));
            std::process::exit(1);
        }
    }
    say(&log, &format!("fase {fase} terminada"));
}

/// A line of the log (on the screen AND in the file).
fn say(log: &PathBuf, texto: &str) {
    let linea = format!("[{}] {}", para::hora_utc(), texto);
    println!("{linea}");
    append_log(log, &format!("{linea}\n"));
}

/// Appends text to the log of the phase.
fn append_log(log: &PathBuf, texto: &str) {
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(log) {
        let _ = f.write_all(texto.as_bytes());
    }
}

/// The check of the remote (the same of the shell).
fn check(rclone_config: &str, remoto: &str, log: &PathBuf) {
    if !PathBuf::from(rclone_config).is_file() {
        say(
            log,
            &format!("ABORT: falta {rclone_config} (autoriza rclone primero)"),
        );
        std::process::exit(1);
    }
    let prueba = Command::new("rclone")
        .args(["about", remoto, "--json"])
        .env("HOME", HOME_TERMUX)
        .env("RCLONE_CONFIG", rclone_config)
        .env(
            "PATH",
            format!("{PREFIX}/bin:{HOME_TERMUX}/bin:{}", env::var("PATH").unwrap_or_default()),
        )
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if !matches!(prueba, Ok(s) if s.success()) {
        say(log, "ABORT: el remoto no responde");
        let salida = rclone_about(remoto, rclone_config);
        for linea in salida.lines().take(3) {
            println!("{linea}");
        }
        std::process::exit(1);
    }
    say(log, &format!("remoto OK: {remoto}"));
    let salida = rclone_about(remoto, rclone_config);
    let texto: String = salida
        .lines()
        .take(4)
        .map(|l| format!("{l}\n"))
        .collect();
    print!("{texto}");
    append_log(log, &texto);
}

/// The answer of `rclone about` (the stdout and the stderr together).
fn rclone_about(remoto: &str, rclone_config: &str) -> String {
    let salida = Command::new("rclone")
        .args(["about", remoto])
        .env("HOME", HOME_TERMUX)
        .env("RCLONE_CONFIG", rclone_config)
        .env(
            "PATH",
            format!("{PREFIX}/bin:{HOME_TERMUX}/bin:{}", env::var("PATH").unwrap_or_default()),
        )
        .output();
    match salida {
        Ok(s) => format!(
            "{}{}",
            String::from_utf8_lossy(&s.stdout),
            String::from_utf8_lossy(&s.stderr)
        ),
        Err(_) => String::new(),
    }
}

/// The listing of the remote (the format `pst` of rclone).
fn rclone_lsf(remoto: &str) -> String {
    let salida = Command::new("rclone")
        .args(["lsf", remoto, "--recursive", "--files-only", "--format", "pst"])
        .env("HOME", HOME_TERMUX)
        .env(
            "RCLONE_CONFIG",
            format!("{HOME_TERMUX}/.config/rclone/rclone.conf"),
        )
        .env(
            "PATH",
            format!("{PREFIX}/bin:{HOME_TERMUX}/bin:{}", env::var("PATH").unwrap_or_default()),
        )
        .stderr(Stdio::null())
        .output();
    match salida {
        Ok(s) => String::from_utf8_lossy(&s.stdout).to_string(),
        Err(_) => String::new(),
    }
}

/// A `rclone copy` with the options of the phase.
fn rclone(args: &[String], opciones: &[String], _log: &PathBuf) {
    let config = format!("{HOME_TERMUX}/.config/rclone/rclone.conf");
    let mut comando = Command::new("rclone");
    comando
        .args(args)
        .args(opciones)
        .env("HOME", HOME_TERMUX)
        .env("RCLONE_CONFIG", config)
        .env(
            "PATH",
            format!("{PREFIX}/bin:{HOME_TERMUX}/bin:{}", env::var("PATH").unwrap_or_default()),
        );
    let _ = comando.status();
}

/// The stream of a partition: dd | rclone rcat (zero staging).
fn rclone_rcat(bloque: &str, destino: &str) -> std::io::Result<()> {
    let mut dd = Command::new("dd")
        .arg(format!("if={bloque}"))
        .arg("bs=4M")
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let salida = dd.stdout.take();
    let mut rcat = Command::new("rclone");
    rcat.args(["rcat", destino, "--drive-chunk-size", "32M", "--stats", "60s", "--stats-one-line"])
        .env("HOME", HOME_TERMUX)
        .env(
            "RCLONE_CONFIG",
            format!("{HOME_TERMUX}/.config/rclone/rclone.conf"),
        )
        .env(
            "PATH",
            format!("{PREFIX}/bin:{HOME_TERMUX}/bin:{}", env::var("PATH").unwrap_or_default()),
        );
    if let Some(s) = salida {
        rcat.stdin(Stdio::from(s));
    }
    let mut hijo = rcat.spawn()?;
    let _ = dd.wait();
    let _ = hijo.wait();
    Ok(())
}

/// The block device of a partition (`/dev/block/by-name/<name>`).
fn bloque_de(particion: &str) -> Option<String> {
    let ruta = format!("/dev/block/by-name/{particion}");
    let salida = proc::run("readlink", &["-f", &ruta])?;
    let destino = salida.stdout.trim().to_string();
    if destino.is_empty() {
        return None;
    }
    use std::os::unix::fs::FileTypeExt;
    let meta = fs::metadata(&destino).ok()?;
    if !meta.is_file() && !meta.file_type().is_block_device() {
        return None;
    }
    Some(destino)
}

/// The size of a block device (`blockdev --getsize64`).
fn tamano_del_bloque(bloque: &str) -> u64 {
    match proc::run("blockdev", &["--getsize64", bloque]) {
        Some(s) => s.stdout.trim().parse().unwrap_or(0),
        None => 0,
    }
}

/// The `awk '{print $3"  "$1}'` of the shell (the fields are separated by
/// spaces: with the format `pst` of rclone the line is ONE field).
fn awk_tercero_primero(linea: &str) -> String {
    let campos: Vec<&str> = linea.split_whitespace().collect();
    let primero = campos.first().copied().unwrap_or("");
    let tercero = campos.get(2).copied().unwrap_or("");
    format!("{tercero}  {primero}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_awk_de_la_manifiesto() {
        // A line with spaces: the third field and the first one.
        assert_eq!(awk_tercero_primero("a b c"), "c  a");
        // The format pst of rclone separates with ";": the line is ONE field.
        assert_eq!(awk_tercero_primero("a;1;2"), "  a;1;2");
    }
}
