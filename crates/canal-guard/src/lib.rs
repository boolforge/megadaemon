//! `canal-guard` — decide CUÁNDO el móvil puede publicar el estado del canal.
//!
//! MEASURED (2026-12-05): el móvil hacía un commit a `main` cada ~30 min
//! (50 de los últimos 50 commits eran «canal: estado del canal») y un POST a
//! paste.rs cada 5 s. Causas:
//!
//! 1. El payload público lleva `ts = ahora` ⇒ el contenido cambiaba SIEMPRE,
//!    aunque la URL del túnel no hubiera cambiado ⇒ cada PUT era un commit.
//! 2. El estado «ya publicado» vivía sólo en memoria ⇒ cada reinicio del
//!    supervisor o del daemon volvía a publicar.
//! 3. El bucle del túnel llamaba a publicar cada 5 s y `publish()` hacía un
//!    POST a paste.rs en cada vuelta.
//! 4. Ante un fallo se reintentaba en bucle, sin esperar.
//!
//! Este crate responde a esas cuatro cosas con funciones puras y probadas.

use serde_json::{json, Value};

/// Si la URL del túnel CAMBIÓ: al menos 5 min entre commits (el sandbox
/// necesita enterarse, pero no a cada reinicio del túnel).
pub const INTERVALO_CAMBIO_S: u64 = 300;
/// Si NO cambió la URL: como mucho un commit cada hora.
pub const INTERVALO_MINIMO_S: u64 = 3600;
/// Tope del backoff tras un fallo de la API de GitHub.
pub const BACKOFF_MAX_S: u64 = 3600;
/// Un paste más viejo que esto se renueva aunque la URL no cambie
/// (los pastes caducan; el de paste.rs dura unas horas).
pub const PASTE_CADUCA_S: u64 = 5 * 3600;

/// Campos que cuentan para decidir si el canal ha cambiado.
/// `ts` NO cuenta: es el instante de la publicación, no un cambio de estado.
pub const CAMPOS_FIRMA: [&str; 4] = ["quick", "duckdns", "canonical", "credenciales"];

/// Firma canónica del estado publicable. Dos estados con la misma firma son
/// el mismo canal aunque su `ts` sea distinto.
pub fn firma(estado: &Value) -> String {
    let mut m = serde_json::Map::new();
    for campo in CAMPOS_FIRMA {
        m.insert(
            campo.to_string(),
            estado.get(campo).cloned().unwrap_or(Value::Null),
        );
    }
    // serde_json::Map es un BTreeMap (sin `preserve_order`): la salida es
    // determinista, así que la misma entrada siempre da la misma firma.
    Value::Object(m).to_string()
}

/// Lo último que se confirmó en el repo, persistido en disco.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registro {
    /// Firma del estado que quedó en el repo.
    pub firma: String,
    /// URL del túnel que quedó en el repo.
    pub quick: String,
    /// Instante (Unix, s) del último commit confirmado.
    pub ultimo_commit: u64,
    /// Fallos seguidos de la API (para el backoff).
    pub fallos: u32,
    /// No volver a intentarlo antes de este instante (Unix, s).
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

    /// Lee el registro. Un fichero corrupto NO es un error: devuelve `None`
    /// y el llamador empieza de cero (lo peor que pasa es un commit extra).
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

/// Qué hacer con la publicación en el repo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// El repo ya tiene este estado: NO hay commit.
    SinCambios,
    /// Hay cambio, pero toca esperar hasta `hasta` (Unix, s).
    Esperar { hasta: u64 },
    /// Hay cambio y se puede publicar ahora.
    Publicar,
}

fn quick_de(estado: &Value) -> &str {
    estado.get("quick").and_then(Value::as_str).unwrap_or("")
}

/// Decide si publicar. `remota` es la firma de lo que hay HOY en el repo
/// (`None` si no se pudo leer: entonces se decide con el registro).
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

/// Registro tras un commit confirmado.
pub fn tras_publicar(local: &Value, ahora: u64) -> Registro {
    Registro {
        firma: firma(local),
        quick: quick_de(local).to_string(),
        ultimo_commit: ahora,
        fallos: 0,
        proximo_intento: 0,
    }
}

