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
    // MEASURED (2026-12-04, the boss): the thread of a conversation shows the
    // attachments of every message.  It is a CAPABILITY: it answers under
    // /api/v2/attachments (the old path keeps working and says which one is
    // the canonical).
    ("/api/attachments", Clase::Capacidad),
    // MEASURED (2026-12-05, CI run 47441694754): the lanes of attachments,
    // accounts, login and web CDP added six v1 routes and the registry was one
    // step behind.  None of them has a twin in the v2 table: they are
    // capabilities of the tool API (the canonical API answers them under
    // /api/v2/<the same path>).
    ("/api/adjuntos", Clase::Capacidad),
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
    ("/api/conversations/accounts", Clase::Capacidad),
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
    ("/api/login", Clase::Capacidad),
    ("/api/login/estado", Clase::Capacidad),
    ("/api/login/recetas", Clase::Capacidad),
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
    // MEASURED (2026-12-13): the server answers /api/versions (the versions of
    // the binary and of the stack) and the registry did not classify it: the
    // audit ninguna_ruta_v1_fuera_del_registro was red (107 routes in the
    // server, 106 in the registry).
    ("/api/versions", Clase::Protocolo),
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
    // The prefix of the routes of the DevTools client (status, recipes, open,
    // eval, send, login, flow): the dispatcher matches it with starts_with.
    ("/api/web/", Clase::Capacidad),
];

/// The class of a v1 route.
pub fn clase_de(ruta: &str) -> Option<Clase> {
    RUTAS_V1.iter().find(|(r, _)| *r == ruta).map(|(_, c)| *c)
}

/// The canonical v2 route of a v1 route (if it has one).
pub fn canonica_de(ruta: &str) -> Option<&'static str> {
    clase_de(ruta).and_then(|c| c.canonica())
}

/// The canonical v2 route of ANY v1 route.
///
/// MEASURED (2026-12-04, the boss): "the api is a chaos, unify both apis
/// at once and use only one". With the class table, 60 routes of
/// CAPACITY (the RE, the device, the synchronization, Antigravity) is
/// They were outside `/api/v2/` and the client had to learn 60 ways
/// different.  Now **everything** lives under `/api/v2/`: one capability is served
/// por `/api/v2/<su nombre>` y la ruta vieja queda como alias que dice cual
/// It is the canonical one.  The PROTOCOL ones do not move: they are spoken by clients
/// external (the probe, the session change, the chat compatible with OpenAI).
pub fn canonica_de_todas(ruta: &str) -> Option<String> {
    match clase_de(ruta)? {
        Clase::Superada(c) => Some(c.to_string()),
        Clase::Capacidad => Some(format!("/api/v2{}", &ruta["/api".len()..])),
        Clase::Protocolo | Clase::Canonica => None,
    }
}

/// The v1 route that serves a CANONICAL path the v2 dispatcher does not
/// know: a capability (the tool API), which now answers under `/api/v2/`.
///
/// Returns `None` if the route is already served by v2 (so it is not touched) or otherwise
/// It is a capability (a protocol stays where it is).
pub fn v1_de_canonica(path: &str) -> Option<String> {
    if crate::webui::es_ruta_v2(path) {
        return None;
    }
    if let Some(nombre) = path.strip_prefix("/api/v2/tools/") {
        return Some(format!("/api/tool/{nombre}"));
    }
    let resto = path.strip_prefix("/api/v2")?;
    if resto.is_empty() || !resto.starts_with('/') {
        return None;
    }
    let v1 = format!("/api{resto}");
    match clase_de(&v1) {
        Some(Clase::Capacidad) => Some(v1),
        _ => None,
    }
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
                "canonical_path": canonica_de_todas(r),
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
        "note": "ONE API: every route answers under /api/v2 (the v1 paths still work as aliases and say which one is canonical). The routes of class 'protocolo' do not move: external clients speak them.",
    })
}

