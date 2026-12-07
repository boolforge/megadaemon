//! `canal` — the verification of the **channel** of the swarm.
//!
//! WHY THIS MODULE EXISTS
//! -----------------------
//! After the three steps (tunnel on the phone, new release, relay + 443 on the
//! router) the canonical has to be confirmed **and** it has to bring the live
//! URL of the tunnel.  Before, that was four commands and a human eye.
//!
//! WHAT IT CHECKS (read only)
//! --------------------------
//! 1. the **DNS** of the domain (the A record);
//! 2. the **canonical** over HTTPS (`/channel.json` answers 200);
//! 3. the **payload** is a JSON with the fields `quick`, `duckdns` and `ts`;
//! 4. the payload **brings** `quick` (the mobile published its tunnel);
//! 5. the announced tunnel **answers** (401/403 count as alive: the daemon is
//!    asking for its credential).
//!
//! IT WRITES NOTHING
//! ---------------
//! It does not publish anything, it does not touch the mobile and it does not
//! print a secret.
//!
//! THE EXIT CODE
//! ------------
//! `0` when everything passed, `1` when something failed.  **Never** `0` with a
//! failure (the `rc=0` lie).

use std::time::Duration;

use super::Informe;

/// The default domain of the swarm.
pub const DOMINIO_POR_DEFECTO: &str = "mdtmfnc.duckdns.org";

/// The default timeout of the probes (seconds).
pub const TIMEOUT_POR_DEFECTO: u64 = 10;

/// Where the channel is looked for.
#[derive(Debug, Clone)]
pub struct Canal {
    /// The domain (the one the relay publishes).
    pub dominio: String,
    /// The canonical URL (what the swarm reads).
    pub canonico: String,
}

impl Canal {
    /// The channel of the default domain.
    pub fn por_defecto() -> Canal {
        Canal::con_dominio(DOMINIO_POR_DEFECTO)
    }

    /// The channel of a domain.
    pub fn con_dominio(dominio: &str) -> Canal {
        Canal {
            dominio: dominio.to_string(),
            canonico: format!("https://{dominio}/channel.json"),
        }
    }
}

/// An HTTP agent with bounded times (no infinite waits).
fn agente(timeout_s: u64) -> ureq::Agent {
    let cfg = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout_s)))
        .timeout_connect(Some(Duration::from_secs(timeout_s)))
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(cfg)
}

/// A raw GET: the code and the body (the body is capped).
pub fn get(url: &str, timeout_s: u64) -> (u16, String) {
    let agente = agente(timeout_s);
    match agente.get(url).call() {
        Ok(resp) => {
            let codigo = resp.status().as_u16();
            let cuerpo = resp.into_body().read_to_string().unwrap_or_default();
            (codigo, cuerpo)
        }
        Err(_) => (0, String::new()),
    }
}

/// The IP of a name (the system resolver).
pub fn resuelve(dominio: &str) -> Option<String> {
    use std::net::ToSocketAddrs;
    let addrs = (dominio, 443).to_socket_addrs().ok()?;
    addrs.into_iter().next().map(|a| a.ip().to_string())
}

/// The IP of a name through DoH (when there is no `dig` nor `getent`).
///
/// MEASURED (2026-11-21): the sandbox has neither, and both resolvers
/// (Google and Cloudflare) answer.
pub fn resuelve_por_doh(dominio: &str, timeout_s: u64) -> Option<String> {
    for base in [
        "https://dns.google/resolve",
        "https://cloudflare-dns.com/dns-query",
    ] {
        let url = format!("{base}?name={dominio}&type=A");
        let (codigo, cuerpo) = get(&url, timeout_s);
        if codigo != 200 || cuerpo.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&cuerpo) else {
            continue;
        };
        if let Some(respuestas) = v.get("Answer").and_then(|a| a.as_array()) {
            for r in respuestas {
                if r.get("type").and_then(|t| t.as_u64()) == Some(1) {
                    if let Some(ip) = r.get("data").and_then(|d| d.as_str()) {
                        return Some(ip.to_string());
                    }
                }
            }
        }
    }
    None
}

