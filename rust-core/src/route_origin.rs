//! MegaDaemon v13.4 — Origin of the route: why this turn goes here.
//!
//! What it brings: when the daemon decides which provider and which model it talks to,
//! **note where that decision came from**. It is not deduced after looking at the
//! supplier/model pair (that doesn't say if it was a fixed route, the classifier
//! automatic or the declared default value).
//!
//! De donde sale (puerto): `codewhale-hq/Codewhale`,
//! `crates/engine/src/turn_route_plan.rs` (`plan_turn_route`,
//! `PlannedTurnRoute`, `TurnRoutingSource`). Alli el planificador es **una
//! single implementation**: the preview calls the same scheduler as the
//! dispatch, so the preview cannot promise a different supplier
//! of the one that was used. And the automatic classifier **never inspects the text
//! of the request**: if there is no signal from the classifier, the value by
//! defecto declarado.
//!
//! Donde se usa en el daemon: `crate::agent_core` (el plan de un turno) y
//! `crate::delegate` (el recibo de la delegacion).
//!
//! Convenciones: nada de `panic` ni de `unwrap` fuera de los tests; los
//! Identifiers are in English and the doc comments are in Spanish.

/// Where did the chosen route for a shift come from?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoutingSource {
    /// The active fixed route was used as is. It is not clear why it was installed.
    ActiveFixedRoute,
    /// Automatic routing used the provider's classifier signal.
    AutoProviderClassifier,
    /// Automatic routing fell to the declared default value: no
    /// There was a signal from the classifier and **the text of the request was not inspired**.
    AutoLocalFallback,
}

impl RoutingSource {
    /// Stable label of origin, for receipt.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ActiveFixedRoute => "active-fixed-route",
            Self::AutoProviderClassifier => "auto-provider-classifier",
            Self::AutoLocalFallback => "auto-local-fallback",
        }
    }
}

/// The route of a shift, with its origin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteDecision {
    /// Proveedor efectivo.
    pub provider: String,
    /// Modelo efectivo.
    pub model: String,
    /// Where did the choice come from?
    pub source: RoutingSource,
}

/// Where did the route come from, according to the mode and the classifier signal.
///
/// Automatic routing, if there is no signal, falls to the default value
/// declared. The text of the request is never seen: that's why this function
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

/// Calculate the route of a turn.
///
/// - With active fixed route: used as is (`ActiveFixedRoute`).
/// - With automatic routing and classifier signal: the provider is used and
///   el modelo que propone el clasificador (`AutoProviderClassifier`).
/// - With automatic routing and no signal: **default value is used
/// declared** (`AutoLocalFallback`), never something inferred from the text.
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
        // The function does not receive the text of the request: that is the guarantee of
        // that automatic routing does not inspect it.
        let decision = plan_route("openai", "gpt-5", "local", "default", true, None);
        assert_ne!(decision.model, "gpt-5");
        assert_eq!(decision.model, "default");
    }
}
