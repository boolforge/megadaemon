//! When a session must move to another provider: Fee ONLY.
//!
//! # ORIGEN (puerto directo, MIT)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `treeleaves30760/all-code` | `src/bridge/failover.rs` | `is_quota_refusal` / `retry_hint` / `FallbackPlan` |
//!
//! The attribution is in `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
//! # THAT IS TRANSPLANT (the idea, not the file)
//!
//! 1. NOT every error changes the session. Only a FEE rejection (429, or 402 of
//! "no credits"). A 400/401/403 is up to the user (a bad request,
//! a bad key): if the session were moved, the error would continue in the next
//!    proveedor o se esconderia detras de uno que funciona.
//! 2. A FALL (5xx) does not change the session either: it is usually a temporary failure that
//! the agent's own retry holds, and a downed supplier is not a
//! provider without fee (moving the session would charge another account for something that
//!    resuelve en un minuto).
//! 3. The wait is said by the SUPPLIER when he says it (the reset of the body, the
//!    `retry-after`, las cabeceras de ventana), y si no, un valor por defecto;
//! but NEVER more than one hour: a plan that is restarted in six days will be
//! asks again every hour, so you can see the credits that are
//!    compran mientras tanto.
//! 4. The session returns to the primary as soon as the wait is over.
//!
//! # ADAPTATIONS (because it is not a copy)
//!
//! * `http::StatusCode` -> the numerical status (`u16`): this module does not depend
//!   de ninguna libreria HTTP.
//! * `HeaderMap` -> un mapa de cabeceras (`BTreeMap<String, String>`).
//! * `Instant` / reloj de tokio -> `std::time::Instant`.
//! * The JSON body is read with `serde_json` (which the daemon already has).

use serde_json::Value;
use std::collections::BTreeMap;
use std::time::Duration;

/// The shortest wait when the supplier does not say any.
pub const ESPERA_MINIMA: Duration = Duration::from_secs(5);
/// The longest wait: a plan that restarts in six days is asked every hour.
pub const ESPERA_MAXIMA: Duration = Duration::from_secs(60 * 60);

/// Why was the request rejected?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motivo {
    /// The quota is over (429 or 402 for "no credits").
    Cuota,
    /// The request is incorrect (400): it is from the user.
    PeticionInvalida,
    /// The password or permission (401/403): belongs to the user.
    Credencial,
    /// The provider failed (5xx): a temporary failure, not a quota exhausted.
    Caida,
    /// Cualquier otro estado.
    Desconocido,
}

impl Motivo {
    /// El nombre corto.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cuota => "cuota",
            Self::PeticionInvalida => "peticion invalida",
            Self::Credencial => "credencial",
            Self::Caida => "caida",
            Self::Desconocido => "desconocido",
        }
    }
}

/// Clasifica un estado HTTP.
#[must_use]
pub fn clasifica(estado: u16) -> Motivo {
    match estado {
        429 | 402 => Motivo::Cuota,
        400 => Motivo::PeticionInvalida,
        401 | 403 => Motivo::Credencial,
        500..=599 => Motivo::Caida,
        _ => Motivo::Desconocido,
    }
}

/// If the status is a quota rejection.
#[must_use]
pub fn es_rechazo_de_cuota(estado: u16) -> bool {
    clasifica(estado) == Motivo::Cuota
}

/// If this reason moves the session to another provider.
///
/// ONLY the quota one. Any other reason it stays where it is: moving it would be
/// charge another account for an error that is not a fee.
#[must_use]
pub fn mueve_la_sesion(motivo: Motivo) -> bool {
    motivo == Motivo::Cuota
}

/// If this status moves the session to another provider.
#[must_use]
pub fn este_error_mueve_la_sesion(estado: u16) -> bool {
    mueve_la_sesion(clasifica(estado))
}