/// Verifies the channel of the swarm.
pub fn comprobar(canal: &Canal, timeout_s: u64) -> Informe {
    let mut i = Informe::nuevo();

    // --- 1) the DNS ---------------------------------------------------------
    let ip = resuelve(&canal.dominio).or_else(|| resuelve_por_doh(&canal.dominio, timeout_s));
    match ip {
        Some(ip) => i.pasa("dns", format!("{} -> {ip}", canal.dominio)),
        None => i.falla(
            "dns",
            format!(
                "{} NO resuelve (¿arranco el relay? ¿se publico el A record?)",
                canal.dominio
            ),
        ),
    }

    // --- 2) the canonical over HTTPS -----------------------------------------
    let (codigo, cuerpo) = get(&canal.canonico, timeout_s);
    match codigo {
        200 => i.pasa("canonico", format!("HTTP 200 ({})", canal.canonico)),
        0 => i.falla(
            "canonico",
            "sin respuesta (000): no resuelve o no hay ruta; el relay no esta arriba",
        ),
        c => i.falla("canonico", format!("HTTP {c}")),
    }

    // --- 3) the payload ------------------------------------------------------
    let mut quick = String::new();
    let mut duckdns = String::new();
    match serde_json::from_str::<serde_json::Value>(&cuerpo) {
        Ok(v) if v.is_object() => {
            quick = v
                .get("quick")
                .and_then(|q| q.as_str())
                .unwrap_or("")
                .to_string();
            duckdns = v
                .get("duckdns")
                .and_then(|q| q.as_str())
                .unwrap_or("")
                .to_string();
            let ts = v
                .get("ts")
                .and_then(|q| q.as_str())
                .unwrap_or("")
                .to_string();
            i.pasa("payload", format!("legible (ts={ts})"));
        }
        _ => i.falla("payload", "el payload no es un JSON con campos"),
    }

    // --- 4) the quick (the tunnel of the mobile) ------------------------------
    if quick.is_empty() {
        i.falla(
            "quick",
            "el payload NO trae 'quick' => el movil no ha publicado el tunel",
        );
    } else {
        i.pasa("quick", format!("quick presente: {quick}"));

        // --- 5) the announced tunnel answers --------------------------------
        let url = format!("{}/mcp", quick.trim_end_matches('/'));
        let (codigo, _) = get(&url, timeout_s);
        match codigo {
            0 => i.falla("tunel", format!("el tunel '{quick}' no responde (000)")),
            401 | 403 => i.pasa(
                "tunel",
                format!("el tunel '{quick}' responde ({codigo} = el daemon exige credencial)"),
            ),
            c => i.pasa("tunel", format!("el tunel '{quick}' responde ({c})")),
        }
    }

    // --- the duckdns (informative) ---------------------------------------------
    if duckdns.is_empty() {
        i.sin_datos(
            "duckdns",
            "sin 'duckdns' en el payload (normal si el canonico es el relay)",
        );
    } else {
        i.pasa("duckdns", format!("duckdns presente: {duckdns}"));
    }

    i
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_canal_por_defecto_apunta_al_canonico() {
        let c = Canal::por_defecto();
        assert_eq!(c.dominio, DOMINIO_POR_DEFECTO);
        assert_eq!(
            c.canonico,
            format!("https://{}/channel.json", DOMINIO_POR_DEFECTO)
        );
    }

    #[test]
    fn un_dominio_propio_cambia_el_canonico() {
        let c = Canal::con_dominio("otro.duckdns.org");
        assert_eq!(c.canonico, "https://otro.duckdns.org/channel.json");
    }

    #[test]
    fn un_get_sobre_una_url_inexistente_da_cero_y_no_un_codigo_falso() {
        let (codigo, _) = get("http://127.0.0.1:1/nada", 2);
        assert_eq!(codigo, 0, "no route is 000, never a fake 200");
    }
}
