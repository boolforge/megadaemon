//! Reintento de cuota: distinguir el 429 DE LA PETICION del 429 DE LA CUENTA,
//!
//! ORIGEN (campaña de ingeniería inversa, tanda 3): `dhkts1/tcr`,
//! DESTINO: `rust-core/src/delegate.rs`.
//!
//! LA IDEA (lo que se trasplanta):
//!
//! 1. **429 de la peticion vs 429 de la cuenta**: si la respuesta NO trae
//!    guia (`retry-after`, estado unificado de cuota) y la peticion NO lleva
//!    la marca `beta=true` (la que pone el SDK de Anthropic), el 429 es de la
//!    PETICION: reintentar con otra cuenta no arregla nada. En cambio, una
//!    llamada con `beta=true` que recibe un 429 sin guia es de la CUENTA:
//!    hay que rotar de cuenta.
//! 2. **Cuantos intentos**: los intentos por peticion se derivan del numero
//!    de cuentas (envios por cuenta + esperas offline), con un minimo de 1.
//! 3. **Cuanto esperar**: la espera se acota (1 h como maximo) y, cuando llega
//!    al tope, se le resta un jitter derivado de los nanosegundos: si no, todas
//!    las cuentas vuelven a la vez y vuelve a caer el proveedor.
//! 4. **Esperar en linea o aparcar**: un 429 con `retry-after` corto se
//!    espera en linea (hasta 15 s y 2 reintentos por cuenta); el resto se
//!    aparca la cuenta y se pasa a otra.
//!
//! ESTE MODULO NO EDITA `delegate.rs`: es pieza propia; el modulo
//! compartido la llama.

/// Envios a la misma cuenta antes de rotar (incluye los reintentos de
/// transporte, los 429 y los 529).
pub const MAX_ENVIOS_POR_CUENTA: usize = 9;
/// Esperas offline (cuenta aparcada) permitidas por peticion.
pub const MAX_ESPERAS_OFFLINE: u32 = 3;
/// Margen extra de intentos por peticion, aparte de las cuentas.
pub const INTENTOS_DE_MARGEN: usize = 4;
/// Tope de espera por cuota, en segundos (1 hora).
pub const MAX_SEGUNDOS_RETENCION: i64 = 3600;
/// Tope del jitter que se resta a una retencion al tope, en segundos.
pub const MAX_JITTER_RETENCION: i64 = 90;
/// Cuantos 429 se aguantan en la misma cuenta.
pub const MAX_429_MISMA_CUENTA: u32 = 2;
/// Espera maxima EN LINEA (sin aparcar la cuenta), en segundos.
pub const MAX_ESPERA_EN_LINEA: i64 = 15;
/// Espera base cuando el proveedor no dice nada, en segundos.
pub const SEGUNDOS_SIN_GUIA: i64 = 15;
/// Jitter maximo cuando el proveedor no dice nada, en segundos.
pub const MAX_JITTER_SIN_GUIA: i64 = 5;
/// Tope de la espera suave de agotamiento (sin guia + su jitter).
pub const MAX_ESPERA_SUAVE: i64 = SEGUNDOS_SIN_GUIA + MAX_JITTER_SIN_GUIA;

/// Cuantos intentos permite una peticion con este numero de cuentas.
pub fn max_intentos_para(cuentas: usize) -> usize {
    cuentas
        .saturating_mul(MAX_ENVIOS_POR_CUENTA)
        .saturating_add(INTENTOS_DE_MARGEN + MAX_ESPERAS_OFFLINE as usize)
        .max(1)
}

/// La retencion por cuota, con jitter para que las cuentas no caigan a la vez.
///
/// `nanos` es la parte de reloj que se usa como semilla del jitter: el mismo
/// instante produce la misma espera (reproducible en las pruebas).
pub fn retencion_con_jitter(retry_after: i64, nanos: u32) -> i64 {
    let acotada = retry_after.clamp(1, MAX_SEGUNDOS_RETENCION);
    if acotada < MAX_SEGUNDOS_RETENCION {
        return acotada;
    }
    let jitter = i64::from(nanos) % (MAX_JITTER_RETENCION + 1);
    (acotada - jitter).max(1)
}

/// Que se hace con un 429.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clausula429 {
    /// Se espera en linea (corta) y se reintenta con la misma cuenta.
    EsperaEnLinea(u64),
    /// Se aparca la cuenta y se pasa a la siguiente.
    Aparcar(u64),
}

