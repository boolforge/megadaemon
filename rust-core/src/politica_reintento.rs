//! Politica de reintentos: que fallo se reintenta, cual no, y con que espera.
//!
//! El daemon llama a proveedores de LLM por HTTP y a veces falla. La tentacion es
//! reintentar siempre, y eso es un error: un 429 de "te has quedado sin cuota" no
//! se arregla esperando (reintentar gasta la cuenta y el tiempo), un 401 tampoco,
//! y un 5xx si se arregla. Este modulo separa los tres casos y ademas acota el
//! numero de intentos y la espera.
//!
//! Reglas:
//!
//! - 429 (limite de tasa): se reintenta SOLO si el motivo es transitorio. Si el
//!   proveedor dice que la cuota, la factura o el saldo se han agotado, el fallo
//!   es PERMANENTE y reintentar es tirar el presupuesto.
//! - 408, 409 y 5xx: fallos transitorios, se reintenta.
//! - Cualquier otro 4xx: es del cliente, no se reintenta.
//! - Fallo de red o tiempo agotado: se reintenta si la politica lo permite.
//! - El numero de intentos y la espera tienen tope: la espera crece por potencias
//!   de dos desde la base y la espera que pide el proveedor (Retry-After) se
//!   respeta pero con el techo puesto, para que un proveedor no nos tenga
//!   esperando una hora.
//!
//! Los motivos de no reintento se buscan en las cabeceras que el proveedor
//! manda (el codigo o el motivo del limite de tasa) y tambien en el cuerpo JSON
//! de la respuesta, donde aparecen como "code", "type" o "reason".
//!
//! Procedencia de la idea: MorseWayne/aisub2api, fichero
//! "crates/aisub2api-providers/src/http.rs" (simbolos "should_retry_result",
//! "should_retry_status", "is_non_retryable_rate_limit_headers",
//! "is_non_retryable_rate_limit_error_body"). Ese repositorio NO publica licencia,
//! asi que no hay cesion de derechos: esto NO es una copia, es una
//! reimplementacion de la idea con otro vocabulario y sin dependencias.

use std::time::Duration;

/// Intentos maximos por defecto antes de rendirse.
pub const INTENTOS_MAXIMOS: usize = 3;

/// Espera base por defecto entre intentos.
pub const ESPERA_BASE: Duration = Duration::from_millis(200);

/// Techo por defecto de la espera entre intentos.
pub const ESPERA_MAXIMA: Duration = Duration::from_secs(5);

/// Valores que el proveedor usa para decir "ya no hay cuota".
///
/// Son codigos de API, no texto creativo: la lista es un dato del protocolo.
pub const VALORES_SIN_CUOTA: &[&str] = &[
    "insufficient_quota",
    "billing",
    "hard_limit",
    "payment_required",
    "quota_exceeded",
    "credit_balance_exhausted",
    "usage_not_included",
];

/// Claves del cuerpo JSON donde el proveedor deja el motivo del fallo.
pub const CLAVES_DE_SENAL: &[&str] = &["code", "type", "reason"];

/// Como fallo la llamada al proveedor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fallo {
    /// El proveedor respondio con un codigo HTTP.
    Estado(u16),
    /// Fallo de red: no hubo respuesta.
    Red,
    /// Se agoto el tiempo de espera de la llamada.
    TiempoAgotado,
}

/// Por que no se reintenta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motivo {
    /// Ya se gastaron los intentos.
    IntentosAgotados,
    /// La cuota, la factura o el saldo se han agotado: reintentar no sirve.
    CuotaAgotada,
    /// El codigo HTTP es del cliente: reintentar dara el mismo error.
    EstadoNoTransitorio,
    /// La politica tiene este tipo de fallo desactivado.
    PoliticaDeshabilitada,
}

