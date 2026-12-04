//! MegaDaemon v13.4 — Techo de salida con procedencia.
//!
//! Qué trae: cuando el daemon pide una respuesta a un LLM y tiene que decidir
//! `max_tokens`, ese numero **siempre lleva consigo de donde sale**. La
//! ausencia de un dato en el catalogo **no es permiso**: si el catalogo no
//! describe el modelo se aplica un tope conservador y se etiqueta como tal; si
//! la ruta declara de verdad que no publica techo, entonces no hay tope, pero
//! tambien se dice.
//!
//! De donde sale (puerto): `codewhale-hq/Codewhale`,
//! `crates/engine/src/route_budget.rs` (`OutputCeilingSource`,
//! `output_ceiling_source`, `effective_max_output_tokens_for_route`). Alli el
//! enum lleva el valor **y** su procedencia (`Documented`, `Uncatalogued`,
//! `Unverified`, `RouteDeclaredUnknown`), y el tope efectivo es la
//! interseccion de lo pedido, lo de la ruta y lo del catalogo.
//!
//! Donde se usa en el daemon: `crate::delegate` (cada delegacion deja en el
//! recibo de donde salio el tope) y `crate::llm_gateway` (el recorte se
//! aplica antes de llamar al proveedor).
//!
//! Convenciones: nada de `panic` ni de `unwrap` fuera de los tests; la API
//! publica es tolerante (`ok:false` + motivo) y devuelve `serde_json::Value`.

use serde_json::{json, Value};

/// Procedencia de un techo de salida.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CeilingSource {
    /// El catalogo publica un techo exacto o conservador.
    Documented(u32),
    /// El catalogo no tiene fila para este modelo: se recorta a un tope
    /// conservador. La ausencia no es permiso.
    Uncatalogued(u32),
    /// La ruta no publica un tope en el que apoyarse, pero hay un suelo
    /// defendible: se recorta y se declara como supuesto.
    Unverified(u32),
    /// La ruta declara de verdad que no publica techo: no se recorta.
    RouteDeclaredUnknown,
}

impl CeilingSource {
    /// El tope con el que hay que intersectar lo pedido, si hay alguno.
    #[must_use]
    pub const fn clamp_tokens(self) -> Option<u32> {
        match self {
            Self::Documented(tokens) | Self::Uncatalogued(tokens) | Self::Unverified(tokens) => {
                Some(tokens)
            }
            Self::RouteDeclaredUnknown => None,
        }
    }

    /// Etiqueta estable de procedencia, para el recibo.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Documented(_) => "documented",
            Self::Uncatalogued(_) => "uncatalogued",
            Self::RouteDeclaredUnknown => "route-declared",
            Self::Unverified(_) => "unverified",
        }
    }
}

/// El techo de salida que se aplica, con su procedencia y con la restriccion
/// que lo limito.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ceiling {
    /// Tokens de salida que se piden como mucho.
    pub max_output_tokens: u32,
    /// De donde sale ese numero.
    pub source: CeilingSource,
    /// Que limite decidio el valor final (`requested`, `route`, `source`,
    /// `automatic`).
    pub limited_by: &'static str,
}

/// Calcula la procedencia del techo.
///
/// - Si el catalogo tiene fila (`catalog`), el techo esta **documentado**.
/// - Si no la tiene y la ruta declara que no publica techo, **no hay tope**.
/// - Si no la tiene y la ruta no lo declara, se aplica un tope **conservador**
///   (`conservative_default`): la ausencia de dato no es permiso.
/// - Si hay un suelo explicito (`explicit_floor`, por politica de la familia
///   del modelo), se aplica como **supuesto** (`Unverified`).
#[must_use]
pub fn ceiling_source(
    catalog: Option<u32>,
    route_declares_unknown: bool,
    explicit_floor: Option<u32>,
    conservative_default: u32,
) -> CeilingSource {
    if let Some(tokens) = catalog {
        return CeilingSource::Documented(tokens);
    }
    if let Some(floor) = explicit_floor {
        return CeilingSource::Unverified(floor);
    }
    if route_declares_unknown {
        return CeilingSource::RouteDeclaredUnknown;
    }
    CeilingSource::Uncatalogued(conservative_default)
}

