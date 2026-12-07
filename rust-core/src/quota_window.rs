//! A supplier's quota window: how much is left, when it restarts and if the
//! dato sigue siendo de fiar.
//!
//! # ORIGEN (puerto directo, MIT)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `avensolutions/ai-allowance` | `src/state.rs` | `QuotaWindow / remaining_percent / Pace / STALE_AFTER_SECS` |
//!
//! The attribution is in `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
//! # THAT IS TRANSPLANT (the idea, not the file)
//!
//! 1. **Never invent a percentage without a valid denominator.** If it is not
//!    conoce el total, no hay porcentaje (`None`): un dato que no llega NO
//!    es un 0 % usado ni un 100 % restante.
//! 2. **The rhythm, not just the level.** Consumption is projected upon restart with
//! the average rate of the window and a traffic light appears. The sample of the first
//!    momento se ignora (minimo un 10 % de ventana transcurrida): sin eso,
//!    una lectura recien empezada pareceria una alarma.
//! 3. **Lo viejo se marca viejo; un fallo de refresco de un dato RECIENTE no
//! It is "old data"**, it is a refresh error. The retained data is
//!    conserva y se etiqueta.
//! 4. **A failure from one provider does not erase data from another**, and a problem
//!    de sesion o de configuracion SI invalida los datos de ESE proveedor
//! (they are from another account).
//!
//! # ADAPTATIONS (because it is not a copy)
//!
//! * `chrono::DateTime<Utc>` -> epoch en segundos (`i64`): el daemon no
//!   depende del crate `chrono`.
//! * the upstream tray app is left out: there is no UI here, there is the
//!   dato y su regla.
//! * names are in Spanish.

use std::collections::BTreeMap;

/// A partir de aqui lo retenido se etiqueta como viejo.
pub const STALE_AFTER_SECS: i64 = 30 * 60;

/// One week: the longest window used by upstream.
pub const SEMANA_SEGS: i64 = 7 * 24 * 60 * 60;

/// The traffic light of the consumption rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ritmo {
    /// Se llega al reinicio sin agotar.
    Verde,
    /// Se llega justo, en el limite.
    Amarillo,
    /// Se agota antes de reiniciar.
    Rojo,
}

/// Una ventana de cuota de una cuenta.
#[derive(Debug, Clone, PartialEq)]
pub struct VentanaCuota {
    /// Identidad estable, p. ej. `claude:overall`.
    pub id: String,
    /// Etiqueta para mostrar.
    pub etiqueta: String,
    /// Percentage used as given by the supplier (0-100).
    pub usado_pct: Option<f64>,
    /// Unidades usadas (p. ej. creditos consumidos).
    pub usadas_unidades: Option<f64>,
    /// Total de la lista, si se conoce.
    pub total_unidades: Option<f64>,
    /// The total came from the user's configuration, not the provider's.
    pub total_configurado: bool,
    /// Units consumed above the list (billed overconsumption).
    pub sobreconsumo: Option<f64>,
    /// Epoch (segundos) del reinicio, si se sabe.
    pub reinicia_en: Option<i64>,
    /// Longitud de la ventana en segundos, si se sabe.
    pub ventana_segs: Option<i64>,
    /// Epoch of the data at the provider, if the provider provides it.
    pub dato_en_proveedor: Option<i64>,
}