/// Clasifica un 429 transitorio.
pub fn clasificar_429(retry_after: Option<i64>, reintentos: u32, jitter: i64) -> Clausula429 {
    match retry_after {
        Some(segundos) => {
            let espera = segundos.clamp(1, 300);
            if reintentos < MAX_429_MISMA_CUENTA && espera <= MAX_ESPERA_EN_LINEA {
                Clausula429::EsperaEnLinea(espera as u64)
            } else {
                Clausula429::Aparcar(espera as u64)
            }
        }
        None => Clausula429::Aparcar((SEGUNDOS_SIN_GUIA + jitter.max(0)) as u64),
    }
}

/// ¿La peticion lleva la marca `beta=true`?
///
/// La pone el SDK de Anthropic (el namespace beta) en cada llamada a
/// Messages: con esa marca, un 429 sin guia es de la CUENTA.
pub fn lleva_marca_beta(ruta_y_query: &str) -> bool {
    ruta_y_query
        .split_once('?')
        .is_some_and(|(_, query)| query.split('&').any(|par| par == "beta=true"))
}

/// ¿El 429 es de la PETICION (y no de la cuenta)?
///
/// `guiado` es si la respuesta trae guia (`retry-after` o el estado
/// unificado de cuota). `cuota_rechazada` es si el proveedor dijo
/// explicitamente que se acabo la cuota.
pub fn es_429_de_la_peticion(ruta_y_query: &str, guiado: bool, cuota_rechazada: bool) -> bool {
    let hay_guia = cuota_rechazada || guiado;
    !hay_guia && !lleva_marca_beta(ruta_y_query)
}

/// Si conviene una espera suave (agotamiento transitorio) o un 429 duro.
///
/// `soonest_free_segundos` es cuando se libera la primera cuenta.
pub fn espera_suave(soonest_free_segundos: i64, ya_esperado: bool) -> Option<u64> {
    if ya_esperado || soonest_free_segundos <= 0 || soonest_free_segundos > MAX_ESPERA_SUAVE {
        None
    } else {
        Some(soonest_free_segundos as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_intentos_crecen_con_las_cuentas() {
        assert_eq!(max_intentos_para(0), 7);
        assert_eq!(max_intentos_para(1), 16);
        assert_eq!(max_intentos_para(3), 34);
    }

    #[test]
    fn la_retencion_se_acota_y_el_jitter_solo_actua_al_tope() {
        assert_eq!(retencion_con_jitter(0, 0), 1);
        assert_eq!(retencion_con_jitter(30, 500), 30);
        assert_eq!(retencion_con_jitter(9999, 0), MAX_SEGUNDOS_RETENCION);
        assert_eq!(retencion_con_jitter(9999, 60), MAX_SEGUNDOS_RETENCION - 60);
        assert_eq!(retencion_con_jitter(9999, 60), 3540);
    }

    #[test]
    fn un_429_corto_se_espera_en_linea() {
        assert_eq!(clasificar_429(Some(5), 0, 0), Clausula429::EsperaEnLinea(5));
        assert_eq!(
            clasificar_429(Some(5), MAX_429_MISMA_CUENTA, 0),
            Clausula429::Aparcar(5)
        );
        assert_eq!(clasificar_429(Some(60), 0, 0), Clausula429::Aparcar(60));
    }

    #[test]
    fn sin_guia_se_aparka_con_la_espera_base() {
        assert_eq!(clasificar_429(None, 0, 0), Clausula429::Aparcar(15));
        assert_eq!(clasificar_429(None, 0, 3), Clausula429::Aparcar(18));
    }

    #[test]
    fn la_marca_beta_convierte_el_429_en_de_cuenta() {
        assert!(es_429_de_la_peticion("/v1/messages", false, false));
        assert!(!es_429_de_la_peticion(
            "/v1/messages?beta=true",
            false,
            false
        ));
        assert!(!es_429_de_la_peticion("/v1/messages", true, false));
        assert!(!es_429_de_la_peticion("/v1/messages", false, true));
    }

    #[test]
    fn la_espera_suave_solo_cabe_una_vez() {
        assert_eq!(espera_suave(10, false), Some(10));
        assert_eq!(espera_suave(10, true), None);
        assert_eq!(espera_suave(999, false), None);
        assert_eq!(espera_suave(0, false), None);
    }
}
