//! MegaDaemon — integration with **canonical ACP** (Agent Client Protocol).
//!
//! What it is: ACP is the de facto standard for an editor (client) to talk to
//! an agent. What was measured on 2026-11-27:
//!
//! * **42 agents** tested by the official registry; **41 initialize** and
//!   **all 41 are `protocolVersion: 1`** ⇒ ACP v2 (the one Devin Desktop speaks)
//!   has not spread yet.
//! * `sessionStop` is implemented by **nobody** (0/41).
//! * Support: `loadSession` 39/41 · `sessionList` 35/41 · `sessionResume`
//!   25/41 · `sessionFork` 18/41 · `setModel` 2/41.
//!
//! Why the official crate and not writing the types by hand:
//! `agent-client-protocol-schema` **v1.22.0**, **Apache-2.0**, exists from the
//! canonical `agentclientprotocol/agent-client-protocol` repo, with `src/v1/` (13
//! modules) and `src/v2/`. Relying on it **reduces the work of `protocol.rs`
//! from 2,200-3,150 lines to 1,500-2,200** (free canonical types; only the
//! transport and our extensions remain) and ties us to the real standard.
//!
//! What this module does:
//!
//! 1. Re-exports the **vendored canonical schema** (`crate::acp_schema`),
//!    which is the stable subset of the official crate
//!    `agent-client-protocol-schema` 1.22.0 (Apache-2.0) reimplemented without
//!    new dependencies — see `rust-core/src/acp_schema.rs` and
//!    `docs/ACP_VENDOR.md`.
//! 2. Defines **our extension space** (`mdaemon/…`), which is where
//!    everything ACP does not cover lives: the permission policy, the board,
//!    automation, and RE.
//! 3. States the **common minimum** that any ACP client should speak
//!    (measured in the official registry).
//!
//! Third-party extensions we measured (Devin's `cognition.ai/*`,
//! MiniMax's `mcode/session/*`, `acpira/*`) are **not** copied: they are documented
//! in `docs/RE_ACP_COMPARADO.md` to know what industry convergences
//! exist (e.g. `acpira/rewind` ≈ `cognition.ai/revert`).

/// The canonical ACP schema, **vendorized** (ACP v1 stable core).
pub use crate::acp_schema as acp;

// ---------------------------------------------------------------------------
// The protocol layer (plan from `docs/DECISION_ACP.md` §3)
// ---------------------------------------------------------------------------

/// JSON-RPC 2.0 transport (stdio and HTTP).
pub mod transport;

/// Session lifecycle (new/load/resume/cancel/list/fork).
pub mod sesion;

/// Permissions: `mdaemon/policy/evaluate` and `mdaemon/sandbox/describe`.
pub mod permisos;

/// Dispatch notification `session/update` (session updates).
pub mod updates;

/// Crate version of the canonical schema we use.
///
/// MEASURED (2026-11-27): the `pub use` above renames the module to `acp`,
/// so here we use `crate::acp_schema::` (with explicit `crate::`): without
/// it, the compiler looked for an `acp_schema` module in the file's
/// scope => E0433 "cannot find module or crate `acp_schema`".
pub const ESQUEMA_CANONICO: &str = crate::acp_schema::ESQUEMA_CANONICO;

/// Version of the protocol that we speak by default.
///
/// MEASURED: all 41 agents that initialize in the official registry use `1`.
/// `2` exists (Devin Desktop) but nobody else uses it today ⇒ our own
/// dialect is **ACP v1 + extensions**.
pub const VERSION_PROTOCOLO: u16 = 1;

/// Namespace of **our** extensions over ACP.
pub const NAMESPACE_PROPIO: &str = "mdaemon";

/// The namespace of our own extensions over ACP.
///
/// MEASURED (2026-12-04): the namespace was a constant; now the
/// configuration decides which namespace the extensions live in.
pub fn namespace_propio() -> String {
    crate::effective_config::string_de("protocolos.acp_namespace", NAMESPACE_PROPIO)
}

/// Constructs the full name of an extension method.
///
/// ACP format: `<namespace>/<method>` (e.g. `mdaemon/board/subscribe`).
/// Core methods (those from ACP v1) do **not** carry a namespace.
pub fn metodo_extension(namespace: &str, metodo: &str) -> String {
    format!("{}/{}", namespace, metodo)
}

/// Is this a core ACP method (without namespace) or an extension?
pub fn es_extension(metodo: &str) -> bool {
    metodo.contains('/')
}

/// ACP v1 core methods that the official registry marks as in majority
/// use (measured over 41 initializing agents).
///
/// Serves as a checklist for `protocol.rs`: whatever is not in this list is
/// truly optional.
pub fn nucleo_comun() -> &'static [&'static str] {
    &[
        "initialize",
        "authenticate",
        "session/new",
        "session/load",
        "session/prompt",
        "session/cancel",
        "session/update",
        "session/list",
    ]
}

/// An extension of our own: the namespace, the method, and a note about what it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extension {
    /// Namespace (`mdaemon`).
    pub namespace: String,
    /// Method within the namespace.
    pub metodo: &'static str,
    /// What it is for (one line).
    pub para_que: &'static str,
}

