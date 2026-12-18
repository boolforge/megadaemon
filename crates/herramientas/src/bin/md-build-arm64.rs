// md-build-arm64 -- the native twin of `deploy/build-arm64.sh`.
//
// WHAT IT REPLACES
// ----------------
// The shell that builds the ARM64 binary of the daemon (and the watchdog of
// the tunnel) with the NDK of Android.
//
// THE CONTRACT
// ------------
// The SAME arguments (none), the SAME stdout, the SAME stderr, the SAME exit
// code and the SAME files written, byte for byte.  The proof is the
// differential test of `crates/herramientas/tests/diferencial_deploy.rs`,
// which runs this binary and the shell with the same fake inputs (a fake
// NDK, a fake `cargo`, a fake repository) and compares the bytes.
//
// WHY IT RUNS THE SAME TOOLS
// --------------------------
// The shell calls `cp`, `sha256sum`, `tee` and `file`: their messages
// ARE part of the output (a missing binary prints the message of `cp`), so
// the twin calls the same programs instead of writing its own version of
// their messages.
//
// USAGE: md-build-arm64
// ENVIRONMENT: NDK, API, JOBS, CARGO_TARGET_DIR.

use std::env;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The NDK that the script uses when the caller does not say another one.
const NDK_POR_DEFECTO: &str = "/opt/ndk/android-ndk-r27c";
/// The API level that the script uses when the caller does not say another one.
const API_POR_DEFECTO: &str = "24";
/// The directory of the target when the caller does not say another one.
const TARGET_POR_DEFECTO: &str = "/run/agent-runtime/md/target-arm64";

fn main() {
    std::process::exit(real_main());
}

/// The root of the repository (the environment wins: the differential test
/// points it at the fake repository of the sandbox).
fn raiz() -> PathBuf {
    if let Ok(v) = env::var("MEGADAEMON_REPO") {
        if !v.is_empty() {
            return PathBuf::from(v);
        }
    }
    megadaemon_herramientas::repo::root()
}

/// A variable of the environment with the default of the shell (`${VAR:-x}`:
/// the default is used when the variable is unset OR empty).
fn variable(nombre: &str, defecto: &str) -> String {
    match env::var(nombre) {
        Ok(v) if !v.is_empty() => v,
        _ => defecto.to_string(),
    }
}

/// Whether the file is there and can be run.
fn ejecutable(ruta: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(ruta) {
        Ok(m) => m.is_file() && m.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

/// Runs a program, hands its stdout to the caller and writes its stderr.
fn correr(mut cmd: Command) -> (i32, Vec<u8>) {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let salida = match cmd.output() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("md-build-arm64: the program did not run: {e}");
            return (127, Vec::new());
        }
    };
    let codigo = salida.status.code().unwrap_or(1);
    let _ = std::io::stderr().write_all(&salida.stderr);
    (codigo, salida.stdout)
}

/// The list of the NDKs of `/opt/ndk` (the expansion of the glob of the
/// shell, sorted like the shell sorts it with `LC_ALL=C`).
fn ndk_instalados() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(entradas) = std::fs::read_dir("/opt/ndk") {
        for e in entradas.flatten() {
            let nombre = e.file_name().to_string_lossy().to_string();
            if nombre.starts_with("android-ndk-") {
                out.push(format!("/opt/ndk/{nombre}"));
            }
        }
    }
    out.sort();
    out
}