/// The wait that the supplier himself names, if he names one.
///
/// Se lee por orden de especificidad: el reset del cuerpo (`resets_in_seconds`),
/// el `retry-after` estandar, y las cabeceras de ventana de OpenAI
/// (`x-ratelimit-reset-*`). La espera se acota a [`ESPERA_MINIMA`, `ESPERA_MAXIMA`].
#[must_use]
pub fn espera_de_rechazo(
    estado: u16,
    cabeceras: &BTreeMap<String, String>,
    cuerpo: &[u8],
    ahora: u64,
) -> Option<Duration> {
    if !es_rechazo_de_cuota(estado) {
        return None;
    }
    let espera = reset_del_cuerpo(cuerpo, ahora)
        .or_else(|| reintento_de_cabecera(cabeceras))
        .or_else(|| reset_de_ventana(cabeceras));
    espera.map(|d| d.clamp(ESPERA_MINIMA, ESPERA_MAXIMA))
}

fn reset_del_cuerpo(cuerpo: &[u8], ahora: u64) -> Option<Duration> {
    if cuerpo.is_empty() {
        return None;
    }
    let valor: Value = serde_json::from_slice(cuerpo).ok()?;
    let segundos = valor.get("resets_in_seconds")?.as_i64()?;
    if segundos < 0 {
        return None;
    }
    let hasta = (ahora as i64).saturating_add(segundos);
    Some(Duration::from_secs((hasta - ahora as i64).max(0) as u64))
}

fn reintento_de_cabecera(cabeceras: &BTreeMap<String, String>) -> Option<Duration> {
    let texto = cabecera(cabeceras, "retry-after")?;
    let segundos: u64 = texto.trim().parse().ok()?;
    Some(Duration::from_secs(segundos))
}

fn reset_de_ventana(cabeceras: &BTreeMap<String, String>) -> Option<Duration> {
    ["x-ratelimit-reset-requests", "x-ratelimit-reset-tokens"]
        .iter()
        .filter_map(|nombre| cabecera(cabeceras, nombre))
        .filter_map(duracion_texto)
        .max()
}

fn cabecera<'a>(cabeceras: &'a BTreeMap<String, String>, nombre: &str) -> Option<&'a str> {
    let minusculas = nombre.to_ascii_lowercase();
    cabeceras
        .iter()
        .find(|(k, _)| k.to_ascii_lowercase() == minusculas)
        .map(|(_, v)| v.trim())
        .filter(|v| !v.is_empty())
}

/// Un texto de duracion al estilo de OpenAI: `1s`, `6m0s`, `1h30m`, `250ms`.
#[must_use]
pub fn duracion_texto(texto: &str) -> Option<Duration> {
    let texto = texto.trim();
    if texto.is_empty() {
        return None;
    }
    let mut total = Duration::ZERO;
    let mut numero = String::new();
    let mut unidad = String::new();
    let mut leido_alguno = false;
    for c in texto.chars() {
        if c.is_ascii_digit() || c == '.' {
            if !unidad.is_empty() {
                total += parte(&numero, &unidad)?;
                numero.clear();
                unidad.clear();
            }
            numero.push(c);
        } else {
            unidad.push(c);
        }
        leido_alguno = true;
    }
    if !leido_alguno {
        return None;
    }
    if !unidad.is_empty() {
        total += parte(&numero, &unidad)?;
    } else if !numero.is_empty() {
        // A loose number is seconds.
        total += Duration::from_secs(numero.parse::<f64>().ok()? as u64);
    } else {
        return None;
    }
    Some(total)
}

fn parte(numero: &str, unidad: &str) -> Option<Duration> {
    let valor: f64 = numero.parse().ok()?;
    let u = unidad.trim();
    let d = if u.is_empty() || u == "s" {
        Duration::from_secs_f64(valor)
    } else if u == "ms" {
        Duration::from_secs_f64(valor / 1000.0)
    } else if u == "m" {
        Duration::from_secs_f64(valor * 60.0)
    } else if u == "h" {
        Duration::from_secs_f64(valor * 3600.0)
    } else {
        return None;
    };
    Some(d)
}

/// The cooling of a supplier: while it is cold, the requests go
/// direct to the substitute without knocking on the doorlimited.
#[derive(Debug, Clone, Default)]
pub struct Enfriamiento {
    hasta: Option<std::time::Instant>,
}

impl Enfriamiento {
    /// Cooling without waiting.
    #[must_use]
    pub fn nuevo() -> Self {
        Self { hasta: None }
    }

    /// Anota que este proveedor esta frio hasta `hasta`.
    pub fn registra(&mut self, hasta: std::time::Instant) {
        self.hasta = Some(hasta);
    }

