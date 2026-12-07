//! `md-push` — the deployment of the ARM64 binary in the phone, from the PC.
//!
//! WHAT IT REPLACES
//! -----------------
//! `deploy/phone_push_arm64.sh` (101 lines of shell).
//!
//! WHAT IS BETTER
//! ---------------
//!   * The SHA-256 is verified BEFORE the push: a binary that does not match
//!     its `.sha256` never reaches the phone.
//!   * The `chmod 755` happens BEFORE the restart (MEASURED: without
//!     the +x bit the supervisor gave up and the cockpit answered 502).
//!   * The daemon is taken down BY PID and only when its identity is
//!     verified in `/proc/PID/cmdline` (`pkill -f` is forbidden:
//!     it kills the phone).
//!   * The health is checked through `adb forward` (the phone has no
//!     `curl`: MEASURED) and a daemon that does not answer is a
//!     FAILURE, not a success.

use megadaemon_pc::{adb, adb_esta, http, say, serial, sha256_de, sha_de_fichero, warn, Args};
use std::path::PathBuf;
use std::time::Duration;

/// The prefix of the phone.
const PREFIX: &str = "/data/local/tmp/megadaemon";

fn main() {
    let a = Args::read();
    if a.has("help") || a.word(0) == "help" {
        println!("md-push: the deployment of the ARM64 binary in the phone");
        println!("uso: md-push [--serial S] [--bin PATH] [--port N] [--template PATH] [--prefix P]");
        std::process::exit(0);
    }
    let prefix = if a.val("prefix").is_empty() {
        PREFIX.to_string()
    } else {
        a.val("prefix")
    };
    let puerto: u16 = a
        .val("port")
        .parse()
        .unwrap_or(9090);
    let binary = if a.val("bin").is_empty() {
        "rust-core/target/aarch64-linux-android/release/megadaemon-core".to_string()
    } else {
        a.val("bin")
    };
    let path = PathBuf::from(&binary);
    if !adb_esta() {
        warn("push", "there is NO adb on this PC (install the platform-tools)");
        std::process::exit(1);
    }
    if !path.is_file() {
        warn(
            "push",
            &format!("the binary {} does NOT exist (build it first)", path.display()),
        );
        std::process::exit(1);
    }

    // --- 1. the SHA-256 ------------------------------------------------------
    let sha = match sha256_de(&path) {
        Some(s) => s,
        None => {
            warn("push", &format!("the sha256 of {} could NOT be computed", path.display()));
            std::process::exit(1);
        }
    };
    let ficha = PathBuf::from(format!("{}.sha256", path.display()));
    if ficha.is_file() {
        let expected = sha_de_fichero(&std::fs::read_to_string(&ficha).unwrap_or_default());
        if !expected.eq_ignore_ascii_case(&sha) {
            warn(
                "push",
                &format!("the SHA-256 does NOT match: {sha} != {expected}: nothing is pushed"),
            );
            std::process::exit(1);
        }
        say("push", &format!("the sha256 is verified: {}", &sha[..16]));
    } else {
        warn(
            "push",
            &format!("there is NO .sha256 next to the binary: its sha256 is {}", &sha[..16]),
        );
    }

    // --- 2. the device --------------------------------------------------------
    let Some(s) = serial(&a.val("serial")) else {
        warn(
            "push",
            "adb does NOT see a phone in state 'device' (the RSA key of ~/.android/adbkey?)",
        );
        std::process::exit(1);
    };
    say("push", &format!("the phone is {s}"));

    // --- 3. the previous one, the push and the chmod -------------------------
    let target = format!("{prefix}/megadaemon-core");
    let _ = adb(&[
        "-s",
        &s,
        "shell",
        "su -mm -c 'cp -f {target} {target}.prev 2>/dev/null'",
    ]);
    if adb(&["-s", &s, "push", &path.to_string_lossy(), &target]).is_none() {
        warn("push", "the adb push FAILED: nothing was installed");
        std::process::exit(1);
    }
    say("push", &format!("pushed to {target}"));
    // The +x bit BEFORE the restart: without it the supervisor gives up.
    if adb(&[
        "-s",
        &s,
        "shell",
        &format!("su -mm -c 'chmod 755 {target}'"),
    ])
    .is_none()
    {
        warn("push", "the chmod 755 FAILED: the supervisor would not start it");
        std::process::exit(1);
    }
    say("push", "the +x bit is set (before the restart: that was the cause of the 502)");

    // --- 4. the template of the web ------------------------------------------
    let template = a.val("template");
    if !template.is_empty() && PathBuf::from(&template).is_file() {
        let web_target = format!("{prefix}/web/cockpit_template.html");
        let _ = adb(&[
            "-s",
            &s,
            "shell",
            &format!("su -mm -c 'mkdir -p {prefix}/web'"),
        ]);
        if adb(&["-s", &s, "push", &template, &web_target]).is_some() {
            let _ = adb(&[
                "-s",
                &s,
                "shell",
                &format!("su -mm -c 'chmod 644 {web_target}'"),
            ]);
            say("push", "the web template was deployed");
        } else {
            warn("push", "the web template could NOT be deployed (it is not fatal)");
        }
    }

    // --- 5. the daemon is taken down BY PID, with its identity verified ------
    let parar = format!(
        "su -mm -c 'for p in $(pidof megadaemon-core 2>/dev/null); do if grep -q megadaemon-core /proc/$p/cmdline 2>/dev/null; then kill $p; fi; done'"
    );
    let _ = adb(&["-s", &s, "shell", &parar]);
    say("push", "the daemon was taken down by PID (its identity was verified)");

    // --- 6. the health -------------------------------------------------------
    let _ = adb(&[
        "-s",
        &s,
        "forward",
        &format!("tcp:{puerto}"),
        &format!("tcp:{puerto}"),
    ]);
    let url = format!("http://127.0.0.1:{puerto}/health");
    let mut code = 0;
    for _ in 0..30 {
        code = http("GET", &url, None, &[], 6).0;
        if code == 200 {
            break;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    if code != 200 {
        warn(
            "push",
            &format!("/health answered {code} (not 200) after 60 s: the push FAILED"),
        );
        std::process::exit(1);
    }
    say("push", "/health answers 200: the phone is serving");
    std::process::exit(0);
}
