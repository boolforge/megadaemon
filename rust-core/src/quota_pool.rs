//! Informe de cuotas por POOL: la salud de cada pool y el estado de las sondas.
//!
//! # ORIGEN (puerto directo, Apache-2.0)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `ugurboz/openchef` | `crates/openchef-api/src/quota.rs` | `PoolQuota` / `QuotaResult` / `ProbeStatus` |
//! | `ugurboz/openchef` | `crates/openchef-quota/src/health.rs` | `Health` / `health_of` |
//!
//! La atribucion esta en `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
//! # QUE SE TRASPLANTA (la idea, no el fichero)
//!
//! 1. La salud de un pool se CALCULA de sus ventanas de uso, no se declara:
//!    verde por debajo del 60 %, amarillo hasta el 85 %, rojo hasta el 99 % y
//!    agotado a partir del 99 %.
//! 2. Un dato VIEJO degrada la salud un nivel (nunca mas alla de rojo): un pool
//!    sin lectura reciente no es un pool verde.
//! 3. Un pool SIN ventanas es `desconocido`: el router lo trata como verde pero
//!    lo MARCA (no se inventa que esta bien).
//! 4. Cada observacion dice de donde salio (L1 el flujo del propio daemon,
//!    L2 una sonda, L3 el historico de coste): sin eso no se sabe si un dato
//!    es una medida o una estimacion.
//! 5. El informe lleva, por pool, su salud y cuando vuelve a poder trabajar, y
//!    por SONDA, por que no puede correr.
//!
//! # ADAPTACIONES (por que no es una copia)
//!
//! * `time::OffsetDateTime` -> epoch en segundos (`i64`): el daemon no depende
//!   del crate `time`.
//! * Los tipos `State` / `Health` del crate `openchef-quota` -> tipos propios y
//!   autocontenidos (este modulo no depende de ningun otro modulo del daemon,
//!   para poder compilarse y probarse solo).
//! * La puerta de entrada es `rust-core/src/quota_guard.rs`: ese modulo es
//!   COMPARTIDO, asi que la pieza va aqui en un modulo NUEVO y no se edita el
//!   compartido a lo bruto (norma de los puertos).

use serde::{Deserialize, Serialize};

/// Metodo del informe de cuotas.
pub const METODO_INFORME_CUOTA: &str = "quota/report";
/// Metodo que enciende o apaga las sondas.
pub const METODO_SONDAS_CUOTA: &str = "quota/probes";

/// Utilizacion desde la que un pool pasa a AMARILLO.
pub const AMARILLO_A: f64 = 0.60;
/// Utilizacion desde la que un pool pasa a ROJO.
pub const ROJO_A: f64 = 0.85;
/// Utilizacion desde la que una ventana cuenta como AGOTADA.
pub const AGOTADO_A: f64 = 0.99;
/// Un dato mas viejo que esto (segundos) degrada la salud un nivel.
pub const VIEJO_AFTER_S: i64 = 15 * 60;

/// De donde salio una observacion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Origen {
    /// El flujo del propio daemon.
    #[serde(rename = "L1")]
    Flujo,
    /// Una sonda fuera de banda.
    #[serde(rename = "L2")]
    Sonda,
    /// El historico de coste.
    #[serde(rename = "L3")]
    Estimacion,
}

impl Origen {
    /// El nivel tal y como se muestra y se guarda: `L1`, `L2` o `L3`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Flujo => "L1",
            Self::Sonda => "L2",
            Self::Estimacion => "L3",
        }
    }
}

/// Una ventana de limite de un pool, normalizada.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ventana {
    /// `five_hour`, `weekly` o el nombre que use el proveedor.
    pub name: String,
    /// En `[0, 1]`.
    pub utilization: f64,
    /// Cuando se reinicia la ventana, si se sabe (epoch, segundos).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<i64>,
    /// La duracion de la ventana, si se sabe (segundos).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<u64>,
}