impl VentanaCuota {
    /// Una ventana vacia.
    #[must_use]
    pub fn nuevo(id: impl Into<String>, etiqueta: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            etiqueta: etiqueta.into(),
            usado_pct: None,
            usadas_unidades: None,
            total_unidades: None,
            total_configurado: false,
            sobreconsumo: None,
            reinicia_en: None,
            ventana_segs: None,
            dato_en_proveedor: None,
        }
    }

    /// El porcentaje que QUEDA, acotado a 0-100, o `None` si no hay base
    /// valida. Un dato ausente o mal formado no se convierte en 0 % usado ni
    /// en 100 % restante.
    #[must_use]
    pub fn porcentaje_restante(&self) -> Option<f64> {
        if let Some(usado) = self.usado_pct {
            if usado.is_finite() {
                return Some((100.0 - usado).clamp(0.0, 100.0));
            }
            return None;
        }
        match (self.usadas_unidades, self.total_unidades) {
            (Some(usado), Some(total)) if total > 0.0 && usado.is_finite() && total.is_finite() => {
                Some(((1.0 - usado / total) * 100.0).clamp(0.0, 100.0))
            }
            _ => None,
        }
    }

    /// El ritmo de consumo proyectado al reinicio.
    ///
    /// `None` if base is missing: no percentage left, no length of
    /// window or without restart nothing can be projected (and it is not invented).
    #[must_use]
    pub fn ritmo(&self, ahora: i64) -> Option<Ritmo> {
        let queda = self.porcentaje_restante()?;
        let ventana = self.ventana_segs.filter(|s| *s > 0)?;
        let reinicio = self.reinicia_en?;
        if reinicio <= ahora {
            return None;
        }
        let hasta_reinicio = (reinicio - ahora).min(ventana);
        // It does not react to a tiny sample from the beginning of the window.
        let transcurrido = ((ventana - hasta_reinicio) as f64 / ventana as f64).max(0.10);
        let usado = 100.0 - queda;
        if queda == 0.0 || usado > 100.0 * transcurrido {
            Some(Ritmo::Rojo)
        } else if usado >= 90.0 * transcurrido {
            Some(Ritmo::Amarillo)
        } else {
            Some(Ritmo::Verde)
        }
    }
}

/// The status of a provider after the last attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EstadoProveedor {
    /// Disabled or without the necessary configuration.
    NoConfigurado(String),
    /// Todavia no hay ninguna lectura.
    Cargando,
    /// The last reading went well.
    Listo,
    /// The last reading failed; What is there is from a previous reading.
    Viejo(String),
    /// The session is missing or the provider rejected it.
    FaltaSesion(String),
    /// The provider asks that the pace be slowed down.
    Limitado(String),
    /// That way does not exist (CLI that is not there, plan without limits).
    NoSoportado(String),
    /// Another failure with no data retained.
    Error(String),
}

/// The snapshot of a supplier: its status and retained windows.
#[derive(Debug, Clone, PartialEq)]
pub struct Instantanea {
    /// El estado.
    pub estado: EstadoProveedor,
    /// Las ventanas de cuota.
    pub ventanas: Vec<VentanaCuota>,
    /// When the windows were collected (epoch, seconds).
    pub recogido_en: Option<i64>,
    /// Of what importance are the windows.
    pub clave_cuenta: Option<String>,
}

impl Instantanea {
    /// Una instantanea de proveedor no configurado.
    #[must_use]
    pub fn sin_configurar(motivo: impl Into<String>) -> Self {
        Self {
            estado: EstadoProveedor::NoConfigurado(motivo.into()),
            ventanas: Vec::new(),
            recogido_en: None,
            clave_cuenta: None,
        }
    }

    /// The data retained is OLD: the last read failed and what is there
    /// es de hace `STALE_AFTER_SECS` o mas.
    ///
    /// Un fallo de refresco de datos recientes NO es "viejo": es un fallo.
    #[must_use]
    pub fn es_vieja(&self, ahora: i64) -> bool {
        !self.ventanas.is_empty()
            && self.estado != EstadoProveedor::Listo
            && self
                .recogido_en
                .is_none_or(|en| ahora - en >= STALE_AFTER_SECS)
    }
}

/// The result of a good reading.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lectura {
    /// What does reading matter?
    pub clave_cuenta: Option<String>,
    /// Las ventanas de cuota.
    pub ventanas: Vec<VentanaCuota>,
}

/// Un fallo de lectura, clasificado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorLectura {
    /// The provider is not configured.
    NoConfigurado(String),
    /// The session is missing or the provider rejected the token.
    FaltaSesion(String),
    /// The provider asks that the pace be slowed down.
    Limitado {
        /// How much does the supplier expect, if they say so.
        espera_s: Option<u64>,
        /// El mensaje.
        mensaje: String,
    },
    /// Esa via no existe.
    NoSoportado(String),
    /// La lectura no llego a tiempo.
    TiempoAgotado(String),
    /// Cualquier otro fallo.
    Otro(String),
}

impl ErrorLectura {
    /// The message, without the detail.
    #[must_use]
    pub fn mensaje(&self) -> &str {
        match self {
            Self::NoConfigurado(m)
            | Self::FaltaSesion(m)
            | Self::NoSoportado(m)
            | Self::TiempoAgotado(m)
            | Self::Otro(m) => m,
            Self::Limitado { mensaje, .. } => mensaje,
        }
    }
}

