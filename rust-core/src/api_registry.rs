//! The ONE registry of the API.
//!
//! MEASURED (2026-12-03): the daemon served 99 v1 routes and 66 v2 routes
//! with no map between them: the boss called the API "a mess".  This
//! module is that map, and a TEST keeps it honest: every v1 route of the
//! server has to be in this table, so a new route cannot appear without
//! saying what it is.
//!
//! THE CLASSES
//! ----------
//! * [`Clase::Canonica`] - the v2 route: the UI talks to it.
//! * [`Clase::Superada`] - a v1 route that still works but has a canonical
//!   v2 equivalent: the new one is the one to use.
//! * [`Clase::Protocolo`] - it must stay exactly as it is: a probe, the
//!   session exchange, the MCP dispatcher or the OpenAI-compatible chat.
//! * [`Clase::Capacidad`] - a capability (RE, device, sync, antigravity):
//!   it is part of the tool API, not of a version.
//!
//! The map is published at `GET /api/v2/routes`.
use serde_json::{json, Value};

/// What a route is, and what replaces it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clase {
    /// The canonical v2 route.
    Canonica,
    /// A v1 route with a canonical v2 equivalent.
    Superada(&'static str),
    /// A protocol route: it stays exactly as it is.
    Protocolo,
    /// A capability route (the tool API).
    Capacidad,
}

impl Clase {
    /// The name of the class (stable, for the API and the UI).
    pub fn as_str(&self) -> &'static str {
        match self {
            Clase::Canonica => "canonica",
            Clase::Superada(_) => "superada",
            Clase::Protocolo => "protocolo",
            Clase::Capacidad => "capacidad",
        }
    }

    /// The canonical v2 route of this one (if any).
    pub fn canonica(&self) -> Option<&'static str> {
        match self {
            Clase::Canonica => None,
            Clase::Superada(c) => Some(c),
            Clase::Protocolo | Clase::Capacidad => None,
        }
    }

    /// Is this route deprecated in favour of another one?
    pub fn superada(&self) -> bool {
        matches!(self, Clase::Superada(_))
    }
}