    /// Write down the rejection and the time you have to wait.
    pub fn registra_con_espera(&mut self, ahora: std::time::Instant, espera: Duration) {
        self.registra(ahora + espera);
    }

    /// If the supplier is still cold.
    #[must_use]
    pub fn es_frio(&self, ahora: std::time::Instant) -> bool {
        match self.hasta {
            Some(hasta) => ahora < hasta,
            None => false,
        }
    }

    /// When it is hot again (if there is no wait, it already is).
    #[must_use]
    pub fn hasta(&self) -> Option<std::time::Instant> {
        self.hasta
    }

    /// If the wait is over: the session returns to the primary.
    #[must_use]
    pub fn ha_vencido(&self, ahora: std::time::Instant) -> bool {
        match self.hasta {
            Some(hasta) => ahora >= hasta,
            None => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn cabeceras(kv: &[(&str, &str)]) -> BTreeMap<String, String> {
        kv.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn solo_el_rechazo_de_cuota_mueve_la_sesion() {
        assert!(es_rechazo_de_cuota(429));
        assert!(es_rechazo_de_cuota(402));
        assert!(!es_rechazo_de_cuota(400));
        assert!(!es_rechazo_de_cuota(401));
        assert!(!es_rechazo_de_cuota(403));
        assert!(!es_rechazo_de_cuota(500));
        assert!(!es_rechazo_de_cuota(503));
        assert!(este_error_mueve_la_sesion(429));
        assert!(!este_error_mueve_la_sesion(503));
        assert_eq!(clasifica(400), Motivo::PeticionInvalida);
        assert_eq!(clasifica(401), Motivo::Credencial);
        assert_eq!(clasifica(500), Motivo::Caida);
        assert_eq!(clasifica(418), Motivo::Desconocido);
    }

    #[test]
    fn la_espera_la_dice_el_proveedor_y_se_acota() {
        let c = cabeceras(&[("retry-after", "120")]);
        assert_eq!(
            espera_de_rechazo(429, &c, b"", 0),
            Some(Duration::from_secs(120))
        );
        // The body rules over the headboard.
        let cuerpo = br#"{"resets_in_seconds": 30}"#;
        assert_eq!(
            espera_de_rechazo(429, &c, cuerpo, 1_000),
            Some(Duration::from_secs(30))
        );
        // Una espera corta se sube al minimo; una larga se baja al maximo.
        let c = cabeceras(&[("retry-after", "1")]);
        assert_eq!(espera_de_rechazo(429, &c, b"", 0), Some(ESPERA_MINIMA));
        let c = cabeceras(&[("retry-after", "999999")]);
        assert_eq!(espera_de_rechazo(429, &c, b"", 0), Some(ESPERA_MAXIMA));
        // An error that is not a quota has no wait to measure.
        assert_eq!(espera_de_rechazo(500, &c, b"", 0), None);
    }

    #[test]
    fn las_cabeceras_de_ventana_se_leen() {
        let c = cabeceras(&[("x-ratelimit-reset-requests", "6m0s")]);
        assert_eq!(
            espera_de_rechazo(429, &c, b"", 0),
            Some(Duration::from_secs(360))
        );
        assert_eq!(duracion_texto("1h30m"), Some(Duration::from_secs(5400)));
        assert_eq!(duracion_texto("250ms"), Some(Duration::from_millis(250)));
        assert_eq!(duracion_texto("45"), Some(Duration::from_secs(45)));
        assert_eq!(duracion_texto(""), None);
        assert_eq!(duracion_texto("abc"), None);
    }

    #[test]
    fn el_enfriamiento_devuelve_la_sesion_al_primario() {
        let mut e = Enfriamiento::nuevo();
        let t0 = Instant::now();
        assert!(!e.es_frio(t0));
        assert!(e.ha_vencido(t0));
        e.registra_con_espera(t0, Duration::from_secs(60));
        assert!(e.es_frio(t0));
        assert!(!e.ha_vencido(t0));
        let t1 = t0 + Duration::from_secs(61);
        assert!(!e.es_frio(t1));
        assert!(e.ha_vencido(t1));
    }
}
