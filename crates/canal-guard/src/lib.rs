//! `canal-guard` — decides WHEN the phone may publish the channel state.
//!
//! MEASURED (2026-12-05): the phone was committing to `main` every ~30 min
// ! (50 of the last 50 commits were "channel: channel status") and POSTing to
// ! paste.rs every 5 s. The causes were:
//!
//! 1. The public payload carries `ts = now`, so the content ALWAYS changed
// !    even when the tunnel URL had not changed: every PUT was a commit.
// ! 2. The "already published" state lived in memory only, so every restart
// !    of the supervisor or of the daemon published again.
//! 3. The tunnel loop called publish every 5 s and `publish()` did a
// !    POST to paste.rs on every turn.
//! 4. On failure it retried in a loop, without waiting.
//!
// ! This crate answers those four things with pure, tested functions.

use serde_json::{json, Value};

// / If the tunnel URL CHANGED: at least 5 min between commits (the sandbox
// / needs to know, but not on every tunnel restart).
pub const INTERVALO_CAMBIO_S: u64 = 300;
// / If the URL did NOT change: at most one commit per hour.
pub const INTERVALO_MINIMO_S: u64 = 3600;
// / Cap of the backoff after a failure of the GitHub API.
pub const BACKOFF_MAX_S: u64 = 3600;
// / A paste older than this is renewed even if the URL did not change
// / (pastes expire; the paste.rs one lasts a few hours).
pub const PASTE_CADUCA_S: u64 = 5 * 3600;

// / The fields that count when deciding whether the channel changed.
/// `ts` does NOT count: it is the instant of the publication, not a change
// / of state.
pub const CAMPOS_FIRMA: [&str; 4] = ["quick", "duckdns", "canonical", "credenciales"];

// / Canonical signature of the publishable state. Two states with the same
/// signature are the same channel even if their `ts` differs.
pub fn firma(estado: &Value) -> String {
    let mut m = serde_json::Map::new();
    for campo in CAMPOS_FIRMA {
        m.insert(
            campo.to_string(),
            estado.get(campo).cloned().unwrap_or(Value::Null),
        );
    }
    // serde_json::Map is a BTreeMap (without `preserve_order`): the output
    // is deterministic, so the same input always gives the same signature.
    Value::Object(m).to_string()
}

// / What was last confirmed in the repo, persisted on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registro {
    // / Signature of the state that ended up in the repo.
    pub firma: String,
    // / Tunnel URL that ended up in the repo.
    pub quick: String,
    // / Instant (Unix, s) of the last confirmed commit.
    pub ultimo_commit: u64,
    // / Consecutive API failures (for the backoff).
    pub fallos: u32,
    // / Do not try again before this instant (Unix, s).
    pub proximo_intento: u64,
}

impl Registro {
    pub fn a_json(&self) -> Value {
        json!({
            "firma": self.firma,
            "quick": self.quick,
            "ultimo_commit": self.ultimo_commit,
            "fallos": self.fallos,
            "proximo_intento": self.proximo_intento,
        })
    }

    /// Reads the record. A corrupt file is NOT an error: it returns `None`
    // / and the caller starts from zero (the worst case is one extra commit).
    pub fn desde_json(v: &Value) -> Option<Registro> {
        Some(Registro {
            firma: v.get("firma")?.as_str()?.to_string(),
            quick: v.get("quick")?.as_str()?.to_string(),
            ultimo_commit: v.get("ultimo_commit")?.as_u64()?,
            fallos: v.get("fallos").and_then(Value::as_u64).unwrap_or(0) as u32,
            proximo_intento: v
                .get("proximo_intento")
                .and_then(Value::as_u64)
                .unwrap_or(0),
        })
    }
}

// / What to do with the publication in the repo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    // / The repo already has this state: NO commit.
    SinCambios,
    /// There is a change, but it is not time yet: wait until `hasta`
    /// (Unix, s).
    Esperar { hasta: u64 },
    // / There is a change and it can be published now.
    Publicar,
}

fn quick_de(estado: &Value) -> &str {
    estado.get("quick").and_then(Value::as_str).unwrap_or("")
}

