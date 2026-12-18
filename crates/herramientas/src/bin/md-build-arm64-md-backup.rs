// md-build-arm64-md-backup -- build the `md-backup` binary for ARM64
// (Android) with the NDK r26c.
//
// IT USES THE SLIM CRATE (`rust-core/md-backup-crate`), which compiles THE
// SAME SOURCE FILES of the backup engine but without the 200+ daemon modules.
//
// WHY (measured 2026-11-22 on this 3 GB sandbox): building the crate
// `megadaemon-core` for ARM64 asked for ~2.2 GB from rustc ⇒ the OOM killer
// killed it (6 SIGKILL).  With the slim crate the peak is ~400 MB.
//
// The profile knobs are those of the CI (`.github/workflows/build.yml`).
//
// USAGE: md-build-arm64-md-backup [cargo arguments...]
// EXIT: the code of cargo.

use std::env;
use std::path::PathBuf;
use std::process::{self, Command};

/// The NDK of the sandbox (the one the CI and the phone use).
const NDK: &str = "/workspace/ndk/android-ndk-r26c";
/// Where the target of the build goes when the caller does not say.
const TARGET_POR_DEFECTO: &str = "/workspace/md-target-bk2";

fn main() {
    let codigo = real_main();
    process::exit(codigo);
}

fn real_main() -> i32 {
    let raiz = match repo_root("rust-core/md-backup-crate") {
        Some(r) => r,
        None => {
            eprintln!("md-build-arm64-md-backup: no encuentro la raiz del repositorio");
            return 1;
        }
    };
    let dir_crate = raiz.join("rust-core/md-backup-crate");
    let bin = PathBuf::from(NDK).join("toolchains/llvm/prebuilt/linux-x86_64/bin");

    let args: Vec<String> = env::args().skip(1).collect();
    let mut cmd = Command::new("cargo");
    cmd.arg("build")
        .arg("--release")
        .arg("--target")
        .arg("aarch64-linux-android")
        .arg("--bin")
        .arg("md-backup")
        .args(&args);
    cmd.env(
        "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER",
        bin.join("aarch64-linux-android26-clang"),
    );
    cmd.env(
        "CC_aarch64_linux_android",
        bin.join("aarch64-linux-android26-clang"),
    );
    cmd.env("AR_aarch64_linux_android", bin.join("llvm-ar"));
    cmd.env(
        "RANLIB_aarch64_linux_android",
        bin.join("llvm-ranlib"),
    );
    let target = match env::var("CARGO_TARGET_DIR") {
        Ok(v) if !v.is_empty() => v,
        _ => TARGET_POR_DEFECTO.to_string(),
    };
    cmd.env("CARGO_TARGET_DIR", target);
    cmd.current_dir(&dir_crate);

    match cmd.status() {
        Ok(st) => st.code().unwrap_or(1),
        Err(e) => {
            eprintln!("md-build-arm64-md-backup: cargo: {}", e);
            127
        }
    }
}

/// The root of the repository: the ancestor that holds the marker.
fn repo_root(marcador: &str) -> Option<PathBuf> {
    let mut inicios: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            inicios.push(dir.to_path_buf());
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        inicios.push(cwd);
    }
    for inicio in inicios {
        let mut dir: &std::path::Path = inicio.as_path();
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
