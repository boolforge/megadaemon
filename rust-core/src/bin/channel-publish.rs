//! `channel-publish` — publishes the channel state **off mobile**.
//!
//! El móvil **no tiene `curl` ni `wget`**: por eso la publicación la hace
//! este binario (que usa el cliente HTTP del propio crate, `ureq`) y no un
//! script de shell. Es la misma lógica que la tool MCP `channel_publish`, así
//! that the watchdog can call it **without the daemon** (not even if the daemon is alive).
//! túnel).
//!
//! ```text
//! channel-publish [--state-dir <dir>] [--quick <url>] [--duckdns <url>]
//!                  [--ip <ip>] [--pids "<pids>"] [--print-only]
//! ```
//!
//! Qué hace:
//!   1. escribe `tunnel.url` (quick) y `channel.url` (DuckDNS) si se pasan;
//!   2. fusiona el estado en `channel.json`
//!      (`duckdns`, `quick`, `ip_publica`, `cloudflared_pids`, `ts`);
//! 3. **publish that JSON in a public paste** ⇒ the sandbox reads it even if
//! the tunnel is down; the paste includes the URL of the previous paste ⇒
//!      la cadena se renueva sola;
//! 4. Write the paste URL into `channel.json` and print it.
//!
//! **Post a device URL on a public site**: that's why the
//! watchdog only calls it when the URL has actually changed.

use megadaemon_core::channel;
use serde_json::{json, Value};
use std::io::Write;
use std::process::ExitCode;

fn arg(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    let mut i = 0;
    while i < args.len() {
        if args[i] == name && i + 1 < args.len() {
            return Some(args[i + 1].clone());
        }
        if let Some(v) = args[i].strip_prefix(&format!("{}=", name)) {
            return Some(v.to_string());
        }
        i += 1;
    }
    None
}

fn flag(name: &str) -> bool {
    std::env::args().any(|a| a == name)
}

/// The GitHub token for the environment.
///
/// MEASURED (2026-11-26): el instalador (`deploy/instalador-megadaemon.sh`)
/// publica el canal con `GITHUB_TOKEN="$TOKGH"` pero el binario sólo leía
/// `MEGADAEMON_GITHUB_TOKEN` ⇒ la publicación al repo **fallaba siempre**
/// ("no_github_token") y el `raw` del repo se quedaba con la URL vieja ⇒ el
/// sandbox could not rediscover the mobile after a tunnel change.
///
/// Se aceptan los DOS nombres (el estándar `GITHUB_TOKEN` y el propio).
fn token_github(state_dir: Option<&str>) -> Option<String> {
    token_entre(&[
        std::env::var("MEGADAEMON_GITHUB_TOKEN").ok(),
        std::env::var("GITHUB_TOKEN").ok(),
        // MEASURED (2026-12-05, mobile): the token lives in
        // `<state_dir>/.gh_token` (0600); without this the publication to the repo
        // It always failed with `no_github_token` and the channel became old.
        channel::token_github(state_dir),
    ])
}

/// The first non-empty token in the list (order of preference).
fn token_entre(vals: &[Option<String>]) -> Option<String> {
    vals.iter().flatten().find_map(|v| {
        let v = v.trim();
        if v.is_empty() {
            None
        } else {
            Some(v.to_string())
        }
    })
}