// ═══════════════════════════════════════════════════════════════════════════
// THE PROTOCOLS THE SYSTEM SPEAKS
// ═══════════════════════════════════════════════════════════════════════════
//
// MEASURED (2026-12-04, the boss): "you have to be a hyper-polyglot to
// understand dozens or hundreds of different protocols and APIs for a lot of
// things, including interoperability, reverse engineering, modifying
// programs and acting as a proxy or MITM: find a way".
//
// WHAT THIS IS
// ------------
// One table where every protocol/API the daemon speaks is described the
// SAME way: what it is, how it is spoken (transport, auth, format), what can
// be done with it and at what risk, and WHERE it is implemented.  The map is
// published at `GET /api/v2/protocols` and painted in the UI, so nobody has
// to learn twenty protocols to know what the system can do.
//
// WHAT IT DELIBERATELY IS NOT
// ----------------------------
// It is not a second implementation: every entry points at the module and
// the tool that really speaks it.  The uniform way to CALL anything stays
// the tool registry (`POST /api/v2/tools/<name>`).

/// What can be done with a protocol, and at what risk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Riesgo {
    /// It only reads.
    Lectura,
    /// It changes state.
    Accion,
    /// It can break something (a process, a file, a session).
    Destructivo,
}

impl Riesgo {
    pub fn as_str(&self) -> &'static str {
        match self {
            Riesgo::Lectura => "read",
            Riesgo::Accion => "action",
            Riesgo::Destructivo => "destructive",
        }
    }
}

/// One operation of a protocol.
pub struct Operacion {
    pub id: &'static str,
    pub que_hace: &'static str,
    pub riesgo: Riesgo,
}

/// One protocol the system speaks.
pub struct Protocolo {
    pub id: &'static str,
    pub nombre: &'static str,
    /// The transport: http, stdio, adb, frida, sqlite, binary, ipc...
    pub transporte: &'static str,
    pub que_es: &'static str,
    /// How it is spoken: auth, format, where it lives.
    pub como_se_habla: &'static str,
    /// The module (or route) that really implements it.
    pub donde: &'static str,
    pub operaciones: &'static [Operacion],
}

