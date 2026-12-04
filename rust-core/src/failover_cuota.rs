//! Cuando una sesion debe mudarse a otro proveedor: SOLO por cuota.
//!
//! # ORIGEN (puerto directo, MIT)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `treeleaves30760/all-code` | `src/bridge/failover.rs` | `is_quota_refusal` / `retry_hint` / `FallbackPlan` |
//!
//! La atribucion esta en `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
//! # QUE SE TRASPLANTA (la idea, no el fichero)
//!
//! 1. NO todo error muda la sesion. Solo un rechazo de CUOTA (429, o el 402 de
//!    "sin creditos"). Un 400/401/403 es cosa del usuario (una peticion mala,
//!    una clave mala): si se mudase la sesion, el error seguiria en el siguiente
//!    proveedor o se esconderia detras de uno que funciona.
//! 2. Una CAIDA (5xx) tampoco muda la sesion: suele ser un fallo pasajero que
//!    el reintento del propio agente aguanta, y un proveedor caido no es un
//!    proveedor sin cuota (mudar la sesion cobraria a otra cuenta algo que se
//!    resuelve en un minuto).
//! 3. La espera la dice el PROVEEDOR cuando la dice (el reset del cuerpo, el
//!    `retry-after`, las cabeceras de ventana), y si no, un valor por defecto;
//!    pero NUNCA mas alla de una hora: un plan que se reinicia en seis dias se
//!    vuelve a preguntar cada hora, asi se ven antes los creditos que se
//!    compran mientras tanto.
//! 4. La sesion vuelve al primario en cuanto se acaba la espera.
//!
//! # ADAPTACIONES (por que no es una copia)
//!
//! * `http::StatusCode` -> el estado numerico (`u16`): este modulo no depende
//!   de ninguna libreria HTTP.
//! * `HeaderMap` -> un mapa de cabeceras (`BTreeMap<String, String>`).
//! * `Instant` / reloj de tokio -> `std::time::Instant`.
//! * El cuerpo JSON se lee con `serde_json` (que el daemon ya tiene).

use serde_json::Value;
use std::collections::BTreeMap;
use std::time::Duration;

/// La espera mas corta cuando el proveedor no dice ninguna.
pub const ESPERA_MINIMA: Duration = Duration::from_secs(5);
/// La espera mas larga: un plan que se reinicia en seis dias se pregunta cada hora.
pub const ESPERA_MAXIMA: Duration = Duration::from_secs(60 * 60);

/// Por que se rechazo la peticion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motivo {
    /// Se acabo la cuota (429 o el 402 de "sin creditos").
    Cuota,
    /// La peticion es incorrecta (400): es del usuario.
    PeticionInvalida,
    /// La clave o el permiso (401/403): es del usuario.
    Credencial,
    /// El proveedor fallo (5xx): un fallo pasajero, no una cuota agotada.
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

/// Si el estado es un rechazo de cuota.
#[must_use]
pub fn es_rechazo_de_cuota(estado: u16) -> bool {
    clasifica(estado) == Motivo::Cuota
}

/// Si este motivo mueve la sesion a otro proveedor.
///
/// SOLO el de cuota. Cualquier otro motivo se queda donde esta: mudarla seria
/// cobrar a otra cuenta un error que no es de cuota.
#[must_use]
pub fn mueve_la_sesion(motivo: Motivo) -> bool {
    motivo == Motivo::Cuota
}

/// Si este estado mueve la sesion a otro proveedor.
#[must_use]
pub fn este_error_mueve_la_sesion(estado: u16) -> bool {
    mueve_la_sesion(clasifica(estado))
}

/// La espera que nombra el propio proveedor, si nombra alguna.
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
        .filter_map(|texto| duracion_texto(texto))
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
        // Un numero suelto son segundos.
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

/// El enfriamiento de un proveedor: mientras esta frio, las peticiones van
/// directas al sustituto sin llamar a la puertalimited.
#[derive(Debug, Clone, Default)]
pub struct Enfriamiento {
    hasta: Option<std::time::Instant>,
}

impl Enfriamiento {
    /// Un enfriamiento sin espera.
    #[must_use]
    pub fn nuevo() -> Self {
        Self { hasta: None }
    }

    /// Anota que este proveedor esta frio hasta `hasta`.
    pub fn registra(&mut self, hasta: std::time::Instant) {
        self.hasta = Some(hasta);
    }

    /// Anota el rechazo y el tiempo que hay que esperar.
    pub fn registra_con_espera(&mut self, ahora: std::time::Instant, espera: Duration) {
        self.registra(ahora + espera);
    }

    /// Si el proveedor sigue frio.
    #[must_use]
    pub fn es_frio(&self, ahora: std::time::Instant) -> bool {
        match self.hasta {
            Some(hasta) => ahora < hasta,
            None => false,
        }
    }

    /// Cuando vuelve a estar caliente (si no hay espera, ya lo esta).
    #[must_use]
    pub fn hasta(&self) -> Option<std::time::Instant> {
        self.hasta
    }

    /// Si la espera se ha acabado: la sesion vuelve al primario.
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
        // El cuerpo manda sobre la cabecera.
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
        // Un error que no es de cuota no tiene espera que medir.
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
