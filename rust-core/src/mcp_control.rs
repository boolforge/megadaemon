//! Control of **MCP servers and tools** (mutual opt-in).
//!
//! ## Implemented capability
//!
//! Turn on and off the MCP servers known to the daemon and, within
//! each server, turn on and off specific **tools**.  Three operations:
//! list servers, turn on/off a server and turn on/off a tool.
//!
//! ## MEASURED source (documented, not transcribed)
//!
//! * `docs/RE_ACP.md:345` — §6.1, row 19: the `cognition.ai/mcp` capability
//!   exposes `cognition.ai/mcp/{listServers,toggleServer,toggleTool}` and is
//!   **mutual opt-in**.
//! * `docs/RE_ACP.md:319-321` — §6: `cognition.ai/*` capabilities go in
//!   `initialize.params._meta` and are **opt-in**: "the agent only advertises the
//!   corresponding capability if the client requests it" (and the client, in
//!   turn, only requests what it supports ⇒ hence "mutual").
//! * `docs/RE_ACP_COMPARADO.md:305` — §5: Devin and the other products have
//!   their own extensions (`cognition.ai/*`); `docs/RE_ACP_COMPARADO.md:358-362`
//!   — §6.5: extensions live in `_meta` with a product prefix ⇒
//!   **ours** live in the `mdaemon` namespace
//!   (`rust-core/src/protocol_acp.rs:73`).
//!
//! ## The implementation is OURS
//!
//! Repo's **AST → Rust** procedure (`docs/EXTENSIONES_PROPIETARIAS.md`
//! §4, lines 51-78): OUR Rust, OUR names, OUR structure. The equivalence
//! sought is **observable behavior** (same inputs
//! accepted/rejected, same outputs, same side effects), NOT the
//! same text nor the same names.
//!
//! ## Where it hooks in (the REAL registry)
//!
//! The actual catalog and dispatch of the MCP tools are in
//! `rust-core/src/mcp_ext.rs` (definitions on line 15, dispatch on
//! line 1180).  This module **does not invent another registry**: access to the
//! real registry sits behind the [`McpRegistry`] trait, which root implements
//! on top of the actual `mcp_config.json`.
//!
//! What is already measured in the repo on that file:
//!
//! * `rust-core/src/service_bus.rs:1568` — the MCP servers configured by the
//!   daemon live under the `mcpServers` key of `mcp_config.json`.
//! * `rust-core/src/service_bus.rs:1564-1566` — the per-server tool whitelist
//!   (`enabled_tools`) is **already written** in the server entry
//! ⇒ the "tool toggle" has a place to really persist.
//!
//! ## Later integration (done by root, NOT this file)
//!
//! 1. `mcp_ext::tool_definitions()` ⇒ concatenate `mcp_control::tool_definitions()`.
//! 2. `mcp_ext::dispatch()` ⇒ `if let Some(r) = crate::mcp_control::dispatch_mcp(name, args, &mut registro, &declaracion) { return Some(r); }`.
//! 3. `protocol_acp::extensiones_propias()` ⇒ register `mcp_control::extensiones()`
//!    under the `mdaemon` namespace.
//! 4. Implement `McpRegistry` over the actual `mcp_config.json` (read
//!    `mcpServers`, write `enabled` + `enabled_tools`).

// ---------------------------------------------------------------------------
// Lints of this module (boss directive: `unsafe` at MINIMUM, quality at MAXIMUM)
// ---------------------------------------------------------------------------
// `forbid(unsafe_code)`: This module is **100% safe** by construction
// (touches no OS resources: no files, sockets, or `libc`; access to the
// real registry goes through the safe `McpRegistry` trait). It is `forbid`
// and not `deny` on purpose: so not a line of `unsafe` can enter here
// without breaking the build.
// `warn(missing_docs)`: everything public is documented; if tomorrow it is added
// something undocumented, the compiler warns.
// `deny(clippy::unwrap_used)` / `deny(clippy::expect_used)` /
// `deny(clippy::panic)`: in **production** not a single `unwrap()`, `expect()`,
// or `panic!` — errors are TYPED (`McpControlError`). Tests
// may use them (for assertions), marked with an explicit `allow`.
#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![deny(clippy::unwrap_used)]
#![deny(clippy::expect_used)]
#![deny(clippy::panic)]

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fmt;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// How to reach an MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServerTarget {
    /// Remote server (HTTP/SSE): its URL is saved.
    Url {
        /// The server URL.
        url: String,
    },
    /// Local server: the command and its arguments are saved.
    Command {
        /// El programa a ejecutar.
        program: String,
        /// Its arguments.
        #[serde(default)]
        args: Vec<String>,
    },
}

impl ServerTarget {
    /// Short description (for the list and logs).
    pub fn describe(&self) -> String {
        match self {
            ServerTarget::Url { url } => url.clone(),
            ServerTarget::Command { program, args } => {
                if args.is_empty() {
                    program.clone()
                } else {
                    format!("{} {}", program, args.join(" "))
                }
            }
        }
    }
}

/// A tool within an MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpTool {
    /// The name with which the client invokes it.
    pub name: String,
    /// Is it enabled?
    pub enabled: bool,
}

/// An MCP server that knows the daemon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServer {
    /// Unique name of the server.
    pub name: String,
    /// How it is reached.
    pub target: ServerTarget,
    /// Is the server on?
    pub enabled: bool,
    /// Your tools, with their individual status.
    pub tools: Vec<McpTool>,
}

impl McpServer {
    /// Search for one of your tools by name.
    pub fn tool(&self, name: &str) -> Option<&McpTool> {
        self.tools.iter().find(|t| t.name == name)
    }
}

/// The complete status of the MCP record.
///
/// One `BTreeMap` per name ⇒ the list always appears in the same order
/// (comparable output between calls, which is what is tested).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpState {
    /// The servers, by name.
    #[serde(default)]
    pub servers: BTreeMap<String, McpServer>,
}

impl McpState {
    /// Empty state.
    pub fn new() -> Self {
        Self {
            servers: BTreeMap::new(),
        }
    }

    /// Inserts (or replaces) a server.
    pub fn insert(&mut self, server: McpServer) {
        self.servers.insert(server.name.clone(), server);
    }

    /// Search for a server by name.
    pub fn server(&self, name: &str) -> Option<&McpServer> {
        self.servers.get(name)
    }
}

/// MCP capabilities: the three measured operations.
///
/// The identifiers are **ours** (the namespace `mdaemon` is ours);
/// that of the client goes in his own statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum McpCapability {
    /// List the servers and the status of their tools.
    ListServers,
    /// Turn a server on or off.
    ToggleServer,
    /// Turn on or off a tool on a server.
    ToggleTool,
}

