//! `md-relay` — the relay of the channel, on the PC of the owner.
//!
//! WHAT IT REPLACES
//! -----------------
//! `deploy/relay-pc.sh` (304 lines of shell).
//!
//! WHAT IS BETTER
//! ---------------
//!   * The A record of DuckDNS is published and then VERIFIED: DuckDNS
//!     answers `OK` even when the subdomain does not exist in the
//!     account, so the DNS is the only proof.
//!   * The token of DuckDNS is read from a file with mode 0600: it never goes
//!     to the argv of a process (it would be visible in `ps`) and it is
//!     never printed (only its SHA-16).
//!   * The channel and the health are checked through the domain: a domain
//!     that does not resolve is a FAILURE (the shell ended with 0).

use crate::pc::{
    escribir_config, escribir_secreto, http, resuelve, say, sha16, warn, Args,
};
use std::path::PathBuf;

/// The domain of the relay.
const DOMINIO: &str = "mdtmfnc.duckdns.org";

/// The IP of the phone in the LAN.
const IP: &str = "192.168.1.124";

/// The port of the phone in the LAN.
const PUERTO: u16 = 3000;

pub fn ejecutar(args: &[String]) -> i32 {
    let a = Args::from(args);
    let code = match a.word(0).as_str() {
        "diagnose" => diagnose(&a),
        "install" => install(&a),
        "help" | "" => {
            println!("md-relay: the relay of the channel");
            println!("uso: md-relay diagnose | install [--domain D] [--phone-ip IP] [--phone-port N] [--token-file F]");
            if a.word(0).is_empty() {
                2
            } else {
                0
            }
        }
        otro => {
            warn("relay", &format!("unknown use: {otro}"));
            2
        }
    };
    code
}

/// The diagnosis: it touches NOTHING.
fn diagnose(a: &Args) -> i32 {
    let dominio = dominio_de(&a);
    let ip = ip_de(&a);
    let puerto = puerto_de(&a);
    let (code, _) = http("GET", &format!("http://{ip}:{puerto}/health"), None, &[], 6);
    say("relay", &format!("the phone answers {code} at http://{ip}:{puerto}/health"));
    match resuelve(&dominio) {
        Some(ip_public) => say("relay", &format!("the domain {dominio} resolves to {ip_public}")),
        None => warn("relay", &format!("the domain {dominio} does NOT resolve")),
    }
    let public_ip = ip_public();
    match public_ip.as_deref() {
        Some(p) => say("relay", &format!("the public IP of this PC is {p}")),
        None => warn("relay", "the public IP could NOT be discovered (api.ipify.org)"),
    }
    say(
        "relay",
        &format!(
            "the proxy: {}",
            if tiene("caddy") {
                "caddy"
            } else if tiene("nginx") {
                "nginx"
            } else {
                "NONE (install one of the two)"
            }
        ),
    );
    let token = token_de(&a);
    say(
        "relay",
        &format!(
            "the token of DuckDNS is {}",
            match &token {
                Some(t) => format!("present (sha16 {})", sha16(t)),
                None => "MISSING".to_string(),
            }
        ),
    );
    if code != 200 {
        warn("relay", "the phone does NOT answer: the relay would be a dead door");
        return 1;
    }
    0
}