/// Decides whether to publish. `remota` is the signature of what is in the
/// repo TODAY (`None` if it could not be read: the record decides then).
pub fn decidir(
    remota: Option<&str>,
    local: &Value,
    registro: Option<&Registro>,
    ahora: u64,
) -> Decision {
    let local_firma = firma(local);
    if remota == Some(local_firma.as_str()) {
        return Decision::SinCambios;
    }
    if let Some(r) = registro {
        if ahora < r.proximo_intento {
            return Decision::Esperar {
                hasta: r.proximo_intento,
            };
        }
        let url_nueva = quick_de(local) != r.quick;
        let minimo = if url_nueva {
            INTERVALO_CAMBIO_S
        } else {
            INTERVALO_MINIMO_S
        };
        let proximo = r.ultimo_commit.saturating_add(minimo);
        if ahora < proximo {
            return Decision::Esperar { hasta: proximo };
        }
    }
    Decision::Publicar
}

// / Record after a confirmed commit.
pub fn tras_publicar(local: &Value, ahora: u64) -> Registro {
    Registro {
        firma: firma(local),
        quick: quick_de(local).to_string(),
        ultimo_commit: ahora,
        fallos: 0,
        proximo_intento: 0,
    }
}

// / Record after a failure: exponential backoff 60 s, 120 s, 240 s... capped
/// at 1 h.
pub fn tras_fallo(anterior: Option<&Registro>, local: &Value, ahora: u64) -> Registro {
    let fallos = anterior.map(|r| r.fallos).unwrap_or(0).saturating_add(1);
    let exponente = (fallos - 1).min(6);
    let espera = (60u64 << exponente).min(BACKOFF_MAX_S);
    Registro {
        firma: anterior.map(|r| r.firma.clone()).unwrap_or_default(),
        quick: anterior
            .map(|r| r.quick.clone())
            .unwrap_or_else(|| quick_de(local).to_string()),
        ultimo_commit: anterior.map(|r| r.ultimo_commit).unwrap_or(0),
        fallos,
        proximo_intento: ahora.saturating_add(espera),
    }
}

// / Is a paste to paste.rs needed? Only if the URL changed with respect to
// / the last paste, if there is no paste, or if the paste expired.
pub fn necesita_paste(
    quick_actual: &str,
    quick_del_paste: &str,
    paste_actual: &str,
    ts_paste: u64,
    ahora: u64,
) -> bool {
    if paste_actual.trim().is_empty() {
        return true;
    }
    if quick_actual.trim().is_empty() {
        return false;
    }
    if quick_actual != quick_del_paste {
        return true;
    }
    ahora.saturating_sub(ts_paste) > PASTE_CADUCA_S
}

# [cfg(test)]
mod tests {
    use super::*;

    fn estado(quick: &str, ts: &str) -> Value {
        json!({
            "quick": quick,
            "duckdns": "https://mdtmfnc.duckdns.org",
            "canonical": "https://mdtmfnc.duckdns.org/channel.json",
            "credenciales": {"drive": "ok"},
            "ts": ts,
        })
    }

    # [test]
    fn la_firma_ignora_el_ts() {
        let a = estado("https://a.trycloudflare.com", "2026-12-05T10:00:00Z");
        let b = estado("https://a.trycloudflare.com", "2026-12-05T11:30:00Z");
        assert_eq!(firma(&a), firma(&b));
    }

    # [test]
    fn la_firma_cambia_con_la_url() {
        let a = estado("https://a.trycloudflare.com", "t");
        let b = estado("https://b.trycloudflare.com", "t");
        assert_ne!(firma(&a), firma(&b));
    }

    # [test]
    fn la_firma_es_determinista_aunque_cambie_el_orden_de_claves() {
        let a = json!({"quick": "u", "duckdns": "d"});
        let b = json!({"duckdns": "d", "quick": "u"});
        assert_eq!(firma(&a), firma(&b));
    }

    # [test]
    fn si_el_repo_ya_tiene_el_estado_no_hay_commit() {
        let local = estado("https://a.trycloudflare.com", "t");
        let remota = firma(&local);
        assert_eq!(
            decidir(Some(&remota), &local, None, 1_000_000),
            Decision::SinCambios
        );
    }