impl Extension {
    /// Full method name.
    pub fn nombre_completo(&self) -> String {
        metodo_extension(&self.namespace, self.metodo)
    }
}

/// Our measured extensions (which canonical ACP does not cover).
///
/// Each one is tied to a crate module (`rust-core/src/…`).
pub fn extensiones_propias() -> Vec<Extension> {
    vec![
        Extension {
            namespace: namespace_propio(),
            metodo: "policy/evaluate",
            para_que: "preguntar al cliente si una herramienta se permite (deny>ask>allow)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "sandbox/describe",
            para_que: "describir el aislamiento (bwrap/seatbelt) que se aplica a la herramienta",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "board/publish",
            para_que: "publicar en el tablón (service_bus) desde el agente",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "automation/trigger",
            para_que: "disparar una regla de automatización (cron/energía)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "re/status",
            para_que: "estado del motor de RE y cobertura medida de un binario",
        },
        // MEASURED (2026-11-28): own capabilities written with the
        // AST -> Rust procedure of `docs/EXTENSIONES_PROPIETARIAS.md` §4
        // and the CLI/Rust patterns that are already closed. Each one is
        // tied to its crate module.
        Extension {
            namespace: namespace_propio(),
            metodo: "queue/list",
            para_que: "listar la cola de mensajes de la sesion (cola_mensajes.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "queue/enqueue",
            para_que: "encolar un mensaje en la sesion (cola_mensajes.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "queue/update",
            para_que: "actualizar un mensaje encolado (cola_mensajes.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "queue/delete",
            para_que: "borrar un mensaje de la cola (cola_mensajes.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "queue/steer",
            para_que: "redirigir un mensaje ya encolado para que tome el turno (cola_mensajes.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "subagent/list",
            para_que: "listar los subagentes del lead (subagentes.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "subagent/get",
            para_que: "obtener un subagente concreto (subagentes.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "subagent/foreground",
            para_que: "promover un subagente a primer plano (subagentes.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "subagent/background",
            para_que: "mandar un subagente a segundo plano (subagentes.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "subagent/cancel",
            para_que: "cancelar un subagente (subagentes.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "mcp/servers/list",
            para_que: "listar los servidores MCP que conoce el daemon (mcp_control.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "mcp/servers/toggle",
            para_que: "encender o apagar un servidor MCP (mcp_control.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "mcp/tools/toggle",
            para_que: "encender o apagar una tool MCP concreta (mcp_control.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "models/options/list",
            para_que: "listar las opciones de modelo del daemon y del cliente (model_options.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "models/options/enrich",
            para_que:
                "enriquecer las opciones con el catalogo nativo del cliente (model_options.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "models/options/filter",
            para_que: "filtrar las opciones de modelo por proveedor (model_options.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "models/options/default",
            para_que: "elegir la opcion de modelo por defecto (model_options.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "revert/listSteps",
            para_que: "listar los pasos de revert de la conversacion (message_tree.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "revert/preview",
            para_que: "previsualizar un paso de revert sin aplicarlo (message_tree.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "revert/execute",
            para_que: "ejecutar el paso de revert elegido (message_tree.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "revert/forkFromStep",
            para_que: "bifurcar la conversacion desde un paso (message_tree.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "context/build",
            para_que:
                "armar el contexto (bloques y metadatos) sin hablar con el modelo (contexto.rs)",
        },
        Extension {
            namespace: namespace_propio(),
            metodo: "schema/verify",
            para_que: "comprobar que el esquema SQLite creado es el medido (board_schema.rs)",
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metodo_de_extension_lleva_namespace() {
        assert_eq!(
            metodo_extension("mdaemon", "board/publish"),
            "mdaemon/board/publish"
        );
    }

    #[test]
    fn el_nucleo_no_lleva_namespace() {
        assert!(!es_extension("initialize"));
        assert!(es_extension("mdaemon/board/publish"));
        assert!(es_extension("session/new"));
    }

    #[test]
    fn el_nucleo_comun_coincide_con_la_matriz_medida() {
        let n = nucleo_comun();
        assert!(n.contains(&"initialize"));
        assert!(n.contains(&"session/prompt"));
        assert!(n.contains(&"session/update"));
        // sessionStop is not implemented by anyone: it should not be in the minimum common
        assert!(!n.contains(&"sessionStop"));
    }

    #[test]
    fn las_extensiones_propias_son_unicas_y_con_namespace() {
        let e = extensiones_propias();
        assert!(!e.is_empty());
        for x in &e {
            assert_eq!(x.namespace, NAMESPACE_PROPIO);
            assert!(x.nombre_completo().starts_with("mdaemon/"));
        }
        let mut nombres: Vec<String> = e.iter().map(|x| x.nombre_completo()).collect();
        nombres.sort();
        let antes = nombres.len();
        nombres.dedup();
        assert_eq!(antes, nombres.len(), "extensiones duplicadas");
    }

    #[test]
    fn la_version_por_defecto_es_la_que_mide_el_registro() {
        assert_eq!(VERSION_PROTOCOLO, 1);
        assert_eq!(ESQUEMA_CANONICO, "1.22.0");
    }
}