/// EVERY protocol the daemon speaks.
pub const PROTOCOLOS: &[Protocolo] = &[
    Protocolo {
        id: "http-v2",
        nombre: "The daemon's own HTTP API",
        transporte: "http",
        que_es: "The canonical API of the daemon: one namespace under /api/v2.",
        como_se_habla: "Bearer session token (X-Seere-Auth-Token) or the API key; JSON; GET/POST.",
        donde: "rust-core/src/webui.rs (dispatch) + rust-core/src/api_registry.rs (the map)",
        operaciones: &[
            Operacion { id: "leer", que_hace: "reads the state of the node", riesgo: Riesgo::Lectura },
            Operacion { id: "actuar", que_hace: "runs an action of the control plane", riesgo: Riesgo::Accion },
        ],
    },
    Protocolo {
        id: "mcp",
        nombre: "MCP (Model Context Protocol)",
        transporte: "stdio + http",
        que_es: "The tool protocol of the agents: the whole catalog of tools with its schemas.",
        como_se_habla: "JSON-RPC 2.0; initialize, tools/list, tools/call.",
        donde: "rust-core/src/mcp_server.rs + rust-core/src/mcp_ext.rs (the catalog)",
        operaciones: &[
            Operacion { id: "listar", que_hace: "lists the tools with their schemas", riesgo: Riesgo::Lectura },
            Operacion { id: "invocar", que_hace: "calls a tool (the policy decides what is allowed)", riesgo: Riesgo::Accion },
        ],
    },
    Protocolo {
        id: "acp",
        nombre: "ACP (Agent Client Protocol)",
        transporte: "stdio",
        que_es: "The protocol of the editors that drive an agent (sessions, turns, tool calls).",
        como_se_habla: "JSON-RPC 2.0 with the ACP schema (acp_schema.rs).",
        donde: "rust-core/src/protocol_acp.rs + rust-core/src/acp_schema.rs + acp_sesion_store.rs",
        operaciones: &[
            Operacion { id: "sesion", que_hace: "opens and keeps a session", riesgo: Riesgo::Accion },
            Operacion { id: "turno", que_hace: "runs a turn of the agent", riesgo: Riesgo::Accion },
        ],
    },
    Protocolo {
        id: "openai-chat",
        nombre: "OpenAI-compatible chat",
        transporte: "http",
        que_es: "The chat endpoint that speaks the OpenAI dialect (it does NOT move: external clients use it).",
        como_se_habla: "POST /api/chat with {model, messages, stream}.",
        donde: "rust-core/src/cockpit_server.rs (class 'protocolo' of the registry)",
        operaciones: &[
            Operacion { id: "completar", que_hace: "completes a conversation", riesgo: Riesgo::Accion },
        ],
    },
    Protocolo {
        id: "adb",
        nombre: "ADB (Android Debug Bridge)",
        transporte: "adb",
        que_es: "The channel to the phone: shell, files, packages, logcat.",
        como_se_habla: "The adb binary (or its protocol) over USB/network; the daemon wraps it.",
        donde: "rust-core/src/adb_client.rs + rust-core/src/adb_tool.rs",
        operaciones: &[
            Operacion { id: "shell", que_hace: "runs a command on the device", riesgo: Riesgo::Accion },
            Operacion { id: "ficheros", que_hace: "pushes and pulls files", riesgo: Riesgo::Accion },
            Operacion { id: "paquetes", que_hace: "lists, installs and uninstalls packages", riesgo: Riesgo::Destructivo },
        ],
    },
    Protocolo {
        id: "frida",
        nombre: "Frida (dynamic instrumentation)",
        transporte: "frida",
        que_es: "Instrumentation of a running process: hooks, memory, the calls it makes.",
        como_se_habla: "The Frida agent injects into the process; the daemon generates and loads the scripts.",
        donde: "rust-core/src/frida_dbi.rs + rust-core/src/frida_hooks.rs + the tool 'frida'",
        operaciones: &[
            Operacion { id: "hooks", que_hace: "installs hooks in a process", riesgo: Riesgo::Destructivo },
            Operacion { id: "memoria", que_hace: "reads and writes the memory of a process", riesgo: Riesgo::Destructivo },
            Operacion { id: "generar", que_hace: "generates the instrumentation script", riesgo: Riesgo::Lectura },
        ],
    },
    Protocolo {
        id: "sqlite",
        nombre: "SQLite (including the MITM of the copy)",
        transporte: "sqlite",
        que_es: "Reads the databases of the device; the MITM variant intercepts the traffic of one.",
        como_se_habla: "A copy of the database is opened read-only; the MITM proxies the connection.",
        donde: "rust-core/src/sqlite_probe.rs + rust-core/src/sqlite_mitm.rs (tool 'sqlite_mitm')",
        operaciones: &[
            Operacion { id: "leer", que_hace: "reads tables and rows", riesgo: Riesgo::Lectura },
            Operacion { id: "mitm", que_hace: "intercepts the queries of an app", riesgo: Riesgo::Accion },
        ],
    },
    Protocolo {
        id: "drive",
        nombre: "Google Drive API",
        transporte: "http",
        que_es: "The vault of the secrets, the bus of the nodes and the backups.",
        como_se_habla: "OAuth2 with a refresh token in a 0600 file; REST JSON; the daemon renews it.",
        donde: "rust-core/src/drive_client.rs + drive_native.rs + drive_vfs.rs",
        operaciones: &[
            Operacion { id: "leer", que_hace: "lists and downloads", riesgo: Riesgo::Lectura },
            Operacion { id: "escribir", que_hace: "uploads and replaces", riesgo: Riesgo::Accion },
            Operacion { id: "secretos", que_hace: "installs the secrets of the vault", riesgo: Riesgo::Accion },
        ],
    },
    Protocolo {
        id: "github",
        nombre: "GitHub API",
        transporte: "http",
        que_es: "The releases (the auto-update), the channel of the swarm and the corpus of the campaign.",
        como_se_habla: "A PAT with 'repo' in a 0600 file, or the App token; REST JSON.",
        donde: "rust-core/src/github_connector.rs + rust-core/src/channel.rs",
        operaciones: &[
            Operacion { id: "leer", que_hace: "reads releases, files and metadata", riesgo: Riesgo::Lectura },
            Operacion { id: "publicar", que_hace: "publishes a file in a repository", riesgo: Riesgo::Accion },
        ],
    },
    Protocolo {
        id: "llm",
        nombre: "The providers of models (OpenAI, Anthropic, Google, OpenRouter...)",
        transporte: "http",
        que_es: "One gateway that speaks the dialect of each provider and normalizes the answer.",
        como_se_habla: "A key per account in the vault; the gateway knows the dialect and the price.",
        donde: "rust-core/src/llm_gateway.rs + providers.rs + dialecto_proveedor.rs",
        operaciones: &[
            Operacion { id: "listar", que_hace: "lists the models with their real price", riesgo: Riesgo::Lectura },
            Operacion { id: "completar", que_hace: "asks a model (with the budget and the quota)", riesgo: Riesgo::Accion },
        ],
    },
    Protocolo {
        id: "antigravity",
        nombre: "The Antigravity dialect (Gemini)",
        transporte: "http + sse",
        que_es: "The internal protocol of the Antigravity app: the daemon acts as its gateway (proxy/MITM).",
        como_se_habla: "The language server calls the loopback gateway; the daemon translates the dialect and streams SSE.",
        donde: "rust-core/src/antigravity_gateway.rs + antigravity_endpoint.rs + agyshim.rs",
        operaciones: &[
            Operacion { id: "proxy", que_hace: "forwards and translates the calls of the app", riesgo: Riesgo::Accion },
            Operacion { id: "observar", que_hace: "records what the app asks (the intelligence)", riesgo: Riesgo::Lectura },
        ],
    },
    Protocolo {
        id: "ghidra",
        nombre: "Ghidra (static reverse engineering)",
        transporte: "http",
        que_es: "Decompilation and analysis of binaries.",
        como_se_habla: "The Ghidra server (HTTP) with its JSON API; the daemon drives it and resumes it.",
        donde: "rust-core/src/ghidra.rs + the tools 'ghidra_dir' and 'ghidra_json'",
        operaciones: &[
            Operacion { id: "analizar", que_hace: "analyzes a binary", riesgo: Riesgo::Accion },
            Operacion { id: "descompilar", que_hace: "decompiles a function", riesgo: Riesgo::Lectura },
        ],
    },
    Protocolo {
        id: "binario",
        nombre: "Binary formats (Kaitai, hex, entropy, carving)",
        transporte: "binary",
        que_es: "The passive analysis of a file: its structure, its strings, its entropy, what is carved out of it.",
        como_se_habla: "The file is read from disk; the analysis is pure (no process is touched).",
        donde: "rust-core/src/kaitai_imhex.rs + re_*.rs (the RE battery) + the tools 'hex_inspect', 'entropy_scan', 'carve_extract'",
        operaciones: &[
            Operacion { id: "inspeccionar", que_hace: "reads the structure of a file", riesgo: Riesgo::Lectura },
            Operacion { id: "extraer", que_hace: "carves embedded files", riesgo: Riesgo::Accion },
        ],
    },
    Protocolo {
        id: "npu",
        nombre: "NPU / NNAPI (the accelerator of the phone)",
        transporte: "ipc",
        que_es: "The neural accelerator of the device: the models that run on it instead of the CPU.",
        como_se_habla: "NNAPI through the Android runtime; the daemon compiles and runs the graphs.",
        donde: "rust-core/src/npu_nnapi.rs + npu_bridge.rs + npu_cv.rs",
        operaciones: &[
            Operacion { id: "estado", que_hace: "says what the accelerator is and whether it is free", riesgo: Riesgo::Lectura },
            Operacion { id: "ejecutar", que_hace: "runs a model on the accelerator", riesgo: Riesgo::Accion },
        ],
    },
    Protocolo {
        id: "kdeconnect",
        nombre: "KDE Connect (the phone as a device of the PC)",
        transporte: "udp + tcp",
        que_es: "The protocol that pairs the phone and the PC: files, notifications, commands.",
        como_se_habla: "UDP discovery + a TCP channel with a TLS handshake; the daemon speaks both sides.",
        donde: "rust-core/src/kdeconnect.rs",
        operaciones: &[
            Operacion { id: "emparejar", que_hace: "pairs two devices", riesgo: Riesgo::Accion },
            Operacion { id: "enviar", que_hace: "sends a file or a notification", riesgo: Riesgo::Accion },
        ],
    },
    Protocolo {
        id: "duckdns",
        nombre: "DuckDNS + the tunnel",
        transporte: "http",
        que_es: "The public name of the node and the tunnel that publishes it.",
        como_se_habla: "A token of DuckDNS for the name; the tunnel (cloudflared) for the traffic.",
        donde: "rust-core/src/duckdns.rs + rust-core/src/drive_tube.rs",
        operaciones: &[
            Operacion { id: "renovar", que_hace: "renews the name", riesgo: Riesgo::Accion },
            Operacion { id: "publicar", que_hace: "publishes the tunnel", riesgo: Riesgo::Accion },
        ],
    },
    Protocolo {
        id: "magisk",
        nombre: "Magisk service.d (the supervisor of the phone)",
        transporte: "shell",
        que_es: "The scripts that start and keep the daemon alive on the phone, with auto-rollback.",
        como_se_habla: "Shell scripts in /data/adb/service.d that the daemon generates and reconciles.",
        donde: "rust-core/src/movil/supervisor.rs + rust-core/src/movil/keeper.rs + instalador.rs",
        operaciones: &[
            Operacion { id: "instalar", que_hace: "writes the scripts", riesgo: Riesgo::Accion },
            Operacion { id: "reparar", que_hace: "repairs the environment", riesgo: Riesgo::Destructivo },
        ],
    },
    Protocolo {
        id: "sse",
        nombre: "SSE (the live channels of the UI)",
        transporte: "http",
        que_es: "The streaming of the events: the chat, the rescue gate, the live output of the actions.",
        como_se_habla: "text/event-stream over HTTP; the UI reads it with EventSource.",
        donde: "rust-core/src/cockpit_server.rs (the SSE writer)",
        operaciones: &[
            Operacion { id: "suscribir", que_hace: "opens a live channel", riesgo: Riesgo::Lectura },
        ],
    },
];

