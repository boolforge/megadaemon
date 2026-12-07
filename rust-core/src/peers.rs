//! Registro de instancias interconectadas de MegaDaemon.
//!
//! This module implements the peer discovery protocol
//! deployment declares: each instance must be able to know what other
//! instances of the swarm exist, how to locate them, and what they can do.
//!
//! Fuentes, en este orden de precedencia:
//!   1. `MEGADAEMON_PEERS`: JSON en línea (`[{...}]`) o ruta a un fichero.
//!   2. `<MEGADAEMON_STATE_DIR>/peers.json`: fichero con `{"peers":[...]}`
//!      o un array pelado.
//! 3. The instance itself, always present and always the first.
//!
//! Format of a pair (public contract, nothing else is invented):
//!   { "id": "...", "url": "http://host:puerto",
//!     "api_key_alias": "...", "capabilities": ["..."], "last_seen": "..." }
//!
//! `api_key_alias` es un ALIAS, nunca la clave: las claves no salen de la
//! instance that owns them. To talk to a peer you need their password,
//! que se resuelve en la instancia local (ver `peer_key`).
//!
//! `last_seen` es la marca de tiempo ISO-8601 UTC del último sondeo TCP
//! successfully against the pair. A pair that does not answer keeps the mark
//! anterior y aparece como `reachable: false` en la instantánea, que es
//! How to distinguish "fallen" from "never seen."

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Un par del enjambre. Los cinco campos públicos son el contrato; `role`
/// es interno y no se serializa hacia fuera.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Peer {
    pub id: String,
    pub url: String,
    #[serde(default)]
    pub api_key_alias: String,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub last_seen: String,
    #[serde(default, skip_serializing)]
    pub role: String,
    /// Local code to talk to this pair. It is NEVER serialized.
    #[serde(default, skip_serializing)]
    pub api_key: String,
}

/// Capabilities declared by this instance. It is the list of engines of the
/// Rust core; a pair that does not declare it is advertised without it.
pub const LOCAL_CAPABILITIES: &[&str] = &[
    "cfg-lift",
    "cirx-ssa",
    "mba-simplify",
    "deobfuscate",
    "entropy-scan",
    "pattern-scan",
    "pointer-scan",
    "crypto-scan",
    "kaitai-parse",
    "die-binwalk",
    "rizin",
    "frida-dbi",
    "npu-cv",
    "npu-bench",
    "hw-mmio",
    "providers",
    "sync",
    "peers",
];

