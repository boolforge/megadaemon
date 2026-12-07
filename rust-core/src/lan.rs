// ! LAN channel: mobile discovery **without internet**.
//!
// ! # Why it exists
//!
//! El canal "estable" (`mdtmfnc.duckdns.org`) depende de internet y de un
// ! third party (DuckDNS) and another third party (Cloudflare) for the quick tunnel.
//! MEASURED (2026-11-21): el canónico daba `000` porque el A record apuntaba a
// ! the IP of the sandbox instead of the home PC, and the quick tunnel is
// ! ephemeral by design.
//!
// ! But the mobile and the home PC are on the **same network**, and the daemon is already
//! escucha en `0.0.0.0` (puertos 3000/3030/8090/9090) ⇒ el PC puede llamar
// ! to the mobile **directly via IP**, without internet and without any third party.
//!
// ! What was missing was (a) **discover** that IP without configuring it by hand (the IP
// ! by DHCP changes) and (b) know if the mobile is alive.  That's exactly what
// ! What this module does: a broadcast **UDP beacon** that the PC/sandbox
//! escucha, y que también deja la información en `state/lan.json`.
//!
// ! #Boundaries (honest)
//!
// ! * The broadcast UDP beacon does not cross routers: it only works on the same one
// !   subnet (or with a router that forwards broadcast).  To go online
// !   The tunnel is still needed.
// ! * **Only** address and port are announced.  Neither the API key nor the token
// !   session, nor any secrets come out here.

use serde_json::json;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

// / UDP port of the beacon (outside the cockpit HTTP ports).
pub const BEACON_PORT: u16 = 9099;

// / Seconds between beacon emissions.
pub const BEACON_INTERVAL_S: u64 = 15;

// / Packet type identifier: allows you to discard noise on the network.
pub const BEACON_KIND: &str = "megadaemon-beacon/v1";

// / Current epoch in seconds.
pub fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// / All IPv4 "up" and non-loopback device.
///
/// Se usa `getifaddrs` (libc) para no depender de internet: el móvil puede
/// tener `wlan0` (red de casa), `rmnet_data0` (datos móviles) y `ap0`
// / (hotspot) at the same time, and each is a different entry route.
#[cfg(unix)]
pub fn local_ipv4_all() -> Vec<String> {
    // Interface enumeration lives on the common crate border
    // (`crate::sys`): allí está el único `unsafe` y la regla es que ningún
    // another module talk to the system on its own.
    crate::sys::ipv4_locales().unwrap_or_default()
}

/// Igual que [`local_ipv4_all`] pero sin `getifaddrs` (respaldo).
///
// / UDP trick: open a socket and "connect" to a public IP **does not send anything**
// / (UDP has no handshake), it just makes the kernel choose the route by
// /default and return the local IP.  It works without internet as long as there is
// / a default route.
pub fn local_ipv4_udp_trick() -> Option<String> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    let addr = s.local_addr().ok()?;
    match addr.ip() {
        IpAddr::V4(v4) if !v4.is_loopback() => Some(v4.to_string()),
        _ => None,
    }
}

// / The "main" IP: the first non-loopback IPv4.  If there are several,
// / prefers what the kernel considers the default route (the UDP trick).
pub fn primary_ipv4() -> Option<String> {
    let all = local_ipv4_all();
    if let Some(pref) = local_ipv4_udp_trick() {
        if all.contains(&pref) {
            return Some(pref);
        }
        if all.is_empty() {
            return Some(pref);
        }
    }
    all.first().cloned()
}

// / Direct HTTP URL to the mobile via LAN.
pub fn lan_url(ip: &str, port: u16) -> String {
    format!("http://{ip}:{port}")
}

// / Beacon content (JSON).  **No secrets**: just identity, IPs and
// / port.  The API key and the session token NEVER come out here.
pub fn beacon_payload(instance_id: &str, http_port: u16) -> serde_json::Value {
    let ips = local_ipv4_all();
    let primary = primary_ipv4();
    json!({
        "kind": BEACON_KIND,
        "id": instance_id,
        "ips": ips,
        "ip": primary,
        // `port` es el puerto CANÓNICO (fijo entre arranques): el que el
        // descubrimiento debe usar.  `primary_port` es el efímero que
        // chose the OS, which changes on every reboot: informative, never
        // to build a URL.
        "port": http_port,
        "url": primary.as_deref().map(|ip| lan_url(ip, http_port)),
        "ts": now_epoch(),
    })
}

// / A beacon received.
#[derive(Debug, Clone)]
pub struct Beacon {
    // / Identifier of the issuing instance.
    pub id: String,
    // / IPs declared by the issuer.
    pub ips: Vec<String>,
    // / Cockpit HTTP port.
    pub port: u16,
    // / Direct URL (if declared by the issuer).
    pub url: Option<String>,
    /// Epoch de emisión.
    pub ts: u64,
}