impl std::fmt::Display for Motivo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::IntentosAgotados => write!(f, "se agotaron los intentos"),
            Self::CuotaAgotada => write!(f, "la cuota o el saldo estan agotados"),
            Self::EstadoNoTransitorio => write!(f, "el error es del cliente y no es transitorio"),
            Self::PoliticaDeshabilitada => write!(f, "la politica no reintenta este tipo de fallo"),
        }
    }
}

/// Que hacer con el fallo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Reintentar, esperando este tiempo.
    Reintentar {
        /// Espera antes del siguiente intento.
        espera: Duration,
    },
    /// No reintentar, y este es el motivo.
    NoReintentar {
        /// Motivo del no reintento.
        motivo: Motivo,
    },
}

impl Decision {
    /// Si la decision es reintentar.
    pub fn reintenta(&self) -> bool {
        matches!(self, Self::Reintentar { .. })
    }
}

/// Politica de reintentos de una llamada a un proveedor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoliticaReintento {
    /// Intentos maximos, contando el primero.
    pub intentos_maximos: usize,
    /// Espera del primer reintento.
    pub espera_base: Duration,
    /// Techo de la espera entre intentos.
    pub espera_maxima: Duration,
    /// Si se reintenta un 429 de motivo transitorio.
    pub reintentar_limite_tasa: bool,
    /// Si se reintenta un 408, un 409 o un 5xx.
    pub reintentar_transitorios: bool,
    /// Si se reintenta un fallo de red.
    pub reintentar_red: bool,
    /// Si se reintenta un tiempo agotado.
    pub reintentar_tiempo: bool,
}

impl Default for PoliticaReintento {
    fn default() -> Self {
        Self {
            intentos_maximos: INTENTOS_MAXIMOS,
            espera_base: ESPERA_BASE,
            espera_maxima: ESPERA_MAXIMA,
            reintentar_limite_tasa: true,
            reintentar_transitorios: true,
            reintentar_red: true,
            reintentar_tiempo: true,
        }
    }
}

impl PoliticaReintento {
    /// Espera antes del siguiente intento.
    ///
    /// Si el proveedor pide una espera (Retry-After), se respeta con el techo
    /// puesto. Si no, la espera crece por potencias de dos desde la base.
    pub fn espera_entre_intentos(&self, intento: usize, pedida: Option<Duration>) -> Duration {
        if let Some(espera) = pedida {
            return espera.min(self.espera_maxima);
        }
        let factor = 1u32 << intento.saturating_sub(1).min(16);
        let espera = self.espera_base.saturating_mul(factor);
        espera.min(self.espera_maxima)
    }

    /// Decide que hacer con un fallo.
    ///
    /// "intento" es el numero del intento que acaba de fallar (1 el primero).
    /// "senales" son los motivos que da el proveedor: los codigos de las
    /// cabeceras o los del cuerpo de la respuesta.
    pub fn decidir(
        &self,
        intento: usize,
        fallo: &Fallo,
        senales: &[&str],
        pedida: Option<Duration>,
    ) -> Decision {
        if intento >= self.intentos_maximos {
            return Decision::NoReintentar {
                motivo: Motivo::IntentosAgotados,
            };
        }
        match fallo {
            Fallo::Estado(429) => {
                if !self.reintentar_limite_tasa {
                    return Decision::NoReintentar {
                        motivo: Motivo::PoliticaDeshabilitada,
                    };
                }
                if contiene_sin_cuota(senales) {
                    return Decision::NoReintentar {
                        motivo: Motivo::CuotaAgotada,
                    };
                }
                Decision::Reintentar {
                    espera: self.espera_entre_intentos(intento, pedida),
                }
            }
            Fallo::Estado(estado) => {
                if !es_transitorio(*estado) {
                    return Decision::NoReintentar {
                        motivo: Motivo::EstadoNoTransitorio,
                    };
                }
                if !self.reintentar_transitorios {
                    return Decision::NoReintentar {
                        motivo: Motivo::PoliticaDeshabilitada,
                    };
                }
                Decision::Reintentar {
                    espera: self.espera_entre_intentos(intento, pedida),
                }
            }
            Fallo::Red => {
                if !self.reintentar_red {
                    return Decision::NoReintentar {
                        motivo: Motivo::PoliticaDeshabilitada,
                    };
                }
                Decision::Reintentar {
                    espera: self.espera_entre_intentos(intento, pedida),
                }
            }
            Fallo::TiempoAgotado => {
                if !self.reintentar_tiempo {
                    return Decision::NoReintentar {
                        motivo: Motivo::PoliticaDeshabilitada,
                    };
                }
                Decision::Reintentar {
                    espera: self.espera_entre_intentos(intento, pedida),
                }
            }
        }
    }
}