fn main() -> ExitCode {
    let state_dir = arg("--state-dir");
    let quick = arg("--quick").filter(|s| !s.trim().is_empty());
    let duckdns = arg("--duckdns").filter(|s| !s.trim().is_empty());
    let ip = arg("--ip").filter(|s| !s.trim().is_empty());
    let pids = arg("--pids").filter(|s| !s.trim().is_empty());

    // ── Campos extra del canal: `--campo clave=<json>`.
    //
    // MEASURED (2026-12-01, boss's mobile): the channel is what the users read
    // nodes, and it said NOTHING about the node credentials: the fleet does not
    // could know that a cell phone had Drive REVOKED (or vice versa, that it
    // had).  With this the STATE is published (never the secret).
    if let Some(campo) = arg("--campo") {
        if let Some((k, v)) = campo.split_once('=') {
            let k = k.trim();
            if !k.is_empty() {
                let valor: Value =
                    serde_json::from_str(v).unwrap_or_else(|_| Value::String(v.to_string()));
                let _ = channel::merge_channel_field(state_dir.as_deref(), k, valor);
            }
        }
    }

    // ── Poll mode: stdout = the HTTP code (for the watchdog), stderr = detail.
    // The mobile does not have curl: the polling is done by this binary.
    if let Some(url) = arg("--probe").filter(|s| !s.trim().is_empty()) {
        let (code, es_daemon, detalle) = channel::probe_url_detalle(&url);
        // `forbidden_body` del daemon: `reason` + `sent_key_fp` + `key_path`.
        // With this, the watchdog knows if it is a credential without opening the phone.
        let reason = detalle
            .get("reason")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let fp = detalle
            .get("sent_key_fp")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let kpath = detalle
            .get("key_path")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        eprintln!(
            "channel-publish: {url} -> HTTP {code} cuerpo_daemon={es_daemon} muerto={} reason={reason} sent_key_fp={fp} key_path={kpath}",
            channel::es_canal_muerto(code)
        );
        println!("{code}");
        return ExitCode::from(0);
    }

    // If nothing happens to us, whatever is already in the state is used.
    let actual = channel::read_channel_json(state_dir.as_deref());
    let quick = quick.or_else(|| {
        actual
            .as_ref()
            .and_then(|v| v.get("quick"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    });
    let duckdns = duckdns.or_else(|| {
        actual
            .as_ref()
            .and_then(|v| v.get("duckdns"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    });

    if flag("--print-only") {
        let estado = actual.unwrap_or_else(|| json!({}));
        println!(
            "{}",
            serde_json::to_string_pretty(&estado).unwrap_or_default()
        );
        return ExitCode::from(0);
    }

    // ── Publication in the REPO (canonical and stable URL) ──────────────────────
    // The paste rotates on each post ⇒ the sandbox cannot discover the
    // following. The `raw` of the repo **always** serves the latest version ⇒ it is the
    // canonical point of discovery. The token is from a file 0600 or from
    // entorno: nunca se imprime.
    if flag("--repo-publish") {
        let repo = arg("--repo").unwrap_or_else(|| "boolforge/megadaemon".to_string());
        let (owner, name) = repo.split_once('/').unwrap_or(("boolforge", "megadaemon"));
        let path = arg("--path").unwrap_or_else(|| "state/channel.json".to_string());
        let token = match arg("--token-file") {
            Some(p) => std::fs::read_to_string(p)
                .ok()
                .map(|s| s.trim().to_string()),
            None => token_github(state_dir.as_deref()),
        }
        .filter(|t| !t.is_empty());
        let Some(token) = token else {
            let msg = json!({
                "ok": false,
                "error": "no_github_token",
                "hint": "put it in a 0600 file (--token-file) or in MEGADAEMON_GITHUB_TOKEN",
            });
            println!("{}", serde_json::to_string_pretty(&msg).unwrap_or_default());
            return ExitCode::from(1);
        };
        let estado = channel::read_channel_json(state_dir.as_deref()).unwrap_or_else(|| json!({}));
        // The PUBLIC payload goes to the repo (only URLs): the repo is public.
        let publico = channel::public_payload(&estado);
        let texto = serde_json::to_string_pretty(&publico).unwrap_or_default();
        // The `match` produces the exit code (it cannot be a statement
        // whose arms devuelven ExitCode: eso no compila).
        // MEASURED (2026-12-08, the owner's phone): the publication was judged
        // by the exit code ONLY and the exit code was 0 even when the repo did
        // not carry the URL (the report said "sin token o fallo", a GUESS).
        // Now the result is VERIFIED (the `raw` URL is read back) and the exit
        // code is 0 ONLY when the repo really carries the published URL.
        let codigo = match channel::publish_to_repo(owner, name, &path, &token, &texto) {
            Some(out) => {
                let _ = writeln!(
                    std::io::stdout(),
                    "{}",
                    serde_json::to_string_pretty(&out).unwrap_or_default()
                );
                let ok = out.get("ok").and_then(|v| v.as_bool()) == Some(true)
                    && out.get("verificado").and_then(|v| v.as_bool()) == Some(true);
                if ok {
                    ExitCode::from(0)
                } else {
                    ExitCode::from(1)
                }
            }
            None => {
                let msg = json!({
                    "ok": false,
                    "verificado": false,
                    "error": "no_se_pudo_publicar_en_el_repo",
                });
                let _ = writeln!(
                    std::io::stdout(),
                    "{}",
                    serde_json::to_string_pretty(&msg).unwrap_or_default()
                );
                ExitCode::from(1)
            }
        };
        return codigo;
    }

    let out = channel::publish(
        state_dir.as_deref(),
        quick.as_deref(),
        duckdns.as_deref(),
        ip.as_deref(),
        pids.as_deref(),
    );
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    ExitCode::from(if out.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        0
    } else {
        1
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_token_propio_tiene_preferencia() {
        let t = token_entre(&[Some("propio".to_string()), Some("generico".to_string())]);
        assert_eq!(t.as_deref(), Some("propio"));
    }

    #[test]
    fn un_token_vacio_no_cuenta() {
        let t = token_entre(&[Some("   ".to_string()), Some("generico".to_string())]);
        assert_eq!(t.as_deref(), Some("generico"));
    }

    #[test]
    fn sin_token_no_hay_token() {
        assert!(token_entre(&[None, Some(String::new())]).is_none());
    }
}