/// The installation: the A record, the proxy and the verification.
fn install(a: &Args) -> i32 {
    let dominio = dominio_de(a);
    let ip = ip_de(a);
    let puerto = puerto_de(a);

    // --- 1. the token ---------------------------------------------------------
    let Some(token) = token_de(a) else {
        warn(
            "relay",
            "there is NO token of DuckDNS (DUCKDNS_TOKEN or --token-file): the domain will NOT resolve",
        );
        return 1;
    };
    let Some(public_ip) = ip_public() else {
        warn("relay", "the public IP could NOT be discovered (api.ipify.org)");
        return 1;
    };
    say("relay", &format!("the A record of {dominio} will point to {public_ip}"));

    // --- 2. the A record ------------------------------------------------------
    let duckdns = std::env::var("MD_MOVIL_DUCKDNS")
        .unwrap_or_else(|_| "https://www.duckdns.org".to_string());
    let url = format!(
        "{duckdns}/update?domains={dominio}&token={token}&ip={public_ip}"
    );
    let (code, body) = http("GET", &url, None, &[], 30);
    let clean = body.trim().to_string();
    if code != 200 || !(clean.starts_with("OK") || clean.contains("ip updated")) {
        warn(
            "relay",
            &format!("DuckDNS did NOT accept the update (HTTP {code}): {clean}"),
        );
        return 1;
    }
    say("relay", "DuckDNS accepted the update");

    // --- 3. the DNS is the proof ----------------------------------------------
    // DuckDNS answers OK even when the subdomain is not registered in the
    // account: the DNS is what proves it.
    let mut resolved = None;
    for _ in 0..10 {
        if let Some(ip_dns) = resuelve(&dominio) {
            resolved = Some(ip_dns);
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    let Some(ip_dns) = resolved else {
        warn(
            "relay",
            &format!("the domain {dominio} does NOT resolve: is the subdomain registered in the account?"),
        );
        return 1;
    };
    if ip_dns != public_ip {
        warn(
            "relay",
            &format!("the domain {dominio} points to {ip_dns} and not to {public_ip}: the propagation is late"),
        );
    } else {
        say("relay", &format!("the domain {dominio} points to {ip_dns}"));
    }

    // --- 4. the proxy ---------------------------------------------------------
    if tiene("caddy") {
        let caddy_dir = if a.val("caddy-dir").is_empty() {
            "/etc/caddy".to_string()
        } else {
            a.val("caddy-dir")
        };
        let path = PathBuf::from(&caddy_dir).join("Caddyfile");
        let contenido = format!(
            "# Written by md-relay: the relay of the channel to the phone.\n\
             {dominio} {{\n    \
                 tls {{\n        \
                     dns duckdns {{\n            \
                         token {{ {token} }}\n        \
                     }}\n    }}\n    \
                 handle /channel.json {{\n        \
                     reverse_proxy {ip}:{puerto}\n    }}\n    \
                 reverse_proxy {ip}:{puerto}\n    \
                 header Strict-Transport-Security \"max-age=31536000\"\n}}\n"
        );
        if escribir_secreto(&path, &contenido).is_err() {
            warn("relay", &format!("the Caddyfile could NOT be written at {}", path.display()));
            return 1;
        }
        say("relay", &format!("the Caddyfile is at {}", path.display()));
        if !recargar("caddy") {
            warn("relay", "caddy could NOT be reloaded");
            return 1;
        }
    } else if tiene("nginx") {
        let path = PathBuf::from("/etc/nginx/conf.d/megadaemon-relay.conf");
        let contenido = format!(
            "# Written by md-relay: the relay of the channel to the phone.\n\
             server {{\n    \
                 listen 443 ssl;\n    \
                 server_name {dominio};\n    \
                 ssl_certificate     /etc/ssl/megadaemon/{dominio}.pem;\n    \
                 ssl_certificate_key /etc/ssl/megadaemon/{dominio}.key;\n    \
                 location = /channel.json {{\n        \
                     proxy_pass http://{ip}:{puerto};\n    }}\n    \
                 location / {{\n        \
                     proxy_pass http://{ip}:{puerto};\n    }}\n}}\n"
        );
        if escribir_config(&path, &contenido).is_err() {
            warn("relay", &format!("the nginx config could NOT be written at {}", path.display()));
            return 1;
        }
        say("relay", &format!("the nginx config is at {}", path.display()));
        if !recargar("nginx") {
            warn("relay", "nginx could NOT be reloaded");
            return 1;
        }
    } else {
        warn("relay", "there is NO caddy and NO nginx: install one of the two");
        return 1;
    }

    // --- 5. the verdict ------------------------------------------------------
    std::thread::sleep(std::time::Duration::from_secs(2));
    let base = std::env::var("MD_MOVIL_RELAY_BASE")
        .unwrap_or_else(|_| format!("https://{dominio}"));
    let (code, body) = http("GET", &format!("{base}/channel.json"), None, &[], 15);
    if code != 200 {
        warn(
            "relay",
            &format!("https://{dominio}/channel.json answered {code}: the relay is NOT serving"),
        );
        return 1;
    }
    let short: String = body.chars().take(300).collect();
    say("relay", &format!("the canonical channel: {short}"));
    let (code, _) = http("GET", &format!("{base}/health"), None, &[], 15);
    if code != 200 {
        warn(
            "relay",
            &format!("https://{dominio}/health answered {code}: the relay is NOT healthy"),
        );
        return 1;
    }
    say("relay", &format!("the stable door is https://{dominio}"));
    0
}

/// The domain of the relay.
fn dominio_de(a: &Args) -> String {
    if !a.val("domain").is_empty() {
        return a.val("domain");
    }
    std::env::var("MEGADAEMON_DOMAIN").unwrap_or_else(|_| DOMINIO.to_string())
}

/// The IP of the phone in the LAN.
fn ip_de(a: &Args) -> String {
    if !a.val("phone-ip").is_empty() {
        return a.val("phone-ip");
    }
    std::env::var("MEGADAEMON_PHONE_IP").unwrap_or_else(|_| IP.to_string())
}

/// The port of the phone in the LAN.
fn puerto_de(a: &Args) -> u16 {
    a.val("phone-port")
        .parse()
        .unwrap_or_else(|_| {
            std::env::var("MEGADAEMON_PHONE_PORT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(PUERTO)
        })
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

/// The public IP of this PC.
fn ip_public() -> Option<String> {
    let ipify = std::env::var("MD_MOVIL_IPIFY")
        .unwrap_or_else(|_| "https://api.ipify.org".to_string());
    let (code, body) = http("GET", &ipify, None, &[], 15);
    if code != 200 {
        return None;
    }
    let ip = body.trim().to_string();
    if ip.is_empty() {
        None
    } else {
        Some(ip)
    }
}

/// Whether a command is installed.
fn tiene(cmd: &str) -> bool {
    megadaemon_herramientas::proc::which(cmd).is_some()
}

/// Reloads a proxy (and starts it when it is not running).
fn recargar(cual: &str) -> bool {
    let out = std::process::Command::new("systemctl")
        .arg("reload")
        .arg(cual)
        .status();
    match out {
        Ok(s) if s.success() => return true,
        _ => {}
    }
    let out = std::process::Command::new("systemctl")
        .arg("restart")
        .arg(cual)
        .status();
    matches!(out, Ok(s) if s.success())
}