impl Beacon {
    /// Convierte un JSON de beacon en estructura, validando el `kind`.
    pub fn from_json(v: &serde_json::Value) -> Option<Beacon> {
        if v.get("kind").and_then(|k| k.as_str()) != Some(BEACON_KIND) {
            return None;
        }
        let id = v
            .get("id")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let ips = v
            .get("ips")
            .and_then(|x| x.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(|x| x.to_string()))
                    .collect::<Vec<String>>()
            })
            .unwrap_or_default();
        let port = v.get("port").and_then(|p| p.as_u64()).unwrap_or(9090) as u16;
        let url = v.get("url").and_then(|u| u.as_str()).map(|s| s.to_string());
        Some(Beacon {
            id,
            ips,
            port,
            url,
            ts: v.get("ts").and_then(|t| t.as_u64()).unwrap_or(0),
        })
    }
}

/// Escucha beacons durante `timeout` y devuelve el primero visto.
///
/// Pensado para el lado PC/sandbox: `md-lan-listen` o el script de Python.
pub fn listen_beacons(timeout: Duration) -> Option<Beacon> {
    let sock = UdpSocket::bind(("0.0.0.0", BEACON_PORT)).ok()?;
    sock.set_read_timeout(Some(Duration::from_millis(500)))
        .ok()?;
    let deadline = std::time::Instant::now() + timeout;
    let mut buf = [0u8; 4096];
    while std::time::Instant::now() < deadline {
        match sock.recv_from(&mut buf) {
            Ok((n, _from)) => {
                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&buf[..n]) {
                    if let Some(b) = Beacon::from_json(&v) {
                        return Some(b);
                    }
                }
            }
            Err(_) => continue,
        }
    }
    None
}

// / Sends the beacon once to the broadcast address and to those of each
// /interface.  Returns how many packets have been sent.
pub fn send_beacon_once(sock: &UdpSocket, payload: &str) -> usize {
    let mut n = 0;
    let targets = [
        SocketAddr::from((Ipv4Addr::BROADCAST, BEACON_PORT)),
        SocketAddr::from((Ipv4Addr::new(255, 255, 255, 255), BEACON_PORT)),
    ];
    for t in targets {
        if sock.send_to(payload.as_bytes(), t).is_ok() {
            n += 1;
        }
    }
    n
}

// / Starts the beacon emitter in the background.
///
/// * Escribe `state/lan.json` (para el PC y para el canal).
/// * Emite por difusión cada [`BEACON_INTERVAL_S`] segundos.
// /* Does not fail if there is no network: it is best-effort and should not bring down the daemon.
pub fn spawn_beacon(instance_id: String, http_port: u16, state_dir: Option<String>) {
    let _ = std::thread::Builder::new()
        .name("md-beacon".into())
        .spawn(move || {
            let sock = match UdpSocket::bind("0.0.0.0:0") {
                Ok(s) => s,
                Err(_) => return,
            };
            let _ = sock.set_broadcast(true);
            loop {
                let payload = beacon_payload(&instance_id, http_port).to_string();
                let _ = send_beacon_once(&sock, &payload);
                // Local state: the PC can read it if it has access to the disk
                // (or the channel publishes it).
                if let Some(dir) = state_dir.as_deref() {
                    let p = std::path::Path::new(dir).join("lan.json");
                    if let Some(parent) = p.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let _ = std::fs::write(&p, &payload);
                }
                std::thread::sleep(Duration::from_secs(BEACON_INTERVAL_S));
            }
        });
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn el_beacon_no_lleva_ningun_secreto() {
        let p = beacon_payload("inst-1", 9090);
        let texto = p.to_string();
        assert_eq!(p["kind"], json!(BEACON_KIND));
        assert_eq!(p["id"], json!("inst-1"));
        assert_eq!(p["port"], json!(9090));
        for prohibido in ["api_key", "token", "secret", "password", "duckdns_token"] {
            assert!(
                !texto.to_lowercase().contains(prohibido),
                "el beacon no puede llevar '{prohibido}': {texto}"
            );
        }
    }

    # [test]
    fn el_beacon_es_reversible() {
        let p = beacon_payload("inst-2", 3030);
        let b = Beacon::from_json(&p).expect("debe parsear");
        assert_eq!(b.id, "inst-2");
        assert_eq!(b.port, 3030);
        assert!(b.ts > 0);
    }

    # [test]
    fn un_json_ajeno_no_es_un_beacon() {
        assert!(Beacon::from_json(&json!({"kind": "otro", "id": "x"})).is_none());
        assert!(Beacon::from_json(&json!({})).is_none());
    }

    # [test]
    fn el_loopback_no_se_anuncia() {
        for ip in local_ipv4_all() {
            assert_ne!(ip, "127.0.0.1", "no se anuncia el loopback");
            assert!(!ip.starts_with("127."), "no se anuncia loopback v4: {ip}");
        }
    }

    # [test]
    fn la_url_lan_tiene_forma_correcta() {
        assert_eq!(lan_url("192.168.1.124", 9090), "http://192.168.1.124:9090");
    }

    # [test]
    fn el_beacon_es_json_valido() {
        let p = beacon_payload("inst-3", 9090);
        let _: serde_json::Value = serde_json::from_str(&p.to_string()).expect("JSON válido");
    }
}