/// Every v1 route of the server and what it is.
///
/// GENERATED from the server source and checked by a test: the table and
/// the code have to say the same thing.
pub const RUTAS_V1: &[(&str, Clase)] = &[
    ("/api/alerts", Clase::Superada("/api/v2/alerts")),
    (
        "/api/antigravity/diagnostico",
        Clase::Superada("/api/v2/diagnostico"),
    ),
    (
        "/api/antigravity/estado",
        Clase::Superada("/api/v2/antigravity"),
    ),
    (
        "/api/antigravity/modelos",
        Clase::Superada("/api/v2/antigravity/models"),
    ),
    (
        "/api/antigravity/sesiones",
        Clase::Superada("/api/v2/antigravity/conversations"),
    ),
    (
        "/api/antigravity/sessions",
        Clase::Superada("/api/v2/antigravity/conversations"),
    ),
    (
        "/api/antigravity/stream",
        Clase::Superada("/api/v2/antigravity/conversation"),
    ),
    ("/api/autorreparar", Clase::Capacidad),
    ("/api/bindiff", Clase::Capacidad),
    ("/api/brain_query", Clase::Superada("/api/v2/agentic")),
    ("/api/brain_status", Clase::Capacidad),
    ("/api/budget", Clase::Superada("/api/v2/delegation")),
    ("/api/capabilities", Clase::Superada("/api/v2/dashboard")),
    ("/api/carve_extract", Clase::Capacidad),
    ("/api/catalog", Clase::Superada("/api/v2/routes")),
    ("/api/cfg_lift", Clase::Capacidad),
    ("/api/chat", Clase::Protocolo),
    ("/api/chat_upload", Clase::Protocolo),
    ("/api/cirx_analyze", Clase::Capacidad),
    ("/api/clipboard", Clase::Capacidad),
    ("/api/coding/run", Clase::Capacidad),
    ("/api/coding/sessions", Clase::Capacidad),
    ("/api/conversations/list", Clase::Capacidad),
    ("/api/conversations/search", Clase::Capacidad),
    ("/api/credenciales", Clase::Capacidad),
    ("/api/crypto_scan", Clase::Capacidad),
    ("/api/deobfuscate", Clase::Capacidad),
    ("/api/devlog", Clase::Superada("/api/v2/devlog")),
    ("/api/die_binwalk", Clase::Capacidad),
    ("/api/disassemble", Clase::Capacidad),
    ("/api/dumper_extract", Clase::Capacidad),
    ("/api/entropy_scan", Clase::Capacidad),
    ("/api/extractor/action", Clase::Capacidad),
    ("/api/frida_generate", Clase::Capacidad),
    ("/api/hardware_telemetry", Clase::Capacidad),
    ("/api/health", Clase::Protocolo),
    ("/api/hex_inspect", Clase::Capacidad),
    ("/api/hw_mmio", Clase::Capacidad),
    ("/api/input", Clase::Capacidad),
    ("/api/kaitai_parse", Clase::Capacidad),
    ("/api/live", Clase::Capacidad),
    ("/api/live_frame", Clase::Capacidad),
    ("/api/live_frame.jpg", Clase::Protocolo),
    ("/api/live_frame_jpg", Clase::Capacidad),
    ("/api/live_procs", Clase::Capacidad),
    ("/api/llm_agent", Clase::Superada("/api/v2/agentic")),
    ("/api/llm_route", Clase::Superada("/api/v2/llm")),
    ("/api/locate_roms", Clase::Capacidad),
    ("/api/mantenimiento", Clase::Capacidad),
    ("/api/mba_simplify", Clase::Capacidad),
    ("/api/memory_freeze", Clase::Capacidad),
    ("/api/metrics", Clase::Protocolo),
    ("/api/minidaemon", Clase::Capacidad),
    ("/api/multiplatform", Clase::Capacidad),
    ("/api/npu_bench", Clase::Capacidad),
    ("/api/npu_cv", Clase::Capacidad),
    ("/api/npu_status", Clase::Capacidad),
    ("/api/pattern_scan", Clase::Capacidad),
    ("/api/peers", Clase::Superada("/api/v2/nodes")),
    ("/api/ping", Clase::Protocolo),
    ("/api/pointer_scan", Clase::Capacidad),
    ("/api/power", Clase::Capacidad),
    ("/api/profile", Clase::Capacidad),
    ("/api/providers", Clase::Superada("/api/v2/llm")),
    ("/api/providers/test", Clase::Capacidad),
    ("/api/purge_cache", Clase::Capacidad),
    ("/api/quota", Clase::Superada("/api/v2/quota")),
    ("/api/rea_analyze", Clase::Capacidad),
    ("/api/remote_auth", Clase::Protocolo),
    ("/api/reparar", Clase::Capacidad),
    ("/api/rescate", Clase::Capacidad),
    ("/api/resonance", Clase::Capacidad),
    ("/api/retro_hook", Clase::Capacidad),
    ("/api/rizin", Clase::Capacidad),
    ("/api/roadmap", Clase::Capacidad),
    ("/api/run_vla", Clase::Capacidad),
    ("/api/runners/control", Clase::Capacidad),
    ("/api/service_bus", Clase::Superada("/api/v2/nodes")),
    ("/api/session/exchange", Clase::Protocolo),
    ("/api/signing_vault", Clase::Capacidad),
    ("/api/snapshot_diff", Clase::Capacidad),
    ("/api/status", Clase::Superada("/api/v2/dashboard")),
    ("/api/stores", Clase::Capacidad),
    ("/api/symbolic", Clase::Capacidad),
    ("/api/sync/harvest", Clase::Capacidad),
    ("/api/sync/ingest", Clase::Capacidad),
    ("/api/sync/run", Clase::Capacidad),
    ("/api/sync/status", Clase::Capacidad),
    ("/api/sync/web", Clase::Capacidad),
    ("/api/tasks", Clase::Superada("/api/v2/tasks")),
    ("/api/tile_render", Clase::Capacidad),
    ("/api/trigger_boost", Clase::Capacidad),
    ("/api/unifier_status", Clase::Capacidad),
    ("/api/uploads", Clase::Capacidad),
    ("/api/vision_start", Clase::Capacidad),
    ("/api/vision_status", Clase::Capacidad),
    ("/api/vision_stop", Clase::Capacidad),
    ("/api/vla", Clase::Capacidad),
    ("/api/voice", Clase::Superada("/api/v2/voice")),
];