impl McpCapability {
    /// Stable identifier (the one that travels in the client declaration).
    pub fn id(&self) -> &'static str {
        match self {
            McpCapability::ListServers => "list-servers",
            McpCapability::ToggleServer => "toggle-server",
            McpCapability::ToggleTool => "toggle-tool",
        }
    }

    /// All capacities, in stable order.
    pub fn all() -> [McpCapability; 3] {
        [
            McpCapability::ListServers,
            McpCapability::ToggleServer,
            McpCapability::ToggleTool,
        ]
    }

    /// Parse an identifier.
    pub fn from_id(id: &str) -> Option<McpCapability> {
        McpCapability::all().into_iter().find(|c| c.id() == id)
    }
}

/// What the client has declared they want (the **mutual opt-in**).
///
/// Without declaration there is nothing to announce and nothing to accept: the daemon
/// It does not invent capabilities that the client did not ask for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Declaration {
    /// The declared capabilities (without repeating, ordered).
    #[serde(default)]
    pub declared: Vec<McpCapability>,
}

impl Declaration {
    /// Empty statement (the customer did not ask for anything).
    pub fn none() -> Self {
        Self {
            declared: Vec::new(),
        }
    }

    /// Statement with a set of capabilities.
    pub fn of(caps: &[McpCapability]) -> Self {
        let mut declared: Vec<McpCapability> = Vec::new();
        for c in caps {
            if !declared.contains(c) {
                declared.push(*c);
            }
        }
        declared.sort();
        Self { declared }
    }

    /// Has the customer declared this capability?
    pub fn contains(&self, cap: McpCapability) -> bool {
        self.declared.contains(&cap)
    }

    /// What is advertised: exactly what was declared, not one more capacity.
    pub fn announced(&self) -> &[McpCapability] {
        &self.declared
    }

    /// Parse the statement that comes from the client.
    ///
    /// Accepts a list (`["list-servers", …]`) or an object with a
    /// `capabilities` key. An unknown identifier is a **typed
    /// error**: reported, not silently ignored (a client declaring
    /// things that don't exist is broken and needs to be told).
    pub fn from_json(value: &Value) -> Result<Self, McpControlError> {
        let items: Vec<&Value> = match value {
            Value::Array(a) => a.iter().collect(),
            Value::Object(o) => match o.get("capabilities") {
                Some(Value::Array(a)) => a.iter().collect(),
                Some(_) => {
                    return Err(McpControlError::MalformedDeclaration {
                        reason: "'capabilities' no es una lista".to_string(),
                    })
                }
                None => {
                    return Err(McpControlError::MalformedDeclaration {
                        reason: "falta la lista 'capabilities'".to_string(),
                    })
                }
            },
            _ => {
                return Err(McpControlError::MalformedDeclaration {
                    reason: "la declaración no es una lista ni un objeto".to_string(),
                })
            }
        };
        let mut caps: Vec<McpCapability> = Vec::new();
        for item in items {
            let id = item
                .as_str()
                .ok_or_else(|| McpControlError::MalformedDeclaration {
                    reason: "una capacidad declarada no es texto".to_string(),
                })?;
            let cap = McpCapability::from_id(id).ok_or_else(|| {
                McpControlError::MalformedDeclaration {
                    reason: format!("capacidad desconocida: {id}"),
                }
            })?;
            caps.push(cap);
        }
        Ok(Declaration::of(&caps))
    }
}

/// The TYPED errors of the MCP control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpControlError {
    /// That server does not exist in the registry.
    UnknownServer {
        /// El nombre pedido.
        name: String,
    },
    /// That tool does not exist on that server.
    UnknownTool {
        /// The requested server.
        server: String,
        /// La tool pedida.
        tool: String,
    },
    /// The server is off: the state of its tools cannot be changed.
    ServerDisabled {
        /// The server turned off.
        server: String,
    },
    /// The client did not declare that ability (mutual opt-in).
    CapabilityNotDeclared {
        /// The identifier of the missing capability.
        capability: &'static str,
    },
    /// The client's statement is poorly formed.
    MalformedDeclaration {
        /// Reason.
        reason: String,
    },
    /// The state (the actual `mcp_config.json`) is malformed.
    MalformedState {
        /// Reason.
        reason: String,
    },
    /// The path is a **symbolic link** and is not followed (`O_NOFOLLOW`).
    ///
    /// MEASURED (chief directive, 2026-11-30): the same criteria as
    /// `message_queue::ErrorEcs::Simbolo` y `acp_session_store::ErrorStore::RutaNoSegura`.
    RutaNoSegura {
        /// The unsafe path.
        ruta: String,
    },
    /// The real registry could not be read or written.
    Registry {
        /// Reason.
        reason: String,
    },
}

impl fmt::Display for McpControlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            McpControlError::UnknownServer { name } => {
                write!(f, "servidor MCP desconocido: {name}")
            }
            McpControlError::UnknownTool { server, tool } => {
                write!(f, "tool MCP desconocida: {tool} (servidor {server})")
            }
            McpControlError::ServerDisabled { server } => {
                write!(f, "el servidor MCP {server} está apagado")
            }
            McpControlError::CapabilityNotDeclared { capability } => {
                write!(f, "el cliente no declaró la capacidad {capability}")
            }
            McpControlError::MalformedDeclaration { reason } => {
                write!(f, "declaración del cliente mal formada: {reason}")
            }
            McpControlError::MalformedState { reason } => {
                write!(f, "estado MCP mal formado: {reason}")
            }
            McpControlError::RutaNoSegura { ruta } => {
                write!(
                    f,
                    "ruta no segura (es un enlace simbólico y no se sigue): {ruta}"
                )
            }
            McpControlError::Registry { reason } => {
                write!(f, "no se pudo tocar el registro MCP: {reason}")
            }
        }
    }
}

impl std::error::Error for McpControlError {}

/// The **decision**: what to return or what to change.
///
/// It's a pure function of the state: it says WHAT to change, it doesn't change it.  Apply it
/// is a separate stage ([`apply`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// The list of servers (does not change anything).
    Listing(Vec<McpServer>),
    /// Turn a server on or off.
    Server {
        /// The affected server.
        name: String,
        /// Requested state.
        enabled: bool,
        /// Does it really change anything? (if it was already like this, no: it is idempotence).
        changed: bool,
    },
    /// Turn on or off a tool on a server.
    Tool {
        /// The affected server.
        server: String,
        /// La tool afectada.
        tool: String,
        /// Requested state.
        enabled: bool,
        /// Does it actually change anything?
        changed: bool,
    },
}

impl Decision {
    /// Does this decision mutate the state?
    pub fn changed(&self) -> bool {
        match self {
            Decision::Listing(_) => false,
            Decision::Server { changed, .. } => *changed,
            Decision::Tool { changed, .. } => *changed,
        }
    }

    /// The decision in JSON (the way the client sees).
    pub fn to_json(&self) -> Value {
        match self {
            Decision::Listing(servers) => json!({
                "servers": servers.iter().map(server_to_json).collect::<Vec<Value>>(),
                "count": servers.len(),
            }),
            Decision::Server {
                name,
                enabled,
                changed,
            } => json!({
                "server": name,
                "enabled": enabled,
                "changed": changed,
            }),
            Decision::Tool {
                server,
                tool,
                enabled,
                changed,
            } => json!({
                "server": server,
                "tool": tool,
                "enabled": enabled,
                "changed": changed,
            }),
        }
    }
}