/// The aggregate status of the suppliers.
#[derive(Debug, Default)]
pub struct EstadoProveedores {
    proveedores: BTreeMap<String, Instantanea>,
}

impl EstadoProveedores {
    /// The snapshot of a supplier, if there is one.
    #[must_use]
    pub fn instantanea(&self, proveedor: &str) -> Option<&Instantanea> {
        self.proveedores.get(proveedor)
    }

    /// The provider is not configured.
    pub fn marca_no_configurado(&mut self, proveedor: &str, motivo: impl Into<String>) {
        self.proveedores
            .insert(proveedor.to_string(), Instantanea::sin_configurar(motivo));
    }

    /// The first reading is in progress.
    pub fn marca_cargando(&mut self, proveedor: &str) {
        let entrada = self
            .proveedores
            .entry(proveedor.to_string())
            .or_insert_with(|| Instantanea {
                estado: EstadoProveedor::Cargando,
                ventanas: Vec::new(),
                recogido_en: None,
                clave_cuenta: None,
            });
        if entrada.ventanas.is_empty() {
            entrada.estado = EstadoProveedor::Cargando;
        }
    }

    /// Aplica una lectura buena. Devuelve `true` si la cuenta CAMBIO, para
    /// for the caller to reset whichever depends on the account.
    pub fn aplica_exito(&mut self, proveedor: &str, lectura: Lectura, ahora: i64) -> bool {
        let cambio_cuenta = self
            .proveedores
            .get(proveedor)
            .and_then(|s| s.clave_cuenta.as_ref())
            .is_some_and(|vieja| lectura.clave_cuenta.as_ref() != Some(vieja));
        self.proveedores.insert(
            proveedor.to_string(),
            Instantanea {
                estado: EstadoProveedor::Listo,
                ventanas: lectura.ventanas,
                recogido_en: Some(ahora),
                clave_cuenta: lectura.clave_cuenta,
            },
        );
        cambio_cuenta
    }

    /// Aplica una lectura mala.
    ///
    /// The good thing about THAT supplier is preserved (old marking when it is already
    /// viejo) y no se toca el resto de proveedores.
    pub fn aplica_fallo(&mut self, proveedor: &str, error: &ErrorLectura) {
        let entrada = self
            .proveedores
            .entry(proveedor.to_string())
            .or_insert_with(|| Instantanea {
                estado: EstadoProveedor::Cargando,
                ventanas: Vec::new(),
                recogido_en: None,
                clave_cuenta: None,
            });
        let mensaje = error.mensaje().to_string();
        entrada.estado = match error {
            ErrorLectura::NoConfigurado(_) => EstadoProveedor::NoConfigurado(mensaje),
            ErrorLectura::FaltaSesion(_) => EstadoProveedor::FaltaSesion(mensaje),
            ErrorLectura::Limitado { .. } => EstadoProveedor::Limitado(mensaje),
            ErrorLectura::NoSoportado(_) => EstadoProveedor::NoSoportado(mensaje),
            ErrorLectura::TiempoAgotado(_) | ErrorLectura::Otro(_) => {
                if entrada.ventanas.is_empty() {
                    EstadoProveedor::Error(mensaje)
                } else {
                    EstadoProveedor::Viejo(mensaje)
                }
            }
        };
        // A session or configuration problem invalidates ESA data
        // account: they are from another account and are of no use.
        if matches!(
            entrada.estado,
            EstadoProveedor::FaltaSesion(_) | EstadoProveedor::NoConfigurado(_)
        ) {
            entrada.ventanas.clear();
            entrada.recogido_en = None;
            entrada.clave_cuenta = None;
        }
    }
}

/// La cuenta atrasada corta: `13m`, `18h`, `7d`.
///
/// If the reset has already passed, it is not invented: it says `checking reset` (that the
/// plan to restart is not proven just because the clock has passed).
#[must_use]
pub fn cuenta_atras(reinicia_en: i64, ahora: i64) -> String {
    let s = reinicia_en - ahora;
    if s <= 0 {
        return "checking reset".to_string();
    }
    let m = (s + 59) / 60;
    if m < 60 {
        return format!("{m}m");
    }
    let h = m / 60;
    if h < 48 {
        return format!("{h}h");
    }
    format!("{}d", h / 24)
}