/// The class of a v1 route.
pub fn clase_de(ruta: &str) -> Option<Clase> {
    RUTAS_V1.iter().find(|(r, _)| *r == ruta).map(|(_, c)| *c)
}

/// The canonical v2 route of a v1 route (if it has one).
pub fn canonica_de(ruta: &str) -> Option<&'static str> {
    clase_de(ruta).and_then(|c| c.canonica())
}

/// The published map: the v2 routes (canonical) and the v1 routes with
/// their class.
pub fn mapa() -> Value {
    let v2: Vec<Value> = crate::webui::api_v2_routes()
        .iter()
        .map(|(m, p)| json!({ "method": m, "path": p, "class": "canonica" }))
        .collect();
    let v1: Vec<Value> = RUTAS_V1
        .iter()
        .map(|(r, c)| {
            json!({
                "method": "*",
                "path": r,
                "class": c.as_str(),
                "canonical": c.canonica(),
            })
        })
        .collect();
    let superadas = RUTAS_V1.iter().filter(|(_, c)| c.superada()).count();
    json!({
        "ok": true,
        "canonical_api": "/api/v2",
        "v2_count": v2.len(),
        "v1_count": v1.len(),
        "v1_superseded": superadas,
        "v2": v2,
        "v1": v1,
        "note": "the v1 routes still work; the ones marked superseded have a canonical v2 route",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ninguna_ruta_v1_fuera_del_registro() {
        // MEASURED (2026-12-03): 99 rutas v1 en el servidor.  Si aparece una
        // nueva, este test falla: hay que decir que clase tiene.
        let src = include_str!("cockpit_server.rs");
        let en_el_codigo = crate::webui::v1_routes_desde_fuente(src);
        let mut unicas: Vec<&str> = Vec::new();
        for (_, p) in &en_el_codigo {
            if !unicas.contains(&p.as_str()) {
                unicas.push(p.as_str());
            }
        }
        unicas.sort();
        assert_eq!(
            unicas.len(),
            RUTAS_V1.len(),
            "the registry and the server disagree: {:?}",
            unicas
        );
        for p in unicas {
            assert!(
                RUTAS_V1.iter().any(|(r, _)| *r == p),
                "the route {} is not in the registry",
                p
            );
        }
    }

    #[test]
    fn el_registro_no_tiene_rutas_repetidas() {
        let mut vistas: Vec<&str> = Vec::new();
        for (r, _) in RUTAS_V1 {
            assert!(
                !vistas.contains(r),
                "the route {} is twice in the registry",
                r
            );
            vistas.push(r);
        }
    }

    #[test]
    fn las_superadas_dicen_cual_es_la_canonica() {
        // MEDIDO (2026-12-03): la cabecera X-MegaDaemon-Canonical sale de
        // aqui.  Si esto se rompe, la respuesta de una ruta v1 superada
        // deja de decir donde migrar.
        assert_eq!(canonica_de("/api/status"), Some("/api/v2/dashboard"));
        assert_eq!(canonica_de("/api/tasks"), Some("/api/v2/tasks"));
        assert_eq!(canonica_de("/api/quota"), Some("/api/v2/quota"));
        assert_eq!(canonica_de("/api/voice"), Some("/api/v2/voice"));
        // Una ruta que NO esta superada no dice nada.
        assert_eq!(canonica_de("/api/live"), None);
        assert_eq!(canonica_de("/api/uploads"), None);
    }

    #[test]
    fn las_superadas_apuntan_a_una_ruta_v2_real() {
        let v2: Vec<&str> = crate::webui::api_v2_routes()
            .iter()
            .map(|(_, p)| *p)
            .collect();
        for (r, c) in RUTAS_V1 {
            if let Clase::Superada(destino) = c {
                assert!(
                    v2.contains(destino),
                    "{} points to {}, which is not a v2 route",
                    r,
                    destino
                );
            }
        }
    }
}