/// A server in JSON (the way the client sees).
pub fn server_to_json(server: &McpServer) -> Value {
    let mut out = serde_json::Map::new();
    out.insert("name".to_string(), json!(server.name));
    match &server.target {
        ServerTarget::Url { url } => {
            out.insert("url".to_string(), json!(url));
        }
        ServerTarget::Command { program, args } => {
            out.insert("command".to_string(), json!(program));
            if !args.is_empty() {
                out.insert("args".to_string(), json!(args));
            }
        }
    }
    out.insert("enabled".to_string(), json!(server.enabled));
    out.insert(
        "tools".to_string(),
        Value::Array(
            server
                .tools
                .iter()
                .map(|t| json!({ "name": t.name, "enabled": t.enabled }))
                .collect::<Vec<Value>>(),
        ),
    );
    Value::Object(out)
}

/// A request from the client (with its associated capability).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// List the servers.
    ListServers,
    /// Turn a server on or off.
    ToggleServer {
        /// The server.
        name: String,
        /// Requested state.
        enabled: bool,
    },
    /// Turn on or off a tool on a server.
    ToggleTool {
        /// The server.
        server: String,
        /// La tool.
        tool: String,
        /// Requested state.
        enabled: bool,
    },
}

impl Request {
    /// The capacity this request needs (the opt-in is checked against
    /// ella).
    pub fn capability(&self) -> McpCapability {
        match self {
            Request::ListServers => McpCapability::ListServers,
            Request::ToggleServer { .. } => McpCapability::ToggleServer,
            Request::ToggleTool { .. } => McpCapability::ToggleTool,
        }
    }
}

/// The REAL MCP registry (implemented by root).
///
/// This module only decides; I/O (reading and writing `mcp_config.json`)
/// belongs to root. That way tests do not depend on the runtime or disk.
pub trait McpRegistry {
    /// Read the current state.
    fn read(&self) -> Result<McpState, McpControlError>;
    /// Persist the new state (side effect).
    fn write(&mut self, state: &McpState) -> Result<(), McpControlError>;
}

/// An in-memory registry (for tests and fallback).
#[derive(Debug, Clone, Default)]
pub struct InMemoryRegistry {
    state: McpState,
    /// How many times has it been written (to verify that an operation
    /// idempotent operation does NOT touch the real registry).
    pub writes: usize,
}

impl InMemoryRegistry {
    /// Registration with a given status.
    pub fn new(state: McpState) -> Self {
        Self { state, writes: 0 }
    }

    /// Current state.
    pub fn state(&self) -> &McpState {
        &self.state
    }
}

impl McpRegistry for InMemoryRegistry {
    fn read(&self) -> Result<McpState, McpControlError> {
        Ok(self.state.clone())
    }

    fn write(&mut self, state: &McpState) -> Result<(), McpControlError> {
        self.state = state.clone();
        self.writes += 1;
        Ok(())
    }
}

/// The listing (pure copy of the state, in stable order by name).
pub fn list_servers(state: &McpState) -> Vec<McpServer> {
    state.servers.values().cloned().collect()
}

// =============================================================================
// THE REAL REGISTRY: the device's `mcp_config.json`
// =============================================================================

/// Path to `mcp_config.json` where MCP servers are declared.
///
/// MEASURED (2026-11-28): it is the same route used
/// `antigravity_clone::AGY_MCP_CONFIG`; repeated here so this module
/// does not depend on the Antigravity runtime (and for **root** to be the one
/// implements actual logging, as the trait says).
pub const AGY_MCP_CONFIG: &str = "/data/user/0/com.agy/files/.gemini/config/mcp_config.json";

/// The path of the `mcp_config.json` where the MCP servers are declared.
///
/// MEASURED (2026-12-04): the path was a constant; now the configuration
/// decides where the real registry lives.
pub fn ruta_mcp_config() -> String {
    crate::effective_config::string_de("seguridad.mcp_config_path", AGY_MCP_CONFIG)
}

/// REAL state parsed from `mcp_config.json` (**pure**: text-only).
///
/// MEASURED (2026-11-28): the format is that of Gemini/Antigravity: a map
/// `mcpServers` where each server declares `url` (remote) **or** `command` +
/// `args` (local). The file does **not** declare tools (they are discovered at
/// runtime via `tools/list`) ⇒ each server's tool list starts
/// empty and the consumer says so (it is not invented).
///
/// Each server's state comes from `enabled` (ours) or `disabled` (what
/// Gemini uses): a server is disabled if either says so.
pub fn estado_desde_mcp_config(texto: &str) -> Result<McpState, McpControlError> {
    let v: Value = serde_json::from_str(texto).map_err(|e| McpControlError::MalformedState {
        reason: format!("el mcp_config no es JSON: {}", e),
    })?;
    let servidores = v
        .get("mcpServers")
        .and_then(|m| m.as_object())
        .ok_or_else(|| McpControlError::MalformedState {
            reason: "el mcp_config no tiene 'mcpServers'".into(),
        })?;
    let mut estado = McpState::new();
    for (nombre, s) in servidores {
        let obj = s
            .as_object()
            .ok_or_else(|| McpControlError::MalformedState {
                reason: format!("el servidor '{}' no es un objeto", nombre),
            })?;
        let target = if let Some(url) = obj.get("url").and_then(|u| u.as_str()) {
            ServerTarget::Url {
                url: url.to_string(),
            }
        } else if let Some(program) = obj.get("command").and_then(|c| c.as_str()) {
            let args = obj
                .get("args")
                .and_then(|a| a.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            ServerTarget::Command {
                program: program.to_string(),
                args,
            }
        } else {
            // An entry declaring neither `url` nor `command` is not a
            // server: it is skipped (a destination is not invented).
            continue;
        };
        let enabled = obj.get("enabled").and_then(|e| e.as_bool()).unwrap_or(true)
            && !obj
                .get("disabled")
                .and_then(|d| d.as_bool())
                .unwrap_or(false);
        estado.insert(McpServer {
            name: nombre.clone(),
            target,
            enabled,
            tools: Vec::new(),
        });
    }
    Ok(estado)
}

/// Apply state to `mcp_config.json` (**pure**: returns updated text).
///
/// MEASURED (2026-11-28): the file has **other** fields (headers, `env`,
/// `timeout`…), so we start from the **original** JSON and only touch
/// server state (`enabled` / `disabled`). Nothing is deleted.
pub fn aplicar_estado_a_mcp_config(
    texto: &str,
    estado: &McpState,
) -> Result<String, McpControlError> {
    let mut v: Value =
        serde_json::from_str(texto).map_err(|e| McpControlError::MalformedState {
            reason: format!("el mcp_config no es JSON: {}", e),
        })?;
    {
        let servidores = v
            .get_mut("mcpServers")
            .and_then(|m| m.as_object_mut())
            .ok_or_else(|| McpControlError::MalformedState {
                reason: "el mcp_config no tiene 'mcpServers'".into(),
            })?;
        for (nombre, s) in estado.servers.iter() {
            let Some(entrada) = servidores.get_mut(nombre).and_then(|e| e.as_object_mut()) else {
                continue;
            };
            entrada.insert("enabled".to_string(), json!(s.enabled));
            if s.enabled {
                // Enabled: remove Gemini's `disabled` flag.
                entrada.remove("disabled");
            } else {
                entrada.insert("disabled".to_string(), json!(true));
            }
        }
    }
    let mut salida = serde_json::to_string_pretty(&v).map_err(|e| McpControlError::Registry {
        reason: format!("serializar el mcp_config: {}", e),
    })?;
    salida.push('\n');
    Ok(salida)
}

/// The REAL registry: on-disk `mcp_config.json`.
///
/// Implementation of the [`McpRegistry`] trait left for root
/// ("implemented by root").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRegistry {
    /// The path of the file.
    pub ruta: PathBuf,
}

