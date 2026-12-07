//! `md-rescue` — the recovery of the phone, driven from the PC.
//!
//! WHAT IT REPLACES
//! -----------------
//! `deploy/phone-recover-from-pc.sh` (291 lines of shell).
//!
//! WHAT IT DOES (all through adb, without restarting the phone and without
//! deleting anything)
//! -------------------------------------------------------------------
//!   1. It detects the mobile (USB or adb over TCP on the LAN) and its
//!      state.
//!   2. It uploads the token of DuckDNS (0600) so that the MOBILE can
//!      publish the A record **with its own public IP** (the home one: the
//!      sandbox would point the domain at the NAT of the datacenter, which
//!      was measured on 2026-11-23).
//!   3. It uploads the native tool of the phone (`md-oneliner`), with
//!      its SHA-256 verified against the one the release publishes, and it
//!      runs the recovery as root.
//!   4. It VERIFIES from the PC (which has the real home network): the A
//!      record over DNS over HTTPS, `/health` through the domain and
//!      the quick tunnel of the phone.
//!
//! EXIT: 0 when the phone answers through the domain, 2 when it does not.

use megadaemon_pc::{
    adb, adb_esta, http, release_assets, registro_a, say, serial, sha16, warn, Args, PREFIX,
};
use std::path::PathBuf;
use std::time::Duration;

/// The asset of the emergency tool of the phone.
const ACTIVO: &str = "md-oneliner-arm64";

fn main() {
    let a = Args::read();
    if a.has("help") || a.word(0) == "help" {
        println!("md-rescue: the recovery of the phone, driven from the PC");
        println!("uso: md-rescue [--serial S] [--domain D] [--token-file F] [--port N] [--repo R]");
        std::process::exit(0);
    }
    let code = recuperar(&a);
    std::process::exit(code);
}