    # [test]
    fn sin_registro_y_con_cambio_se_publica() {
        let local = estado("https://a.trycloudflare.com", "t");
        assert_eq!(
            decidir(Some("otra"), &local, None, 1_000_000),
            Decision::Publicar
        );
    }

    # [test]
    fn un_cambio_de_url_espera_los_5_minutos_minimos() {
        let viejo = estado("https://a.trycloudflare.com", "t");
        let nuevo = estado("https://b.trycloudflare.com", "t");
        let reg = tras_publicar(&viejo, 1_000_000);
        assert_eq!(
            decidir(Some("otra"), &nuevo, Some(&reg), 1_000_000 + 60),
            Decision::Esperar {
                hasta: 1_000_000 + INTERVALO_CAMBIO_S
            }
        );
        assert_eq!(
            decidir(
                Some("otra"),
                &nuevo,
                Some(&reg),
                1_000_000 + INTERVALO_CAMBIO_S
            ),
            Decision::Publicar
        );
    }

    # [test]
    fn sin_cambio_de_url_espera_una_hora() {
        let local = estado("https://a.trycloudflare.com", "t");
        let reg = tras_publicar(&local, 1_000_000);
        // Something that is not the URL (e.g. the credentials) changed:
        let mut otro = local.clone();
        otro["credenciales"] = json!({"drive": "revoked"});
        assert_eq!(
            decidir(Some("otra"), &otro, Some(&reg), 1_000_000 + 600),
            Decision::Esperar {
                hasta: 1_000_000 + INTERVALO_MINIMO_S
            }
        );
    }

    # [test]
    fn el_backoff_crece_y_se_corta_al_tope() {
        let local = estado("https://a.trycloudflare.com", "t");
        let r1 = tras_fallo(None, &local, 1_000);
        assert_eq!(r1.fallos, 1);
        assert_eq!(r1.proximo_intento, 1_000 + 60);
        let r2 = tras_fallo(Some(&r1), &local, 1_000);
        assert_eq!(r2.proximo_intento, 1_000 + 120);
        let mut r = r2;
        for _ in 0..20 {
            r = tras_fallo(Some(&r), &local, 1_000);
        }
        assert_eq!(r.proximo_intento, 1_000 + BACKOFF_MAX_S);
    }

    # [test]
    fn mientras_dura_el_backoff_no_se_intenta() {
        let local = estado("https://b.trycloudflare.com", "t");
        let r = tras_fallo(None, &local, 1_000);
        assert_eq!(
            decidir(Some("otra"), &local, Some(&r), 1_030),
            Decision::Esperar { hasta: 1_060 }
        );
    }

    # [test]
    fn el_registro_sobrevive_a_json() {
        let local = estado("https://a.trycloudflare.com", "t");
        let r = tras_publicar(&local, 42);
        let vuelta = Registro::desde_json(&r.a_json()).unwrap();
        assert_eq!(r, vuelta);
    }

    # [test]
    fn un_registro_corrupto_no_rompe_nada() {
        assert!(Registro::desde_json(&json!({"basura": 1})).is_none());
        assert!(Registro::desde_json(&json!("not an object")).is_none());
    }

    # [test]
    fn paste_solo_si_hace_falta() {
        let u = "https://a.trycloudflare.com";
        // No previous paste: yes.
        assert!(necesita_paste(u, "", "", 0, 100));
        // Current paste and same URL: NO (the every-5-s case).
        assert!(!necesita_paste(u, u, "https://paste.rs/x", 100, 200));
        // The URL changed: yes.
        assert!(necesita_paste(
            "https://b.trycloudflare.com",
            u,
            "https://paste.rs/x",
            100,
            200
        ));
        // Expired paste: yes.
        assert!(necesita_paste(
            u,
            u,
            "https://paste.rs/x",
            0,
            PASTE_CADUCA_S + 1
        ));
        // No live URL means nothing to publish.
        assert!(!necesita_paste("", u, "https://paste.rs/x", 100, 200));
    }
}