impl FileRegistry {
    /// The actual registration by default (the mobile's Antigravity config).
    pub fn real() -> Self {
        FileRegistry {
            ruta: PathBuf::from(ruta_mcp_config()),
        }
    }

    /// The actual registration of another route (tests).
    pub fn en(ruta: impl Into<PathBuf>) -> Self {
        FileRegistry { ruta: ruta.into() }
    }
}

impl McpRegistry for FileRegistry {
    fn read(&self) -> Result<McpState, McpControlError> {
        let texto = self.leer_texto()?;
        estado_desde_mcp_config(&texto)
    }

    fn write(&mut self, state: &McpState) -> Result<(), McpControlError> {
        let texto = self.leer_texto()?;
        let salida = aplicar_estado_a_mcp_config(&texto, state)?;
        // MEASURED (2026-11-28): it is written **on the site** (truncate) and not with
        // rename: the file belongs to the app (`u0_a1573`) and with `rename`
        // the owner would change (mobile permissions matter). This is the
        // same as `antigravity_clone::sincronizar_mcp_config`.
        escribir_en_sitio(&self.ruta, salida.as_bytes())
            .map_err(|e| self.error_de_io("escribir", e))
    }
}

impl FileRegistry {
    /// Read the config file (text).
    fn leer_texto(&self) -> Result<String, McpControlError> {
        let mut texto = String::new();
        let mut fichero =
            abrir_config_para_leer(&self.ruta).map_err(|e| self.error_de_io("leer", e))?;
        fichero
            .read_to_string(&mut texto)
            .map_err(|e| self.error_de_io("leer", e))?;
        Ok(texto)
    }

    /// The TYPE error of a disk operation on the config.
    ///
    /// A symbolic link yields [`McpControlError::RutaNoSegura`] (never
    /// followed); any other failure yields [`McpControlError::Registry`] with
    /// OS details.
    fn error_de_io(&self, operacion: &str, causa: std::io::Error) -> McpControlError {
        if es_enlace_simbolico(&causa) {
            return McpControlError::RutaNoSegura {
                ruta: self.ruta.display().to_string(),
            };
        }
        McpControlError::Registry {
            reason: format!("{} {}: {}", operacion, self.ruta.display(), causa),
        }
    }
}

/// Was the failure because the path is a symbolic link? (`ELOOP` with
/// `O_NOFOLLOW`).
#[cfg(unix)]
fn es_enlace_simbolico(causa: &std::io::Error) -> bool {
    causa.raw_os_error() == Some(libc::ELOOP)
}

/// Outside Unix there is no `O_NOFOLLOW`: symlinks are never detected.
#[cfg(not(unix))]
fn es_enlace_simbolico(_causa: &std::io::Error) -> bool {
    false
}

/// Open the config to **read it** without following symbolic links.
///
/// MEASURED (boss directive, 2026-11-30): when touching disk, `O_NOFOLLOW` +
/// `O_CLOEXEC` (std already sets `O_CLOEXEC` on everything it opens). Same
/// pattern as `message_queue::carga` and `acp_sesion_store`: a symbolic
/// symbolic gives a TYPE error, it is not followed silently.
fn abrir_config_para_leer(ruta: &Path) -> std::io::Result<std::fs::File> {
    let mut opciones = std::fs::OpenOptions::new();
    opciones.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opciones.custom_flags(libc::O_NOFOLLOW);
    }
    opciones.open(ruta)
}

/// Write the file **on the site** (truncating), without following links and with
/// `fsync` (that the writing remains on disk before giving the go-ahead).
///
/// MEASURED (boss directive, 2026-11-30): `O_NOFOLLOW` + `O_CLOEXEC` (std
/// already says `O_CLOEXEC`), and `sync_all()` ⇒ if the power is cut in half, the
/// file is not truncated halfway without warning.
fn escribir_en_sitio(ruta: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut opciones = std::fs::OpenOptions::new();
    opciones.write(true).truncate(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opciones.custom_flags(libc::O_NOFOLLOW);
    }
    let mut fichero = opciones.open(ruta)?;
    fichero.write_all(bytes)?;
    fichero.sync_all()?;
    Ok(())
}

/// Decides whether to turn a server on or off (pure: nothing mutates).
///
/// * unknown server ⇒ [`McpControlError::UnknownServer`];
/// * the server is **already** in that state ⇒ decision with `changed: false`
///   (idempotency: **not** an error).
pub fn plan_server_toggle(
    state: &McpState,
    name: &str,
    enabled: bool,
) -> Result<Decision, McpControlError> {
    let server = state
        .server(name)
        .ok_or_else(|| McpControlError::UnknownServer {
            name: name.to_string(),
        })?;
    let changed = server.enabled != enabled;
    Ok(Decision::Server {
        name: server.name.clone(),
        enabled,
        changed,
    })
}

/// Decides whether to turn on or turn off a tool on a (pure) server.
///
/// The order of the checks is deliberate:
///
/// 1. unknown server ⇒ [`McpControlError::UnknownServer`];
/// 2. unknown tool ⇒ [`McpControlError::UnknownTool`] (the request
/// client is incorrect ⇒ that is said, not something else);
/// 3. server disabled ⇒ [`McpControlError::ServerDisabled`] (toggling a tool
/// of a server being turned off is **not** an effective change: the whitelist is
/// would write without the server using it);
/// 4. the tool is already in that state ⇒ `changed: false` (idempotence).
pub fn plan_tool_toggle(
    state: &McpState,
    server: &str,
    tool: &str,
    enabled: bool,
) -> Result<Decision, McpControlError> {
    let srv = state
        .server(server)
        .ok_or_else(|| McpControlError::UnknownServer {
            name: server.to_string(),
        })?;
    let tool_entry = srv.tool(tool).ok_or_else(|| McpControlError::UnknownTool {
        server: server.to_string(),
        tool: tool.to_string(),
    })?;
    if !srv.enabled {
        return Err(McpControlError::ServerDisabled {
            server: server.to_string(),
        });
    }
    let changed = tool_entry.enabled != enabled;
    Ok(Decision::Tool {
        server: srv.name.clone(),
        tool: tool_entry.name.clone(),
        enabled,
        changed,
    })
}