/// La salud de un pool para el router.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Salud {
    /// Por debajo del 60 %.
    Verde,
    /// Del 60 % al 85 % (sin incluir).
    Amarillo,
    /// Del 85 % al 99 %: solo pasos pequenos.
    Rojo,
    /// Una ventana llena, o el proveedor lo dijo: no hay trabajo hasta el reset.
    Agotado,
    /// Todavia no hay observacion; el router lo trata como verde pero lo marca.
    Desconocido,
}

impl Salud {
    /// El nombre en minusculas (`green`, `yellow`, ...).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Verde => "green",
            Self::Amarillo => "yellow",
            Self::Rojo => "red",
            Self::Agotado => "exhausted",
            Self::Desconocido => "unknown",
        }
    }
}

/// Calcula la salud de un pool en `ahora`.
///
/// * lo AGOTADO manda: si el proveedor lo dijo, se acabo;
/// * sin ventanas no hay dato: `desconocido`;
/// * si no, la peor de sus ventanas;
/// * y si el dato es viejo, la salud baja un nivel (nunca mas alla de rojo).
#[must_use]
pub fn salud_de(
    ventanas: &[Ventana],
    agotado: bool,
    actualizado_en: Option<i64>,
    ahora: i64,
) -> Salud {
    if agotado {
        return Salud::Agotado;
    }
    if ventanas.is_empty() {
        return Salud::Desconocido;
    }
    let peor = ventanas
        .iter()
        .map(|v| v.utilization)
        .fold(0.0_f64, f64::max);
    if peor >= AGOTADO_A {
        // Una ventana llena esta llena por muy vieja que sea la lectura.
        return Salud::Agotado;
    }
    let fresca = if peor >= ROJO_A {
        Salud::Rojo
    } else if peor >= AMARILLO_A {
        Salud::Amarillo
    } else {
        Salud::Verde
    };
    // Sin hora de actualizacion, el dato es tan viejo como se pueda.
    let viejo = match actualizado_en {
        None => true,
        Some(u) => ahora.saturating_sub(u) > VIEJO_AFTER_S,
    };
    if !viejo {
        return fresca;
    }
    match fresca {
        Salud::Verde => Salud::Amarillo,
        Salud::Amarillo | Salud::Rojo => Salud::Rojo,
        Salud::Agotado => Salud::Agotado,
        Salud::Desconocido => Salud::Desconocido,
    }
}

/// La cuota de un pool, como se lee.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CuotaPool {
    /// El pool.
    pub nombre: String,
    /// Su salud ahora.
    pub salud: Salud,
    /// Cuando vuelve a poder trabajar un pool agotado (epoch, segundos).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_at: Option<i64>,
    /// De donde salio el dato que dio la salud.
    pub origen: Origen,
    /// Las ventanas observadas.
    #[serde(default)]
    pub ventanas: Vec<Ventana>,
}

impl CuotaPool {
    /// Calcula la salud de este pool en `ahora`.
    #[must_use]
    pub fn salud(&self, agotado: bool, actualizado_en: Option<i64>, ahora: i64) -> Salud {
        salud_de(&self.ventanas, agotado, actualizado_en, ahora)
    }
}

/// El estado de una sonda.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EstadoSonda {
    /// El nombre de la sonda (`claude`, `chatgpt`, ...).
    pub name: String,
    /// El pool que observa.
    pub pool: String,
    /// Por que no puede correr, o por que fallo su ultima vez; `None` cuando
    /// esta bien.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// El resultado del informe de cuotas.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct InformeCuota {
    /// Los pools conocidos.
    #[serde(default)]
    pub pools: Vec<CuotaPool>,
    /// Las sondas configuradas.
    #[serde(default)]
    pub probes: Vec<EstadoSonda>,
}

impl InformeCuota {
    /// El pool por su nombre.
    #[must_use]
    pub fn pool(&self, nombre: &str) -> Option<&CuotaPool> {
        self.pools.iter().find(|p| p.nombre == nombre)
    }

    /// Las sondas que observan un pool.
    #[must_use]
    pub fn sondas_de(&self, pool: &str) -> Vec<&EstadoSonda> {
        self.probes.iter().filter(|s| s.pool == pool).collect()
    }