/// Registro tras un fallo: backoff exponencial 60 s, 120 s, 240 s… tope 1 h.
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

/// ¿Hace falta publicar en paste.rs? Sólo si la URL cambió respecto al último
/// paste, si no hay paste, o si el paste está caducado.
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

#[cfg(test)]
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

    #[test]
    fn la_firma_ignora_el_ts() {
        let a = estado("https://a.trycloudflare.com", "2026-12-05T10:00:00Z");
        let b = estado("https://a.trycloudflare.com", "2026-12-05T11:30:00Z");
        assert_eq!(firma(&a), firma(&b));
    }

    #[test]
    fn la_firma_cambia_con_la_url() {
        let a = estado("https://a.trycloudflare.com", "t");
        let b = estado("https://b.trycloudflare.com", "t");
        assert_ne!(firma(&a), firma(&b));
    }

    #[test]
    fn la_firma_es_determinista_aunque_cambie_el_orden_de_claves() {
        let a = json!({"quick": "u", "duckdns": "d"});
        let b = json!({"duckdns": "d", "quick": "u"});
        assert_eq!(firma(&a), firma(&b));
    }

    #[test]
    fn si_el_repo_ya_tiene_el_estado_no_hay_commit() {
        let local = estado("https://a.trycloudflare.com", "t");
        let remota = firma(&local);
        assert_eq!(
            decidir(Some(&remota), &local, None, 1_000_000),
            Decision::SinCambios
        );
    }

    #[test]
    fn sin_registro_y_con_cambio_se_publica() {
        let local = estado("https://a.trycloudflare.com", "t");
        assert_eq!(
            decidir(Some("otra"), &local, None, 1_000_000),
            Decision::Publicar
        );
    }

    #[test]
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

    #[test]
    fn sin_cambio_de_url_espera_una_hora() {
        let local = estado("https://a.trycloudflare.com", "t");
        let reg = tras_publicar(&local, 1_000_000);
        // Algo que no es la URL (p.ej. credenciales) cambió:
        let mut otro = local.clone();
        otro["credenciales"] = json!({"drive": "revocada"});
        assert_eq!(
            decidir(Some("otra"), &otro, Some(&reg), 1_000_000 + 600),
            Decision::Esperar {
                hasta: 1_000_000 + INTERVALO_MINIMO_S
            }
        );
    }

    #[test]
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

    #[test]
    fn mientras_dura_el_backoff_no_se_intenta() {
        let local = estado("https://b.trycloudflare.com", "t");
        let r = tras_fallo(None, &local, 1_000);
        assert_eq!(
            decidir(Some("otra"), &local, Some(&r), 1_030),
            Decision::Esperar { hasta: 1_060 }
        );
    }

    #[test]
    fn el_registro_sobrevive_a_json() {
        let local = estado("https://a.trycloudflare.com", "t");
        let r = tras_publicar(&local, 42);
        let vuelta = Registro::desde_json(&r.a_json()).unwrap();
        assert_eq!(r, vuelta);
    }

    #[test]
    fn un_registro_corrupto_no_rompe_nada() {
        assert!(Registro::desde_json(&json!({"basura": 1})).is_none());
        assert!(Registro::desde_json(&json!("no es un objeto")).is_none());
    }

    #[test]
    fn paste_solo_si_hace_falta() {
        let u = "https://a.trycloudflare.com";
        // Sin paste previo: sí.
        assert!(necesita_paste(u, "", "", 0, 100));
        // Paste vigente y misma URL: NO (el caso de cada 5 s).
        assert!(!necesita_paste(u, u, "https://paste.rs/x", 100, 200));
        // La URL cambió: sí.
        assert!(necesita_paste(
            "https://b.trycloudflare.com",
            u,
            "https://paste.rs/x",
            100,
            200
        ));
        // Paste caducado: sí.
        assert!(necesita_paste(
            u,
            u,
            "https://paste.rs/x",
            0,
            PASTE_CADUCA_S + 1
        ));
        // Sin URL viva no hay nada que publicar.
        assert!(!necesita_paste("", u, "https://paste.rs/x", 100, 200));
    }
}