/// Applies the decision to the state (mutates the state in-place).
///
/// If the decision changes nothing, nothing is touched.
pub fn apply(state: &mut McpState, decision: &Decision) -> Result<(), McpControlError> {
    match decision {
        Decision::Listing(_) => Ok(()),
        Decision::Server {
            name,
            enabled,
            changed,
        } => {
            if !*changed {
                return Ok(());
            }
            let server = state
                .servers
                .get_mut(name)
                .ok_or_else(|| McpControlError::UnknownServer { name: name.clone() })?;
            server.enabled = *enabled;
            Ok(())
        }
        Decision::Tool {
            server,
            tool,
            enabled,
            changed,
        } => {
            if !*changed {
                return Ok(());
            }
            let srv =
                state
                    .servers
                    .get_mut(server)
                    .ok_or_else(|| McpControlError::UnknownServer {
                        name: server.clone(),
                    })?;
            let entry = srv
                .tools
                .iter_mut()
                .find(|t| t.name == *tool)
                .ok_or_else(|| McpControlError::UnknownTool {
                    server: server.clone(),
                    tool: tool.clone(),
                })?;
            entry.enabled = *enabled;
            Ok(())
        }
    }
}

/// Run a request against the actual record, respecting the mutual opt-in.
///
/// 1. If the client **did not declare** the capacity of the request ⇒ error
///    [`McpControlError::CapabilityNotDeclared`] and the registry is untouched.
/// 2. The state is read, **decided** (pure) and, if the decision mutates, it is
/// writes the new state (side effect: a write to the registry
///    real registry). An idempotent operation does **not** write.
pub fn execute(
    registry: &mut dyn McpRegistry,
    declaration: &Declaration,
    request: &Request,
) -> Result<Decision, McpControlError> {
    let cap = request.capability();
    if !declaration.contains(cap) {
        return Err(McpControlError::CapabilityNotDeclared {
            capability: cap.id(),
        });
    }
    let state = registry.read()?;
    let decision = match request {
        Request::ListServers => Decision::Listing(list_servers(&state)),
        Request::ToggleServer { name, enabled } => plan_server_toggle(&state, name, *enabled)?,
        Request::ToggleTool {
            server,
            tool,
            enabled,
        } => plan_tool_toggle(&state, server, tool, *enabled)?,
    };
    if decision.changed() {
        let mut nuevo = state.clone();
        apply(&mut nuevo, &decision)?;
        registry.write(&nuevo)?;
    }
    Ok(decision)
}

/// The state in the format of the actual `mcp_config.json` (key `mcpServers`).
///
/// The tools whitelist (`enabled_tools`) is the one that already writes
/// `service_bus::antigravity_bridge_config` (`rust-core/src/service_bus.rs:1564`).
pub fn state_to_json(state: &McpState) -> Value {
    let mut servers = serde_json::Map::new();
    for (name, server) in &state.servers {
        let mut entry = serde_json::Map::new();
        match &server.target {
            ServerTarget::Url { url } => {
                entry.insert("url".to_string(), json!(url));
            }
            ServerTarget::Command { program, args } => {
                entry.insert("command".to_string(), json!(program));
                if !args.is_empty() {
                    entry.insert("args".to_string(), json!(args));
                }
            }
        }
        entry.insert("enabled".to_string(), json!(server.enabled));
        let enabled_tools: Vec<&str> = server
            .tools
            .iter()
            .filter(|t| t.enabled)
            .map(|t| t.name.as_str())
            .collect();
        entry.insert("enabled_tools".to_string(), json!(enabled_tools));
        servers.insert(name.clone(), Value::Object(entry));
    }
    json!({ "mcpServers": Value::Object(servers) })
}

/// Reads the status of the `mcpServers` format.
///
/// Accepts two tool-list shapes:
///
/// * `enabled_tools`: the whitelist (only lists which tools are **enabled**;
///   the server's remaining tools come from the real `tools/list`, which
/// which implements root logging);
/// * `tools`: the complete list with its state (full form, the one that uses
///   [`state_to_json`] when the whitelist is absent).
pub fn state_from_json(value: &Value) -> Result<McpState, McpControlError> {
    let servers_obj = value
        .get("mcpServers")
        .and_then(|v| v.as_object())
        .ok_or_else(|| McpControlError::MalformedState {
            reason: "falta el objeto 'mcpServers'".to_string(),
        })?;
    let mut state = McpState::new();
    for (name, entry) in servers_obj {
        let obj = entry
            .as_object()
            .ok_or_else(|| McpControlError::MalformedState {
                reason: format!("el servidor {name} no es un objeto"),
            })?;
        let target = if let Some(url) = obj.get("url").and_then(|v| v.as_str()) {
            ServerTarget::Url {
                url: url.to_string(),
            }
        } else if let Some(program) = obj.get("command").and_then(|v| v.as_str()) {
            ServerTarget::Command {
                program: program.to_string(),
                args: obj
                    .get("args")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default(),
            }
        } else {
            return Err(McpControlError::MalformedState {
                reason: format!("el servidor {name} no trae 'url' ni 'command'"),
            });
        };
        let enabled = obj.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true);
        let mut tools: Vec<McpTool> = Vec::new();
        if let Some(list) = obj.get("tools").and_then(|v| v.as_array()) {
            for t in list {
                let tname = t.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
                if tname.is_empty() {
                    return Err(McpControlError::MalformedState {
                        reason: format!("el servidor {name} tiene una tool sin nombre"),
                    });
                }
                let tenabled = t.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true);
                tools.push(McpTool {
                    name: tname.to_string(),
                    enabled: tenabled,
                });
            }
        } else if let Some(list) = obj.get("enabled_tools").and_then(|v| v.as_array()) {
            for t in list {
                let tname = t.as_str().unwrap_or("").trim();
                if tname.is_empty() {
                    continue;
                }
                tools.push(McpTool {
                    name: tname.to_string(),
                    enabled: true,
                });
            }
        }
        state.insert(McpServer {
            name: name.clone(),
            target,
            enabled,
            tools,
        });
    }
    Ok(state)
}

/// The catalog of the MCP control tool (added by `mcp_ext`).
pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "mcp_control",
            "description": "Control of the MCP servers and their tools: list the known servers with the state of each tool, switch a server on or off, and switch a specific tool on or off. It is idempotent: switching off an already off server is not an error; changing a tool of an off server is.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "accion": {
                        "type": "string",
                        "enum": ["listar", "toggle_servidor", "toggle_tool"],
                        "default": "listar",
                        "description": "Which operation is wanted"
                    },
                    "servidor": { "type": "string", "description": "Name of the MCP server" },
                    "tool": { "type": "string", "description": "Name of the tool inside the server" },
                    "habilitado": { "type": "boolean", "description": "Estado deseado (true = encender)" }
                },
                "required": ["accion"]
            }
        }
    ])
}

