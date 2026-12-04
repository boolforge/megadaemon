//! Regimen de cuota de una cuenta: antes de delegar hay que saber COMO
//! cuenta esa cuenta, porque un regimen y otro se miden distinto.
//!
//! ORIGEN (campaña de ingeniería inversa, tanda 3): `roviix/nexus`,
//! `crates/nexus-accounts/src/usage.rs` — `AccountUsage`, `UsageWindow`,
//! `PlanRegime`, `plan_regime`, `includes_third_party_models`.
//! DESTINO: `rust-core/src/quota_guard.rs`.
//!
//! LA IDEA (lo que se trasplanta): una cuenta puede estar en un regimen
//! "legacy" (cuota mensual con cubos separados de uso automatico y de API) o
//! en un regimen de suscripcion unificada (un solo cubo, con ciclo corto).
//! Medir el % gastado de una cuenta sin saber su regimen da numeros que no
//! significan nada: el 90 % de un ciclo semanal no es el 90 % de uno mensual.
//!
//! El regimen se deduce de:
//!
//! * si la cuenta entro por clave de API: regimen DESCONOCIDO (no hay ciclo);
//! * si tiene cubos automatico/API separados: LEGACY;
//! * si el nombre del plan es de los antiguos (`pro`, `hobby`, `start`...):
//!   LEGACY;
//! * si el nombre del plan es de los nuevos (`plus`, `premium`, `super`) o
//!   empieza por `x_`/`grok_`: suscripcion unificada;
//! * si el nombre es compartido (`ultra`, `enterprise`, `team`): se decide por
//!   la DURACION del ciclo (10 dias o menos = unificada, 20 o mas = legacy).
//!
//! ESTE MODULO NO EDITA `quota_guard.rs`: es pieza propia; el modulo
//! compartido la llama.

/// Como se mide la cuota de una cuenta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Regimen {
    /// Ciclo mensual con cubos separados (uso automatico y API).
    Legacy,
    /// Suscripcion unificada: un solo cubo con ciclo corto.
    SuscripcionUnificada,
    /// No se puede saber (no hay ciclo o no hay datos).
    Desconocido,
}

/// Milisegundos de un dia.
pub const DIA_MS: i64 = 86_400_000;

/// Los datos de cuota de una cuenta, tal y como los devuelve el proveedor.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cuenta {
    /// Nombre del plan, tal cual lo da el proveedor.
    pub plan: Option<String>,
    /// Via de entrada (`apiKey` si entro con clave de API).
    pub via: Option<String>,
    /// Porcentaje gastado del cubo de uso automatico, si lo hay.
    pub porcentaje_automatico: Option<f64>,
    /// Porcentaje gastado del cubo de API, si lo hay.
    pub porcentaje_api: Option<f64>,
    /// Porcentaje gastado del total, si lo hay.
    pub porcentaje_total: Option<f64>,
    /// Inicio del ciclo (epoch en milisegundos).
    pub inicio_ciclo: Option<i64>,
    /// Fin del ciclo (epoch en milisegundos).
    pub fin_ciclo: Option<i64>,
}

impl Cuenta {
    /// El regimen de cuota de esta cuenta.
    pub fn regimen(&self) -> Regimen {
        if self.via.as_deref() == Some("apiKey") {
            return Regimen::Desconocido;
        }
        let plan = self
            .plan
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();

        let tiene_cubos_separados =
            self.porcentaje_automatico.is_some() || self.porcentaje_api.is_some();
        if tiene_cubos_separados {
            return Regimen::Legacy;
        }

        if matches!(
            plan.as_str(),
            "pro" | "pro_plus" | "pro-plus" | "proplus" | "hobby" | "start" | "free_trial"
        ) {
            return Regimen::Legacy;
        }

        if matches!(plan.as_str(), "plus" | "premium" | "super")
            || plan.starts_with("x_")
            || plan.starts_with("grok_")
        {
            return Regimen::SuscripcionUnificada;
        }

        if !plan.is_empty() && self.porcentaje_total.is_some() {
            if let (Some(inicio), Some(fin)) = (self.inicio_ciclo, self.fin_ciclo) {
                let duracion = fin.saturating_sub(inicio);
                if duracion > 0 && duracion <= 10 * DIA_MS {
                    return Regimen::SuscripcionUnificada;
                }
                if duracion >= 20 * DIA_MS {
                    return Regimen::Legacy;
                }
            }
        }

        Regimen::Desconocido
    }