/// The whole map, ready for the API and the UI.
pub fn catalogo() -> Value {
    let protocolos: Vec<Value> = PROTOCOLOS
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "name": p.nombre,
                "transport": p.transporte,
                "what": p.que_es,
                "how": p.como_se_habla,
                "where": p.donde,
                "operations": p.operaciones.iter().map(|o| json!({
                    "id": o.id,
                    "what": o.que_hace,
                    "risk": o.riesgo.as_str(),
                })).collect::<Vec<Value>>(),
                "destructive": p.operaciones.iter().any(|o| o.riesgo == Riesgo::Destructivo),
            })
        })
        .collect();
    json!({
        "ok": true,
        "count": protocolos.len(),
        "protocols": protocolos,
        "call": "POST /api/v2/tools/<name> — one way to call anything; every protocol says which tool speaks it",
        "note": "one map: what the system speaks, how it is spoken, what can be done with it and at what risk",
    })
}

/// One protocol by id.
pub fn por_id(id: &str) -> Option<&'static Protocolo> {
    PROTOCOLOS.iter().find(|p| p.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_mapa_no_tiene_ids_repetidos() {
        let mut vistos: Vec<&str> = Vec::new();
        for p in PROTOCOLOS {
            assert!(!vistos.contains(&p.id), "the protocol {} is twice", p.id);
            vistos.push(p.id);
        }
    }

    #[test]
    fn todo_protocolo_dice_como_se_habla_y_donde_vive() {
        for p in PROTOCOLOS {
            assert!(!p.que_es.is_empty(), "{} does not say what it is", p.id);
            assert!(
                !p.como_se_habla.is_empty(),
                "{} does not say how it is spoken",
                p.id
            );
            assert!(!p.donde.is_empty(), "{} does not say where it lives", p.id);
            assert!(!p.operaciones.is_empty(), "{} has no operation", p.id);
        }
    }

    #[test]
    fn el_catalogo_publica_todos() {
        let c = catalogo();
        assert_eq!(c["count"].as_u64(), Some(PROTOCOLOS.len() as u64));
        assert!(por_id("mcp").is_some());
        assert!(por_id("no-existe").is_none());
    }

    #[test]
    fn ninguna_ruta_v1_fuera_del_registro() {
        // MEASURED (2026-12-03): 99 v1 routes on the server.  If a
        // new, this test fails: you have to say what class it has.
        // MEASURED (2026-12-05, CI run 47441694754): 106 now, the six routes
        // of the lanes (see the table).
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
        // MEASURED (2026-12-03): X-MegaDaemon-Canonical header exits
        // here.  If this breaks, the response of a route v1 exceeded
        // stop telling where to migrate.
        assert_eq!(canonica_de("/api/status"), Some("/api/v2/dashboard"));
        assert_eq!(canonica_de("/api/tasks"), Some("/api/v2/tasks"));
        assert_eq!(canonica_de("/api/quota"), Some("/api/v2/quota"));
        assert_eq!(canonica_de("/api/voice"), Some("/api/v2/voice"));
        // A route that is NOT surpassed says nothing.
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
