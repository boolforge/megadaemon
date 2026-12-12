//! `doctor` — **why do I not get MegaDaemon from my PC**?
//!
//! WHY THIS MODULE EXISTS
//! -----------------------
//! When the user says "it does not work for me", the responsible swarm resets
//! the mobile, but the problem is usually in the **PC**: the relay is down, the
//! domain does not resolve, the mobile is not on the LAN or the mobile does not
//! find its own key (a 403 is **not** "the key expired").
//!
//! This module says, in one pass, **what** is broken and **what exact command**
//! fixes it.
//!
//! IT IS READ ONLY
//! ----------------
//! It does not write anything, it does not restart anything and it does not
//! print a secret (of the key, only its fingerprint).
//!
//! THE EXIT CODE
//! ------------
//! `0` when everything is fine, `1` when something is broken, `2` on a
//! wrong usage.

use super::canal::{get, resuelve, resuelve_por_doh};
use super::Informe;

/// The default domain of the swarm.
pub const DOMINIO_POR_DEFECTO: &str = "mdtmfnc.duckdns.org";

/// The default IP of the mobile on the LAN.
pub const IP_MOVIL_POR_DEFECTO: &str = "192.168.1.124";

/// The default port of the mobile on the LAN.
pub const PUERTO_MOVIL_POR_DEFECTO: u16 = 3000;

/// The default timeout of the probes (seconds).
pub const TIMEOUT_POR_DEFECTO: u64 = 6;

/// The configuration of the diagnosis.
#[derive(Debug, Clone)]
pub struct Opciones {
    /// The domain that the relay publishes.
    pub dominio: String,
    /// The IP of the mobile on the LAN.
    pub telefono: String,
    /// The port of the mobile on the LAN.
    pub puerto_movil: u16,
    /// The timeout of the probes (seconds).
    pub timeout_s: u64,
}

impl Default for Opciones {
    fn default() -> Opciones {
        Opciones {
            dominio: DOMINIO_POR_DEFECTO.to_string(),
            telefono: IP_MOVIL_POR_DEFECTO.to_string(),
            puerto_movil: PUERTO_MOVIL_POR_DEFECTO,
            timeout_s: TIMEOUT_POR_DEFECTO,
        }
    }
}