fn real_main() -> i32 {
    let ndk = variable("NDK", NDK_POR_DEFECTO);
    let api = variable("API", API_POR_DEFECTO);
    let jobs = variable("JOBS", "1");
    let root = raiz();
    let tc = PathBuf::from(&ndk).join("toolchains/llvm/prebuilt/linux-x86_64");

    // The clang of the NDK has to be there.
    let clang = tc.join(format!("bin/aarch64-linux-android{api}-clang"));
    if !ejecutable(&clang) {
        eprintln!(
            "ERROR: no encuentro el clang del NDK en {} (API={api})",
            tc.display()
        );
        eprintln!("       ajusta NDK= o API= ; NDKs en /opt/ndk:");
        // The `ls -d` of the shell: its stdout goes to /dev/null and its
        // stderr goes to the stderr of the script.
        let patron = "/opt/ndk/android-ndk-*";
        let encontrados = ndk_instalados();
        let mut cmd = Command::new("ls");
        cmd.arg("-d");
        if encontrados.is_empty() {
            cmd.arg(patron);
        } else {
            for e in &encontrados {
                cmd.arg(e);
            }
        }
        let _ = correr(cmd);
        return 1;
    }

    // The environment of the build (the same one that the shell exports).
    let target_dir = variable("CARGO_TARGET_DIR", TARGET_POR_DEFECTO);
    let entorno = vec![
        (
            "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER".to_string(),
            clang.display().to_string(),
        ),
        (
            "CC_aarch64_linux_android".to_string(),
            clang.display().to_string(),
        ),
        (
            "CXX_aarch64_linux_android".to_string(),
            tc.join(format!("bin/aarch64-linux-android{api}-clang++"))
                .display()
                .to_string(),
        ),
        (
            "AR_aarch64_linux_android".to_string(),
            tc.join("bin/llvm-ar").display().to_string(),
        ),
        (
            "RANLIB_aarch64_linux_android".to_string(),
            tc.join("bin/llvm-ranlib").display().to_string(),
        ),
        ("CARGO_TARGET_DIR".to_string(), target_dir.clone()),
        ("CARGO_PROFILE_RELEASE_DEBUG".to_string(), "0".to_string()),
        ("CARGO_PROFILE_RELEASE_CODEGEN_UNITS".to_string(), "16".to_string()),
        ("CARGO_PROFILE_RELEASE_LTO".to_string(), "false".to_string()),
    ];

    // The build of the daemon.
    let codigo = compilar(&root.join("rust-core"), &jobs, &entorno);
    if codigo != 0 {
        return codigo;
    }

    // The artifacts.
    let dist = root.join("dist");
    if let Some(c) = mkdir(&dist) {
        return c;
    }
    let bin = PathBuf::from(&target_dir).join("aarch64-linux-android/release/megadaemon-core");
    let destino = dist.join("megadaemon-core-arm64");
    if let Some(c) = copiar(&bin, &destino) {
        return c;
    }
    if let Some(c) = sha256_con_tee(&destino, &dist.join("megadaemon-core-arm64.sha256")) {
        return c;
    }
    let _ = file(&destino);

    // The build of the watchdog of the tunnel (its own binary).
    let codigo = compilar(&root.join("crates/tunnel-watchdog"), &jobs, &entorno);
    if codigo != 0 {
        return codigo;
    }
    let wd_bin = PathBuf::from(&target_dir).join("aarch64-linux-android/release/md-watchdog-tunel");
    let wd_destino = dist.join("md-watchdog-tunel-arm64");
    if let Some(c) = copiar(&wd_bin, &wd_destino) {
        return c;
    }
    if let Some(c) = sha256_con_tee(&wd_destino, &dist.join("md-watchdog-tunel-arm64.sha256")) {
        return c;
    }
    let _ = file(&wd_destino);

    0
}

/// The `cargo build` of one crate (the exit code of cargo is the exit code
/// of the script).
fn compilar(crate_dir: &Path, jobs: &str, entorno: &[(String, String)]) -> i32 {
    let mut cmd = Command::new("cargo");
    cmd.arg("build")
        .arg("--release")
        .arg("--target")
        .arg("aarch64-linux-android")
        .arg("-j")
        .arg(jobs)
        .current_dir(crate_dir);
    for (clave, valor) in entorno {
        cmd.env(clave, valor);
    }
    match cmd.status() {
        Ok(estado) => estado.code().unwrap_or(1),
        Err(e) => {
            eprintln!("md-build-arm64: cargo: {e}");
            127
        }
    }
}

/// The `mkdir -p` of the shell (None: it worked).
fn mkdir(ruta: &Path) -> Option<i32> {
    let mut cmd = Command::new("mkdir");
    cmd.arg("-p").arg(ruta);
    let (codigo, _) = correr(cmd);
    if codigo == 0 {
        None
    } else {
        Some(codigo)
    }
}

/// The `cp` of the shell (None: it worked).
fn copiar(origen: &Path, destino: &Path) -> Option<i32> {
    let mut cmd = Command::new("cp");
    cmd.arg(origen).arg(destino);
    let (codigo, _) = correr(cmd);
    if codigo == 0 {
        None
    } else {
        Some(codigo)
    }
}

/// The `sha256sum X | tee Y` of the shell: the hash goes to the stdout and
/// to the file (None: it worked).
fn sha256_con_tee(artefacto: &Path, resumen: &Path) -> Option<i32> {
    let mut cmd = Command::new("sha256sum");
    cmd.arg(artefacto);
    let (codigo, salida) = correr(cmd);
    if codigo != 0 {
        return Some(codigo);
    }
    if let Err(e) = std::fs::write(resumen, &salida) {
        eprintln!("md-build-arm64: no se puede escribir {}: {e}", resumen.display());
        return Some(1);
    }
    let _ = std::io::stdout().write_all(&salida);
    let _ = std::io::stdout().flush();
    None
}

/// The `file X 2>/dev/null || true` of the shell: its stderr is dropped and
/// its failure does not stop the script.
fn file(artefacto: &Path) -> Option<i32> {
    let mut cmd = Command::new("file");
    cmd.arg(artefacto).stderr(Stdio::null());
    let (codigo, salida) = correr(cmd);
    let _ = std::io::stdout().write_all(&salida);
    let _ = std::io::stdout().flush();
    if codigo == 0 {
        None
    } else {
        Some(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_ndk_por_defecto_es_el_del_script() {
        assert_eq!(NDK_POR_DEFECTO, "/opt/ndk/android-ndk-r27c");
        assert_eq!(API_POR_DEFECTO, "24");
    }

    #[test]
    fn la_variable_vacia_usa_el_defecto() {
        // The shell uses `${VAR:-x}`: an empty variable is the default.
        env::set_var("MD_TEST_VACIA", "");
        assert_eq!(variable("MD_TEST_VACIA", "defecto"), "defecto");
        env::set_var("MD_TEST_VACIA", "valor");
        assert_eq!(variable("MD_TEST_VACIA", "defecto"), "valor");
        env::remove_var("MD_TEST_VACIA");
    }
}