/// Si el codigo HTTP es de un fallo transitorio.
pub fn es_transitorio(estado: u16) -> bool {
    estado == 408 || estado == 409 || estado == 429 || (500..=599).contains(&estado)
}

/// Si alguna de las senales dice que la cuota o el saldo se han agotado.
pub fn contiene_sin_cuota(senales: &[&str]) -> bool {
    senales.iter().any(|senal| {
        let senal = senal.trim().to_ascii_lowercase();
        VALORES_SIN_CUOTA.iter().any(|valor| *valor == senal)
    })
}

/// Extrae del cuerpo JSON de la respuesta las senales de fallo.
///
/// Se buscan los valores de las claves "code", "type" y "reason", a cualquier
/// nivel. Es una lectura aproximada del texto: si el cuerpo no es JSON o no trae
/// esas claves, no hay senales. Quien tenga el cuerpo ya parseado puede pasarle
/// las senales directamente a "decidir".
pub fn senales_del_cuerpo(cuerpo: &str) -> Vec<String> {
    let mut salida: Vec<String> = Vec::new();
    for clave in CLAVES_DE_SENAL {
        let patron = format!("\"{clave}\"");
        let mut inicio = 0usize;
        while let Some(posicion) = cuerpo[inicio..].find(&patron) {
            let absoluto = inicio + posicion;
            let resto = &cuerpo[absoluto + patron.len()..];
            if let Some(tras) = resto.trim_start().strip_prefix(':') {
                if let Some(valor) = tras.trim_start().strip_prefix('"') {
                    if let Some(fin) = valor.find('"') {
                        let texto = valor[..fin].trim().to_ascii_lowercase();
                        if !texto.is_empty() && !salida.iter().any(|senal| *senal == texto) {
                            salida.push(texto);
                        }
                    }
                }
            }
            inicio = absoluto + patron.len();
            if salida.len() >= 16 {
                return salida;
            }
        }
    }
    salida
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_429_de_cuota_agotada_no_se_reintenta() {
        let politica = PoliticaReintento::default();
        let decision = politica.decidir(1, &Fallo::Estado(429), &["insufficient_quota"], None);
        assert_eq!(
            decision,
            Decision::NoReintentar {
                motivo: Motivo::CuotaAgotada
            }
        );
    }

    #[test]
    fn un_429_transitorio_si_se_reintenta() {
        let politica = PoliticaReintento::default();
        let decision = politica.decidir(1, &Fallo::Estado(429), &["rate_limit_exceeded"], None);
        assert!(decision.reintenta());
    }

    #[test]
    fn los_errores_del_cliente_no_se_reintentan() {
        let politica = PoliticaReintento::default();
        for estado in [400u16, 401, 403, 404, 422] {
            let decision = politica.decidir(1, &Fallo::Estado(estado), &[], None);
            assert_eq!(
                decision,
                Decision::NoReintentar {
                    motivo: Motivo::EstadoNoTransitorio
                },
                "el estado {estado} no deberia reintentarse"
            );
        }
    }

    #[test]
    fn los_errores_del_servidor_si_se_reintentan() {
        let politica = PoliticaReintento::default();
        for estado in [408u16, 409, 500, 502, 503, 504] {
            assert!(
                politica
                    .decidir(1, &Fallo::Estado(estado), &[], None)
                    .reintenta(),
                "el estado {estado} deberia reintentarse"
            );
        }
    }

    #[test]
    fn el_numero_de_intentos_es_el_tope() {
        let politica = PoliticaReintento::default();
        assert!(politica.decidir(1, &Fallo::Red, &[], None).reintenta());
        assert!(politica.decidir(2, &Fallo::Red, &[], None).reintenta());
        assert_eq!(
            politica.decidir(3, &Fallo::Red, &[], None),
            Decision::NoReintentar {
                motivo: Motivo::IntentosAgotados
            }
        );
    }

    #[test]
    fn la_espera_crece_y_tiene_techo() {
        let politica = PoliticaReintento::default();
        assert_eq!(
            politica.espera_entre_intentos(1, None),
            Duration::from_millis(200)
        );
        assert_eq!(
            politica.espera_entre_intentos(2, None),
            Duration::from_millis(400)
        );
        assert_eq!(
            politica.espera_entre_intentos(9, None),
            Duration::from_secs(5)
        );
    }

    #[test]
    fn la_espera_pedida_se_respeta_con_techo() {
        let politica = PoliticaReintento::default();
        assert_eq!(
            politica.espera_entre_intentos(1, Some(Duration::from_secs(1))),
            Duration::from_secs(1)
        );
        assert_eq!(
            politica.espera_entre_intentos(1, Some(Duration::from_secs(3600))),
            Duration::from_secs(5)
        );
    }

    #[test]
    fn la_politica_puede_desactivar_cada_tipo_de_fallo() {
        let politica = PoliticaReintento {
            reintentar_limite_tasa: false,
            reintentar_transitorios: false,
            reintentar_red: false,
            reintentar_tiempo: false,
            ..PoliticaReintento::default()
        };
        assert_eq!(
            politica.decidir(1, &Fallo::Estado(429), &[], None),
            Decision::NoReintentar {
                motivo: Motivo::PoliticaDeshabilitada
            }
        );
        assert_eq!(
            politica.decidir(1, &Fallo::Estado(503), &[], None),
            Decision::NoReintentar {
                motivo: Motivo::PoliticaDeshabilitada
            }
        );
        assert_eq!(
            politica.decidir(1, &Fallo::Red, &[], None),
            Decision::NoReintentar {
                motivo: Motivo::PoliticaDeshabilitada
            }
        );
        assert_eq!(
            politica.decidir(1, &Fallo::TiempoAgotado, &[], None),
            Decision::NoReintentar {
                motivo: Motivo::PoliticaDeshabilitada
            }
        );
    }

    #[test]
    fn las_senales_se_sacan_del_cuerpo_de_la_respuesta() {
        let cuerpo = "{\"error\":{\"code\":\"insufficient_quota\",\"type\":\"billing_error\"}}";
        let senales = senales_del_cuerpo(cuerpo);
        assert!(senales.contains(&"insufficient_quota".to_string()));
        assert!(senales.contains(&"billing_error".to_string()));
        let vistas: Vec<&str> = senales.iter().map(|senal| senal.as_str()).collect();
        assert!(contiene_sin_cuota(&vistas));
    }

    #[test]
    fn un_cuerpo_que_no_aporta_nada_no_inventa_senales() {
        assert!(senales_del_cuerpo("no soy json").is_empty());
        assert!(senales_del_cuerpo("{\"error\":{}}").is_empty());
    }

    #[test]
    fn las_senales_no_hay_que_normalizar_para_detectar_la_cuota() {
        assert!(contiene_sin_cuota(&["  INSUFFICIENT_QUOTA "]));
        assert!(contiene_sin_cuota(&["credit_balance_exhausted"]));
        assert!(!contiene_sin_cuota(&["rate_limit_exceeded"]));
        assert!(!contiene_sin_cuota(&[]));
    }
}