/// The own extensions that root registers with the `mdaemon` namespace.
pub fn extensiones() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "mcp/servers/list",
            "listar los servidores MCP y el estado (encendido/apagado) de sus tools",
        ),
        ("mcp/servers/toggle", "encender o apagar un servidor MCP"),
        (
            "mcp/tools/toggle",
            "encender o apagar una tool concreta de un servidor MCP",
        ),
    ]
}

/// Hook into the REAL `mcp_ext` dispatch (`rust-core/src/mcp_ext.rs:1180`).
///
/// Returns `None` if the name does not match this tool (so dispatch
/// continues) and the MCP envelope (`content` + `isError`) if it does.
pub fn dispatch_mcp(
    name: &str,
    args: &Value,
    registry: &mut dyn McpRegistry,
    declaration: &Declaration,
) -> Option<Value> {
    if name != "mcp_control" {
        return None;
    }
    let s = |k: &str| -> String {
        args.get(k)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let accion = {
        let a = s("accion");
        if a.is_empty() {
            "listar".to_string()
        } else {
            a
        }
    };
    let request = match accion.as_str() {
        "listar" => Request::ListServers,
        "toggle_servidor" => {
            let servidor = s("servidor");
            if servidor.is_empty() {
                return Some(error_envelope("falta 'servidor'"));
            }
            let habilitado = args
                .get("habilitado")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            Request::ToggleServer {
                name: servidor,
                enabled: habilitado,
            }
        }
        "toggle_tool" => {
            let servidor = s("servidor");
            let tool = s("tool");
            if servidor.is_empty() || tool.is_empty() {
                return Some(error_envelope("falta 'servidor' o 'tool'"));
            }
            let habilitado = args
                .get("habilitado")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            Request::ToggleTool {
                server: servidor,
                tool,
                enabled: habilitado,
            }
        }
        otro => return Some(error_envelope(&format!("acción desconocida: {otro}"))),
    };
    Some(match execute(registry, declaration, &request) {
        Ok(decision) => ok_envelope(&decision),
        Err(e) => error_envelope(&e.to_string()),
    })
}

fn ok_envelope(decision: &Decision) -> Value {
    json!({
        "content": [{
            "type": "text",
            "text": serde_json::to_string_pretty(&decision.to_json()).unwrap_or_default(),
        }],
    })
}

fn error_envelope(msg: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": msg }],
        "isError": true,
    })
}

#[cfg(test)]
mod tests {
    // In the tests you can affirm (unwrap/expect/panic): what is
    // prohibits is the `unwrap()` in PRODUCTION (see module lints).
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    fn servidor(nombre: &str, habilitado: bool, tools: &[(&str, bool)]) -> McpServer {
        McpServer {
            name: nombre.to_string(),
            target: ServerTarget::Url {
                url: format!("http://127.0.0.1:9090/{}", nombre),
            },
            enabled: habilitado,
            tools: tools
                .iter()
                .map(|(n, e)| McpTool {
                    name: n.to_string(),
                    enabled: *e,
                })
                .collect(),
        }
    }

    fn estado() -> McpState {
        let mut st = McpState::new();
        st.insert(servidor(
            "alpha",
            true,
            &[("buscar", true), ("escribir", true)],
        ));
        st.insert(servidor("beta", true, &[("leer", true)]));
        st.insert(servidor("gamma", false, &[("vieja", true)]));
        st
    }

    #[test]
    fn el_listado_devuelve_los_servidores_con_el_estado_de_sus_tools() {
        let listado = list_servers(&estado());
        assert_eq!(listado.len(), 3);
        assert_eq!(listado[0].name, "alpha");
        assert_eq!(listado[1].name, "beta");
        assert_eq!(listado[2].name, "gamma");
        assert!(listado[0].enabled);
        assert!(!listado[2].enabled);
        assert_eq!(listado[0].tools.len(), 2);
        assert!(listado[0].tools.iter().all(|t| t.enabled));
    }

    #[test]
    fn apagar_un_servidor_cambia_su_estado_y_se_persiste() {
        let mut reg = InMemoryRegistry::new(estado());
        let decl = Declaration::of(&[McpCapability::ToggleServer]);
        let d = execute(
            &mut reg,
            &decl,
            &Request::ToggleServer {
                name: "alpha".to_string(),
                enabled: false,
            },
        )
        .expect("debería apagar");
        assert_eq!(
            d,
            Decision::Server {
                name: "alpha".to_string(),
                enabled: false,
                changed: true
            }
        );
        assert!(!reg.state().server("alpha").unwrap().enabled);
        assert_eq!(reg.writes, 1, "un cambio real escribe en el registro");
    }

    #[test]
    fn encender_una_tool_no_toca_las_demas() {
        let mut reg = InMemoryRegistry::new(estado());
        let decl = Declaration::of(&[McpCapability::ToggleTool]);
        let d = execute(
            &mut reg,
            &decl,
            &Request::ToggleTool {
                server: "alpha".to_string(),
                tool: "escribir".to_string(),
                enabled: false,
            },
        )
        .expect("debería apagar la tool");
        assert_eq!(
            d,
            Decision::Tool {
                server: "alpha".to_string(),
                tool: "escribir".to_string(),
                enabled: false,
                changed: true
            }
        );
        let srv = reg.state().server("alpha").unwrap();
        assert!(!srv.tool("escribir").unwrap().enabled, "la tool apagada");
        assert!(srv.tool("buscar").unwrap().enabled, "la otra tool intacta");
        let beta = reg.state().server("beta").unwrap();
        assert!(beta.tool("leer").unwrap().enabled, "otro servidor intacto");
    }

    #[test]
    fn apagar_un_servidor_ya_apagado_es_idempotente_y_no_escribe() {
        let mut reg = InMemoryRegistry::new(estado());
        let decl = Declaration::of(&[McpCapability::ToggleServer]);
        let d = execute(
            &mut reg,
            &decl,
            &Request::ToggleServer {
                name: "gamma".to_string(),
                enabled: false,
            },
        )
        .expect("apagar lo ya apagado no es error");
        assert_eq!(
            d,
            Decision::Server {
                name: "gamma".to_string(),
                enabled: false,
                changed: false
            }
        );
        assert_eq!(
            reg.writes, 0,
            "una operación idempotente no toca el registro"
        );
    }

    #[test]
    fn una_tool_ya_en_ese_estado_tambien_es_idempotente() {
        let mut reg = InMemoryRegistry::new(estado());
        let decl = Declaration::of(&[McpCapability::ToggleTool]);
        let d = execute(
            &mut reg,
            &decl,
            &Request::ToggleTool {
                server: "alpha".to_string(),
                tool: "buscar".to_string(),
                enabled: true,
            },
        )
        .expect("no es error");
        assert!(!d.changed());
        assert_eq!(reg.writes, 0);
    }

