//! `md-install` — the installer of MegaDaemon, from the PC.
//!
//! WHAT IT REPLACES
//! -----------------
//! `deploy/instalador-megadaemon.sh` (802 lines of shell),
//! `deploy/fix-entorno.sh` (the compatibility entry) and
//! `deploy/build-arm64.sh` (the build of the ARM64 binary).
//!
//! WHAT IS BETTER
//! ---------------
//!   * The phone receives a NATIVE BINARY (`md-oneliner`), not a shell
//!     script: the SHA-256 is verified before the push and the install on the
//!     phone is atomic.
//!   * The health is checked through `adb forward` (the phone has no
//!     `curl`) and a phone that does not answer is a FAILURE.
//!   * The build of the ARM64 binary verifies the NDK before it starts and it
//!     writes the `.sha256` of what it built.

use megadaemon_pc::{adb, adb_esta, http, http_bytes, say, serial, sha256_de, sha_de_fichero, warn, Args, PREFIX, REPO};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The asset of the emergency tool of the phone.
const ASSET: &str = "md-oneliner-arm64";

/// The NDK of the build of the ARM64 binary.
const NDK: &str = "/opt/ndk/android-ndk-r27c";

fn main() {
    let a = Args::read();
    let uso = a.word(0);
    let code = match uso.as_str() {
        "diagnose" => diagnose(&a),
        "install" => install(&a),
        "build-arm64" => build_arm64(&a),
        "help" | "" => {
            println!("md-install: the installer of MegaDaemon");
            println!("uso: md-install diagnose | install | build-arm64 [--serial S] [--repo R] [--ndk D]");
            if uso.is_empty() {
                2
            } else {
                0
            }
        }
        otro => {
            warn("install", &format!("unknown use: {otro}"));
            2
        }
    };
    std::process::exit(code);
}

/// The diagnosis: the phone, its state and the health of the daemon.
fn diagnose(a: &Args) -> i32 {
    if !adb_esta() {
        warn("diagnose", "there is NO adb on this PC");
        return 1;
    }
    let Some(s) = serial(&a.val("serial")) else {
        warn(
            "diagnose",
            "adb does NOT see a phone in state 'device' (the RSA key of ~/.android/adbkey?)",
        );
        return 1;
    };
    say("diagnose", &format!("the phone is {s}"));
    let puerto: u16 = a.val("port").parse().unwrap_or(9090);
    let _ = adb(&[
        "-s",
        &s,
        "forward",
        &format!("tcp:{puerto}"),
        &format!("tcp:{puerto}"),
    ]);
    let (code, body) = http(
        "GET",
        &format!("http://127.0.0.1:{puerto}/health"),
        None,
        &[],
        6,
    );
    say("diagnose", &format!("/health answered {code}"));
    if code != 200 {
        warn(
            "diagnose",
            "the daemon does NOT answer: run 'md-install install' (it does not touch anything else)",
        );
        return 1;
    }
    if !body.trim().is_empty() {
        let short: String = body.chars().take(200).collect();
        say("diagnose", &format!("the body of /health: {short}"));
    }
    0
}

