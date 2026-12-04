//! MegaDaemon v13.4 — Origen de la ruta: por que este turno va aqui.
//!
//! Qué trae: cuando el daemon decide con que proveedor y con que modelo habla,
//! **anota de donde salio esa decision**. No se deduce despues mirando el
//! par proveedor/modelo (eso no dice si fue una ruta fija, el clasificador
//! automatico o el valor por defecto declarado).
//!
//! De donde sale (puerto): `codewhale-hq/Codewhale`,
//! `crates/engine/src/turn_route_plan.rs` (`plan_turn_route`,
//! `PlannedTurnRoute`, `TurnRoutingSource`). Alli el planificador es **una
//! sola implementacion**: la vista previa llama al mismo planificador que el
//! despacho, asi que la vista previa no puede prometer un proveedor distinto
//! del que se usara. Y el clasificador automatico **nunca inspecciona el texto
//! de la peticion**: si no hay senal del clasificador, se usa el valor por
//! defecto declarado.
//!
//! Donde se usa en el daemon: `crate::agent_core` (el plan de un turno) y
//! `crate::delegate` (el recibo de la delegacion).
//!
//! Convenciones: nada de `panic` ni de `unwrap` fuera de los tests; los
//! identificadores van en ingles y los doc comments en espanol.

/// De donde salio la ruta elegida para un turno.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoutingSource {
    /// La ruta fija activa se uso tal cual. No se adivina por que se instalo.
    ActiveFixedRoute,
    /// El enrutado automatico uso la senal del clasificador del proveedor.
    AutoProviderClassifier,
    /// El enrutado automatico cayo en el valor por defecto declarado: no
    /// hubo senal del clasificador y **el texto de la peticion no se inspiro**.
    AutoLocalFallback,
}

impl RoutingSource {
    /// Etiqueta estable de procedencia, para el recibo.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ActiveFixedRoute => "active-fixed-route",
            Self::AutoProviderClassifier => "auto-provider-classifier",
            Self::AutoLocalFallback => "auto-local-fallback",
        }
    }
}

/// La ruta de un turno, con su procedencia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteDecision {
    /// Proveedor efectivo.
    pub provider: String,
    /// Modelo efectivo.
    pub model: String,
    /// De donde salio la eleccion.
    pub source: RoutingSource,
}

/// De donde salio la ruta, segun el modo y la senal del clasificador.
///
/// El enrutado automatico, si no tiene senal, cae en el valor por defecto
/// declarado. El texto de la peticion no se mira jamas: por eso esta funcion
/// no lo recibe.
#[must_use]
pub const fn resolve_route_source(auto_model: bool, classifier_signal: bool) -> RoutingSource {
    if !auto_model {
        return RoutingSource::ActiveFixedRoute;
    }
    if classifier_signal {
        RoutingSource::AutoProviderClassifier
    } else {
        RoutingSource::AutoLocalFallback
    }
}

/// Calcula la ruta de un turno.
///
/// - Con la ruta fija activa: se usa tal cual (`ActiveFixedRoute`).
/// - Con enrutado automatico y senal del clasificador: se usa el proveedor y
///   el modelo que propone el clasificador (`AutoProviderClassifier`).
/// - Con enrutado automatico y sin senal: se usa el **valor por defecto
///   declarado** (`AutoLocalFallback`), nunca algo deducido del texto.
#[must_use]
pub fn plan_route(
    fixed_provider: &str,
    fixed_model: &str,
    default_provider: &str,
    default_model: &str,
    auto_model: bool,
    classifier_signal: Option<(String, String)>,
) -> RouteDecision {
    let source = resolve_route_source(auto_model, classifier_signal.is_some());
    match (auto_model, classifier_signal) {
        (false, _) => RouteDecision {
            provider: fixed_provider.to_string(),
            model: fixed_model.to_string(),
            source,
        },
        (true, Some((provider, model))) => RouteDecision {
            provider,
            model,
            source,
        },
        (true, None) => RouteDecision {
            provider: default_provider.to_string(),
            model: default_model.to_string(),
            source,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fixed_route_is_used_unchanged() {
        let decision = plan_route("openai", "gpt-5", "anthropic", "claude", false, None);
        assert_eq!(decision.provider, "openai");
        assert_eq!(decision.model, "gpt-5");
        assert_eq!(decision.source, RoutingSource::ActiveFixedRoute);
        assert_eq!(decision.source.label(), "active-fixed-route");
    }

    #[test]
    fn the_classifier_signal_decides_when_there_is_one() {
        let signal = Some(("anthropic".to_string(), "claude-x".to_string()));
        let decision = plan_route("openai", "gpt-5", "local", "default", true, signal);
        assert_eq!(decision.provider, "anthropic");
        assert_eq!(decision.model, "claude-x");
        assert_eq!(decision.source, RoutingSource::AutoProviderClassifier);
        assert_eq!(decision.source.label(), "auto-provider-classifier");
    }

    #[test]
    fn without_a_signal_the_declared_default_wins() {
        let decision = plan_route("openai", "gpt-5", "local", "default", true, None);
        assert_eq!(decision.provider, "local");
        assert_eq!(decision.model, "default");
        assert_eq!(decision.source, RoutingSource::AutoLocalFallback);
        assert_eq!(decision.source.label(), "auto-local-fallback");
    }

    #[test]
    fn the_fallback_never_reads_the_request() {
        // La funcion no recibe el texto de la peticion: eso es la garantia de
        // que el enrutado automatico no la inspecciona.
        let decision = plan_route("openai", "gpt-5", "local", "default", true, None);
        assert_ne!(decision.model, "gpt-5");
        assert_eq!(decision.model, "default");
    }
}