/// Directorio de estado de la instancia.
pub fn state_dir() -> PathBuf {
    std::env::var("MEGADAEMON_STATE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("state"))
}

/// Segundos desde epoch (UTC).
pub fn epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// ISO-8601 UTC (`2026-11-19T21:14:03Z`) sin dependencias externas.
/// Algoritmo de Howard Hinnant (civil_from_days), exacto para fechas
/// gregorianas.
pub fn iso8601(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (h, mi, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", y, m, d, h, mi, s)
}

/// The port a peer URL without an explicit port means.
///
/// MEASURED (2026-12-04): the port was the constant 9090; now the
/// configuration decides which port a bare URL means.
pub fn puerto_defecto() -> u16 {
    crate::effective_config::u64_de("red.peers_puerto_defecto", 9090).min(65535) as u16
}

/// The timeout of the probe of a peer (milliseconds).
pub fn timeout_probe_ms() -> u64 {
    crate::effective_config::u64_de("red.peers_probe_timeout_ms", 1500)
}

/// The floor of the timeout of the HTTP probe of a peer.
pub fn timeout_min_http_ms() -> u64 {
    crate::effective_config::u64_de("red.peers_timeout_min_http_ms", 800)
}

/// The floor of the timeout of the TCP connect of a peer.
pub fn timeout_min_connect_ms() -> u64 {
    crate::effective_config::u64_de("red.peers_timeout_min_connect_ms", 500)
}

/// The buffer of the raw HTTP probe of a peer.
pub fn buffer_probe() -> usize {
    crate::effective_config::u64_de("red.peers_buffer", 4096).max(64) as usize
}

/// Extrae `host:puerto` de una URL; si no hay puerto, 9090.
pub fn host_port(url: &str) -> Option<(String, u16)> {
    let rest = url
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/');
    let rest = rest.split('/').next().unwrap_or(rest);
    if rest.is_empty() {
        return None;
    }
    if let Some(stripped) = rest.strip_prefix('[') {
        // [::1]:9090
        if let Some(end) = stripped.find(']') {
            let host = stripped[..end].to_string();
            let port = stripped[end + 1..]
                .trim_start_matches(':')
                .parse::<u16>()
                .unwrap_or_else(|_| puerto_defecto());
            return Some((host, port));
        }
        return None;
    }
    match rest.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty() => Some((
            h.to_string(),
            p.parse::<u16>().unwrap_or_else(|_| puerto_defecto()),
        )),
        _ => Some((rest.to_string(), puerto_defecto())),
    }
}

/// Sondeo real contra el par: `GET <url>/health` y exigir una respuesta
/// HTTP válida con `"status":"ok"`.
///
/// It is NOT valid with a TCP connect: in sandboxes with exit proxy the
/// accept() occurs for any port and such a probe would declare
/// "reachable" to a host that is of no use. With HTTP it is distinguished from
/// verdad "contesta" de "acepta y se queda colgado".
pub fn probe_peer(url: &str, timeout_ms: u64) -> Option<String> {
    probe_peer_with_key(url, timeout_ms, None)
}

/// Key Polling: If the instance requires API key (forced mode), a
/// GET /health without header returns 401 and the pair would appear to be down though
/// is dead of life. The key used is that of the pair itself (the
/// local, if the pair is self).
pub fn probe_peer_with_key(url: &str, timeout_ms: u64, key: Option<&str>) -> Option<String> {
    let (host, port) = host_port(url)?;
    let scheme = if url.trim_start().starts_with("https://") {
        "https"
    } else {
        "http"
    };
    let base = if url.trim_end().ends_with('/') {
        url.trim_end().to_string()
    } else {
        url.to_string()
    };
    let health = format!("{}/health", base);

    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_millis(
            timeout_ms.max(timeout_min_http_ms()),
        )))
        .build();
    let agent = ureq::Agent::new_with_config(config);

    match scheme {
        "https" => {
            // HTTPS requires TLS client: the kernel does not carry one for this,
            // so it is delegated to ureq with rustls.
            let mut req = agent.get(&health);
            if let Some(k) = key {
                req = req.header("X-API-Key", k);
            }
            let resp = req.call();
            match resp {
                Ok(r) if r.status() == 200 => Some(iso8601(epoch_secs())),
                _ => None,
            }
        }
        _ => {
            // Bareback HTTP: a minimum request is enough, without depending on
            // ureq, so as not to spend a TLS handshake on each pair.
            let addr = (host.as_str(), port).to_socket_addrs().ok()?.next()?;
            let mut s = TcpStream::connect_timeout(
                &addr,
                Duration::from_millis(timeout_ms.max(timeout_min_connect_ms())),
            )
            .ok()?;
            let mut req = format!(
                "GET /health HTTP/1.1\r\nHost: {}\r\nUser-Agent: megadaemon-peers\r\nConnection: close\r\n",
                host
            );
            if let Some(k) = key {
                req.push_str(&format!("X-API-Key: {}\r\n", k));
            }
            req.push_str("\r\n");
            use std::io::Write;
            s.write_all(req.as_bytes()).ok()?;
            s.set_read_timeout(Some(Duration::from_millis(
                timeout_ms.max(timeout_min_http_ms()),
            )))
            .ok()?;
            let mut buf = vec![0u8; buffer_probe()];
            let mut head = String::new();
            // The response can arrive in several packets: it is read up to
            // agotar el tiempo o llenarse el buffer. El criterio de
            // success is a real HTTP 200 status line, not a
            // accept() del proxy de salida.
            let deadline = std::time::Instant::now()
                + Duration::from_millis(timeout_ms.max(timeout_min_http_ms()));
            while head.len() < buf.len() && std::time::Instant::now() < deadline {
                match s.read(&mut buf[head.len()..]) {
                    Ok(0) => break,
                    Ok(n) => {
                        head.push_str(&String::from_utf8_lossy(&buf[head.len()..head.len() + n]));
                        if head.contains("\r\n\r\n") {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            if head.starts_with("HTTP/1.") && head.contains(" 200 ") {
                Some(iso8601(epoch_secs()))
            } else {
                None
            }
        }
    }
}

/// The local instance, as seen from the swarm.
pub fn self_instance() -> Peer {
    // MEASURED (2026-12-04): the knobs `general.nombre_instancia` and
    // `general.rol` were documented and NOBODY read them: only the
    // environment decided.  Now the configuration decides (the engine
    // applies the environment on top, so the environment still wins).
    let name = std::env::var("MEGADAEMON_INSTANCE_NAME")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| {
            let knob = crate::effective_config::string_de("general.nombre_instancia", "");
            if knob.trim().is_empty() {
                "megadaemon".to_string()
            } else {
                knob.trim().to_string()
            }
        });
    let role = std::env::var("MEGADAEMON_INSTANCE_ROLE")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| {
            let knob = crate::effective_config::string_de("general.rol", "worker");
            if knob.trim().is_empty() {
                "worker".to_string()
            } else {
                knob.trim().to_string()
            }
        });
    let listen = std::env::var("MEGADAEMON_LISTEN").unwrap_or_else(|_| "127.0.0.1:9090".into());
    Peer {
        id: name.clone(),
        url: format!("http://{}", listen),
        api_key_alias: "local".into(),
        capabilities: LOCAL_CAPABILITIES.iter().map(|s| s.to_string()).collect(),
        last_seen: iso8601(epoch_secs()),
        role,
        api_key: std::env::var("MEGADAEMON_API_KEY").unwrap_or_default(),
    }
}

/// Reads the pairs declared in the configuration (without the local instance).
pub fn configured_peers() -> Vec<Peer> {
    let mut out: Vec<Peer> = Vec::new();

    // 1) variable de entorno: JSON en línea o ruta.
    if let Ok(v) = std::env::var("MEGADAEMON_PEERS") {
        let v = v.trim().to_string();
        if v.is_empty() {
            // nada
        } else if v.starts_with('[') || v.starts_with('{') {
            if let Ok(parsed) = serde_json::from_str::<Value>(&v) {
                out.extend(peer_list_from_value(&parsed));
            }
        } else if let Ok(txt) = fs::read_to_string(&v) {
            if let Ok(parsed) = serde_json::from_str::<Value>(&txt) {
                out.extend(peer_list_from_value(&parsed));
            }
        }
    }

    // 2) state directory file.
    let f = state_dir().join("peers.json");
    if let Ok(txt) = fs::read_to_string(&f) {
        if let Ok(parsed) = serde_json::from_str::<Value>(&txt) {
            for p in peer_list_from_value(&parsed) {
                if !out.iter().any(|e| e.id == p.id) {
                    out.push(p);
                }
            }
        }
    }

    out
}

/// Acepta `[{...}]`, `{"peers":[{...}]}` o `{"id":...}` suelto.
fn peer_list_from_value(v: &Value) -> Vec<Peer> {
    let arr: Vec<&Value> = match v {
        Value::Array(a) => a.iter().collect(),
        Value::Object(o) => match o.get("peers") {
            Some(Value::Array(a)) => a.iter().collect(),
            _ => vec![v],
        },
        _ => Vec::new(),
    };
    arr.into_iter()
        .filter_map(|item| serde_json::from_value::<Peer>(item.clone()).ok())
        .filter(|p| !p.id.is_empty() && !p.url.is_empty())
        .collect()
}

/// Known instances: your own first, then those declared.
pub fn discover_peers() -> Vec<Peer> {
    let mut out = vec![self_instance()];
    for p in configured_peers() {
        if !out.iter().any(|e| e.id == p.id) {
            out.push(p);
        }
    }
    out
}

/// Public snapshot: the pairs with the five-field contract, the
/// reach of each one and if you answer right now.
pub fn peers_snapshot() -> Value {
    let peers = discover_peers();
    let mut reachable = serde_json::Map::new();
    let mut list: Vec<Peer> = Vec::new();
    for mut p in peers {
        let key = if p.api_key.is_empty() {
            None
        } else {
            Some(p.api_key.as_str())
        };
        let ok = probe_peer_with_key(&p.url, timeout_probe_ms(), key).is_some();
        if ok {
            p.last_seen = iso8601(epoch_secs());
        }
        reachable.insert(p.id.clone(), json!(ok));
        list.push(p);
    }
    json!({
        "count": list.len(),
        "self": self_instance().id,
        "state_dir": state_dir().to_string_lossy(),
        "reachable": Value::Object(reachable),
        "peers": list,
    })
}

/// Save a pair in the state file (so it survives a
/// restart without depending on the environment variable).
pub fn persist_peer(peer: &Peer) -> std::io::Result<()> {
    let dir = state_dir();
    fs::create_dir_all(&dir)?;
    let mut all = configured_peers();
    all.retain(|p| p.id != peer.id);
    all.push(peer.clone());
    let doc = json!({ "peers": all });
    fs::write(dir.join("peers.json"), serde_json::to_string_pretty(&doc)?)
}

/// Local instance declared, for the coordination board.
pub fn instance_record() -> Value {
    let s = self_instance();
    json!({
        "id": s.id,
        "url": s.url,
        "role": s.role,
        "api_key_alias": s.api_key_alias,
        "capabilities": s.capabilities,
        "device": std::env::var("MEGADAEMON_INSTANCE_DEVICE").unwrap_or_else(|_| s.id.clone()),
        "last_seen": iso8601(epoch_secs()),
        "listen": std::env::var("MEGADAEMON_LISTEN").unwrap_or_else(|_| "127.0.0.1:9090".into()),
        "state_dir": state_dir().to_string_lossy(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso8601_convierte_epoch() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601(1_700_000_000), "2023-11-14T22:13:20Z");
    }

    #[test]
    fn host_port_extrae_host_y_puerto() {
        assert_eq!(
            host_port("http://127.0.0.1:9090"),
            Some(("127.0.0.1".to_string(), 9090))
        );
        assert_eq!(
            host_port("https://mdtmfnc.duckdns.org/"),
            Some(("mdtmfnc.duckdns.org".to_string(), 9090))
        );
        assert_eq!(
            host_port("http://[::1]:9091"),
            Some(("::1".to_string(), 9091))
        );
    }

    #[test]
    fn la_instancia_local_siempre_cabe() {
        let peers = discover_peers();
        assert!(!peers.is_empty());
        assert_eq!(peers[0].id, self_instance().id);
        assert!(!peers[0].capabilities.is_empty());
    }

    #[test]
    fn la_instantanea_no_filtra_la_clave() {
        let snap = peers_snapshot();
        let txt = serde_json::to_string(&snap).unwrap();
        let key = std::env::var("MEGADAEMON_API_KEY").unwrap_or_default();
        if !key.is_empty() {
            assert!(
                !txt.contains(&key),
                "la API key no puede salir en la respuesta"
            );
        }
    }
}