/// The installation: the native tool of the phone, verified and pushed.
fn install(a: &Args) -> i32 {
    if !adb_esta() {
        warn("install", "there is NO adb on this PC");
        return 1;
    }
    let Some(s) = serial(&a.val("serial")) else {
        warn(
            "install",
            "adb does NOT see a phone in state 'device' (the RSA key of ~/.android/adbkey?)",
        );
        return 1;
    };
    let repo = if a.val("repo").is_empty() {
        REPO.to_string()
    } else {
        a.val("repo")
    };

    // --- 1. the release ------------------------------------------------------
    let api = std::env::var("MD_MOVIL_GITHUB_API")
        .unwrap_or_else(|_| "https://api.github.com".to_string());
    let (code, body) = http(
        "GET",
        &format!("{api}/repos/{repo}/releases/latest"),
        None,
        &[("Accept", "application/vnd.github+json")],
        30,
    );
    if code != 200 {
        warn("install", &format!("the release could NOT be resolved (HTTP {code})"));
        return 2;
    }
    let Ok(json) = serde_json::from_str::<Value>(&body) else {
        warn("install", "the answer of the API is not JSON");
        return 2;
    };
    let tag = json
        .get("tag_name")
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .to_string();
    let vacio = Vec::new();
    let assets = json
        .get("assets")
        .and_then(|a| a.as_array())
        .unwrap_or(&vacio);
    let url_de = |name: &str| -> Option<String> {
        assets
            .iter()
            .find(|a| a.get("name").and_then(|n| n.as_str()) == Some(name))
            .and_then(|a| a.get("browser_download_url"))
            .and_then(|u| u.as_str())
            .map(String::from)
    };
    let Some(url_bin) = url_de(ASSET) else {
        warn("install", &format!("the release {tag} does NOT publish {ASSET}"));
        return 2;
    };
    let Some(url_sha) = url_de(&format!("{ASSET}.sha256")) else {
        warn(
            "install",
            &format!("the release {tag} does NOT publish {ASSET}.sha256: nothing is installed"),
        );
        return 2;
    };
    say("install", &format!("the release is {tag}"));

    // --- 2. the download and the verification --------------------------------
    let (code, binary) = http_bytes(&url_bin, 180);
    if code != 200 || binary.is_empty() {
        warn("install", &format!("the binary could NOT be downloaded (HTTP {code})"));
        return 2;
    }
    let (code, texto_sha) = http("GET", &url_sha, None, &[], 30);
    if code != 200 {
        warn("install", &format!("the checksum could NOT be downloaded (HTTP {code})"));
        return 2;
    }
    let expected = sha_de_fichero(&texto_sha);
    let real = megadaemon_herramientas::sha::sha256_hex(&binary);
    if !expected.eq_ignore_ascii_case(&real) {
        warn(
            "install",
            &format!("the SHA-256 does NOT match: {real} != {expected}: nothing is pushed"),
        );
        return 2;
    }
    say("install", &format!("the sha256 is verified: {}", &real[..16]));

    // --- 3. the push ----------------------------------------------------------
    let tmp = std::env::temp_dir().join("md-install-oneliner");
    if std::fs::write(&tmp, &binary).is_err() {
        warn("install", "the downloaded binary could NOT be written");
        return 2;
    }
    let _ = adb(&[
        "-s",
        &s,
        "shell",
        &format!("su -mm -c 'mkdir -p {PREFIX}'"),
    ]);
    let remote = format!("{PREFIX}/md-oneliner.new");
    if adb(&["-s", &s, "push", &tmp.to_string_lossy(), &remote]).is_none() {
        warn("install", "the adb push FAILED: nothing was installed");
        return 2;
    }
    // The install is atomic and the +x bit is set BEFORE the move.
    let _ = adb(&[
        "-s",
        &s,
        "shell",
        &format!(
            "su -mm -c 'chmod 755 {remote} && mv -f {remote} {PREFIX}/md-oneliner'"
        ),
    ]);
    say("install", &format!("the tool of the phone is in {PREFIX}/md-oneliner"));

    // --- 4. the recovery on the phone ---------------------------------------
    let command = format!(
        "su -mm -c '{PREFIX}/md-oneliner recover --install-dir /data/adb/megadaemon --state-dir /data/adb/megadaemon/state'"
    );
    let out = adb(&["-s", &s, "shell", &command]).unwrap_or_default();
    for line in out.lines().take(40) {
        println!("  {line}");
    }

    // --- 5. the verdict ------------------------------------------------------
    let puerto: u16 = a.val("port").parse().unwrap_or(9090);
    let _ = adb(&[
        "-s",
        &s,
        "forward",
        &format!("tcp:{puerto}"),
        &format!("tcp:{puerto}"),
    ]);
    let mut code = 0;
    for _ in 0..30 {
        code = http(
            "GET",
            &format!("http://127.0.0.1:{puerto}/health"),
            None,
            &[],
            6,
        )
        .0;
        if code == 200 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    if code != 200 {
        warn(
            "install",
            &format!("/health answered {code} (not 200): the installation is NOT proven"),
        );
        return 2;
    }
    say("install", "/health answers 200: the phone is installed and serving");
    0
}

/// The build of the ARM64 binary (the NDK is verified BEFORE it starts).
fn build_arm64(a: &Args) -> i32 {
    let ndk = if a.val("ndk").is_empty() {
        NDK.to_string()
    } else {
        a.val("ndk")
    };
    let api = if a.val("api").is_empty() {
        "24".to_string()
    } else {
        a.val("api")
    };
    let toolchain = format!("{ndk}/toolchains/llvm/prebuilt/linux-x86_64");
    let clang = format!("{toolchain}/bin/aarch64-linux-android{api}-clang");
    if !Path::new(&clang).is_file() {
        warn(
            "build",
            &format!("there is NO clang of the NDK at {clang}"),
        );
        let mut ndks = Vec::new();
        if let Ok(entradas) = std::fs::read_dir("/opt/ndk") {
            for e in entradas.flatten() {
                ndks.push(e.file_name().to_string_lossy().to_string());
            }
        }
        ndks.sort();
        warn("build", &format!("the NDKs found in /opt/ndk: {ndks:?}"));
        return 1;
    }
    let jobs = if a.val("jobs").is_empty() {
        "1".to_string()
    } else {
        a.val("jobs")
    };
    let target = if a.val("target-dir").is_empty() {
        "/run/agent-runtime/md/target-arm64".to_string()
    } else {
        a.val("target-dir")
    };
    let raiz = if a.val("root").is_empty() {
        ".".to_string()
    } else {
        a.val("root")
    };
    say("build", &format!("the NDK is {ndk} (API {api})"));
    // The target dir goes to a LOCAL disk: on NFS the builds fail with
    // "failed to copy bitcode".
    let mut cmd = std::process::Command::new("cargo");
    cmd.arg("build")
        .arg("--release")
        .arg("--target")
        .arg("aarch64-linux-android")
        .arg("-j")
        .arg(&jobs)
        .current_dir(Path::new(&raiz).join("rust-core"))
        .env("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER", &clang)
        .env("CC_aarch64_linux_android", &clang)
        .env(
            "CXX_aarch64_linux_android",
            format!("{toolchain}/bin/aarch64-linux-android{api}-clang++"),
        )
        .env("AR_aarch64_linux_android", format!("{toolchain}/bin/llvm-ar"))
        .env(
            "RANLIB_aarch64_linux_android",
            format!("{toolchain}/bin/llvm-ranlib"),
        )
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_PROFILE_RELEASE_DEBUG", "0")
        .env("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "16")
        .env("CARGO_PROFILE_RELEASE_LTO", "false");
    let estado = cmd.status();
    match estado {
        Ok(s) if s.success() => {}
        Ok(s) => {
            warn("build", &format!("the cargo build FAILED ({s})"));
            return 1;
        }
        Err(e) => {
            warn("build", &format!("the cargo build could NOT be started: {e}"));
            return 1;
        }
    }
    let binary = PathBuf::from(&target)
        .join("aarch64-linux-android")
        .join("release")
        .join("megadaemon-core");
    if !binary.is_file() {
        warn("build", &format!("{} was NOT built", binary.display()));
        return 1;
    }
    let dist = PathBuf::from(&raiz).join("dist");
    let _ = std::fs::create_dir_all(&dist);
    let out = dist.join("megadaemon-core-arm64");
    if std::fs::copy(&binary, &out).is_err() {
        warn("build", &format!("the binary could NOT be copied to {}", out.display()));
        return 1;
    }
    let Some(sha) = sha256_de(&out) else {
        warn("build", "the sha256 of the binary could NOT be computed");
        return 1;
    };
    let _ = std::fs::write(
        dist.join("megadaemon-core-arm64.sha256"),
        format!("{sha}  megadaemon-core-arm64\n"),
    );
    say("build", &format!("the binary is in {}", out.display()));
    say("build", &format!("its sha256 is {sha}"));
    0
}