/// The whole recovery.
fn recuperar(a: &Args) -> i32 {
    if !adb_esta() {
        warn("rescue", "there is NO adb on this PC");
        return 2;
    }
    let Some(s) = serial(&a.val("serial")) else {
        warn(
            "rescue",
            "adb does NOT see a phone in state 'device' (the RSA key of ~/.android/adbkey?)",
        );
        return 2;
    };
    say("rescue", &format!("the phone is {s}"));

    // --- 1. the token of DuckDNS (it travels in a file with mode 0600) -----
    let token = token_de(a);
    match &token {
        Some(value) => {
            let path = a.val("token-file");
            say(
                "rescue",
                &format!("the token of DuckDNS is present (sha16 {})", sha16(value)),
            );
            let _ = &path;
        }
        None => warn(
            "rescue",
            "there is NO token of DuckDNS: the domain will not resolve from the phone",
        ),
    }

    // --- 2. the native tool of the phone -----------------------------------
    let repo = if a.val("repo").is_empty() {
        "boolforge/megadaemon".to_string()
    } else {
        a.val("repo")
    };
    let api = std::env::var("MD_MOVIL_GITHUB_API")
        .unwrap_or_else(|_| "https://api.github.com".to_string());
    let (tag, url_bin, url_sha) = match release_assets(&repo, &api, ACTIVO) {
        Ok(v) => v,
        Err(e) => {
            warn("rescue", &format!("the release could NOT be resolved: {e}"));
            return 2;
        }
    };
    say("rescue", &format!("the release is {tag}"));
    let (code, binary) = megadaemon_pc::http_bytes(&url_bin, 180);
    if code != 200 || binary.is_empty() {
        warn("rescue", &format!("the tool of the phone could NOT be downloaded (HTTP {code})"));
        return 2;
    }
    let (code, texto_sha) = http("GET", &url_sha, None, &[], 30);
    if code != 200 {
        warn(
            "rescue",
            &format!("the checksum could NOT be downloaded (HTTP {code})"),
        );
        return 2;
    }
    let expected = megadaemon_pc::sha_de_fichero(&texto_sha);
    let real = megadaemon_herramientas::sha::sha256_hex(&binary);
    if !expected.eq_ignore_ascii_case(&real) {
        warn(
            "rescue",
            &format!("the SHA-256 does NOT match: {real} != {expected}: nothing is pushed"),
        );
        return 2;
    }
    say("rescue", &format!("the sha256 is verified: {}", &real[..16]));

    let tmp = std::env::temp_dir().join("md-rescue-oneliner");
    if std::fs::write(&tmp, &binary).is_err() {
        warn("rescue", "the downloaded tool could NOT be written");
        return 2;
    }
    let _ = adb(&[
        "-s",
        &s,
        "shell",
        &format!("su -mm -c 'mkdir -p {PREFIX}'"),
    ]);
    if adb(&["-s", &s, "push", &tmp.to_string_lossy(), &format!("{PREFIX}/md-oneliner.new")])
        .is_none()
    {
        warn("rescue", "the adb push FAILED: nothing was installed");
        return 2;
    }
    let _ = adb(&[
        "-s",
        &s,
        "shell",
        &format!("su -mm -c 'chmod 755 {PREFIX}/md-oneliner.new && mv -f {PREFIX}/md-oneliner.new {PREFIX}/md-oneliner'"),
    ]);
    say("rescue", &format!("the tool of the phone is in {PREFIX}/md-oneliner"));

    // --- 3. the token on the phone (0600) ----------------------------------
    if let Some(value) = &token {
        let path = PathBuf::from(a.val("token-file"));
        if path.is_file() {
            if adb(&["-s", &s, "push", &path.to_string_lossy(), &format!("{PREFIX}/duckdns.token")])
                .is_some()
            {
                let _ = adb(&[
                    "-s",
                    &s,
                    "shell",
                    &format!("su -mm -c 'chmod 600 {PREFIX}/duckdns.token'"),
                ]);
                say(
                    "rescue",
                    &format!("the token of DuckDNS is on the phone ({PREFIX}/duckdns.token, 0600)"),
                );
            } else {
                warn("rescue", "the token could NOT be pushed to the phone");
            }
        }
        let _ = value;
    }

    // --- 4. the recovery on the phone (as root) ----------------------------
    let command = format!(
        "su -mm -c '{PREFIX}/md-oneliner recover --install-dir /data/adb/megadaemon --state-dir /data/adb/megadaemon/state'"
    );
    let out = adb(&["-s", &s, "shell", &command]).unwrap_or_default();
    for line in out.lines().take(40) {
        println!("  {line}");
    }

    // --- 5. the verification ------------------------------------------------
    let puerto: u16 = a.val("port").parse().unwrap_or(9090);
    let _ = adb(&[
        "-s",
        &s,
        "forward",
        &format!("tcp:{puerto}"),
        &format!("tcp:{puerto}"),
    ]);
    let mut codigo_local = 0;
    for _ in 0..30 {
        codigo_local = http(
            "GET",
            &format!("http://127.0.0.1:{puerto}/health"),
            None,
            &[],
            6,
        )
        .0;
        if codigo_local == 200 {
            break;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    if codigo_local != 200 {
        warn(
            "rescue",
            &format!("/health answered {codigo_local} (not 200) on the phone"),
        );
        return 2;
    }
    say("rescue", "the phone answers /health");

    let dominio = if a.val("domain").is_empty() {
        "mdtmfnc.duckdns.org".to_string()
    } else {
        a.val("domain")
    };
    let doh = std::env::var("MD_MOVIL_DOH")
        .unwrap_or_else(|_| "https://dns.google".to_string());
    match registro_a(&dominio, &doh) {
        Some(ip) => say("rescue", &format!("the domain {dominio} points to {ip}")),
        None => warn(
            "rescue",
            &format!("the domain {dominio} does NOT resolve: publish the A record from the phone"),
        ),
    }
    let base = std::env::var("MD_MOVIL_RELAY_BASE")
        .unwrap_or_else(|_| format!("https://{dominio}"));
    let (code, _) = http("GET", &format!("{base}/health"), None, &[], 15);
    if code != 200 {
        warn(
            "rescue",
            &format!("{base}/health answered {code}: the stable door is NOT open"),
        );
        return 2;
    }
    say("rescue", &format!("the stable door is open: {base}"));
    0
}

/// The token of DuckDNS: the environment first, then the file.
fn token_de(a: &Args) -> Option<String> {
    if let Ok(v) = std::env::var("DUCKDNS_TOKEN") {
        if !v.trim().is_empty() {
            return Some(v.trim().to_string());
        }
    }
    let path = if a.val("token-file").is_empty() {
        let casa = std::env::var("HOME").unwrap_or_else(|_| "/root".to_string());
        PathBuf::from(casa).join(".mavis").join("duckdns.token")
    } else {
        PathBuf::from(a.val("token-file"))
    };
    let v = std::fs::read_to_string(path).ok()?;
    if v.trim().is_empty() {
        None
    } else {
        Some(v.trim().to_string())
    }
}