    /// Si el pool de la cuenta incluye cuota de modelos de terceros.
    ///
    /// `linea_api` es el umbral de agotamiento del cubo de API (por ejemplo
    /// `99.5`). `None` significa que todavia no se ha consultado el uso.
    pub fn incluye_modelos_de_terceros(&self, linea_api: f64) -> Option<bool> {
        let plan = self
            .plan
            .as_deref()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if matches!(plan.as_str(), "free" | "hobby") || plan.starts_with("credit-grant") {
            return Some(false);
        }
        match self.regimen() {
            Regimen::SuscripcionUnificada => Some(false),
            Regimen::Legacy => {
                if let Some(porcentaje) = self.porcentaje_api {
                    return Some(porcentaje < linea_api);
                }
                if let Some(porcentaje) = self.porcentaje_total {
                    return Some(porcentaje < linea_api);
                }
                Some(true)
            }
            Regimen::Desconocido => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn una_cuenta_por_clave_de_api_tiene_regimen_desconocido() {
        let cuenta = Cuenta {
            via: Some("apiKey".to_string()),
            plan: Some("pro".to_string()),
            ..Cuenta::default()
        };
        assert_eq!(cuenta.regimen(), Regimen::Desconocido);
    }

    #[test]
    fn los_cubos_separados_son_del_regimen_legacy() {
        let cuenta = Cuenta {
            porcentaje_api: Some(12.0),
            ..Cuenta::default()
        };
        assert_eq!(cuenta.regimen(), Regimen::Legacy);
    }

    #[test]
    fn los_nombres_de_plan_dicen_el_regimen() {
        let legacy = Cuenta {
            plan: Some("Pro".to_string()),
            ..Cuenta::default()
        };
        assert_eq!(legacy.regimen(), Regimen::Legacy);

        let unificada = Cuenta {
            plan: Some("x_premium".to_string()),
            ..Cuenta::default()
        };
        assert_eq!(unificada.regimen(), Regimen::SuscripcionUnificada);
    }

    #[test]
    fn con_nombre_compartido_manda_la_duracion_del_ciclo() {
        let semanal = Cuenta {
            plan: Some("ultra".to_string()),
            porcentaje_total: Some(10.0),
            inicio_ciclo: Some(0),
            fin_ciclo: Some(7 * DIA_MS),
            ..Cuenta::default()
        };
        assert_eq!(semanal.regimen(), Regimen::SuscripcionUnificada);

        let mensual = Cuenta {
            plan: Some("ultra".to_string()),
            porcentaje_total: Some(10.0),
            inicio_ciclo: Some(0),
            fin_ciclo: Some(30 * DIA_MS),
            ..Cuenta::default()
        };
        assert_eq!(mensual.regimen(), Regimen::Legacy);
    }

    #[test]
    fn sin_datos_no_se_inventa_un_regimen() {
        assert_eq!(Cuenta::default().regimen(), Regimen::Desconocido);
        assert_eq!(Cuenta::default().incluye_modelos_de_terceros(99.5), None);
    }

    #[test]
    fn la_suscripcion_unificada_no_trae_modelos_de_terceros() {
        let cuenta = Cuenta {
            plan: Some("super".to_string()),
            ..Cuenta::default()
        };
        assert_eq!(cuenta.incluye_modelos_de_terceros(99.5), Some(false));
    }

    #[test]
    fn el_legacy_mira_el_cubo_de_api() {
        let cuenta = Cuenta {
            plan: Some("pro".to_string()),
            porcentaje_api: Some(50.0),
            ..Cuenta::default()
        };
        assert_eq!(cuenta.incluye_modelos_de_terceros(99.5), Some(true));

        let agotado = Cuenta {
            plan: Some("pro".to_string()),
            porcentaje_api: Some(99.9),
            ..Cuenta::default()
        };
        assert_eq!(agotado.incluye_modelos_de_terceros(99.5), Some(false));
    }
}
