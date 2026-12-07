// ! Account quota regime: before delegating you must know HOW
// ! That account counts, because one regime and another are measured differently.
//!
//! ORIGEN (campaña de ingeniería inversa, tanda 3): `roviix/nexus`,
//! `crates/nexus-accounts/src/usage.rs` — `AccountUsage`, `UsageWindow`,
//! `PlanRegime`, `plan_regime`, `includes_third_party_models`.
//! DESTINO: `rust-core/src/quota_guard.rs`.
//!
// ! THE IDEA (what is transplanted): an account can be in a regime
// ! "legacy" (monthly fee with separate buckets for automatic and API usage) or
// ! in a unified subscription regime (single bucket, with short cycle).
//! Medir el % gastado de una cuenta sin saber su regimen da numeros que no
//! significan nada: el 90 % de un ciclo semanal no es el 90 % de uno mensual.
//!
//! El regimen se deduce de:
//!
// ! * if the account entered by API key: UNKNOWN regime (no cycle);
// ! * if you have separate automatic/API buckets: LEGACY;
//! * si el nombre del plan es de los antiguos (`pro`, `hobby`, `start`...):
//!   LEGACY;
//! * si el nombre del plan es de los nuevos (`plus`, `premium`, `super`) o
//!   empieza por `x_`/`grok_`: suscripcion unificada;
//! * si el nombre es compartido (`ultra`, `enterprise`, `team`): se decide por
// !   the DURATION of the cycle (10 days or less = unified, 20 or more = legacy).
//!
//! ESTE MODULO NO EDITA `quota_guard.rs`: es pieza propia; el modulo
// ! shared the flame.

// / How the quota of an account is measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Regimen {
    // / Monthly cycle with separate buckets (automatic use and API).
    Legacy,
    // / Unified subscription: a single bucket with short cycle.
    SuscripcionUnificada,
    // / Cannot know (no cycle or no data).
    Desconocido,
}

// / Milliseconds of a day.
pub const DIA_MS: i64 = 86_400_000;

// / The quota data for an account, as returned by the provider.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cuenta {
    // / Name of the plan, as given by the provider.
    pub plan: Option<String>,
    /// Via de entrada (`apiKey` si entro con clave de API).
    pub via: Option<String>,
    // / Spent percentage of the automatic use cube, if any.
    pub porcentaje_automatico: Option<f64>,
    // / API bucket spent percentage, if any.
    pub porcentaje_api: Option<f64>,
    // / Percentage spent of the total, if any.
    pub porcentaje_total: Option<f64>,
    // / Start of the cycle (epoch in milliseconds).
    pub inicio_ciclo: Option<i64>,
    // / End of cycle (epoch in milliseconds).
    pub fin_ciclo: Option<i64>,
}

impl Cuenta {
    // / The quota regime of this account.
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

    // / If the account pool includes quota for third-party models.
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

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn una_cuenta_por_clave_de_api_tiene_regimen_desconocido() {
        let cuenta = Cuenta {
            via: Some("apiKey".to_string()),
            plan: Some("pro".to_string()),
            ..Cuenta::default()
        };
        assert_eq!(cuenta.regimen(), Regimen::Desconocido);
    }

    # [test]
    fn los_cubos_separados_son_del_regimen_legacy() {
        let cuenta = Cuenta {
            porcentaje_api: Some(12.0),
            ..Cuenta::default()
        };
        assert_eq!(cuenta.regimen(), Regimen::Legacy);
    }

    # [test]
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

    # [test]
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

    # [test]
    fn sin_datos_no_se_inventa_un_regimen() {
        assert_eq!(Cuenta::default().regimen(), Regimen::Desconocido);
        assert_eq!(Cuenta::default().incluye_modelos_de_terceros(99.5), None);
    }

    # [test]
    fn la_suscripcion_unificada_no_trae_modelos_de_terceros() {
        let cuenta = Cuenta {
            plan: Some("super".to_string()),
            ..Cuenta::default()
        };
        assert_eq!(cuenta.incluye_modelos_de_terceros(99.5), Some(false));
    }

    # [test]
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