/// The diagnosis of the local installation.
pub fn diagnosticar(opts: &Opciones) -> Informe {
    let mut i = Informe::nuevo();

    // --- 1) the DNS ----------------------------------------------------------
    let ip = resuelve(&opts.dominio).or_else(|| resuelve_por_doh(&opts.dominio, opts.timeout_s));
    if ip.is_some() {
        i.pasa("dns", format!("{} resuelve", opts.dominio));
    } else {
        i.falla(
            "dns",
            format!(
                "el dominio no resuelve: el RELAY del PC publica el A record de DuckDNS. En el PC: sudo ./deploy/relay-pc.sh --instalar"
            ),
        );
    }

    // --- 2) the relay listens on 80/443 ---------------------------------------
    let (code80, _) = get(&format!("http://{}/", opts.dominio), opts.timeout_s);
    let (code443, _) = get(&format!("https://{}/", opts.dominio), opts.timeout_s);
    if code80 == 0 && code443 == 0 {
        i.falla(
            "relay",
            "el relay del PC esta CAIDO (80 y 443 sin respuesta). En el PC: sudo ./deploy/relay-pc.sh --instalar (o --diagnostico para ver por que)",
        );
    } else {
        i.pasa("relay", format!("http={code80}  https={code443}"));
    }

    // --- 3) the daemon -------------------------------------------------------
    let (codigo, cuerpo) = get(
        &format!("https://{}/api/status", opts.dominio),
        opts.timeout_s,
    );
    match codigo {
        200 => i.pasa(
            "daemon",
            "GET /api/status -> 200 (el daemon vive y la credencial vale)",
        ),
        530 => i.falla(
            "daemon",
            "530 = el relay/vpn esta VIVO pero el ORIGEN (movil) esta caido => reinicia el movil (o 'sudo ./deploy/relay-pc.sh --diagnostico')",
        ),
        403 => {
            let razon = campo_json(&cuerpo, "reason");
            let huella = campo_json(&cuerpo, "sent_key_fp");
            let rotado = campo_json(&cuerpo, "key_rotated_at");
            if razon.is_empty() {
                i.falla(
                    "daemon",
                    "403 SIN JSON del daemon => no es el daemon: es un proxy/relay que corta (runbook §5). Revisa: sudo ./deploy/relay-pc.sh --diagnostico",
                );
            } else if razon.contains("no tiene ninguna key configurada") {
                i.falla(
                    "daemon",
                    format!(
                        "el daemon NO tiene key (NO es key caducada): su state_dir esta vacio (state_dir={}). Copia el fichero a su state_dir (sin reiniciar) => deploy/phone_finalize.sh (paso 0). sent_key_fp={huella}",
                        campo_json(&cuerpo, "state_dir")
                    ),
                );
            } else {
                i.falla(
                    "daemon",
                    format!(
                        "la credencial no coincide con la vigente (key rotada). Copia la vigente al state_dir del daemon y publica SOLO su sha16 (nunca la key). reason={razon} sent_key_fp={huella} key_rotated_at={rotado}",
                    ),
                );
            }
        }
        401 => i.falla(
            "daemon",
            "401 = la ruta pide TOKEN DE SESION, no API key: abre la UI en el movil, no desde el PC (runbook §5)",
        ),
        0 => i.falla(
            "daemon",
            "000 = no hay ruta: no resuelve o el relay no escucha. Mira el DNS y el relay (pasos anteriores)",
        ),
        c => i.falla(
            "daemon",
            format!(
                "codigo inesperado ({c}): mira la respuesta cruda con 'curl -s -i https://{}/api/status'",
                opts.dominio
            ),
        ),
    }

    // --- 4) the canonical ------------------------------------------------------
    let (code_canal, _) = get(
        &format!("https://{}/channel.json", opts.dominio),
        opts.timeout_s,
    );
    if code_canal == 200 {
        i.pasa("canal", "el canonico /channel.json responde 200");
    } else {
        i.falla(
            "canal",
            format!(
                "el canonico /channel.json no responde 200 (code={code_canal}): el proxy no tiene el upstream (el movil) o la ruta esta mal. Revisa: sudo ./deploy/relay-pc.sh --diagnostico"
            ),
        );
    }

    // --- 5) the mobile on the LAN ----------------------------------------------
    let url = format!("http://{}:{}/health", opts.telefono, opts.puerto_movil);
    let (code_movil, _) = get(&url, opts.timeout_s);
    if code_movil == 200 {
        i.pasa(
            "movil_lan",
            format!("{}:{} -> 200", opts.telefono, opts.puerto_movil),
        );
    } else {
        i.falla(
            "movil_lan",
            format!(
                "el movil no responde en {}:{}/health (code={code_movil}): esta en otra red o cambio de IP por DHCP. El beacon LAN lo publica: tools/phone_url.py; o fija MEGADAEMON_PHONE_IP",
                opts.telefono, opts.puerto_movil
            ),
        );
    }

    i
}

/// A field of a JSON body (empty when the body is not a JSON).
pub fn campo_json(cuerpo: &str, campo: &str) -> String {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(cuerpo) else {
        return String::new();
    };
    v.get(campo)
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_campo_de_un_json_se_lee() {
        let cuerpo = r#"{"reason":"no tiene ninguna key configurada","sent_key_fp":"abc"}"#;
        assert_eq!(
            campo_json(cuerpo, "reason"),
            "no tiene ninguna key configurada"
        );
        assert_eq!(campo_json(cuerpo, "sent_key_fp"), "abc");
        assert_eq!(campo_json(cuerpo, "no_existe"), "");
    }

    #[test]
    fn un_cuerpo_que_no_es_json_no_rompe() {
        assert_eq!(campo_json("esto no es json", "reason"), "");
        assert_eq!(campo_json("", "reason"), "");
    }

    #[test]
    fn el_uso_por_defecto_es_el_del_swarm() {
        let o = Opciones::default();
        assert_eq!(o.dominio, DOMINIO_POR_DEFECTO);
        assert_eq!(o.puerto_movil, PUERTO_MOVIL_POR_DEFECTO);
    }
}