    /// Los pools que no admiten trabajo ya (agotados o en rojo).
    #[must_use]
    pub fn pools_bloqueados(&self) -> Vec<&CuotaPool> {
        self.pools
            .iter()
            .filter(|p| matches!(p.salud, Salud::Agotado | Salud::Rojo))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ventana(utilization: f64) -> Ventana {
        Ventana {
            name: "five_hour".to_string(),
            utilization,
            resets_at: None,
            duration: None,
        }
    }

    #[test]
    fn la_salud_se_calcula_de_la_peor_ventana() {
        let ahora = 1_000;
        let v = vec![ventana(0.10), ventana(0.70), ventana(0.20)];
        assert_eq!(salud_de(&v, false, Some(ahora), ahora), Salud::Amarillo);
        assert_eq!(salud_de(&v, false, Some(ahora), ahora).as_str(), "yellow");
        let v2 = vec![ventana(0.10), ventana(0.90)];
        assert_eq!(salud_de(&v2, false, Some(ahora), ahora), Salud::Rojo);
        let v3 = vec![ventana(0.10)];
        assert_eq!(salud_de(&v3, false, Some(ahora), ahora), Salud::Verde);
    }

    #[test]
    fn un_dato_viejo_degrada_un_nivel_y_nunca_mas_alla_de_rojo() {
        let ahora = 10_000;
        let viejo = Some(ahora - VIEJO_AFTER_S - 1);
        let v = vec![ventana(0.10)];
        assert_eq!(salud_de(&v, false, viejo, ahora), Salud::Amarillo);
        let v = vec![ventana(0.70)];
        assert_eq!(salud_de(&v, false, viejo, ahora), Salud::Rojo);
        let v = vec![ventana(0.99)];
        assert_eq!(salud_de(&v, false, viejo, ahora), Salud::Agotado);
        // Sin hora de actualizacion el dato es tan viejo como se pueda.
        assert_eq!(salud_de(&v, false, None, ahora), Salud::Agotado);
    }

    #[test]
    fn sin_ventanas_no_se_inventa_que_esta_bien() {
        assert_eq!(salud_de(&[], false, Some(1), 1), Salud::Desconocido);
        assert_eq!(salud_de(&[], false, Some(1), 1).as_str(), "unknown");
    }

    #[test]
    fn lo_agotado_manda_sobre_cualquier_ventana() {
        let v = vec![ventana(0.01)];
        assert_eq!(salud_de(&v, true, Some(1), 1), Salud::Agotado);
        // Una ventana llena esta llena por muy vieja que sea.
        let v = vec![ventana(1.0)];
        assert_eq!(salud_de(&v, false, Some(0), 10_000), Salud::Agotado);
    }

    #[test]
    fn el_informe_encuentra_pools_sondas_y_bloqueos() {
        let informe = InformeCuota {
            pools: vec![
                CuotaPool {
                    nombre: "claude".to_string(),
                    salud: Salud::Rojo,
                    reset_at: Some(42),
                    origen: Origen::Flujo,
                    ventanas: vec![],
                },
                CuotaPool {
                    nombre: "chatgpt".to_string(),
                    salud: Salud::Verde,
                    reset_at: None,
                    origen: Origen::Sonda,
                    ventanas: vec![],
                },
            ],
            probes: vec![
                EstadoSonda {
                    name: "claude".to_string(),
                    pool: "claude".to_string(),
                    problem: None,
                },
                EstadoSonda {
                    name: "chatgpt".to_string(),
                    pool: "chatgpt".to_string(),
                    problem: Some("sin sesion".to_string()),
                },
            ],
        };
        assert_eq!(informe.pool("claude").map(|p| p.salud), Some(Salud::Rojo));
        assert!(informe.pool("nada").is_none());
        assert_eq!(informe.sondas_de("claude").len(), 1);
        assert_eq!(informe.pools_bloqueados().len(), 1);
        assert_eq!(informe.pools_bloqueados()[0].nombre, "claude");
        assert_eq!(Origen::Flujo.as_str(), "L1");
        assert_eq!(Origen::Sonda.as_str(), "L2");
        assert_eq!(Origen::Estimacion.as_str(), "L3");
    }
}