/// Calcula el tope efectivo: la interseccion de lo pedido, lo que permite la
/// ruta, lo que dice la procedencia y el tope automatico del daemon.
#[must_use]
pub fn effective_ceiling(
    requested: Option<u32>,
    route_cap: Option<u32>,
    source: CeilingSource,
    automatic_cap: u32,
) -> Ceiling {
    let mut value = requested.unwrap_or(automatic_cap);
    // Sin peticiones explicita manda el tope automatico del daemon.
    let mut limited_by = if requested.is_some() {
        "requested"
    } else {
        "automatic"
    };

    if let Some(route) = route_cap {
        if route < value {
            value = route;
            limited_by = "route";
        }
    }
    if let Some(clamp) = source.clamp_tokens() {
        if clamp < value {
            value = clamp;
            limited_by = "source";
        }
    }
    if automatic_cap < value {
        value = automatic_cap;
        limited_by = "automatic";
    }

    Ceiling {
        max_output_tokens: value,
        source,
        limited_by,
    }
}

/// API publica en JSON: el techo efectivo con su procedencia, o el motivo del
/// fallo. Nunca lanza excepcion.
#[must_use]
pub fn ceiling_json(
    requested: Option<u32>,
    route_cap: Option<u32>,
    catalog: Option<u32>,
    route_declares_unknown: bool,
    explicit_floor: Option<u32>,
    conservative_default: u32,
    automatic_cap: u32,
) -> Value {
    if automatic_cap == 0 {
        return json!({
            "ok": false,
            "motivo": "el tope automatico tiene que ser mayor que cero",
        });
    }
    let source = ceiling_source(
        catalog,
        route_declares_unknown,
        explicit_floor,
        conservative_default,
    );
    let ceiling = effective_ceiling(requested, route_cap, source, automatic_cap);
    json!({
        "ok": true,
        "max_output_tokens": ceiling.max_output_tokens,
        "source": ceiling.source.as_str(),
        "limited_by": ceiling.limited_by,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_catalogue_row_is_documented() {
        let source = ceiling_source(Some(8192), false, None, 4096);
        assert_eq!(source, CeilingSource::Documented(8192));
        assert_eq!(source.as_str(), "documented");
        assert_eq!(source.clamp_tokens(), Some(8192));
    }

    #[test]
    fn absence_of_a_row_is_not_permission() {
        let source = ceiling_source(None, false, None, 4096);
        assert_eq!(source, CeilingSource::Uncatalogued(4096));
        assert_eq!(source.clamp_tokens(), Some(4096));
    }

    #[test]
    fn a_route_that_declares_no_ceiling_is_not_clamped() {
        let source = ceiling_source(None, true, None, 4096);
        assert_eq!(source, CeilingSource::RouteDeclaredUnknown);
        assert_eq!(source.clamp_tokens(), None);
        let ceiling = effective_ceiling(Some(32000), None, source, 64000);
        assert_eq!(ceiling.max_output_tokens, 32000);
    }

    #[test]
    fn an_explicit_floor_is_declared_as_an_assumption() {
        let source = ceiling_source(None, false, Some(64_000), 4096);
        assert_eq!(source, CeilingSource::Unverified(64_000));
        assert_eq!(source.as_str(), "unverified");
    }

    #[test]
    fn the_effective_ceiling_is_the_intersection() {
        let source = CeilingSource::Documented(8192);
        let ceiling = effective_ceiling(Some(1000), Some(2000), source, 64000);
        assert_eq!(ceiling.max_output_tokens, 1000);
        assert_eq!(ceiling.limited_by, "requested");

        let ceiling = effective_ceiling(Some(100_000), Some(2000), source, 64000);
        assert_eq!(ceiling.max_output_tokens, 2000);
        assert_eq!(ceiling.limited_by, "route");

        let ceiling = effective_ceiling(Some(100_000), None, source, 64000);
        assert_eq!(ceiling.max_output_tokens, 8192);
        assert_eq!(ceiling.limited_by, "source");

        let ceiling = effective_ceiling(None, None, source, 4096);
        assert_eq!(ceiling.max_output_tokens, 4096);
        assert_eq!(ceiling.limited_by, "automatic");
    }

    #[test]
    fn json_api_carries_the_provenance() {
        let value = ceiling_json(Some(100_000), None, None, false, None, 4096, 64000);
        assert_eq!(value["ok"], json!(true));
        assert_eq!(value["max_output_tokens"], json!(4096));
        assert_eq!(value["source"], json!("uncatalogued"));

        let ko = ceiling_json(None, None, None, false, None, 4096, 0);
        assert_eq!(ko["ok"], json!(false));
        assert!(ko["motivo"].as_str().is_some_and(|m| !m.is_empty()));
    }
}