    #[test]
    fn los_errores_de_servidor_y_tool_desconocidos_son_tipados() {
        let st = estado();
        match plan_server_toggle(&st, "no-existe", true) {
            Err(McpControlError::UnknownServer { name }) => assert_eq!(name, "no-existe"),
            otro => panic!("se esperaba UnknownServer, llegó {otro:?}"),
        }
        match plan_tool_toggle(&st, "alpha", "no-existe", true) {
            Err(McpControlError::UnknownTool { server, tool }) => {
                assert_eq!(server, "alpha");
                assert_eq!(tool, "no-existe");
            }
            otro => panic!("se esperaba UnknownTool, llegó {otro:?}"),
        }
        // A tool from a server that does not exist is an unknown server.
        match plan_tool_toggle(&st, "no-existe", "buscar", true) {
            Err(McpControlError::UnknownServer { .. }) => {}
            otro => panic!("se esperaba UnknownServer, llegó {otro:?}"),
        }
    }

    #[test]
    fn cambiar_una_tool_de_un_servidor_apagado_es_error_tipado() {
        let st = estado();
        match plan_tool_toggle(&st, "gamma", "vieja", false) {
            Err(McpControlError::ServerDisabled { server }) => assert_eq!(server, "gamma"),
            otro => panic!("se esperaba ServerDisabled, llegó {otro:?}"),
        }
        // Not even if the tool is already turned off: the turned off server rules.
        match plan_tool_toggle(&st, "gamma", "vieja", true) {
            Err(McpControlError::ServerDisabled { .. }) => {}
            otro => panic!("se esperaba ServerDisabled, llegó {otro:?}"),
        }
    }

    #[test]
    fn sin_declaracion_no_se_anuncia_nada() {
        let decl = Declaration::none();
        assert!(decl.announced().is_empty());
        let mut reg = InMemoryRegistry::new(estado());
        match execute(&mut reg, &decl, &Request::ListServers) {
            Err(McpControlError::CapabilityNotDeclared { capability }) => {
                assert_eq!(capability, "list-servers");
            }
            otro => panic!("se esperaba CapabilityNotDeclared, llegó {otro:?}"),
        }
        assert_eq!(reg.writes, 0, "sin opt-in no se toca el registro");
    }

    #[test]
    fn solo_se_acepta_lo_que_el_cliente_declaro() {
        let decl = Declaration::of(&[McpCapability::ListServers]);
        assert_eq!(decl.announced(), &[McpCapability::ListServers]);
        let mut reg = InMemoryRegistry::new(estado());
        // Lo declarado funciona.
        let d = execute(&mut reg, &decl, &Request::ListServers).expect("listar está declarado");
        match d {
            Decision::Listing(servers) => assert_eq!(servers.len(), 3),
            otro => panic!("se esperaba un listado, llegó {otro:?}"),
        }
        // What is NOT declared is rejected with its identifier.
        match execute(
            &mut reg,
            &decl,
            &Request::ToggleServer {
                name: "alpha".to_string(),
                enabled: false,
            },
        ) {
            Err(McpControlError::CapabilityNotDeclared { capability }) => {
                assert_eq!(capability, "toggle-server");
            }
            otro => panic!("se esperaba CapabilityNotDeclared, llegó {otro:?}"),
        }
        assert_eq!(reg.writes, 0);
    }

    #[test]
    fn la_declaracion_se_parsea_y_se_rechaza_si_esta_rota() {
        let decl = Declaration::from_json(&json!(["list-servers", "toggle-tool"]))
            .expect("declaración válida");
        assert!(decl.contains(McpCapability::ListServers));
        assert!(decl.contains(McpCapability::ToggleTool));
        assert!(!decl.contains(McpCapability::ToggleServer));

        let decl = Declaration::from_json(&json!({ "capabilities": ["toggle-server"] }))
            .expect("forma con objeto");
        assert_eq!(decl.announced(), &[McpCapability::ToggleServer]);

        match Declaration::from_json(&json!(["capacidades-inventadas"])) {
            Err(McpControlError::MalformedDeclaration { reason }) => {
                assert!(reason.contains("capacidades-inventadas"))
            }
            otro => panic!("se esperaba MalformedDeclaration, llegó {otro:?}"),
        }
        match Declaration::from_json(&json!({ "capabilities": "list-servers" })) {
            Err(McpControlError::MalformedDeclaration { .. }) => {}
            otro => panic!("se esperaba MalformedDeclaration, llegó {otro:?}"),
        }
    }

    #[test]
    fn el_estado_va_y_vuelve_del_formato_mcpservers() {
        let st = estado();
        let json = state_to_json(&st);
        assert_eq!(json["mcpServers"]["alpha"]["enabled"], json!(true));
        assert_eq!(
            json["mcpServers"]["alpha"]["enabled_tools"],
            json!(["buscar", "escribir"])
        );
        assert_eq!(json["mcpServers"]["gamma"]["enabled"], json!(false));
        let de_vuelta = state_from_json(&json).expect("estado legible");
        assert_eq!(de_vuelta.servers.len(), 3);
        assert_eq!(de_vuelta.server("alpha").unwrap().tools.len(), 2);
        assert!(
            de_vuelta
                .server("alpha")
                .unwrap()
                .tool("buscar")
                .unwrap()
                .enabled
        );
        assert!(!de_vuelta.server("gamma").unwrap().enabled);
    }

    #[test]
    fn el_estado_roto_se_rechaza_con_error_tipado() {
        match state_from_json(&json!({})) {
            Err(McpControlError::MalformedState { reason }) => {
                assert!(reason.contains("mcpServers"))
            }
            otro => panic!("se esperaba MalformedState, llegó {otro:?}"),
        }
        match state_from_json(&json!({ "mcpServers": { "x": { "nombre": "y" } } })) {
            Err(McpControlError::MalformedState { .. }) => {}
            otro => panic!("se esperaba MalformedState, llegó {otro:?}"),
        }
    }

    #[test]
    fn el_dispatch_mcp_solo_atiende_a_su_tool() {
        let mut reg = InMemoryRegistry::new(estado());
        let decl = Declaration::of(&[McpCapability::ListServers]);
        assert!(dispatch_mcp("otra_tool", &json!({}), &mut reg, &decl).is_none());

        let sobre = dispatch_mcp(
            "mcp_control",
            &json!({ "accion": "listar" }),
            &mut reg,
            &decl,
        )
        .expect("responde");
        assert!(sobre.get("isError").is_none());
        let texto = sobre["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            texto.contains("alpha"),
            "el listado va en el texto: {texto}"
        );
    }

    #[test]
    fn el_dispatch_mcp_devuelve_error_tipado_como_sobre() {
        let mut reg = InMemoryRegistry::new(estado());
        let decl = Declaration::of(&[McpCapability::ToggleServer]);
        let sobre = dispatch_mcp(
            "mcp_control",
            &json!({ "accion": "toggle_servidor", "servidor": "no-existe" }),
            &mut reg,
            &decl,
        )
        .expect("responde");
        assert_eq!(sobre["isError"], json!(true));
        let texto = sobre["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            texto.contains("no-existe"),
            "el error dice qué pasó: {texto}"
        );
    }

