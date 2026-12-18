// md-patch-csc-recording -- the native twin of `deploy/patch_csc_recording.sh`.
//
// WHAT IT REPLACES
// ----------------
// The shell that patches the `cscfeature.xml` of the current CSC (so the
// mobile records the calls natively) and writes the Magisk module that
// mounts it.
//
// THE CONTRACT
// ------------
// The SAME arguments (`--apply` or nothing), the SAME stdout, the SAME
// stderr, the SAME exit code and the SAME files written, byte for byte.  The
// proof is the differential test of `crates/herramientas/tests/diferencial_deploy.rs`.
//
// WHY THE PATHS CAN BE MOVED
// --------------------------
// The script of the phone writes in `/optics` (the original of the
// manufacturer), in `/data/adb/modules` (the module) and in
// `/data/local/tmp/megadaemon` (the patch).  The differential test needs
// to run it in a sandbox, so the paths come from the environment
// (`MD_CSC_SRC`, `MD_CSC_MOD`, `MD_CSC_PY`, `MD_CSC_PATCH` and
// `MD_CSC_PATCHDIR`) with the SAME defaults that the shell has.  The shell
// and this binary read the SAME variables: the default behavior of the
// phone does not change.
//
// USAGE: md-patch-csc-recording [--apply]

use std::env;
use std::io::Write;
use std::process::{Command, Stdio};

/// The CSC that the script patches.
const CSC: &str = "AMO";
/// The original of the manufacturer.
const SRC_POR_DEFECTO: &str =
    "/optics/configs/carriers/single/AMO/conf/system/cscfeature.xml";
/// The module of Magisk that mounts the patched file.
const MOD_POR_DEFECTO: &str = "/data/adb/modules/megadaemon_csc_recording";
/// The python of Termux (the one that applies the OMC algorithm).
const PY_POR_DEFECTO: &str = "/data/data/com.termux/files/usr/bin/python3";
/// The script that writes the patched file.
const PATCH_POR_DEFECTO: &str = "/data/local/tmp/megadaemon/patch_csc.py";
/// The directory with the patched file and with the database.
const PATCHDIR_POR_DEFECTO: &str = "/data/local/tmp/megadaemon/csc_patch";

fn main() {
    std::process::exit(real_main());
}

/// A variable of the environment with the default of the shell (`${VAR:-x}`).
fn variable(nombre: &str, defecto: &str) -> String {
    match env::var(nombre) {
        Ok(v) if !v.is_empty() => v,
        _ => defecto.to_string(),
    }
}

fn real_main() -> i32 {
    let src = variable("MD_CSC_SRC", SRC_POR_DEFECTO);
    let mod_dir = variable("MD_CSC_MOD", MOD_POR_DEFECTO);
    let py = variable("MD_CSC_PY", PY_POR_DEFECTO);
    let patch = variable("MD_CSC_PATCH", PATCH_POR_DEFECTO);
    let patch_dir = variable("MD_CSC_PATCHDIR", PATCHDIR_POR_DEFECTO);
    let argumentos: Vec<String> = env::args().skip(1).collect();
    let aplicar = argumentos.first().map(|a| a == "--apply").unwrap_or(false);

    println!("CSC={CSC}  fichero={src}");
    if !megadaemon_herramientas::shell::es_fichero(&src) {
        println!("no existe el fichero original");
        return 1;
    }
    println!("sha256 original: {}", sha256_de(&src));

    if aplicar {
        // The patch of the python (its output goes to the stdout and to the
        // stderr of the script).
        let mut cmd = Command::new(&py);
        for palabra in megadaemon_herramientas::shell::expandir(&patch) {
            cmd.arg(palabra);
        }
        match cmd.status() {
            Ok(estado) => {
                let codigo = estado.code().unwrap_or(1);
                if codigo != 0 {
                    return codigo;
                }
            }
            Err(e) => {
                eprintln!("md-patch-csc-recording: {py}: {e}");
                return 127;
            }
        }
        let mut codigo = 0;
        // The directory of the module.
        let mut cmd = Command::new("mkdir");
        cmd.arg("-p");
        for palabra in megadaemon_herramientas::shell::expandir(&mod_dir) {
            cmd.arg(palabra);
        }
        codigo = correr(cmd);
        if codigo != 0 {
            return codigo;
        }
        // The patched file and the database.
        for (origen, destino) in [
            (
                format!("{patch_dir}/cscfeature.xml"),
                format!("{mod_dir}/cscfeature.xml"),
            ),
            (
                format!("{patch_dir}/contents.db"),
                format!("{mod_dir}/contents.db"),
            ),
        ] {
            let mut cmd = Command::new("cp");
            for palabra in megadaemon_herramientas::shell::expandir(&origen) {
                cmd.arg(palabra);
            }
            for palabra in megadaemon_herramientas::shell::expandir(&destino) {
                cmd.arg(palabra);
            }
            codigo = correr(cmd);
            if codigo != 0 {
                return codigo;
            }
        }
        // The module.prop (the source and the destination are the SAME file:
        // the shell copies it onto itself and swallows the complaint).
        let mut cmd = Command::new("cp");
        for palabra in megadaemon_herramientas::shell::expandir(&format!("{mod_dir}/module.prop"))
        {
            cmd.arg(palabra);
        }
        for palabra in megadaemon_herramientas::shell::expandir(&format!("{mod_dir}/module.prop"))
        {
            cmd.arg(palabra);
        }
        cmd.stderr(Stdio::null());
        let _ = correr(cmd);
        // The post-fs-data.sh (its failure does not stop the script).
        let mut cmd = Command::new("chmod");
        cmd.arg("0755");
        for palabra in megadaemon_herramientas::shell::expandir(&format!("{mod_dir}/post-fs-data.sh"))
        {
            cmd.arg(palabra);
        }
        cmd.stderr(Stdio::null());
        let _ = correr(cmd);
        println!("modulo listo en {mod_dir} (se activa en el siguiente reinicio)");
    } else {
        println!("dry-run: no se escribe nada (usa --apply)");
    }
    0
}

/// The hash of the original (the shell runs `sha256sum $SRC | cut -d' ' -f1`:
/// the path is NOT quoted, so it is split and expanded like the shell does,
/// and a failure leaves the hash empty).
fn sha256_de(src: &str) -> String {
    let mut cmd = Command::new("sha256sum");
    for palabra in megadaemon_herramientas::shell::expandir(src) {
        cmd.arg(palabra);
    }
    // The stderr of the hash goes to the stderr of the script (the shell
    // does not capture it: the error of a path that does not exist is seen).
    let salida = match cmd.stderr(Stdio::inherit()).output() {
        Ok(s) => s,
        Err(_) => return String::new(),
    };
    let texto = String::from_utf8_lossy(&salida.stdout).to_string();
    match texto.split(' ').next() {
        Some(primero) => primero.to_string(),
        None => String::new(),
    }
}

/// Runs a program and returns its exit code.
fn correr(mut cmd: Command) -> i32 {
    cmd.stdout(Stdio::inherit()).stderr(Stdio::inherit());
    match cmd.status() {
        Ok(estado) => estado.code().unwrap_or(1),
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "md-patch-csc-recording: {e}");
            127
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_defectos_son_los_del_shell() {
        assert_eq!(SRC_POR_DEFECTO, "/optics/configs/carriers/single/AMO/conf/system/cscfeature.xml");
        assert_eq!(MOD_POR_DEFECTO, "/data/adb/modules/megadaemon_csc_recording");
        assert_eq!(CSC, "AMO");
    }
}