/// El valor compacto de una ventana: `75% left` o `412 used`.
///
/// Without a valid denominator there is no percentage: the usage text appears.
#[must_use]
pub fn valor_ventana(ventana: &VentanaCuota) -> Option<String> {
    if let Some(queda) = ventana.porcentaje_restante() {
        return Some(format!("{}% left", queda.round() as i64));
    }
    ventana.usadas_unidades.map(|usado| {
        if usado.fract() == 0.0 {
            format!("{} used", usado as i64)
        } else {
            format!("{usado:.1} used")
        }
    })
}

/// La fila de una ventana: `Claude: 75% left | 7h`.
#[must_use]
pub fn fila_ventana(ventana: &VentanaCuota, ahora: i64, viejo: bool) -> Option<String> {
    let valor = valor_ventana(ventana)?;
    let mut fila = format!("{}: {valor}", ventana.etiqueta);
    if let Some(reinicio) = ventana.reinicia_en {
        fila.push_str(&format!(" | {}", cuenta_atras(reinicio, ahora)));
    }
    if viejo {
        fila.push_str(" (stale)");
    }
    Some(fila)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cerca(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    fn ventana_claude(usado: f64) -> VentanaCuota {
        let mut v = VentanaCuota::nuevo("claude:overall", "Claude");
        v.usado_pct = Some(usado);
        v
    }

    #[test]
    fn sin_denominador_valido_no_hay_porcentaje() {
        let mut v = VentanaCuota::nuevo("x", "X");
        assert_eq!(v.porcentaje_restante(), None);
        v.usado_pct = Some(f64::NAN);
        assert_eq!(v.porcentaje_restante(), None);
        v.usado_pct = None;
        v.usadas_unidades = Some(10.0);
        assert_eq!(v.porcentaje_restante(), None);
        v.total_unidades = Some(0.0);
        assert_eq!(v.porcentaje_restante(), None);
        v.total_unidades = Some(100.0);
        let queda = v.porcentaje_restante().unwrap();
        assert!(cerca(queda, 90.0), "{queda}");
        v.usado_pct = Some(63.0);
        assert!(cerca(v.porcentaje_restante().unwrap(), 37.0));
        v.usado_pct = Some(130.0);
        assert!(cerca(v.porcentaje_restante().unwrap(), 0.0));
        v.usado_pct = Some(-5.0);
        assert!(cerca(v.porcentaje_restante().unwrap(), 100.0));
    }

    #[test]
    fn el_ritmo_avisa_cerca_del_tope_y_se_pone_rojo_por_encima() {
        let ahora = 1_000_000i64;
        let mut v = VentanaCuota::nuevo("codex:primary", "Codex");
        v.ventana_segs = Some(SEMANA_SEGS);
        v.reinicia_en = Some(ahora + SEMANA_SEGS / 2);
        for (usado, esperado) in [
            (44.0, Ritmo::Verde),
            (45.0, Ritmo::Amarillo),
            (50.0, Ritmo::Amarillo),
            (51.0, Ritmo::Rojo),
        ] {
            v.usado_pct = Some(usado);
            assert_eq!(
                v.ritmo(ahora),
                Some(esperado),
                "{usado}% a mitad de ventana"
            );
        }
        // Outside the window (I've already restarted) nothing is projected.
        assert_eq!(v.ritmo(v.reinicia_en.unwrap()), None);
        // Sin datos de ventana tampoco.
        v.ventana_segs = None;
        assert_eq!(v.ritmo(ahora), None);
    }

    #[test]
    fn una_muestra_minuscula_al_principio_no_es_una_alarma() {
        let ahora = 1_000_000i64;
        let mut v = VentanaCuota::nuevo("x", "X");
        v.usado_pct = Some(5.0);
        v.ventana_segs = Some(SEMANA_SEGS);
        v.reinicia_en = Some(ahora + SEMANA_SEGS);
        assert_eq!(v.ritmo(ahora), Some(Ritmo::Verde));
    }

    #[test]
    fn un_fallo_de_refresco_no_convierte_en_viejo_un_dato_reciente() {
        let recogido = 1_000_000i64;
        let mut estado = EstadoProveedores::default();
        let mut v = VentanaCuota::nuevo("copilot:credits", "Copilot");
        v.usado_pct = Some(50.0);
        estado.aplica_exito(
            "copilot",
            Lectura {
                clave_cuenta: None,
                ventanas: vec![v],
            },
            recogido,
        );
        estado.aplica_fallo("copilot", &ErrorLectura::Otro("sin datos".to_string()));
        let instantanea = estado.instantanea("copilot").unwrap();
        assert!(matches!(instantanea.estado, EstadoProveedor::Viejo(_)));
        assert_eq!(instantanea.ventanas.len(), 1);
        // With recent data the bug is a bug, not "old data".
        assert!(!instantanea.es_vieja(recogido + STALE_AFTER_SECS - 1));
        assert!(instantanea.es_vieja(recogido + STALE_AFTER_SECS));
        let viejo = instantanea.es_vieja(recogido + STALE_AFTER_SECS);
        assert_eq!(
            fila_ventana(&instantanea.ventanas[0], recogido + STALE_AFTER_SECS, viejo),
            Some("Copilot: 50% left (stale)".to_string())
        );
    }

    #[test]
    fn un_fallo_de_un_proveedor_no_toca_los_datos_de_otro() {
        let ahora = 1_000_000i64;
        let mut estado = EstadoProveedores::default();
        estado.aplica_exito(
            "claude",
            Lectura {
                clave_cuenta: None,
                ventanas: vec![ventana_claude(10.0)],
            },
            ahora,
        );
        let mut codex = VentanaCuota::nuevo("codex:primary", "Codex");
        codex.usado_pct = Some(20.0);
        estado.aplica_exito(
            "codex",
            Lectura {
                clave_cuenta: None,
                ventanas: vec![codex],
            },
            ahora,
        );
        estado.aplica_fallo("claude", &ErrorLectura::TiempoAgotado("lento".to_string()));
        assert_eq!(estado.instantanea("codex").unwrap().ventanas.len(), 1);
        assert_eq!(estado.instantanea("claude").unwrap().ventanas.len(), 1);
        assert!(matches!(
            estado.instantanea("claude").unwrap().estado,
            EstadoProveedor::Viejo(_)
        ));
    }

    #[test]
    fn un_problema_de_sesion_invalida_los_datos_de_esa_cuenta() {
        let ahora = 1_000_000i64;
        let mut estado = EstadoProveedores::default();
        let mut v = VentanaCuota::nuevo("copilot:credits", "Copilot");
        v.usado_pct = Some(50.0);
        estado.aplica_exito(
            "copilot",
            Lectura {
                clave_cuenta: Some("u1".to_string()),
                ventanas: vec![v],
            },
            ahora,
        );
        estado.aplica_fallo(
            "copilot",
            &ErrorLectura::FaltaSesion("token rechazado".to_string()),
        );
        let instantanea = estado.instantanea("copilot").unwrap();
        assert!(instantanea.ventanas.is_empty());
        assert!(instantanea.clave_cuenta.is_none());
        assert!(matches!(
            instantanea.estado,
            EstadoProveedor::FaltaSesion(_)
        ));
    }

    #[test]
    fn la_cuenta_atras_no_inventa_un_reinicio() {
        let ahora = 1_000_000i64;
        assert_eq!(cuenta_atras(ahora + 7 * 24 * 3600, ahora), "7d");
        assert_eq!(cuenta_atras(ahora + 18 * 3600, ahora), "18h");
        assert_eq!(cuenta_atras(ahora + 47 * 3600, ahora), "47h");
        assert_eq!(cuenta_atras(ahora + 12 * 60, ahora), "12m");
        assert_eq!(cuenta_atras(ahora, ahora), "checking reset");
        assert_eq!(cuenta_atras(ahora - 10, ahora), "checking reset");
    }

    #[test]
    fn el_cambio_de_cuenta_se_avisa() {
        let ahora = 1_000_000i64;
        let mut estado = EstadoProveedores::default();
        let lectura = |cuenta: &str| Lectura {
            clave_cuenta: Some(cuenta.to_string()),
            ventanas: vec![VentanaCuota::nuevo("codex:primary", "Codex")],
        };
        assert!(!estado.aplica_exito("codex", lectura("a"), ahora));
        assert!(!estado.aplica_exito("codex", lectura("a"), ahora));
        assert!(estado.aplica_exito("codex", lectura("b"), ahora));
    }
}