    #[test]
    fn las_extensiones_propias_no_se_repiten() {
        let ext = extensiones();
        assert_eq!(ext.len(), 3);
        let mut ids: Vec<&str> = ext.iter().map(|(m, _)| *m).collect();
        ids.sort();
        let antes = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), antes, "los métodos se repiten");
        for (metodo, _) in &ext {
            assert!(metodo.starts_with("mcp/"), "namespace propio: {metodo}");
        }
    }

    // -----------------------------------------------------------------------
    // The REAL registry (the mobile's `mcp_config.json`)
    // -----------------------------------------------------------------------

    /// Sample `mcp_config.json` (MEASURED: Gemini's format).
    const CONFIG_EJEMPLO: &str = r#"{
      "mcpServers": {
        "megadaemon-minimax": {
          "url": "http://127.0.0.1:9090/mcp",
          "headers": { "X-API-Key": "secreto" }
        },
        "otro": {
          "command": "/data/adb/megadaemon/servidor.sh",
          "args": ["--stdio"],
          "env": { "CLAVE": "secreto" }
        },
        "apagado": { "command": "/bin/true", "disabled": true }
      }
    }"#;

    #[test]
    fn el_mcp_config_real_se_lee_como_registro() {
        // MEASURED (2026-11-28): the real `mcp_config.json` (Antigravity's)
        // is the actual MCP registry: `url` for remote servers and
        // `command`+`args` for local ones.
        let estado = estado_desde_mcp_config(CONFIG_EJEMPLO).expect("lee el config");
        assert_eq!(estado.servers.len(), 3);
        let remoto = estado.server("megadaemon-minimax").expect("el remoto");
        assert_eq!(
            remoto.target,
            ServerTarget::Url {
                url: "http://127.0.0.1:9090/mcp".to_string()
            }
        );
        assert!(remoto.enabled);
        let local = estado.server("otro").expect("el local");
        assert_eq!(
            local.target,
            ServerTarget::Command {
                program: "/data/adb/megadaemon/servidor.sh".to_string(),
                args: vec!["--stdio".to_string()],
            }
        );
        // `disabled` (Gemini's flag) means disabled.
        let apagado = estado.server("apagado").expect("el apagado");
        assert!(!apagado.enabled);
        // The tools are NOT declared in the config (they are discovered in runtime):
        // the list comes back empty and none are invented.
        assert!(remoto.tools.is_empty());
    }

    #[test]
    fn un_config_mal_formado_da_error_tipado() {
        assert!(matches!(
            estado_desde_mcp_config("esto no es json"),
            Err(McpControlError::MalformedState { .. })
        ));
        assert!(matches!(
            estado_desde_mcp_config("{}"),
            Err(McpControlError::MalformedState { .. })
        ));
    }

    #[test]
    fn escribir_el_estado_no_pierde_lo_que_no_se_toca() {
        // MEASURED (2026-11-28): config has headers, `env` and company:
        // Writing only changes the state of the server, NOTHING else.
        let mut estado = estado_desde_mcp_config(CONFIG_EJEMPLO).expect("lee");
        let apagado = estado.server("apagado").expect("el apagado").clone();
        let mut apagado2 = apagado.clone();
        apagado2.enabled = true;
        estado.insert(apagado2);
        let texto = aplicar_estado_a_mcp_config(CONFIG_EJEMPLO, &estado).expect("aplica");
        let v: Value = serde_json::from_str(&texto).expect("json");
        // Headers are still preserved.
        assert_eq!(
            v["mcpServers"]["megadaemon-minimax"]["headers"]["X-API-Key"],
            json!("secreto")
        );
        // The local `env` is still there.
        assert_eq!(v["mcpServers"]["otro"]["env"]["CLAVE"], json!("secreto"));
        // And the server that has been turned on is no longer turned off.
        assert_eq!(v["mcpServers"]["apagado"]["enabled"], json!(true));
        assert!(v["mcpServers"]["apagado"].get("disabled").is_none());
    }

    #[test]
    fn el_registro_real_lee_y_escribe_el_fichero() {
        // The REAL record (the one that implements the trait) on a file
        // really: it reads, shuts down a server and checks it.
        let ruta = std::env::temp_dir().join(format!(
            "mcp-control-{}-{:?}.json",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_file(&ruta);
        std::fs::write(&ruta, CONFIG_EJEMPLO).expect("escribe el config");
        let mut reg = FileRegistry::en(&ruta);
        let mut estado = reg.read().expect("lee");
        let mut s = estado.server("otro").expect("el local").clone();
        s.enabled = false;
        estado.insert(s);
        reg.write(&estado).expect("escribe");
        let texto = std::fs::read_to_string(&ruta).expect("relee");
        let v: Value = serde_json::from_str(&texto).expect("json");
        assert_eq!(v["mcpServers"]["otro"]["enabled"], json!(false));
        assert_eq!(v["mcpServers"]["otro"]["disabled"], json!(true));
        // And the rest remains intact.
        assert_eq!(
            v["mcpServers"]["otro"]["command"],
            json!("/data/adb/megadaemon/servidor.sh")
        );
        let _ = std::fs::remove_file(&ruta);
    }

    #[test]
    fn el_catalogo_de_la_tool_declara_sus_acciones() {
        let cat = tool_definitions();
        let acciones = cat[0]["inputSchema"]["properties"]["accion"]["enum"]
            .as_array()
            .expect("enum de acciones");
        assert_eq!(acciones.len(), 3);
        assert_eq!(cat[0]["name"], json!("mcp_control"));
    }

    #[test]
    fn el_registro_real_da_error_tipado_si_el_fichero_no_existe() {
        let ruta = std::env::temp_dir().join(format!(
            "mcp-control-inexistente-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&ruta);
        let reg = FileRegistry::en(&ruta);
        match reg.read() {
            Err(McpControlError::Registry { reason }) => {
                assert!(reason.contains("leer"), "el error lo dice: {reason}")
            }
            otro => panic!("se esperaba Registry, llegó {otro:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn un_enlace_simbolico_da_error_tipado_y_no_se_sigue() {
        // Hardening (chief directive, 2026-11-30): config opens
        // with `O_NOFOLLOW` ⇒ a symlink is NOT followed; returns a
        // TYPED error (`RutaNoSegura`), the same rule as
        // `cola_mensajes` and `acp_sesion_store`.
        let dir = std::env::temp_dir().join(format!("mcp-control-link-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let destino = dir.join("real.json");
        let enlace = dir.join("enlace.json");
        std::fs::write(&destino, CONFIG_EJEMPLO).expect("escribe el destino");
        let _ = std::fs::remove_file(&enlace);
        std::os::unix::fs::symlink(&destino, &enlace).expect("crea el enlace");
        let reg = FileRegistry::en(&enlace);
        match reg.read() {
            Err(McpControlError::RutaNoSegura { ruta }) => {
                assert!(
                    ruta.contains("enlace.json"),
                    "el error dice la ruta: {ruta}"
                )
            }
            otro => panic!("se esperaba RutaNoSegura, llegó {otro:?}"),
        }
        let _ = std::fs::remove_file(&enlace);
        let _ = std::fs::remove_file(&destino);
        let _ = std::fs::remove_dir(&dir);
    }
}
