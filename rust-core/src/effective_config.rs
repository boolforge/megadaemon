//! MegaDaemon — **canonical configuration engine**.
//!
//! THE PROBLEM (measured on 2026-11-23)
//! -----------------------------------
//! The daemon had **91 environment variables** spread across 194 modules and
//! ~40 ficheros de estado sueltos.  Consecuencias reales:
//!
//! * Nothing was hot editable: changing a threshold forced a restart.
//! * The user had no way to **see** what was configured.
//! * The Web UI was a one-third mirror of the daemon.
//! * Two modules could read the same setting in two different ways.
//!
//! WHAT THIS MODULE DOES
//! --------------------
//! A **single source of truth** for the configuration, in
//! `<state>/config.json`:
//!
//! * `leer()` ⇒ la configuración **efectiva**: valores de fábrica + fichero
//! + environment variables (variables win, so as not to break boot
//!   ya desplegado).
//! * `escribir()` ⇒ guarda cambios de forma **atómica** y con validación.
//! * Accesores con ruta punteada (`instrumentacion_agy.mitm_db`).
//! * **Hot reload**: it is reread if the file has changed (mtime), like this
//! editing from the UI takes effect on the next call.
//!
//! VALORES DE FÁBRICA
//! ------------------
//! Each section has its default value **documented in the section itself
//! code**: The UI shows these as "default" vs. "edited".

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// Canonical configuration file.
pub const FICHERO: &str = "config.json";

/// Absolute path of the configuration file.
pub fn ruta() -> PathBuf {
    PathBuf::from(format!("{}/{FICHERO}", crate::cockpit_server::state_dir()))
}

/// Cache del fichero: `((mtime, bytes), valor)` para no releer en cada acceso.
static CACHE: Mutex<Option<((u64, u64), Value)>> = Mutex::new(None);

/// The factory values, built ONCE (`fabrica()`).
static FABRICA: OnceLock<Value> = OnceLock::new();

/// How many times the factory was built (the tests prove that it is one).
static FABRICAS_CONSTRUIDAS: AtomicUsize = AtomicUsize::new(0);

/// The EFFECTIVE configuration, cached until the file changes:
/// `((mtime, bytes), value)`.
static EFECTIVA: Mutex<Option<((u64, u64), Arc<Value>)>> = Mutex::new(None);

/// **Factory defaults** (the documented configuration).
///
/// Everything the daemon can adjust is here.  If something can be touched,
/// is touched from here: there are no hidden settings in `env::var` loose for
/// what the user may need to change.
/// The factory values (a clone: the caller owns it).
pub fn por_defecto() -> Value {
    fabrica().clone()
}

/// The factory values, built ONCE and shared.
///
/// MEASURED (2026-12-04, the boss: the knobs have to grow a lot): every read
/// of a knob rebuilt the WHOLE factory (every section) and merged the file;
/// with thousands of knobs that is milliseconds per read.  It is built once.
fn fabrica() -> &'static Value {
    FABRICA.get_or_init(|| {
        FABRICAS_CONSTRUIDAS.fetch_add(1, Ordering::Relaxed);

        // MEASURED (2026-12-04, the boss: the knobs have to grow a lot): one
        // function per section, assembled here.  A single json! with thousands
        // of keys would blow the recursion limit of the compiler.
        let mut v = json!({});
        for (nombre, seccion) in [
            ("general", seccion_general()),
            ("tuning", seccion_tuning()),
            ("seguridad", seccion_seguridad()),
            ("instrumentacion_agy", seccion_instrumentacion_agy()),
            ("auto_update", seccion_auto_update()),
            ("energia", seccion_energia()),
            ("proveedores", seccion_proveedores()),
            ("cuota", seccion_cuota()),
            ("agente", seccion_agente()),
            ("delegacion", seccion_delegacion()),
            ("auto_mejora", seccion_auto_mejora()),
            ("cola", seccion_cola()),
            ("conversations", seccion_conversations()),
            ("drive", seccion_drive()),
            ("gmail", seccion_gmail()),
            ("re", seccion_re()),
            ("tunel", seccion_tunel()),
            ("ui", seccion_ui()),
            ("red", seccion_red()),
            ("protocolos", seccion_protocolos()),
            ("modelos", seccion_modelos()),
            ("forense", seccion_forense()),
            ("movil", seccion_movil()),
            ("boveda", seccion_boveda()),
            ("sistema", seccion_sistema()),
            ("datos", seccion_datos()),
            ("backups", seccion_backups()),
            ("autorreparacion", seccion_autorreparacion()),
            ("bus", seccion_bus()),
            ("diagnostico", seccion_diagnostico()),
            ("telemetria", seccion_telemetria()),
            // MEASURED (2026-12-08): the sections `tokens` and
            // `modulos_vivos` were NOT in this registry: their factory
            // values never reached the configuration (their knobs fell
            // back to the default of the declaration).
            ("tokens", seccion_tokens()),
            ("modulos_vivos", seccion_modulos_vivos()),
        ] {
            v[nombre] = seccion;
        }
        v
    })
}

// The factory values of the section `red`.
//
// MEASURED (2026-12-04, the boss: the knobs have to grow a lot): this
// section is filled with the tunables of its modules; every knob is
// read by the code that uses it.
// The factory values of the section `red`.
crate::seccion_knobs! {
    seccion_red, mod red {
        /// MEASURED (2026-12-04): the probe of a peer had the timeout 1500 ms
        /// hardcoded (the fleet could not be probed faster nor slower).
        peers_probe_timeout_ms: u64 = 1500, rango 0..=3600000;
        /// MEASURED (2026-12-04): the HTTP probe of a peer never went below
        /// 800 ms and the TCP connect never below 500 ms (the floors that
        /// kept a busy sandbox from declaring every peer dead).
        peers_timeout_min_http_ms: u64 = 800, rango 0..=3600000;
        /// The floor of the timeout of the TCP connect of a peer.
        peers_timeout_min_connect_ms: u64 = 500, rango 0..=3600000;
        /// The port a peer URL without an explicit port means.
        peers_puerto_defecto: u64 = 9090, rango 0..=1000000;
        /// The buffer of the raw HTTP probe of a peer.
        peers_buffer: u64 = 4096, rango 0..=1000000;
        /// MEASURED (2026-12-04): the lease of a mesh task was the constant
        /// 300 s (a task whose worker died was free again after 5 min).
        mesh_lease_s: u64 = 300, rango 0..=86400;
        /// A peer without a signal for this long is stale (and is pruned).
        mesh_stale_peer_s: u64 = 90, rango 0..=86400;
        /// Grace before a task is deferred to a better ranked instance.
        mesh_defer_grace_s: u64 = 30, rango 0..=86400;
        /// The timeout of the lock of the shared board.
        mesh_lock_timeout_ms: u64 = 5000, rango 0..=3600000;
        /// The pause between two attempts of that lock.
        mesh_lock_retry_ms: u64 = 20, rango 0..=3600000;
        /// The age from which a lock is considered orphaned.
        mesh_stale_lock_s: u64 = 120, rango 0..=86400;
        /// The schema of the board (the migration refuses a newer one).
        mesh_schema: u64 = 2, rango 0..=1000000;
        /// The names of the files of the mesh inside the state directory.
        mesh_fichero_instancia: str = "instance.json";
        /// The name of the file of the shared board.
        mesh_fichero_tablero: str = "mesh_board.json";
        /// The name of the file of the journal of the mesh.
        mesh_fichero_diario: str = "mesh_journal.ndjson";
        /// MEASURED (2026-12-04): the frame of the daemon socket was capped
        /// at 64 KiB (protection against an endless memory).
        daemon_max_linea: u64 = 65536, rango 0..=1000000;
        /// The read timeout of a daemon socket connection (25 s: an idle
        /// peer does not hold the daemon).
        daemon_timeout_lectura_s: u64 = 25, rango 0..=86400;
        /// The names of the files of the daemon socket.
        daemon_fichero_lock: str = "daemon.lock";
        /// The name of the file of the Unix socket.
        daemon_fichero_socket: str = "daemon.sock";
        /// The label of the protocol of the daemon socket.
        daemon_protocolo: str = "megadaemon-daemon-socket/1";
        /// The synthetic node of the work that runs in this machine.
        daemon_nodo_local: str = "local";
        /// The schema of the service bus catalog (the UI detects the drift).
        service_bus_schema: str = "service-bus/v1";
        /// The timeout of the TCP probe of a service of the bus.
        service_bus_timeout_probe_ms: u64 = 1500, rango 0..=3600000;
        /// The output tokens assumed when the cost of a decision call is
        /// estimated (the prompts of the voice are short).
        service_bus_output_tokens: u64 = 256, rango 0..=1000000;
        /// The name of the Antigravity server inside the MCP config.
        service_bus_server_name: str = "megadaemon-minimax";
        /// MEASURED (2026-12-04): the log of the supervisor rotated at
        /// 10 MB and kept 5 rotated files (50 MB in total).
        supervisor_max_bytes_log: u64 = 10485760, rango 0..=10485760;
        /// How many rotated logs are kept.
        supervisor_keep_logs: u64 = 5, rango 0..=1000000;
        /// The backoff of the supervisor: 10 s, 20 s, 40 s ... up to 300 s.
        supervisor_backoff_base_s: u64 = 10, rango 0..=86400;
        /// The ceiling of the backoff of the supervisor (seconds).
        supervisor_backoff_max_s: u64 = 300, rango 0..=86400;
        /// The maximum exponent of the backoff of the supervisor.
        supervisor_backoff_max_exp: u64 = 5, rango 0..=1000000;
        /// The pause before a failed boot is retried.
        supervisor_reintento_s: u64 = 300, rango 0..=86400;
        /// MEASURED (2026-12-06, the phone): the supervisor waited only 3
        /// health probes before it restarted a daemon that was ALIVE but
        /// hung (with load1=22 a /health can take 10 s).  Three failures
        /// were 15-30 s: the supervisor killed a healthy daemon and the phone
        /// was without a daemon most of the time.  Now the threshold is 12.
        supervisor_fallos_sin_respuesta: u64 = 12, rango 0..=1000000;
        /// MEASURED (2026-12-06, the phone): the grace period after the daemon
        /// starts.  During the boot /health does not answer yet, and those
        /// probes were counted as failures.
        supervisor_gracia_arranque_s: u64 = 60, rango 0..=86400;
        /// How long the supervisor waits for the daemon to die after a
        /// SIGTERM before it sends the SIGKILL (the race of 'Address already
        /// in use' was measured on 2026-11-23).
        supervisor_espera_sigterm_s: u64 = 5, rango 0..=86400;
        /// The read timeout of the daemon probe (seconds).  MEASURED
        /// (2026-12-06, the phone): with load1=22 a /health can take 10 s:
        /// 12 failures x (5 s + 25 s) = 6 min before the supervisor restarts
        /// a daemon that is alive but hung.
        supervisor_sonda_read_timeout_s: u64 = 25, rango 0..=300;
        /// The waits of the supervisor around the daemon.
        supervisor_espera_arranque_s: u64 = 3, rango 0..=86400;
        /// The wait of the health probe of the daemon (seconds).
        supervisor_espera_salud_s: u64 = 1, rango 0..=86400;
        /// How many times the supervisor waits for the port to be free.
        supervisor_espera_puerto_intentos: u64 = 20, rango 0..=1000000;
        /// The wait before the tunnel is started again (seconds).
        supervisor_espera_previo_s: u64 = 2, rango 0..=86400;
        /// The maximum size of the metrics of the edge that are read.
        supervisor_metricas_max_bytes: u64 = 65536, rango 0..=1073741824;
        /// How many supervisor rounds between two searches of the secrets.
        supervisor_secreto_cada_vueltas: u64 = 12, rango 0..=1000000;
        /// The characters of the SHA-256 that identify a binary.
        supervisor_sha16_chars: u64 = 16, rango 0..=100000000;
        /// How many CONSECUTIVE failures of the health probe of the daemon
        /// are needed before the supervisor kills it.
        ///
        /// MEASURED (2026-12-06, the phone SM-G998B): with load1 = 22 the
        /// cockpit needs more than 8 s to answer /health, and the supervisor
        /// was killing a HEALTHY daemon (and relaunching it) every ~15 s.
        /// The price of this threshold (it only applies to a daemon that is
        /// ALIVE but does not answer): 2 min if the port is closed, 7 min if
        /// the port is open but the daemon is hung (12 probes of 25 s).
        supervisor_fallos_sin_respuesta: u64 = 12, rango 0..=1000000;
        /// The grace after the daemon is started (the failures during the
        /// start are not failures: /health does not answer yet).
        supervisor_gracia_arranque_s: u64 = 60, rango 0..=86400;
        /// The wait between the SIGTERM and the SIGKILL of the daemon.
        ///
        /// MEASURED (2026-12-05): the daemon had no SIGTERM handler, so the
        /// kernel ends it (exit code 143). The wait is what removes the race
        /// of "Address already in use" with the alias ports.
        supervisor_espera_sigterm_s: u64 = 5, rango 0..=86400;
        /// The read timeout of the health probe of the daemon (seconds).
        ///
        /// MEASURED (2026-12-06): with load1 = 22 a /health of 10 s is
        /// normal. It multiplies the price of the worst case of the
        /// threshold above (12 probes of this timeout).
        supervisor_sonda_read_timeout_s: u64 = 25, rango 0..=300;
        /// The ports where the cockpit is expected to listen.
        doctor_puertos: lista = ["3000", "3030", "8090", "9090"];
        /// The timeout of the HTTP probe of the doctor.
        doctor_timeout_ms: u64 = 1500, rango 0..=3600000;
        /// The buffer of that probe.
        doctor_buffer: u64 = 256, rango 0..=1000000;
        /// The paths the doctor inspects on the phone.
        doctor_prefijo: str = "/data/local/tmp/megadaemon";
        /// The log of the boot supervisor that the doctor reads.
        doctor_log: str = "/sdcard/megadaemon.log";
        /// The script of the boot supervisor (Magisk `service.d`).
        doctor_service_script: str = "/data/adb/service.d/99-megadaemon.sh";
        /// The pattern of pgrep that finds the cockpit process.
        doctor_process_pattern: str = "megadaemon-core cockpit";
    }
}

// The factory values of the section `protocolos`.
//
// MEASURED (2026-12-04, the boss: the knobs have to grow a lot): this
// section is filled with the tunables of its modules; every knob is
// read by the code that uses it.
crate::seccion_knobs! {
    seccion_protocolos, mod protocolos {
        /// MEASURED (2026-12-04): the version of the app-server protocol was
        /// a constant ("1.0"); now the configuration decides which version
        /// the daemon announces in the handshake.
        version: str = "1.0";
        /// The name of the protocol (the handshake of the app-server).
        nombre: str = "megadaemon.app-server";
        /// The methods the daemon implements (the handshake announces them).
        metodos: lista = ["initialize", "session/create", "session/list", "session/message", "session/abort", "tool/list", "tool/call", "shutdown"];
        /// The error code of the invalid request (the one the handshake
        /// answers when the client speaks another version).
        err_invalid_request: f64 = -32600.0, rango -100000.0..=100000.0;
        /// MEASURED (2026-12-04): the namespace of the own extensions was
        /// the constant "mdaemon".
        acp_namespace: str = "mdaemon";
        /// The label of the JSON-RPC version that ACP speaks.
        jsonrpc_version: str = "2.0";
        /// The error codes of the ACP transport.
        acp_err_parse: f64 = -32700.0, rango -100000.0..=100000.0;
        /// The code of the invalid request error (the configuration decides).
        acp_err_invalid_request: f64 = -32600.0, rango -100000.0..=100000.0;
        /// The method of the session update notification.
        acp_metodo_update: str = "session/update";
        /// MEASURED (2026-12-04): the MCP server announced the protocol
        /// version "2024-11-05" (a constant).
        mcp_version: str = "2024-11-05";
        /// The default output tokens of the chat tools (1024 and 2048).
        mcp_max_tokens: u64 = 1024, rango 0..=1000000;
        /// Max tokens of the gateway that answers the MCP requests.
        mcp_max_tokens_gateway: u64 = 2048, rango 0..=1000000;
        /// The error code of an unknown MCP method.
        mcp_err_desconocido: f64 = -32601.0, rango -100000.0..=100000.0;
        /// The port of the local gateway that the MCP tools talk to.
        mcp_puerto_gateway: u64 = 9090, rango 0..=1000000;
        /// The default limits of the MCP tools (search, claim, tail).
        mcp_busqueda_limite: u64 = 20, rango 0..=1000000;
        /// Priority of the group of tools that a claim dispatches.
        mcp_prioridad_claim: u64 = 5, rango 0..=1000000;
        /// Max claims that a dispatch takes at once.
        mcp_claim_max: u64 = 1, rango 0..=1000000;
        /// Seconds that the lease of a claimed task is held.
        mcp_lease_s: u64 = 900, rango 0..=86400;
        /// Max workers that dispatch the claims of the MCP.
        mcp_workers: u64 = 4, rango 0..=1000000;
        /// Max characters of the body of an MCP request.
        mcp_cuerpo_chars: u64 = 4000, rango 0..=100000000;
        /// Lines of the log of the MCP that the answer carries.
        mcp_log_tail: u64 = 20, rango 0..=1000000;
        /// MEASURED (2026-12-04): the bridge to the language server of
        /// Antigravity had the port, the host and the timeout hardcoded.
        agy_puerto: u64 = 45157, rango 0..=1000000;
        /// The host of the language server (it only listens on loopback).
        agy_host: str = "127.0.0.1";
        /// The timeout of one RPC call (seconds).
        agy_timeout_s: u64 = 25, rango 0..=86400;
        /// The timeout of the connect of the agent (seconds).
        agy_connect_s: u64 = 5, rango 0..=86400;
        /// The Connect RPC service, the CSRF header and the SPA route.
        agy_servicio: str = "exa.language_server_pb.LanguageServerService";
        /// The header that carries the CSRF token.
        agy_csrf_header: str = "x-codeium-csrf-token";
        /// The version of the Connect protocol.
        agy_connect_version: str = "1";
        /// The route of the SPA that carries the CSRF.
        agy_spa_path: str = "/";
        /// The model used when the device does not say which one it wants.
        agy_modelo: str = "MODEL_PLACEHOLDER_M319";
        /// The characters of the body kept when a call fails.
        agy_error_chars: u64 = 200, rango 0..=100000000;
        /// The characters of the body kept when the answer is not a JSON.
        agy_cuerpo_chars: u64 = 400, rango 0..=100000000;
        /// The trajectory labels of a cascade launched by the client.
        agy_source_cascade: str = "CORTEX_TRAJECTORY_SOURCE_CASCADE_CLIENT";
        /// The trajectory type of a conversation of the user.
        agy_trajectory_mainline: str = "CORTEX_TRAJECTORY_TYPE_USER_MAINLINE";
        /// The prefix of the path that the language server uses to talk to
        /// the gateway (it carries the local secret).
        agy_prefijo_agente: str = "/mda";
        /// The characters of the prompt kept in the trace of the gateway.
        gateway_prompt_chars: u64 = 400, rango 0..=100000000;
        /// The file where the gateway writes its traffic trace.
        gateway_fichero_traza: str = "antigravity_gateway.ndjson";
        /// The version and the owner that the catalog of the gateway
        /// announces (the dialect of Gemini and of OpenAI).
        gateway_version_modelo: str = "001";
        /// The owner that the catalog of the gateway announces.
        gateway_propietario: str = "megadaemon";
    }
}

// The factory values of the section `modelos`.
//
// MEASURED (2026-12-04, the boss: the knobs have to grow a lot): this
// section is filled with the tunables of its modules; every knob is
// read by the code that uses it.
crate::seccion_knobs! {
    seccion_modelos, mod modelos {
        /// Default threshold of compaction of a conversation, in characters.
        umbral_compactacion_chars: u64 = 12000, rango 0..=100000000;
        /// Threshold of compaction of the local models, in characters.
        umbral_local_chars: u64 = 6000, rango 0..=100000000;
        /// Threshold of compaction of the Qwen models, in characters.
        umbral_qwen_chars: u64 = 8000, rango 0..=100000000;
        /// Threshold of compaction of the Llama models, in characters.
        umbral_llama_chars: u64 = 8000, rango 0..=100000000;
        /// Threshold of compaction of the Gemini models, in characters.
        umbral_gemini_chars: u64 = 12000, rango 0..=100000000;
        /// Threshold of compaction of the Claude models, in characters.
        umbral_claude_chars: u64 = 12000, rango 0..=100000000;
        /// Threshold of compaction of the OpenAI models, in characters.
        umbral_openai_chars: u64 = 12000, rango 0..=100000000;
        /// Threshold of compaction of the Grok models, in characters.
        umbral_grok_chars: u64 = 12000, rango 0..=100000000;
        /// Weight of a model that comes from the catalog of the daemon.
        peso_origen_daemon: u64 = 1, rango 0..=1000000;
        /// Weight of a model that comes from the catalog of the client.
        peso_origen_cliente: u64 = 0, rango 0..=1000000;
        /// Weight of a model whose tools travel as plain text.
        peso_formatter_texto: u64 = 0, rango 0..=1000000;
        /// Weight of a model that speaks structured tool calling.
        peso_formatter_estructurado: u64 = 1, rango 0..=1000000;
        /// Character budget of the prompt that the gateway forwards.
        max_prompt_chars: u64 = 120000, rango 0..=100000000;
        /// Ceiling of the output tokens asked to a model.
        max_output_tokens: u64 = 32768, rango 0..=1000000;
        /// Min characters of a valid thinking signature.
        firma_thinking_min_chars: u64 = 20, rango 0..=100000000;
        /// Length of the placeholder hex signature that is rejected.
        firma_thinking_hex_chars: u64 = 64, rango 0..=100000000;
        /// Units a context block keeps before it starts losing them.
        contexto_unidades_minimas: u64 = 3, rango 0..=1000000;
        /// Read timeout of the local engine, in seconds.
        llm_timeout_lectura_s: u64 = 30, rango 0..=86400;
        /// Write timeout of the local engine, in seconds.
        llm_timeout_escritura_s: u64 = 5, rango 0..=86400;
        /// Max attempts of a call to the local engine.
        llm_intentos_max: u64 = 12, rango 0..=1000000;
        /// Base wait between the attempts of the local engine, in
        /// milliseconds.
        llm_espera_base_ms: u64 = 150, rango 0..=3600000;
        /// Max factor of the wait between the attempts of the local engine.
        llm_espera_factor_max: u64 = 16, rango 0..=1000000;
        /// Floor of the budget of the local engine, in characters.
        llm_presupuesto_min_chars: u64 = 1024, rango 0..=100000000;
        /// Margin kept free in the context of the local engine.
        llm_margen_contexto: f64 = 0.85, rango 0.0..=1.0;
        /// Fraction of the budget of the local engine for the last message.
        llm_cola_fraccion: f64 = 0.5, rango 0.0..=1.0;
        /// Floor of the trimmed budget of the local engine, in characters.
        llm_recorte_min_chars: u64 = 512, rango 0..=100000000;
        /// Floor of a trimmed message of the local engine, in characters.
        llm_mensaje_min_chars: u64 = 64, rango 0..=100000000;
        /// Size of the read buffer of the local engine, in bytes.
        llm_buffer_bytes: u64 = 8192, rango 0..=1073741824;
        /// Characters kept of the error of the local engine.
        llm_error_snippet_chars: u64 = 240, rango 0..=100000000;
        /// Top-p sampling of the local engine.
        top_p: f64 = 0.95, rango 0.0..=1.0;
        /// Min-p sampling of the local engine.
        min_p: f64 = 0.05, rango 0.0..=1.0;
        /// Repeat penalty of the local engine.
        repeat_penalty: f64 = 1.0, rango 0.0..=10.0;
        /// DRY multiplier of the local engine.
        dry_multiplier: f64 = 0.8, rango 0.0..=10.0;
        /// DRY base of the local engine.
        dry_base: f64 = 1.75, rango 0.0..=10.0;
        /// DRY allowed length of the local engine.
        dry_allowed_length: u64 = 2, rango 0..=1000000;
        /// Seed of the local engine.
        seed: u64 = 42, rango 0..=1000000;
        /// Temperature of the local engine.
        temperatura: f64 = 0.0, rango 0.0..=10.0;
    }
}

// The factory values of the section `forense`.
//
// MEASURED (2026-12-04, the boss: the knobs have to grow a lot): this
// section is filled with the tunables of its modules; every knob is
// read by the code that uses it.
crate::seccion_knobs! {
    seccion_forense, mod forense {
        /// The pages of the list of conversations of the forensic archiver of
        /// ChatGPT (`forense.chatgpt_max_paginas`).
        chatgpt_max_paginas: u64 = 500, rango 0..=100000;
        /// The conversations of one page of that list
        /// (`forense.chatgpt_page_limit`).
        chatgpt_page_limit: u64 = 25, rango 1..=200;
        /// The conversations downloaded at the same time by that archiver
        /// (`forense.chatgpt_hilos`).
        chatgpt_hilos: u64 = 4, rango 1..=32;
        /// The timeout of one request of that archiver
        /// (`forense.chatgpt_timeout_ms`).
        chatgpt_timeout_ms: u64 = 60000, rango 1000..=600000;
        /// Whether that archiver downloads the attachments
        /// (`forense.chatgpt_adjuntos`).
        chatgpt_adjuntos: bool = true;
        /// The cap of one attachment of that archiver
        /// (`forense.chatgpt_max_attachment_bytes`).  Zero means NO cap.
        chatgpt_max_attachment_bytes: u64 = 0, rango 0..=1073741824;
        /// The level of zstd of the stored files of that archiver
        /// (`forense.chatgpt_compresion_nivel`).  22 is the maximum.
        chatgpt_compresion_nivel: u64 = 22, rango 1..=22;
        /// Maximum characters of asset text that are concatenated
        /// (`forense.asset_text_max_bytes`).
        asset_text_max_bytes: u64 = 524288, rango 0..=1073741824;
        /// Elements decoded as a maximum (`forense.axml_max_elements`).
        axml_max_elements: u64 = 20000, rango 0..=1000000;
        /// Maximum strings of the pool that are reserved in memory
        /// (`forense.axml_max_strings_capacity`).
        ///
        /// MEASURED (2026-12-04): the capacity was a constant (65536), so the
        /// operator could not tune how much RAM a hostile manifest may reserve.
        axml_max_strings_capacity: u64 = 65536, rango 0..=1000000;
        /// Bytes scanned by the bulk extractor (`forense.binwalk_bulk_scan_bytes`).
        binwalk_bulk_scan_bytes: u64 = 524288, rango 0..=1073741824;
        /// Bytes scanned looking for the compiler strings (`forense.binwalk_compiler_scan_bytes`).
        binwalk_compiler_scan_bytes: u64 = 524288, rango 0..=1073741824;
        /// Decimals kept of the entropy (`forense.binwalk_entropy_precision`).
        binwalk_entropy_precision: f64 = 1000.0, rango 0.0..=10000.0;
        /// Bytes measured to compute the global entropy (`forense.binwalk_entropy_scan_bytes`).
        binwalk_entropy_scan_bytes: u64 = 1048576, rango 0..=1073741824;
        /// Bytes probed looking for the old console magics (`forense.binwalk_magic_probe_bytes`).
        binwalk_magic_probe_bytes: u64 = 512, rango 0..=1073741824;
        /// Longest string of the bulk extractor (`forense.binwalk_max_bulk_string`).
        binwalk_max_bulk_string: u64 = 160, rango 0..=1000000;
        /// Bytes carved out of one signature (`forense.binwalk_max_carve_bytes`).
        binwalk_max_carve_bytes: u64 = 262144, rango 0..=1073741824;
        /// Files carved as a maximum (`forense.binwalk_max_carved`).
        binwalk_max_carved: u64 = 12, rango 0..=1000000;
        /// Embedded signatures reported as a maximum (`forense.binwalk_max_embedded_sigs`).
        binwalk_max_embedded_sigs: u64 = 64, rango 0..=1000000;
        /// Files listed after an extraction as a maximum (`forense.binwalk_max_extracted_files`).
        binwalk_max_extracted_files: u64 = 60, rango 0..=1000000;
        /// Hits of the same signature kept as a maximum (`forense.binwalk_max_hits_per_sig`).
        binwalk_max_hits_per_sig: u64 = 8, rango 0..=1000000;
        /// Characters of the log of an extraction (`forense.binwalk_max_log_chars`).
        binwalk_max_log_chars: u64 = 600, rango 0..=100000000;
        /// Bytes of a section name that are read (`forense.binwalk_max_section_name`).
        binwalk_max_section_name: u64 = 32, rango 0..=1000000;
        /// ELF sections read as a maximum (`forense.binwalk_max_sections`).
        binwalk_max_sections: u64 = 32, rango 0..=1000000;
        /// Shortest string of the bulk extractor (`forense.binwalk_min_bulk_string`).
        binwalk_min_bulk_string: u64 = 7, rango 0..=1000000;
        /// Bytes probed to guess the target OS (`forense.binwalk_probe_bytes`).
        binwalk_probe_bytes: u64 = 65536, rango 0..=1073741824;
        /// Bytes scanned looking for embedded signatures (`forense.binwalk_sig_scan_bytes`).
        binwalk_sig_scan_bytes: u64 = 2097152, rango 0..=1073741824;
        /// Tool that extracts the archives (`forense.binwalk_tool_7zz`).
        binwalk_tool_7zz: str = "7zz";
        /// Characters of the short certificate digest (`forense.cert_short_chars`).
        cert_short_chars: u64 = 8, rango 0..=100000000;
        /// Bytes asked to the device on every chunk (`forense.chunk_bytes`).
        ///
        /// MEASURED (2026-12-04): the chunk was a constant (288 KiB → 393216
        /// base64 characters, below the 512 KiB ceiling of `android::root_exec`,
        /// so a chunk is NEVER truncated), so the operator could not tune it.
        /// Now the knob decides and the factory default is the measured one.
        chunk_bytes: u64 = 294912, rango 0..=1073741824;
        /// Predecessors that reach a block and mean a cycle (`forense.cirx_min_reaching_preds`).
        cirx_min_reaching_preds: u64 = 2, rango 0..=1000000;
        /// MAS that selects the Track A prime (`forense.cirx_track_a2_min`).
        cirx_track_a2_min: f64 = 0.30, rango 0.0..=1.0;
        /// MAS that selects the Track A (`forense.cirx_track_a_min`).
        cirx_track_a_min: f64 = 0.70, rango 0.0..=1.0;
        /// Dominant colors reported (`forense.cv_dominant_colors`).
        cv_dominant_colors: u64 = 5, rango 0..=1000000;
        /// Milliseconds between two polls while the vision is stopped
        /// (`forense.cv_idle_poll_ms`).
        cv_idle_poll_ms: u64 = 200, rango 0..=3600000;
        /// Milliseconds between two frames in the other policies (`forense.cv_interval_default_ms`).
        cv_interval_default_ms: u64 = 5000, rango 0..=3600000;
        /// Milliseconds between two frames in the performance policy
        /// (`forense.cv_interval_performance_ms`).
        cv_interval_performance_ms: u64 = 500, rango 0..=3600000;
        /// Milliseconds between two frames in the saver policy (`forense.cv_interval_saver_ms`).
        cv_interval_saver_ms: u64 = 5000, rango 0..=3600000;
        /// Microseconds between two measurements of the frame rate
        /// (`forense.cv_measure_period_us`).
        cv_measure_period_us: u64 = 2000000, rango 0..=60000000;
        /// Base confidence of the ProGuard heuristic (`forense.deobf_conf_base`).
        deobf_conf_base: f64 = 40.0, rango 0.0..=40.0;
        /// Ceiling of the ProGuard heuristic (`forense.deobf_conf_cap`).
        deobf_conf_cap: f64 = 95.0, rango 0.0..=10000.0;
        /// Penalty of an ambiguous `Cipher` mode (`forense.deobf_conf_cipher_penalty`).
        deobf_conf_cipher_penalty: u64 = 12, rango 0..=1000000;
        /// Confidence of a signature found by a class (`forense.deobf_conf_class`).
        deobf_conf_class: u64 = 85, rango 0..=1000000;
        /// Ceiling of the confidence of a classifier (`forense.deobf_conf_classifier_max`).
        deobf_conf_classifier_max: u64 = 95, rango 0..=1000000;
        /// Bonus of a class with several signals (`forense.deobf_conf_count_bonus`).
        deobf_conf_count_bonus: u64 = 4, rango 0..=1000000;
        /// Ceiling of the reported confidence (`forense.deobf_conf_max`).
        deobf_conf_max: u64 = 97, rango 0..=1000000;
        /// Bonus of a method whose name is obfuscated (`forense.deobf_conf_method_bonus`).
        deobf_conf_method_bonus: u64 = 6, rango 0..=1000000;
        /// Bonus of a method of an obfuscated class (`forense.deobf_conf_method_class_bonus`).
        deobf_conf_method_class_bonus: u64 = 4, rango 0..=1000000;
        /// Confidence of a signature found by a native library (`forense.deobf_conf_native`).
        deobf_conf_native: u64 = 88, rango 0..=1000000;
        /// Bonus of an already obfuscated class (`forense.deobf_conf_obfuscated_bonus`).
        deobf_conf_obfuscated_bonus: u64 = 5, rango 0..=1000000;
        /// Confidence of a signature found by a path (`forense.deobf_conf_path`).
        deobf_conf_path: u64 = 90, rango 0..=1000000;
        /// Confidence of the R8 map-id proof (`forense.deobf_conf_r8`).
        deobf_conf_r8: u64 = 99, rango 0..=1000000;
        /// Penalty of a class that is already readable (`forense.deobf_conf_readable_penalty`).
        deobf_conf_readable_penalty: u64 = 40, rango 0..=1000000;
        /// Bonus of a class with several roles (`forense.deobf_conf_roles_bonus`).
        deobf_conf_roles_bonus: u64 = 6, rango 0..=1000000;
        /// Bonus of a build without `SourceFile` (`forense.deobf_conf_source_bonus`).
        deobf_conf_source_bonus: u64 = 6, rango 0..=1000000;
        /// Spread of the ProGuard heuristic (`forense.deobf_conf_spread`).
        deobf_conf_spread: f64 = 55.0, rango 0.0..=10000.0;
        /// Confidence of a signature found by a string (`forense.deobf_conf_string`).
        deobf_conf_string: u64 = 78, rango 0..=1000000;
        /// Strings kept of the whole DEX as a maximum (`forense.deobf_max_all_strings`).
        deobf_max_all_strings: u64 = 40000, rango 0..=1000000;
        /// Size of an asset that is inspected as a maximum (`forense.deobf_max_asset_bytes`).
        deobf_max_asset_bytes: u64 = 2097152, rango 0..=1073741824;
        /// Classes analyzed per DEX as a maximum (`forense.deobf_max_classes`).
        deobf_max_classes: u64 = 20000, rango 0..=1000000;
        /// Endpoints reported as evidence of cleartext (`forense.deobf_max_endpoint_samples`).
        deobf_max_endpoint_samples: u64 = 6, rango 0..=1000000;
        /// Endpoints reported as a maximum (`forense.deobf_max_endpoints`).
        deobf_max_endpoints: u64 = 300, rango 0..=1000000;
        /// ZIP entries listed in the report as a maximum (`forense.deobf_max_entries_reported`).
        deobf_max_entries_reported: u64 = 400, rango 0..=1000000;
        /// Evidence items reported per rename (`forense.deobf_max_evidence`).
        deobf_max_evidence: u64 = 8, rango 0..=1000000;
        /// Copies of the same finding that are kept (`forense.deobf_max_finding_copies`).
        deobf_max_finding_copies: u64 = 4, rango 0..=1000000;
        /// Framework hits kept per library as a maximum (`forense.deobf_max_framework_hits`).
        deobf_max_framework_hits: u64 = 12, rango 0..=1000000;
        /// Hook surface kept per library as a maximum (`forense.deobf_max_hook_surface`).
        deobf_max_hook_surface: u64 = 24, rango 0..=1000000;
        /// Instructions of one method as a maximum (`forense.deobf_max_insns`).
        deobf_max_insns: u64 = 2000000, rango 0..=2000000;
        /// Interfaces of one class as a maximum (`forense.deobf_max_interfaces`).
        deobf_max_interfaces: u64 = 64, rango 0..=1000000;
        /// Methods disassembled per DEX as a maximum (`forense.deobf_max_methods`).
        deobf_max_methods: u64 = 120000, rango 0..=1000000;
        /// Size of a `.so` analyzed in memory as a maximum (`forense.deobf_max_native_bytes`).
        deobf_max_native_bytes: u64 = 8388608, rango 0..=1073741824;
        /// Native symbols listed per `.so` as a maximum (`forense.deobf_max_native_symbols`).
        deobf_max_native_symbols: u64 = 120, rango 0..=1000000;
        /// Parameters of one method as a maximum (`forense.deobf_max_params`).
        deobf_max_params: u64 = 64, rango 0..=1000000;
        /// Registers of one call as a maximum (`forense.deobf_max_reg_args`).
        deobf_max_reg_args: u64 = 5, rango 0..=1000000;
        /// Renames reported as a maximum (`forense.deobf_max_renames`).
        deobf_max_renames: u64 = 400, rango 0..=1000000;
        /// Literals kept per class as a maximum (`forense.deobf_max_string_literals`).
        deobf_max_string_literals: u64 = 96, rango 0..=1000000;
        /// Strings kept per DEX as a maximum (`forense.deobf_max_strings`).
        deobf_max_strings: u64 = 60000, rango 0..=1000000;
        /// Classes needed to run the ProGuard heuristic (`forense.deobf_min_classes`).
        deobf_min_classes: u64 = 20, rango 0..=1000000;
        /// Bytes needed to call a text encrypted (`forense.deobf_min_encrypted_bytes`).
        deobf_min_encrypted_bytes: u64 = 12, rango 0..=1073741824;
        /// Length of a token that is reported (`forense.deobf_min_token_len`).
        deobf_min_token_len: u64 = 4, rango 0..=1000000;
        /// Length of a URL that is reported (`forense.deobf_min_url_len`).
        deobf_min_url_len: u64 = 10, rango 0..=1000000;
        /// Length of the scheme prefix of a URL (`forense.deobf_min_url_prefix`).
        deobf_min_url_prefix: u64 = 7, rango 0..=1000000;
        /// Ratio of short classes that means obfuscation (`forense.deobf_ratio_threshold`).
        deobf_ratio_threshold: f64 = 0.40, rango 0.0..=1.0;
        /// Confidence from which a rename is applied (`forense.deobf_rename_confidence`).
        deobf_rename_confidence: u64 = 60, rango 0..=1000000;
        /// Ceiling of the global risk (`forense.deobf_risk_max`).
        deobf_risk_max: u64 = 100, rango 0..=1000000;
        /// Length of a name that counts as obfuscated (`forense.deobf_short_name_len`).
        deobf_short_name_len: u64 = 2, rango 0..=1000000;
        /// Ratio of `SourceFile` that means a stripped build (`forense.deobf_source_ratio_threshold`).
        deobf_source_ratio_threshold: f64 = 0.20, rango 0.0..=1.0;
        /// Bytes read of one string of the DEX pool (`forense.deobf_string_data_bytes`).
        deobf_string_data_bytes: u64 = 65536, rango 0..=1073741824;
        /// Maximum characters of DEX text that are kept (`forense.dex_text_max_bytes`).
        dex_text_max_bytes: u64 = 2097152, rango 0..=1073741824;
        /// Packages that `drift` looks at on every sweep (`forense.drift_package_limit`).
        drift_package_limit: u64 = 200, rango 0..=1000000;
        /// Maximum characters captured from the FULL `dumpsys package`
        /// (`forense.dumpsys_full_max_chars`).
        dumpsys_full_max_chars: u64 = 16777216, rango 0..=100000000;
        /// Maximum characters captured from a `dumpsys package` (`forense.dumpsys_max_chars`).
        dumpsys_max_chars: u64 = 16384, rango 0..=100000000;
        /// Timeout of `dumpsys package` (`forense.dumpsys_timeout_ms`).
        dumpsys_timeout_ms: u64 = 45000, rango 0..=3600000;
        /// Maximum characters captured from a `root_exec` (`forense.exec_max_chars`).
        exec_max_chars: u64 = 524288, rango 0..=100000000;
        /// Characters captured of the loader (`forense.frida_exec_max_chars`).
        frida_exec_max_chars: u64 = 8192, rango 0..=100000000;
        /// Milliseconds of the wrapper around the loader (`forense.frida_exec_timeout_ms`).
        frida_exec_timeout_ms: u64 = 40000, rango 0..=3600000;
        /// Seconds that the frida loader may run (`forense.frida_timeout_s`).
        frida_timeout_s: u64 = 25, rango 0..=86400;
        /// Threads that hash the APKs in parallel (`forense.hash_workers`).
        ///
        /// The SHA-256 is the expensive part (many reads of the device), so the
        /// hashing is the part that is worth parallelizing.
        hash_workers: u64 = 4, rango 0..=1000000;
        /// Default package (the one that is looked for when nobody says another)
        /// (`forense.hooks_default_package`).
        hooks_default_package: str = "com.google.antigravity";
        /// Permissions of the injector (root runs it) (`forense.hooks_injector_perm`).
        hooks_injector_perm: str = "755";
        /// Permissions of the payload (the app process has to be able to READ it)
        /// (`forense.hooks_payload_perm`).
        hooks_payload_perm: str = "755";
        /// Characters captured of the package manager query (`forense.hooks_pm_max_chars`).
        hooks_pm_max_chars: u64 = 1024, rango 0..=100000000;
        /// Milliseconds of the package manager query (`forense.hooks_pm_timeout_ms`).
        hooks_pm_timeout_ms: u64 = 20000, rango 0..=3600000;
        /// Safety ceiling: libraries bigger than this are not parsed
        /// (`forense.inject_max_elf_bytes`).
        ///
        /// MEASURED (2026-12-04): the ceiling was a constant (64 MiB), so the
        /// operator could not tune how big a library the injector parses.
        inject_max_elf_bytes: u64 = 67108864, rango 0..=1073741824;
        /// Milliseconds between two checks of the stopped process
        /// (`forense.inject_poll_ms`).
        inject_poll_ms: u64 = 2, rango 0..=3600000;
        /// Bytes of the raw preview of one field (`forense.kaitai_hex_preview_bytes`).
        ///
        /// MEASURED (2026-12-04): the preview was a constant (16 bytes), so the
        /// operator could not choose how much of the field is shown.
        kaitai_hex_preview_bytes: u64 = 16, rango 0..=1073741824;
        /// Maximum bytes read from the `AndroidManifest.xml` of an APK
        /// (`forense.manifest_max_bytes`).
        manifest_max_bytes: u64 = 4194304, rango 0..=1073741824;
        /// Maximum bytes read from an asset (to look for URLs and packs)
        /// (`forense.max_asset_bytes`).
        max_asset_bytes: u64 = 262144, rango 0..=1073741824;
        /// Assets read per APK (to look for endpoints and packs)
        /// (`forense.max_assets_read`).
        max_assets_read: u64 = 24, rango 0..=1000000;
        /// Assets listed as a maximum in the report (`forense.max_assets_reported`).
        max_assets_reported: u64 = 100, rango 0..=1000000;
        /// DEX files analyzed per APK (the rest is counted but not read)
        /// (`forense.max_dex_analyzed`).
        max_dex_analyzed: u64 = 3, rango 0..=1000000;
        /// Maximum bytes read from one DEX (`forense.max_dex_bytes`).
        max_dex_bytes: u64 = 25165824, rango 0..=1073741824;
        /// Endpoints reported per APK (`forense.max_endpoints`).
        max_endpoints: u64 = 150, rango 0..=1000000;
        /// ZIP entries reported as a maximum (`forense.max_entries_reported`).
        max_entries_reported: u64 = 200, rango 0..=1000000;
        /// Packages processed as a maximum in a full sweep (`forense.max_packages`).
        max_packages: u64 = 2000, rango 0..=1000000;
        /// Apps that `scan_installed` analyzes when `limit` is 0
        /// (`forense.max_scan_apps`).
        ///
        /// Safety ceiling: the phone is loaded (load 17.6) and every APK reads
        /// its manifest from the device.  An explicit `limit` wins over this
        /// ceiling.
        max_scan_apps: u64 = 60, rango 0..=1000000;
        /// `.so` files analyzed per APK (the rest is listed without opening it)
        /// (`forense.max_so_analyzed`).
        max_so_analyzed: u64 = 8, rango 0..=1000000;
        /// Maximum bytes read from a `.so` (header + sections) (`forense.max_so_bytes`).
        max_so_bytes: u64 = 12582912, rango 0..=1073741824;
        /// Delay factor when the device is COOL (`forense.npu_delay_cool`).
        npu_delay_cool: f64 = 1.5, rango 0.0..=10000.0;
        /// Delay factor when the device is HOT (`forense.npu_delay_hot`).
        npu_delay_hot: f64 = 12.0, rango 0.0..=10000.0;
        /// Delay factor when the device is WARM (`forense.npu_delay_warm`).
        npu_delay_warm: f64 = 5.0, rango 0.0..=10000.0;
        /// Battery temperature that throttles (`forense.npu_hot_bat_c`).
        npu_hot_bat_c: f64 = 41.0, rango 0.0..=1000.0;
        /// CPU temperature that throttles (`forense.npu_hot_cpu_c`).
        npu_hot_cpu_c: f64 = 72.0, rango 0.0..=1000.0;
        /// Cores read as a maximum (`forense.npu_max_cores`).
        npu_max_cores: u64 = 16, rango 0..=1000000;
        /// TTL of the cached probe (`forense.npu_probe_ttl_s`).
        ///
        /// MEASURED (2026-12-04): the TTL was a constant (5 s), so the operator
        /// could not tune how long the telemetry of /sys is reused.
        npu_probe_ttl_s: u64 = 5, rango 0..=86400;
        /// Temperature (C) that is not a real one (`forense.npu_temp_max_c`).
        npu_temp_max_c: f64 = 115.0, rango 0.0..=1000.0;
        /// Temperature (C) that is not a real one (`forense.npu_temp_min_c`).
        npu_temp_min_c: f64 = 20.0, rango 0.0..=1000.0;
        /// Battery temperature that warms the device (`forense.npu_warm_bat_c`).
        npu_warm_bat_c: f64 = 38.0, rango 0.0..=1000.0;
        /// CPU temperature that warms the device (`forense.npu_warm_cpu_c`).
        npu_warm_cpu_c: f64 = 62.0, rango 0.0..=1000.0;
        /// Minimum score of the HIGH obfuscation level (`forense.obf_alta_min`).
        obf_alta_min: u64 = 70, rango 0..=10080;
        /// Minimum score of the LOW obfuscation level (`forense.obf_baja_min`).
        obf_baja_min: u64 = 10, rango 0..=10080;
        /// Minimum score of the MEDIUM obfuscation level (`forense.obf_media_min`).
        obf_media_min: u64 = 35, rango 0..=10080;
        /// Points of a detected packer (`forense.packer_weight`).
        packer_weight: u64 = 5, rango 0..=1000000;
        /// Cap of the dangerous permission points (`forense.perm_dangerous_cap`).
        perm_dangerous_cap: u64 = 30, rango 0..=1000000;
        /// Points per dangerous permission (`forense.perm_dangerous_weight`).
        perm_dangerous_weight: u64 = 3, rango 0..=1000000;
        /// Cap of the exported component points (`forense.perm_exported_cap`).
        perm_exported_cap: u64 = 18, rango 0..=1000000;
        /// Points per exported component without permission (`forense.perm_exported_weight`).
        perm_exported_weight: u64 = 6, rango 0..=1000000;
        /// Cap of the high risk permission points (`forense.perm_high_cap`).
        perm_high_cap: u64 = 20, rango 0..=1000000;
        /// Points per high risk permission (`forense.perm_high_weight`).
        perm_high_weight: u64 = 4, rango 0..=1000000;
        /// Timeout of the package manager queries (`forense.pm_timeout_ms`).
        pm_timeout_ms: u64 = 60000, rango 0..=3600000;
        /// Timeout of ONE read of the device (`forense.read_timeout_ms`).
        read_timeout_ms: u64 = 90000, rango 0..=3600000;
        /// Minimum score of the HIGH risk level (`forense.risk_alto_min`).
        risk_alto_min: u64 = 15, rango 0..=10080;
        /// Minimum score of the CRITICAL risk level (`forense.risk_critico_min`).
        risk_critico_min: u64 = 25, rango 0..=10080;
        /// Minimum score of the MEDIUM risk level (`forense.risk_medio_min`).
        risk_medio_min: u64 = 8, rango 0..=10080;
        /// Timeout of the FULL `dumpsys package` of the scan
        /// (`forense.scan_timeout_ms`).
        scan_timeout_ms: u64 = 120000, rango 0..=3600000;
        /// Cap of the control flow obfuscation points (`forense.score_cfo_cap`).
        score_cfo_cap: u64 = 10, rango 0..=1000000;
        /// Weight of the obfuscated classes in the score (`forense.score_classes_weight`).
        score_classes_weight: u64 = 2, rango 0..=1000000;
        /// Weight of the encrypted strings in the score (`forense.score_encrypted_weight`).
        score_encrypted_weight: u64 = 1000, rango 0..=1000000;
        /// Weight of the obfuscated fields in the score (`forense.score_fields_weight`).
        score_fields_weight: u64 = 3, rango 0..=1000000;
        /// Maximum score of the obfuscation report (`forense.score_max`).
        score_max: u64 = 100, rango 0..=1000000;
        /// Weight of the obfuscated methods in the score (`forense.score_methods_weight`).
        score_methods_weight: u64 = 4, rango 0..=1000000;
        /// Points of a release build without `SourceFile` (`forense.score_no_sourcefile`).
        score_no_sourcefile: u64 = 10, rango 0..=1000000;
        /// Bytes of the end of the APK that are read to find the signing block
        /// (`forense.sig_tail_bytes`).
        sig_tail_bytes: u64 = 131072, rango 0..=1073741824;
        /// Characters of stderr that the report keeps (`forense.stderr_detail_chars`).
        stderr_detail_chars: u64 = 200, rango 0..=100000000;
        /// Path of the python3 binary of Termux that runs the VS4L probe.
        vs4l_python_bin: str = "/data/data/com.termux/files/usr/bin/python3";
    }
}

// The factory values of the section `movil`.
//
// MEASURED (2026-12-04, the boss: the knobs have to grow a lot): this
// section is filled with the tunables of its modules; every knob is
// read by the code that uses it.
crate::seccion_knobs! {
    seccion_movil, mod movil {
        /// The CIDR that is allowed to reach the ADB port (empty = the local net).
        adb_allow_from: str = "";
        /// The wait after `adbd` is restarted (seconds).
        adb_espera_restart_s: u64 = 2, rango 0..=86400;
        /// How often the watcher checks that the port is still open (seconds).
        adb_intervalo_s: u64 = 60, rango 0..=86400;
        /// The file where the watcher writes its log.
        adb_log: str = "/sdcard/megadaemon-adb.log";
        /// The TCP port of `adbd` (the one the watcher keeps alive).
        adb_puerto: u64 = 5555, rango 0..=1000000;
        /// The maximum duration of the catch-up cycle (seconds).
        agy_catchup_max_runtime_s: u64 = 300, rango 0..=86400;
        /// The window in which a fresh daemon log means "the daemon is alive" (s).
        agy_daemon_alive_window_s: u64 = 600, rango 0..=86400;
        /// How often the runner looks at the app (seconds).
        agy_intervalo_s: u64 = 300, rango 0..=86400;
        /// How many logs of the runner are kept.
        agy_keep_logs: u64 = 50, rango 0..=1000000;
        /// The wait between SIGTERM and SIGKILL of an expired cycle (seconds).
        agy_kill_espera_s: u64 = 10, rango 0..=86400;
        /// The grace of a lock that was left by a dead runner (seconds).
        agy_lock_grace_s: u64 = 60, rango 0..=86400;
        /// The maximum duration of one cycle of the runner (seconds).
        agy_max_runtime_s: u64 = 900, rango 0..=86400;
        /// How often the wait loop checks the child (milliseconds).
        agy_poll_ms: u64 = 200, rango 0..=3600000;
        /// The root of the files of the app.
        agy_root: str = "/data/user/0/com.agy/files";
        /// The interval of the auto-updater that the bootstrap writes in the env.
        bootstrap_auto_update_intervalo_min: str = "30";
        /// How many probes are made before giving up.
        bootstrap_esperas: u64 = 12, rango 0..=1000000;
        /// How many CONSECUTIVE failures abort the probe.
        bootstrap_fallos_seguidos: u64 = 3, rango 0..=1000000;
        /// The wait between two probes of the daemon (seconds).
        bootstrap_intervalo_sonda_s: u64 = 30, rango 0..=86400;
        /// The size of the folder where the big file is looked for.
        drive_carpeta_media: str = "/data/media/0";
        /// The size of the chunk of the upload to Drive (bytes).
        drive_chunk_bytes: u64 = 8388608, rango 0..=1073741824;
        /// How many characters of a raw answer are shown in the report.
        drive_cuerpo_max_chars: u64 = 240, rango 0..=100000000;
        /// How long the device code is valid when Google does not say it (seconds).
        drive_expires_in_s: u64 = 1800, rango 0..=86400;
        /// How often the token is polled when Google does not say it (seconds).
        drive_intervalo_poll_s: u64 = 5, rango 0..=86400;
        /// How many seconds are added to the poll interval when Google says "slow down".
        drive_slow_down_incremento_s: u64 = 5, rango 0..=86400;
        /// The budget of the TCP connection of an OAuth request (seconds).
        drive_timeout_conexion_s: u64 = 15, rango 0..=86400;
        /// The global budget of an OAuth request (seconds).
        drive_timeout_global_s: u64 = 60, rango 0..=86400;
        /// How many times the repairer waits for the daemon to come back.
        fix_espera_intentos: u64 = 20, rango 0..=1000000;
        /// The wait between the SIGTERM and the SIGKILL of the daemon (milliseconds).
        fix_espera_signal_ms: u64 = 200, rango 0..=3600000;
        /// The wait between two probes of the daemon (milliseconds).
        fix_espera_sonda_ms: u64 = 100, rango 0..=3600000;
        /// The interval of the watchdog (seconds).
        fix_intervalo_s: u64 = 1800, rango 0..=86400;
        /// The ports where the daemon may live (the one that answers `/health`).
        fix_puertos_salud: lista = ["8080", "8090", "3000", "9090"];
        /// The wait at the start, so the supervisor has time to install (seconds).
        keeper_espera_inicio_s: u64 = 90, rango 0..=86400;
        /// The wait after the supervisor is relaunched (seconds).
        keeper_espera_reintento_s: u64 = 20, rango 0..=86400;
        /// How often the keeper checks the supervisor (seconds).
        keeper_intervalo_s: u64 = 60, rango 0..=86400;
        /// How often the keeper checks the PUBLIC TUNNEL (seconds).
        ///
        /// MEASURED (2026-12-05): nobody watched the tunnel and the phone
        /// was invisible for hours with the cloudflared alive and the
        /// hostname burnt.  The keeper is a separate process, so it is the
        /// one that brings the tunnel back.
        /// MEASURED (2026-12-06, the phone): 120 s x 3 failures = 6 minutes
        /// without a way in. The guardian of the tunnel now watches it every
        /// 30 s.
        keeper_intervalo_tunel_s: u64 = 30, rango 0..=86400;
        /// How many failed probes in a row before the tunnel is relaunched.
        ///
        /// MEASURED (2026-12-06, the phone): 3 failures x 120 s left the
        /// phone WITHOUT a way in for 6 minutes, right when it was saturated.
        keeper_fallos_tunel: u64 = 2, rango 1..=100;
        /// The timeout of the probe of the public tunnel (seconds).
        ///
        /// MEASURED (2026-12-06): the probe goes through the Internet, and
        /// the network of this phone to Cloudflare is unstable (timeouts of
        /// DNS and UDP): a short timeout makes the probe fail for the wrong
        /// reason and relaunches a tunnel that is fine.
        keeper_timeout_tunel_s: u64 = 10, rango 1..=300;
        /// The folders where the binary of the engine may live.
        motor_local_binarios: lista = ["/data/data/com.agy/files/runtime/bin/llama-server", "/data/data/com.agy/files/usr/bin/llama-server", "/data/adb/megadaemon/runtime/bin/llama-server"];
        /// The type of the KV cache of the local engine ("f16" or "q8_0").
        ///
        /// MEASURED (2026-12-05, the phone SM-G998B): the KV cache of
        /// Qwen3-0.6B with a context of 4096 is about 115 MB in f16 and about
        /// 57 MB in q8_0.  The phone has about 3 GB of free RAM with the
        /// engine running, so f16 is the default and q8_0 is the answer for
        /// the moments with no RAM.
        motor_local_cache: str = "f16";
        /// The context window of the local engine (0 = the value of the caller).
        motor_local_contexto: u64 = 4096, rango 0..=1000000;
        /// Whether the local engine asks for the flash attention.
        ///
        /// MEASURED (2026-12-05): the flash attention is the kernel that the
        /// CPU likes the most on this SoC (it keeps the KV cache in the
        /// registers instead of walking the DRAM on every token).
        motor_local_flash_attn: bool = true;
        /// The layers of the LLM that go to the GPU (0 = the policy decides).
        ///
        /// MEASURED (2026-12-05, the phone SM-G998B): this device has NO
        /// Vulkan device and NO OpenCL platform (there is no ICD registered),
        /// so llama.cpp cannot offload a single layer and the policy always
        /// decides 0.  The knob is the manual override for a device that
        /// DOES have a GPU.
        motor_local_gpu_capas: u64 = 0, rango 0..=200;
        /// Whether the guardian of the memory pressure runs (it protects the
        /// control plane, relieves the pressure and watches the tunnel).
        ///
        /// MEASURED (2026-12-05): with two lanes measuring models at the same
        /// time the swap went to 0 MB and the OOM killer took the tunnel and
        /// the daemon; the phone was left without a way in.
        presion_enabled: bool = true;
        /// The free RAM (kB) under which the pressure is "aviso": no NEW heavy
        /// work (a benchmark, a download of models, the local engine).
        presion_aviso_kb: u64 = 1500000, rango 0..=10485760;
        /// The free RAM (kB) under which the pressure is "critico": the local
        /// engine and the benchmarks are stopped and the control plane is
        /// protected.
        presion_critico_kb: u64 = 700000, rango 0..=10485760;
        /// The free swap (kB) under which the pressure is "critico" (the OOM
        /// killer is next).
        presion_swap_minimo_kb: u64 = 300000, rango 0..=4194304;
        /// Whether the guardian stops the local engine and the benchmarks
        /// when the pressure is "critico".
        presion_parar_motor: bool = true;
        /// Whether the guardian protects the control plane (the daemon, the
        /// tunnel, its watchdog and the keeper get oom_score_adj = -1000 and
        /// the engine +1000).
        presion_oom_inmune: bool = true;
        /// Whether `root_exec` refuses the commands that start heavy work
        /// while the pressure is not "normal" (unless forzar=true).
        presion_root_exec_guardia: bool = true;
        /// Whether the guardian watches the tunnel and relaunches its
        /// watchdog when it is not there.
        presion_tunel_vigilar: bool = true;
        /// The cycles with the tunnel dead after which the guardian replaces
        /// the watchdog with one that does not refuse because of the load
        /// (the watchdog does not relaunch the tunnel while load >= MAX_LOAD).
        presion_tunel_forzar_ciclos: u64 = 2, rango 0..=1000;
        /// The load of one minute from which the pressure is "aviso" (the
        /// local engine is not started and no NEW heavy work is allowed).
        ///
        /// MEASURED (2026-12-06, the phone SM-G998B): load1 = 22 with 8
        /// cores, and the load was caused by the stack itself, so the local
        /// engine could never start. The recommended value for a phone with
        /// 8 cores is 32 (4 x the cores); 48 for "critico" (6 x the cores).
        presion_carga_aviso: u64 = 12, rango 0..=1000;
        /// The load of one minute from which the pressure is "critico" (the
        /// engine and the benchmarks are stopped and the control plane is
        /// protected).
        presion_carga_critico: u64 = 30, rango 0..=1000;
        /// Whether the guardian stops the local engine when the pressure is
        /// "aviso" (and not only when it is "critico").
        ///
        /// MEASURED (2026-12-05): with the engine at 1,6 GB and the swap at
        /// 79 % the phone stopped answering. With this off the engine stays
        /// up at "aviso" (but never at "critico").
        presion_parar_motor_aviso: bool = true;
        /// The percentage of the swap in use that is already a warning.
        ///
        /// MEASURED (2026-12-05): 79 % of the swap in use and 4 GB
        /// "available" (reclaimable cache) and the guardian said "normal"
        /// while the phone did not answer: the PERCENTAGE is what tells the
        /// thrashing.
        presion_swap_usado_aviso_pct: u64 = 60, rango 0..=100;
        /// The percentage of the swap in use that is critical.
        presion_swap_usado_critico_pct: u64 = 85, rango 0..=100;
        /// The time the level of the pressure is kept after it changes
        /// (the hysteresis: without it the engine was born and died every
        /// 30 s, 159 zombies in 15 minutes).
        ///
        /// MEASURED (2026-12-05, the phone): the local engine started and
        /// died in a loop because the level changed with every cycle.
        presion_histeresis_s: u64 = 120, rango 0..=86400;
        /// Whether the guardian starts `cloudflared` itself when the watchdog
        /// of the tunnel is not there.
        ///
        /// MEASURED (2026-12-05): the watchdog lived in `/data/local/tmp`
        /// (volatile) and it was gone after the OOM: without it nobody
        /// relaunched the tunnel and nobody published the new URL.
        tunel_arrancar_directo: bool = true;
        /// The binary of the tunnel: the PREFIX (where the installer copies
        /// it), not Termux.
        ///
        /// MEASURED (2026-12-06, the phone): the default pointed at the
        /// Termux path, which does not exist on this phone, so the guardian
        /// answered {"ok":false,"error":"no_binario"} and nobody could
        /// relaunch the tunnel: the mobile went blind (HTTP 530).
        tunel_binario: str = "/data/adb/megadaemon/cloudflared";
        /// The local URL the tunnel points at (the daemon).
        tunel_url_local: str = "http://127.0.0.1:9090";
        /// The log of the tunnel (where its URL is printed).
        tunel_log: str = "/data/adb/megadaemon/tunnel.log";
        /// The minutes after which the lock of the heavy jobs is stale (the
        /// job died without releasing it).
        trabajo_pesado_max_min: u64 = 45, rango 1..=1440;
        /// The threads of the local engine (0 = the value of the caller).
        motor_local_hilos: u64 = 4, rango 0..=1000000;
        /// The model that is used when the caller does not choose one.
        ///
        /// MEASURED (2026-12-05, the phone SM-G998B): EMPTY means "the
        /// catalog decides": the engine serves the best model of the catalog
        /// that fits in the RAM that is free (modelo_local::resolver).  The
        /// winner of the measurement is Qwen3-1.7B-Q4_K_M.gguf.
        motor_local_modelo: str = "";
        /// The folders where the model of the engine may live.
        motor_local_modelos: lista = ["/data/data/com.agy/files/models", "/data/adb/megadaemon/models"];
        /// The timeout of the probe of the port of the local engine (milliseconds).
        motor_local_timeout_ms: u64 = 250, rango 0..=3600000;
        /// The size of the chunk that is read of a binary (bytes).
        root_chunk_bytes: u64 = 524288, rango 0..=1073741824;
        /// The wait after the app is launched in the execution test (seconds).
        root_exec_settle_s: u64 = 5, rango 0..=86400;
        /// How many DEX files are read per APK.
        root_max_dex: u64 = 8, rango 0..=1000000;
        /// How many hits are kept per signal.
        root_max_hits: u64 = 6, rango 0..=1000000;
        /// How many `.so` files are read per APK.
        root_max_so: u64 = 24, rango 0..=1000000;
        /// How many bytes of a `.so` are read.
        root_max_so_bytes: u64 = 4194304, rango 0..=1073741824;
        /// How many strings of the DEX are kept per APK.
        root_max_strings: u64 = 120000, rango 0..=1000000;
        /// The maximum duration of a runtime probe (milliseconds).
        root_probe_timeout_ms: u64 = 30000, rango 0..=3600000;
    }
}

// The factory values of the section `boveda`.
//
// MEASURED (2026-12-06, the phone): the vault of the attachments was 5,8 GB
// and NOTHING pruned it: the cap was per import, not global.
crate::seccion_knobs! {
    seccion_boveda, mod boveda {
        /// The maximum size of the vault of the attachments (bytes). What does
        /// not fit is NOT copied: the attachment stays on the device and it
        /// is served from there, with the reason.
        max_bytes: u64 = 8589934592, rango 0..=1099511627776;
        /// How old the contents of the vault must be to be pruned (days).
        poda_dias: u64 = 90, rango 0..=3650;
        /// The maximum number of contents pruned in ONE pass.
        poda_maximo: u64 = 500, rango 0..=1000000;
        /// The time budget of ONE prune (seconds).
        ///
        /// MEASURED (2026-12-06): a prune must never lengthen the extraction
        /// that calls it: when the budget is spent the prune stops and the
        /// rest is left for the next call.
        poda_segundos: u64 = 30, rango 0..=3600;
    }
}

// The factory values of the section `sistema`.
//
// MEASURED (2026-12-04, the boss: the knobs have to grow a lot): this
// section is filled with the tunables of its modules; every knob is
// read by the code that uses it.
crate::seccion_knobs! {
    seccion_sistema, mod sistema {
        /// The timeout of the connection with `adbd` (seconds).
        adb_connect_timeout_s: u64 = 5, rango 0..=86400;
        /// The default ceiling of the output of a command (bytes).
        adb_max_bytes: u64 = 1048576, rango 0..=1073741824;
        /// The size of the biggest payload that is announced to `adbd` (bytes).
        adb_max_payload: u64 = 4096, rango 0..=1000000;
        /// The size of the block of a transfer (bytes).
        adb_sync_chunk: u64 = 65536, rango 0..=1000000;
        /// The default ceiling of the output of a command (bytes).
        adb_tool_max_bytes: u64 = 262144, rango 0..=1073741824;
        /// The default port of `adbd`.
        adb_tool_puerto: u64 = 5555, rango 0..=1000000;
        /// The default timeout of the connection (seconds).
        adb_tool_timeout_s: u64 = 10, rango 0..=86400;
        /// The default ceiling of the output of a command (characters).
        android_max_chars: u64 = 65536, rango 0..=100000000;
        /// The absolute ceiling of the output of a command (characters).
        android_max_chars_ceiling: u64 = 524288, rango 0..=1000000;
        /// The floor of the output of a command (characters).
        android_max_chars_min: u64 = 1024, rango 0..=10080;
        /// The absolute ceiling of the timeout of a command (milliseconds).
        android_max_timeout_ms: u64 = 300000, rango 0..=3600000;
        /// How often the wait loop checks the child (milliseconds).
        android_poll_ms: u64 = 40, rango 0..=3600000;
        /// The floor of the timeout of a command (milliseconds).
        android_timeout_min_ms: u64 = 1000, rango 0..=3600000;
        /// The size of the piece of a payload that is written at once (bytes).
        android_troceado_bytes: u64 = 49152, rango 0..=1073741824;
        /// The ceiling of concurrent clients of the cockpit.
        /// The maximum size of the audit file (bytes) before it is rotated.
        ///
        /// MEASURED (2026-12-06, the phone): the audit grew without limit
        /// (1,9 MB and counting). The rotation is the same scheme as the
        /// log of the supervisor (10 MB x 5).
        audit_max_bytes: u64 = 10485760, rango 0..=1073741824;
        /// How many rotated audit files are kept.
        audit_ficheros: u64 = 5, rango 0..=1000;
        /// How old a rotated audit file must be to be deleted (days).
        audit_dias: u64 = 30, rango 0..=3650;
        cockpit_max_clientes: u64 = 64, rango 0..=1000000;
        /// The ceiling of the body of a request (bytes).
        cockpit_max_cuerpo_bytes: u64 = 8388608, rango 0..=1073741824;
        /// The timeout of the write of a response (seconds).
        cockpit_timeout_escritura_s: u64 = 60, rango 0..=86400;
        /// The timeout of the read of a request (seconds).
        cockpit_timeout_lectura_s: u64 = 60, rango 0..=86400;
        /// The timeout of the write of the refusal when there are too many clients (s).
        cockpit_timeout_rechazo_s: u64 = 2, rango 0..=86400;
        /// The folder where the backup of the kernel is written.
        kernel_backup_dir: str = "/data/local/tmp/kernel-backup";
        /// The partitions that are backed up by default.
        kernel_boot_partitions: lista = ["boot", "vendor_boot", "recovery", "init_boot"];
        /// The size of the chunk of the upload to Drive (bytes).
        kernel_drive_chunk: u64 = 8388608, rango 0..=8388608;
        /// The Drive folder where the point of return is uploaded.
        kernel_drive_folder: str = "15FRlRwDQdAicoZcfKFOTzeWqJQMjXIC0";
        /// The budget of the TCP connection to Drive (seconds).
        kernel_drive_timeout_conexion_s: u64 = 20, rango 0..=86400;
        /// The budget of the requests to Drive (seconds).
        kernel_drive_timeout_global_s: u64 = 900, rango 0..=86400;
        /// The ceiling of the timeout of a root command (milliseconds).
        kernel_max_timeout_ms: u64 = 300000, rango 0..=3600000;
        /// The floor of the timeout of a root command (milliseconds).
        kernel_timeout_min_ms: u64 = 1000, rango 0..=3600000;
        /// The actions that the dispatcher understands.
        mantenimiento_acciones: lista = ["estado", "historial", "reiniciar", "comprobar", "actualizar", "verificar", "reparar", "restaurar", "restaurar_arbol", "recuperar", "instalar", "selftest"];
        /// How many lines of the log are returned when the caller does not say.
        rescate_lineas: u64 = 200, rango 0..=1000000;
        /// The file with the live output of the rescue.
        rescate_log: str = "rescate.log";
        /// The file with the PID of the rescue that is running.
        rescate_pid: str = "rescate.pid";
        /// The name of the gate of the rescue inside the prefix.
        rescate_script: str = "md-rescate.sh";
        /// The files of `service.d` whose copy is a second service.
        self_repair_ficheros_service_d: lista = ["99-megadaemon.sh", "97-megadaemon-keeper.sh", "98-cloudflared.sh", "91-adb-tcp.sh"];
        /// The name of the script of the ADB bridge.
        self_repair_nombre_adb_tcp: str = "91-adb-tcp.sh";
        /// The name of the script of the tunnel.
        self_repair_nombre_cloudflared: str = "98-cloudflared.sh";
        /// The name of the script of the watchdog of the tunnel.
        self_repair_nombre_watchdog: str = "md-watchdog-tunel";
        /// The legacy port of the MCP (if something listens there, it is one too many).
        self_repair_puerto_legacy: u64 = 8765, rango 0..=1000000;
        /// How old the last publication of the telemetry may be (seconds).
        self_repair_telemetria_max_vieja_s: u64 = 2700, rango 0..=86400;
        /// The subfolder of the data of the connection.
        telemetria_carpeta_conexion: str = "MegaDaemon/conexion";
        /// The VFS folder where the telemetry is published in Drive.
        telemetria_carpeta_vfs: str = "MegaDaemon/telemetria";
        /// How many lines of the log of the updater are shown.
        telemetria_lineas_update: u64 = 12, rango 0..=1000000;
        /// How many bytes of the SHA are used in the short fingerprint.
        telemetria_sha16_bytes: u64 = 8, rango 0..=1073741824;
        /// How many characters of the SHA are shown.
        telemetria_sha_corto_chars: u64 = 16, rango 0..=100000000;
        /// How many interfaces are shown in the top of the traffic.
        telemetria_top_interfaces: u64 = 5, rango 0..=1000000;
        /// The local file with the last state (JSON).
        telemetria_ultimo_json: str = "ultimo.json";
        /// The local file with the last report (Markdown).
        telemetria_ultimo_md: str = "ultimo.md";
    }
}

// The factory values of the section `datos`.
//
// MEASURED (2026-12-04, the boss: the knobs have to grow a lot): this
// section is filled with the tunables of its modules; every knob is
// read by the code that uses it.
crate::seccion_knobs! {
    seccion_datos, mod datos {
        /// MEASURED (2026-12-04): the stderr of the extractor is only the
        /// last thing that failed (it is not a log): it is trimmed to this
        /// many characters.
        sync_stderr_chars: u64 = 400, rango 0..=100000000;
        /// The snippet of a search hit: the characters of the message that
        /// are shown around the match.
        sync_snippet_chars: u64 = 420, rango 0..=100000000;
        /// The characters of context BEFORE the first match of the snippet.
        sync_context_chars: u64 = 140, rango 0..=100000000;
        /// The occurrences of ONE term that are counted per message (the
        /// score stops counting after this many).
        sync_term_max_hits: u64 = 50, rango 0..=1000000;
        /// The tokens shorter than this are not indexed.
        sync_min_token_len: u64 = 2, rango 0..=1000000;
        /// The maximum number of hits a search returns.
        sync_search_limit_max: u64 = 200, rango 0..=1000000;
        /// The maximum number of conversations a list returns.
        sync_list_limit_max: u64 = 1000, rango 0..=1000000;
        /// The default number of hits of the search tool.
        sync_search_default_limit: u64 = 20, rango 0..=1000000;
        /// The default number of conversations of the list tool.
        sync_list_default_limit: u64 = 50, rango 0..=1000000;
        /// The characters of the last message that the list shows under the
        /// name of the conversation (a number that is not in the contacts is
        /// recognized by what it says).
        sync_list_snippet_chars: u64 = 90, rango 20..=400;
        /// The mode of the extracted script (0755: it has to be executable).
        sync_extractor_mode: u64 = 493, rango 0..=1000000;
        /// The interpreter of the device (Termux comes first).
        termux_python: str = "/data/data/com.termux/files/usr/bin/python3";
        /// The margin: the access token is renewed BEFORE it expires.
        token_renew_margin_s: u64 = 60, rango 0..=86400;
        /// The backoff of the renewal, per consecutive attempt (seconds).
        token_backoff_1_s: u64 = 60, rango 0..=86400;
        /// Seconds to wait before trying again (with a limit of 1 hour).
        ///
        /// MEASURED (2026-12-04): the backoff was an array of constants: the owner
        /// of the instance could not tune how long the daemon waits between two
        /// attempts of the renewal.
        token_backoff_2_s: u64 = 120, rango 0..=86400;
        /// Seconds to wait before trying again (with a limit of 1 hour).
        ///
        /// MEASURED (2026-12-04): the backoff was an array of constants: the owner
        /// of the instance could not tune how long the daemon waits between two
        /// attempts of the renewal.
        token_backoff_3_s: u64 = 300, rango 0..=86400;
        /// Seconds to wait before trying again (with a limit of 1 hour).
        ///
        /// MEASURED (2026-12-04): the backoff was an array of constants: the owner
        /// of the instance could not tune how long the daemon waits between two
        /// attempts of the renewal.
        token_backoff_4_s: u64 = 900, rango 0..=86400;
        /// Seconds to wait before trying again (with a limit of 1 hour).
        ///
        /// MEASURED (2026-12-04): the backoff was an array of constants: the owner
        /// of the instance could not tune how long the daemon waits between two
        /// attempts of the renewal.
        token_backoff_5_s: u64 = 3600, rango 0..=86400;
        /// The timeouts of the HTTP client of the OAuth.
        token_http_timeout_s: u64 = 60, rango 0..=86400;
        /// Ureq HTTP agent with limited times (no infinite waits).
        token_connect_timeout_s: u64 = 15, rango 0..=86400;
        /// The token read from the configuration of rclone is valid this
        /// long (the API does not give its expiry).
        token_rclone_ttl_s: u64 = 1800, rango 0..=86400;
        /// The configuration of rclone where a token can be found.
        rclone_conf_path: str = "/data/local/tmp/rc/rclone.conf";
        /// The cooldown between two verifications of the credentials.
        credential_cooldown_s: u64 = 300, rango 0..=86400;
        /// The maximum size of ONE item of the clipboard.
        clipboard_max_item_bytes: u64 = 65536, rango 0..=1073741824;
        /// The number of items of the history of the clipboard.
        clipboard_max_entries: u64 = 200, rango 0..=1000000;
        /// The maximum size of the WHOLE history of the clipboard.
        clipboard_max_history_bytes: u64 = 2097152, rango 0..=1073741824;
        /// The characters of the preview of a message of the tree.
        message_preview_chars: u64 = 60, rango 0..=100000000;
        /// The constant "k" of the reciprocal rank fusion.
        rrf_k: f64 = 60.0, rango 0.0..=10000.0;
        /// The weight levels of the channels of the fusion.
        rrf_level_high: f64 = 0.35, rango 0.0..=1.0;
        /// Weight of a result of medium relevance in the RRF fusion.
        rrf_level_medium: f64 = 0.2, rango 0.0..=1.0;
        /// Weight of a result of low relevance in the RRF fusion.
        rrf_level_low: f64 = 0.08, rango 0.0..=1.0;
        /// The tau of the recency signal of the fusion (days).
        rrf_recency_tau_days: f64 = 30.0, rango 0.0..=10000.0;
        /// Path of the database file, relative to the state directory.
        db_path: str = "datos/datos.db";
        /// Mode of the database: 0 = legacy only, 1 = both, 2 = database only.
        modo: u64 = 2, rango 0..=2;
        /// Largest text kept in clear before it is stored compressed.
        texto_plano_max_bytes: u64 = 1024, rango 256..=65536;
        /// zstd level of the compressed texts.
        zstd_nivel: u64 = 3, rango 1..=19;
        /// Messages per chunk of a conversation.
        chunk_mensajes: u64 = 12, rango 2..=64;
        /// Largest number of characters per chunk of a conversation.
        chunk_chars: u64 = 4000, rango 500..=32000;
        /// Raw bytes per chunk of an attachment (the granularity of Drive).
        chunk_adjunto_bytes: u64 = 262144, rango 65536..=1048576;
        /// Largest number of rows per page in the reads of the API.
        filas_pagina: u64 = 200, rango 10..=5000;
        /// Largest number of results of the full-text search.
        busqueda_max: u64 = 200, rango 1..=5000;
    }
}

// The factory values of the section `backups`.
//
// MEASURED (2026-12-04, the boss: the knobs have to grow a lot): this
// section is filled with the tunables of its modules; every knob is
// read by the code that uses it.
crate::seccion_knobs! {
    seccion_backups, mod backups {
        /// The default size of a segment of the container of an app.
        segment_bytes: u64 = 16777216, rango 0..=1073741824;
        /// The cap of the size of a segment: the peak of RAM is three copies
        /// of it (with more, the OOM killer takes the daemon down).
        max_segment_bytes: u64 = 33554432, rango 0..=1073741824;
        /// The minimum granularity that Drive requires in a resumable upload.
        min_segment_bytes: u64 = 262144, rango 0..=1073741824;
        /// The cap of the segments IN FLIGHT (the bounded queue of the
        /// pipeline) and its floor.
        max_inflight_segments: u64 = 8, rango 0..=1000000;
        /// Creates the consumer (it does not start the threads yet).
        min_inflight_segments: u64 = 4, rango 0..=1000000;
        /// The depth of the tree of the data of an app that is measured.
        max_depth: u64 = 8, rango 0..=1000000;
        /// The number of files between two pauses of the governor.
        batch_size: u64 = 64, rango 0..=1000000;
        /// The pause between two batches of the governor (ms).
        sleep_ms: u64 = 120, rango 0..=3600000;
        /// The "nice" and the "ionice" class that the engine forces.
        nice: u64 = 15, rango 0..=1000000;
        /// I/O class of the backup (the ionice of the process).
        ionice_class: u64 = 3, rango 0..=1000000;
        /// The load from which the governor rests and the one from which it
        /// goes back to work.
        load_high: f64 = 8.0, rango 0.0..=10000.0;
        /// Load at which an interrupted backup resumes.
        load_resume: f64 = 4.0, rango 0.0..=10000.0;
        /// The cap of the wait of the governor (seconds).
        max_pause_s: u64 = 300, rango 0..=86400;
        /// The retries of the upload of a chunk.
        max_retries: u64 = 4, rango 0..=1000000;
        /// The size of the chunk of the encrypted container.
        crypto_chunk_bytes: u64 = 1048576, rango 0..=1073741824;
        /// The size of the chunk of the inventory.
        inventory_chunk_bytes: u64 = 262144, rango 0..=1073741824;
        /// The budgets of a backup (0 = without a cap).
        policy_max_total_bytes: u64 = 0, rango 0..=1073741824;
        /// Max bytes of one entry of the backup policy.
        policy_max_entry_bytes: u64 = 0, rango 0..=1073741824;
        /// Max files that the backup policy walks.
        policy_max_files: u64 = 0, rango 0..=1000000;
        /// Max packages that the backup policy walks.
        policy_max_packages: u64 = 0, rango 0..=1000000;
        /// The cap of the packages and of the patterns of a plan.
        max_planned_packages: u64 = 200, rango 0..=1000000;
        /// The cap of the patterns of a plan (the knob decides it).
        max_planned_patterns: u64 = 64, rango 0..=1000000;
        /// The size of the chunk of the streaming upload.
        stream_chunk_bytes: u64 = 8388608, rango 0..=1073741824;
        /// The granularity that the streaming upload aligns its chunks to.
        stream_drive_granularity: u64 = 262144, rango 0..=1000000;
        /// The size of the chunk of the vault.
        vault_chunk_bytes: u64 = 1048576, rango 0..=1073741824;
        /// The iterations of PBKDF2 of the vault.
        vault_pbkdf2_iterations: u64 = 120000, rango 0..=1000000;
        /// From this size the upload of the vault to Drive is resumable.
        vault_resumable_threshold: u64 = 8388608, rango 0..=8388608;
    }
}

// The factory values of the section `general`.
//
// MEASURED (2026-12-04): one function per section, so the knobs can grow
// without a single giant json! (which would blow the recursion limit).
crate::seccion_knobs! {
    seccion_general, mod general {
        /// Name of this node (it is part of the paths of Drive).
        nombre_instancia: str = "";
        /// MEASURED (2026-12-04): the factory default is the value the
        /// code REALLY used ("worker", the role of a node of the swarm).
        rol: str = "worker";
        /// MEASURED (2026-12-04): the ports are BOOT decisions.  The
        /// factory default is the port the daemon REALLY used and the
        /// knob only applies when it is set to another one (an instance
        /// that never touched it keeps booting exactly the same way).
        puerto_cockpit: u64 = 3000, rango 0..=1000000;
        /// Port of the gateway that answers the requests of the fleet.
        puerto_gateway: u64 = 9090, rango 0..=1000000;
        /// The port where the MCP endpoint is served (`general.puerto_mcp`).
        ///
        /// MEASURED (2026-12-04): the knob was decoration: the endpoint was ALWAYS
        /// the historical 9090.  Now the port is read and the cockpit BINDS it, so
        /// the endpoint that the bus advertises is the one that is really serving.
        puerto_mcp: u64 = 9090, rango 0..=1000000;
        /// MEASURED (2026-12-04): the state directory is a BOOT decision
        /// too.  Empty means "the environment/default one" (the phone
        /// keeps its directory); the knob only applies when it is set.
        estado_dir: str = "";
    }
}

// The factory values of the section `seguridad`.
//
// MEASURED (2026-12-04): one function per section, so the knobs can grow
// without a single giant json! (which would blow the recursion limit).
crate::seccion_knobs! {
    seccion_seguridad, mod seguridad {
        /// MEASURED (2026-12-04): the factory default is the value the
        /// code REALLY used: without the environment the key was NOT
        /// forced (the key is asked for when there is one configured).
        exigir_api_key: bool = false;
        /// MEASURED (2026-12-04): the factory default is the value the
        /// code REALLY used (60/min), so wiring the knob does not change
        /// the behavior of an instance that never touched it.
        rate_max_peticiones: u64 = 60, rango 0..=1000000;
        /// MEASURED (2026-12-04): the factory default is the value the
        /// code REALLY used: the limit did NOT apply to the loopback
        /// (the local UI and the internal proxy must not compete for the
        /// bucket of the remote agents).
        rate_loopback: bool = false;
        /// Origins that the cockpit accepts (empty means none).
        origenes_permitidos: lista = Vec::<String>::new();
        /// MEASURED (2026-12-04): the session token was synchronized with
        /// the local browser ALWAYS, so the knob was decoration.  Now it
        /// decides: with it off the browser gets NO token and has to
        /// exchange the API key for a session token.
        sincronizar_token_navegador: bool = true;
        /// MEASURED (2026-12-04): a credential file was rejected when it
        /// was readable by the group or by the others (bits 0o077).  The
        /// knob is the maximum of those bits that is still accepted: 0
        /// keeps the behavior the code REALLY had (0600 or 0400 only).
        permisos_grupo_otros_max: u64 = 0, rango 0..=1000000;
        /// MEASURED (2026-12-04): the names of the credential files of the
        /// daemon socket were constants.
        daemon_fichero_token_cockpit: str = "cockpit_token";
        /// The name of the file of the own credential of the daemon.
        daemon_fichero_token_daemon: str = "daemon_token";
        /// MEASURED (2026-12-04): the local secret of the proxy of the
        /// agent had a fixed length of 15 hex characters (the URL of the
        /// language server has a fixed size: the patch is rejected if it
        /// does not fit).
        agy_largo_secreto: u64 = 15, rango 0..=1000000;
        /// The file (0600) where that secret lives.
        agy_fichero_secreto: str = "agy_proxy.secret";
        /// MEASURED (2026-12-04): the path of the `mcp_config.json` of
        /// Antigravity was a constant.
        mcp_config_path: str = "/data/user/0/com.agy/files/.gemini/config/mcp_config.json";
        /// How many random bytes the generated key has.
        api_key_bytes_aleatorios: u64 = 32, rango 0..=1000000;
        /// The length below which a key is masked completely.
        api_key_enmascarar_min_chars: u64 = 16, rango 0..=100000000;
        /// How many characters of the beginning of a key are shown.
        api_key_enmascarar_prefijo: u64 = 12, rango 0..=1000000;
        /// How many characters of the end of a key are shown.
        api_key_enmascarar_sufijo: u64 = 4, rango 0..=1000000;
        /// The shortest length that a key may have to be accepted.
        api_key_longitud_min: u64 = 16, rango 0..=10080;
        /// The shortest target that may be used to revoke a key.
        api_key_revocar_min_chars: u64 = 8, rango 0..=100000000;
        /// The window of the rate limit (seconds).
        rate_ventana_s: u64 = 60, rango 0..=86400;
    }
}

// The factory values of the section `instrumentacion_agy`.
//
// MEASURED (2026-12-04): one function per section, so the knobs can grow
// without a single giant json! (which would blow the recursion limit).
crate::seccion_knobs! {
    seccion_instrumentacion_agy, mod instrumentacion_agy {
        /// **Applies** the instrumentation according to the configuration.
        ///
        /// Returns a report per piece: `aplicado` (it was already applied),
        /// `aplicado_ahora` (just done), `omitido` (the config turns it off) or
        /// `fallo` (with the reason).  It never gives up: if one part fails, the others go on.
        activa: bool = true;
        /// The knobs (what can be fine-tuned) with their default values.
        automatica: bool = true;
        /// The knobs (what can be fine-tuned) with their default values.
        intervalo_s: u64 = 60, rango 0..=86400;
        /// Is the `.so` mode active?  `falso` (the daemon owns the original),
        /// `in situ` (patched in place) or `ninguno`.
        modo_so: str = "falso";
        /// **CHEAP review**: which pieces are NOT in place.
        ///
        /// It only looks at metadata and small files: it never hashes the 181 MB
        /// `.so`.  That is what the automatic cycle (every minute) does at no cost.
        modelo: bool = true;
        /// **CHEAP review**: which pieces are NOT in place.
        ///
        /// It only looks at metadata and small files: it never hashes the 181 MB
        /// `.so`.  That is what the automatic cycle (every minute) does at no cost.
        puente_mcp: bool = true;
        /// **Applies** the instrumentation according to the configuration.
        ///
        /// Returns a report per piece: `aplicado` (it was already applied),
        /// `aplicado_ahora` (just done), `omitido` (the config turns it off) or
        /// `fallo` (with the reason).  It never gives up: if one part fails, the others go on.
        mitm_db: bool = false;
        // MEASURED (2026-11-23): after re-patching the `.so` you must
        // restart the app so that the language server loads the
        /// new binary (it has it in memory).  With 5 min cooldown.
        reiniciar_app: bool = true;
        // MEASURED (2026-11-24): the app re-extracts its runtime at each
        // boot ⇒ restarting it eats the `.so` patch.  Instead of
        // that kills the LS (which the app relaunches itself) so that it loads the
        /// Patched binary without crashing the UI.
        relanzar_ls: bool = true;
        // Clean up Antigravity permission grants: LS only
        // accepts `command(...)` and `n(...)`; If not, the app paints the
        // UI bug (measured 2026-11-24).
        /// **Applies** the instrumentation according to the configuration.
        ///
        /// Returns a report per piece: `aplicado` (it was already applied),
        /// `aplicado_ahora` (just done), `omitido` (the config turns it off) or
        /// `fallo` (with the reason).  It never gives up: if one part fails, the others go on.
        sanear_grants: bool = true;
        // only when applying instrumentation (without network).
        /// El payload de frida-gum va EMBEBIDO en el daemon: se instala
        payload_frida: bool = true;
        // The hooks plan (pclntab addresses) that reads the payload
        // from frida-gum: rewritten every time the `.so` changes.
        /// **Applies** the instrumentation according to the configuration.
        ///
        /// Returns a report per piece: `aplicado` (it was already applied),
        /// `aplicado_ahora` (just done), `omitido` (the config turns it off) or
        /// `fallo` (with the reason).  It never gives up: if one part fails, the others go on.
        plan_hooks: bool = true;
        /// The knobs (what can be fine-tuned) with their default values.
        ocultar: lista = Vec::<String>::new();
        /// The knobs (what can be fine-tuned) with their default values.
        reescribir: mapa = std::collections::BTreeMap::<String, String>::new();
        /// MEASURED (2026-12-04): the timeouts of the shim, the characters
        /// of its log and the name of its model were constants.
        shim_timeout_s: u64 = 90, rango 0..=86400;
        /// The timeout of the connect of the passthrough (seconds).
        shim_connect_s: u64 = 10, rango 0..=86400;
        /// The characters of the body kept in the log of the shim.
        shim_log_chars: u64 = 400, rango 0..=100000000;
        /// The timeout of the upstream of the shim (seconds).
        shim_upstream_timeout_s: u64 = 300, rango 0..=86400;
        /// The canonical model of the gateway (the alias that means "full routing").
        ///
        /// MEASURED (2026-12-04): the model, the backend and the timeouts of the
        /// shim were constants; now the configuration decides them.
        shim_modelo: str = "megadaemon";
        /// The REAL backend of Antigravity.
        shim_backend: str = "https://daily-cloudcode-pa.googleapis.com";
        /// The route prefixes that the shim serves as a real proxy.
        shim_prefijos_proxy: lista = ["/v1internal", "/v1beta", "/proxy"];
        /// The files of the rules and of the log of the shim.
        shim_fichero_reglas: str = "agyshim_rules.json";
        /// Path of the file of the log of the shim.
        shim_fichero_log: str = "agyshim.ndjson";
        /// MEASURED (2026-12-04): the endpoint that the patch replaces, the
        /// condition of the GUI and the ports of the daemon were constants.
        endpoint_url: str = "https://daily-cloudcode-pa.googleapis.com";
        /// The condition that the GUI uses to enable the custom models.
        endpoint_gate: str = "osName===\"linux\"&&k.isGoogleInternal";
        /// The port of the gateway of the daemon on the phone.
        endpoint_puerto: u64 = 9090, rango 0..=1000000;
        /// The ports that the daemon really serves (the main one and its aliases).
        endpoint_puertos_servidos: lista = ["8080", "9090"];
        /// The root of the data of the app on the phone.
        endpoint_raiz_app: str = "/data/user/0/com.agy/files";
        /// The candidates of the binary of the language server.
        endpoint_candidatas_ls: lista = ["runtime/bin/liblanguage_server.so", "standalone_runtime/bin/liblanguage_server.so", "standalone_runtime/bin/language_server", "agy_standalone/bin/liblanguage_server.so", "agy_standalone/bin/language_server"];
        /// MEASURED (2026-12-04): the paths of the runtime of Antigravity
        /// and the size of its catalog were constants.
        env_runtime_bin: str = "/data/user/0/com.agy/files/runtime/bin";
        /// The directory of the real binaries of the userland.
        env_prefix_bin: str = "/data/user/0/com.agy/files/usr/bin";
        /// The manifest of the runtime (the sha256 of every file).
        env_manifest: str = "/data/user/0/com.agy/files/runtime/manifest.json";
        /// The cap of the entries of the catalog.
        env_catalogo_limite: u64 = 400, rango 0..=1000000;
        /// The ceiling of the entries of the catalog.
        env_catalogo_max: u64 = 4096, rango 0..=1000000;
        /// The tools of the environment that are worth knowing.
        env_herramientas_clave: lista = ["git", "python3", "java", "apksigner", "aapt", "zipalign", "llvm-ar", "clang", "cmake", "make", "node", "curl", "bash", "rish"];
        /// The bounds of the timeout when a version of a tool is asked for.
        env_timeout_min_ms: u64 = 1000, rango 0..=3600000;
        /// The ceiling of the timeout when the version of a tool is asked for.
        env_timeout_max_ms: u64 = 120000, rango 0..=3600000;
        /// The default timeout when the version of a tool is asked for.
        env_timeout_defecto_ms: u64 = 15000, rango 0..=3600000;
    }
}

// The factory values of the section `auto_update`.
//
// MEASURED (2026-12-04): one function per section, so the knobs can grow
// without a single giant json! (which would blow the recursion limit).
crate::seccion_knobs! {
    seccion_auto_update, mod auto_update {
        /// Is the automatic updater enabled (the knob `auto_update.activo`)?
        ///
        /// MEASURED (2026-12-04): this knob was documented and NOBODY read it: the
        /// auto-update thread was ALWAYS started and only `MD_NO_AUTO_UPDATE=1`
        /// stopped it.  Now the configuration decides.
        ///
        /// The environment wins over the knob (the documented layering): when
        /// `MD_NO_AUTO_UPDATE` is present it decides on its own (`1`/`true`/`yes` =
        /// off), because the configuration engine maps that variable to this very
        /// knob.
        activo: bool = true;
        /// MEASURED (2026-12-04): the factory default is the value the
        /// auto-updater REALLY used: the caller (`main.rs`) asks for 30
        /// min, so the default is 30 and wiring the knob does not change
        /// the rhythm of anybody.
        intervalo_min: u64 = 30, rango 0..=10080;
        /// Whether the daemon is restarted after the install.
        reiniciar_despues: bool = true;
        /// Whether the update is applied (false = only check).
        aplicar: bool = true;
        /// The window of the jitter that spreads the fleet (seconds).
        jitter_max_s: u64 = 300, rango 0..=86400;
        /// How many lines of the log of the updater are kept in the report.
        rastro_lineas: u64 = 25, rango 0..=1000000;
        /// The repository where the releases are published.
        repo: str = "boolforge/megadaemon";
        /// How many characters of the commit are shown (the short commit).
        sha_corto_chars: u64 = 7, rango 0..=100000000;
        /// How many characters of the SHA are shown (the short fingerprint).
        sha_prefijo_chars: u64 = 16, rango 0..=100000000;
        /// The budget of the download of the binary (38 MB).
        timeout_binario_s: u64 = 600, rango 0..=86400;
        /// The budget of the TCP connection of the download (seconds).
        timeout_conexion_binario_s: u64 = 30, rango 0..=86400;
        /// The budget of the TCP connection of the small requests (seconds).
        timeout_conexion_s: u64 = 10, rango 0..=86400;
        /// The budget of one read of the download (seconds).
        timeout_lectura_s: u64 = 60, rango 0..=86400;
        /// The budget of the small requests (the manifest and the `.sha256`).
        timeout_texto_s: u64 = 60, rango 0..=86400;
        /// How many versions are kept in the `versions/` directory.
        versions_a_conservar: u64 = 3, rango 0..=1000000;
    }
}

// The factory values of the section `energia`.
//
// MEASURED (2026-12-04): one function per section, so the knobs can grow
// without a single giant json! (which would blow the recursion limit).
crate::seccion_knobs! {
    seccion_energia, mod energia {
        /// The energy profile the daemon has to use (the knob `energia.perfil`).
        ///
        /// MEASURED (2026-12-04): the knob was documented but nobody read it: the
        /// active profile came only from the state file (the MCP tool) and, with no
        /// profile stored, the daemon always chose by itself.  "auto" (the factory
        /// value) keeps that automatic choice; any other value forces that profile
        /// (as long as it exists and is enabled).
        perfil: str = "auto";
        /// The global charge limit (the knob `energia.limite_carga_pct`).
        ///
        /// MEASURED (2026-12-04): the knob was an orphan: the charge limit came
        /// only from the profile (80 % for "conservacion", 85 % for "viaje" and no
        /// limit at all for "normal").  Now it is the limit used by the profiles
        /// that do not define one.
        limite_carga_pct: u64 = 80, rango 0..=100;
        /// The global ceiling of the thermal veto (the knob `energia.termico_aviso_c`).
        ///
        /// MEASURED (2026-12-04): the knob was an orphan: the thermal veto used the
        /// limit of the profile only (45/42/44 C).  Now the strictest of the two
        /// wins: the daemon never runs heavy work above this temperature (the knob
        /// can tighten the profiles, never loosen them).
        termico_aviso_c: u64 = 45, rango 0..=1000000;
        /// The thresholds of the canonical configuration (the knobs
        /// `energia.termico_*` and `energia.suelo_*`).
        ///
        /// MEASURED (2026-12-04): the thresholds were hardcoded here, so the
        /// knobs were orphans: nobody could move the thermal limits or the
        /// RAM/disk floors without recompiling the daemon.  Now they come from
        /// the canonical config (hot reload included) and the factory values
        /// are the measured ones (45/55/80 C, 512 MB of RAM, 1 GB of disk), so
        /// an instance that never touched the config behaves exactly the same.
        termico_hard_c: u64 = 55, rango 0..=1000000;
        /// MEASURED (2026-12-04): the device energy policy REALLY used
        /// 80 C as the absolute ceiling, with 45 C (warning) and 55 C
        /// (critical) below it; the factory default is the measured
        /// value so wiring the knob does not change the behavior of an
        /// instance that never touched it.
        termico_critico_c: u64 = 80, rango 0..=1000000;
        /// Whether the temperature vetoes the heavy work (the knob
        /// `energia.veto_trabajo_pesado`).
        veto_trabajo_pesado: bool = true;
        /// MEASURED (2026-12-04): the RAM floor REALLY used was 512 MiB
        /// (524288 kB), the value measured on the S21 Ultra; the knob
        /// was an orphan (the floor was a constant), so the factory
        /// default is the measured one.
        suelo_ram_kb: u64 = 524288, rango 0..=1000000;
        /// The thresholds of the canonical configuration (the knobs
        /// `energia.termico_*` and `energia.suelo_*`).
        ///
        /// MEASURED (2026-12-04): the thresholds were hardcoded here, so the
        /// knobs were orphans: nobody could move the thermal limits or the
        /// RAM/disk floors without recompiling the daemon.  Now they come from
        /// the canonical config (hot reload included) and the factory values
        /// are the measured ones (45/55/80 C, 512 MB of RAM, 1 GB of disk), so
        /// an instance that never touched the config behaves exactly the same.
        suelo_disco_kb: u64 = 1048576, rango 0..=1048576;
        /// How many entries the wakelock/alarm audit keeps.
        auditoria_max: u64 = 64, rango 0..=1000000;
        /// Battery percentage that turns the SAVER policy on when not charging.
        bateria_ahorro_pct: u64 = 35, rango 0..=100;
        /// Battery percentage that is CRITICAL when the phone is not charging.
        bateria_critica_pct: u64 = 15, rango 0..=100;
        /// Battery temperature (C) from which the policy gets harder.
        bateria_termica_aviso_c: f64 = 42.0, rango 0.0..=1000.0;
        /// Critical battery temperature (C): strong warning to unplug the charger.
        bateria_termica_critica_adv_c: f64 = 45.0, rango 0.0..=1000.0;
        /// Battery temperature (C) that is CRITICAL (the phone must be unplugged).
        bateria_termica_critica_c: f64 = 50.0, rango 0.0..=1000.0;
        /// TTL of the internal caches of this module (seconds).
        brillo_cache_ttl_s: u64 = 30, rango 0..=86400;
        /// TTL of the "does `screen_brightness_float` exist?" cache (seconds).
        brillo_float_cache_ttl_s: u64 = 300, rango 0..=86400;
        /// How often the watcher looks at the phone (seconds).
        brillo_intervalo_s: u64 = 15, rango 0..=86400;
        /// The brightness the daemon applies by default (the top of the scale).
        brillo_maximo: u64 = 255, rango 0..=1000000;
        /// The policy of the watcher: `respetar_usuario`, `manual`, `automatico`...
        brillo_politica: str = "respetar_usuario";
        /// TTL of the "are we root?" cache (seconds).
        brillo_root_cache_ttl_s: u64 = 30, rango 0..=86400;
        /// How often the wait loop of a shell call checks the child (milliseconds).
        brillo_sh_poll_ms: u64 = 30, rango 0..=3600000;
        /// The floor of the timeout of a shell call (milliseconds).
        brillo_sh_timeout_min_ms: u64 = 500, rango 0..=3600000;
        /// Timeout of a read of the settings provider (milliseconds).
        brillo_timeout_ajustes_ms: u64 = 20000, rango 0..=3600000;
        /// Timeout of the grouped `dumpsys` read (milliseconds).
        brillo_timeout_dumpsys_ms: u64 = 45000, rango 0..=3600000;
        /// Timeout of the `settings get` fallback (milliseconds).
        brillo_timeout_fallback_ms: u64 = 30000, rango 0..=3600000;
        /// Timeout of the root check (milliseconds).
        brillo_timeout_root_ms: u64 = 8000, rango 0..=3600000;
        /// TTL of the "which read path works" cache (seconds).
        brillo_via_cache_ttl_s: u64 = 300, rango 0..=86400;
        /// Milliseconds that the cache of the energy stays fresh.
        cache_ttl_ms: u64 = 1500, rango 0..=3600000;
        /// Nominal cycles of a Li-ion cell down to 80 % of capacity.
        ciclos_nominales: f64 = 500.0, rango 0.0..=10000.0;
        /// The battery level below which the `conservacion` profile is used (%).
        conservacion_bateria_pct: u64 = 25, rango 0..=100;
        /// CPU temperature (C) that is CRITICAL (the phone must be unplugged).
        cpu_termica_critica_c: f64 = 75.0, rango 0.0..=1000.0;
        /// How many characters of an error are kept.
        error_chars: u64 = 120, rango 0..=100000000;
        /// Where Magisk leaves the modules that wait for the next reboot.
        magisk_modules_update_dir: str = "/data/adb/modules_update";
        /// The id of the module of the energy core.
        magisk_modulo_id: str = "megadaemon_energy";
        /// The official repository of Shamiko.
        magisk_shamiko_repo: str = "https://github.com/LSPosed/Shamiko";
        /// Where the ZIPs of the modules are staged.
        magisk_stage_dir: str = "/data/local/tmp/megadaemon/modules";
        /// The state directory that the module writes.
        magisk_state_dir: str = "/data/local/tmp/megadaemon/state";
        /// How many background processes are inspected.
        max_procesos_background: u64 = 80, rango 0..=1000000;
        /// The apps that must never be killed.
        never_matar: lista = ["com.android.systemui", "com.android.phone", "com.android.mms", "com.android.providers.downloads", "com.google.android.gms", "com.google.android.apps.messaging", "org.telegram.messenger", "com.whatsapp", "com.termux", "com.topjohnwu.magisk"];
        /// The packages that eat the RAM of the phone in the background.
        paquetes_pesados: lista = ["com.google.android.youtube", "com.android.chrome"];
        /// The packages that must NEVER be touched (ours).
        paquetes_protegidos: lista = ["com.termux", "com.termux.api", "com.agy"];
        /// The charge limit of the `conservacion` profile (%).
        perfil_conservacion_carga_pct: u64 = 80, rango 0..=100;
        /// The CPU ceiling of the `conservacion` profile (%).
        perfil_conservacion_cpu_pct: u64 = 60, rango 0..=100;
        /// The charge start of the `conservacion` profile (%).
        perfil_conservacion_inicio_pct: u64 = 25, rango 0..=100;
        /// The thermal limit of the `conservacion` profile (C).
        perfil_conservacion_termico_c: f64 = 42.0, rango 0.0..=1000.0;
        /// The thermal limit of the `normal` profile (C).
        perfil_normal_termico_c: f64 = 45.0, rango 0.0..=1000.0;
        /// The charge limit of the `viaje` profile (%).
        perfil_viaje_carga_pct: u64 = 85, rango 0..=100;
        /// The charge start of the `viaje` profile (%).
        perfil_viaje_inicio_pct: u64 = 20, rango 0..=100;
        /// The thermal limit of the `viaje` profile (C).
        perfil_viaje_termico_c: f64 = 44.0, rango 0.0..=1000.0;
        /// Below this health percentage the cell is considered degraded.
        salud_degradada_pct: f64 = 90.0, rango 0.0..=100.0;
        /// "End of life" threshold of a Li-ion cell (80 % of the original capacity).
        salud_fin_vida_pct: f64 = 80.0, rango 0.0..=100.0;
        /// CPU temperature (C) that marks the phone as THERMALLY HOT.
        termica_caliente_c: f64 = 62.0, rango 0.0..=1000.0;
        /// Highest CPU temperature (C) that is read from the thermal zones.
        ///
        /// Above it the reading is broken (a zone of another kind), so it is
        /// ignored instead of poisoning the policy.
        termica_max_lectura_c: f64 = 120.0, rango 0.0..=1000.0;
        /// Lowest CPU temperature (C) that is read from the thermal zones.
        ///
        /// Below it the reading is noise (the zone is idle), so it is ignored.
        termica_min_lectura_c: f64 = 20.0, rango 0.0..=1000.0;
        /// Token ceiling of one call in the SAVER policy.
        tokens_ahorro: u64 = 320, rango 0..=1000000;
        /// Token ceiling of one call in the CRITICAL policy.
        tokens_critico: u64 = 256, rango 0..=1000000;
        /// Token ceiling of one call in the NORMAL policy.
        tokens_normal: u64 = 448, rango 0..=1000000;
        /// Token ceiling of one call in the THERMAL policy.
        tokens_termico: u64 = 384, rango 0..=1000000;
        /// How many turns the agent may spend in the SAVER policy.
        turnos_ahorro: u64 = 2, rango 0..=1000000;
        /// How many turns the agent may spend in the CRITICAL policy.
        turnos_critico: u64 = 1, rango 0..=1000000;
        /// How many turns the agent may spend in the NORMAL policy.
        turnos_normal: u64 = 4, rango 0..=1000000;
        /// How many turns the agent may spend in the THERMAL policy.
        turnos_termico: u64 = 2, rango 0..=1000000;
        /// The packages of Xtreme Battery Saver that are looked for.
        xbs_paquetes: lista = ["com.ryangconrad.xbs", "com.ryangconrad.xbs.pro", "com.ryangconrad.xbs.free"];
    }
}

// The factory values of the section `proveedores`.
//
// MEASURED (2026-12-04): one function per section, so the knobs can grow
// without a single giant json! (which would blow the recursion limit).
crate::seccion_knobs! {
    seccion_proveedores, mod proveedores {
        /// Timeout of ONE call to a provider, in seconds.  MEASURED
        /// (2026-12-03): it was documented and nobody read it (the timeout was
        /// a constant); now it is live and the engine can adjust it.
        timeout_s: u64 = 45, rango 5..=600, por motor;
        /// Retries per provider (only 429/5xx/transport/timeout).  MEASURED
        /// (2026-12-04): they were a constant (2), so the knob was decoration;
        /// now the engine reads it and the factory default is what the code
        /// really used.
        reintentos: u64 = 2, rango 0..=10, por motor;
        /// Connect timeout of the provider HTTP transport, in seconds.
        timeout_conexion_s: u64 = 10, rango 0..=86400;
        /// Write timeout of the provider HTTP transport, in seconds.
        timeout_escritura_s: u64 = 10, rango 0..=86400;
        /// Base wait between the retries of a provider, in milliseconds.
        backoff_base_ms: u64 = 250, rango 0..=3600000;
        /// Hard ceiling of the max_tokens that are sent to a provider.
        max_tokens_cap: u64 = 32768, rango 0..=1000000;
        /// The max_tokens used when the caller does not ask for one.
        default_max_tokens: u64 = 4096, rango 0..=1000000;
        /// Whether the cascade may fall back to a PAID provider.
        ///
        /// MEASURED (2026-12-05, the boss): "you left out options".  With the
        /// default `false` the cascade skipped EVERY paid provider (MiniMax,
        /// Google AI Studio...) although the owner pays for them, and the note
        /// of the router said so on every answer.  The knob is the permission
        /// of the owner; the router still says in its note when it falls back
        /// to a paid provider (never in silence).
        allow_paid_fallback: bool = true;
        /// Character budget of the prompt that leaves toward a provider.
        prompt_max_chars: u64 = 12000, rango 0..=100000000;
        /// Floor of the message budget once the tools are discounted.
        prompt_min_chars: u64 = 1024, rango 0..=100000000;
        /// Floor of the budget of the last (user) message.
        prompt_ultimo_min_chars: u64 = 512, rango 0..=100000000;
        /// Floor of a trimmed history message.
        prompt_mensaje_min_chars: u64 = 64, rango 0..=100000000;
        /// Characters reserved for the "characters omitted" marker.
        prompt_marcador_reserva: u64 = 120, rango 0..=1000000;
        /// Percent of the prompt budget that is kept in the head.
        prompt_cabeza_pct: u64 = 35, rango 0..=100;
        /// Numerator of the fraction of the prompt budget for the tools.
        prompt_tools_numerador: u64 = 2, rango 0..=1000000;
        /// Denominator of the fraction of the prompt budget for the tools.
        prompt_tools_denominador: u64 = 3, rango 0..=1000000;
        /// Max characters kept of the description of a tool.
        tool_descripcion_max_chars: u64 = 200, rango 0..=100000000;
        /// Characters kept of the error detail of a provider.
        error_detalle_chars: u64 = 200, rango 0..=100000000;
        /// Characters kept of the detail of a provider that failed.
        traza_detalle_chars: u64 = 120, rango 0..=100000000;
        /// Max characters of the id of a provider.
        id_max_chars: u64 = 64, rango 0..=100000000;
        /// Min characters of an API key before it is masked.
        clave_min_chars: u64 = 12, rango 0..=100000000;
        /// Seconds the cached GitHub token is reused.
        gh_token_cache_s: u64 = 300, rango 0..=86400;
        /// Max passes of the merge loop of the turns of Gemini.
        gemini_fusion_pasos: u64 = 8, rango 0..=1000000;
        /// Read timeout of the Drive request of the secret store.
        secretos_timeout_s: u64 = 30, rango 0..=86400;
        /// Connect timeout of the Drive request of the secret store.
        secretos_timeout_conexion_s: u64 = 10, rango 0..=86400;
        /// Characters of the fingerprint (sha) of a key.
        secretos_sha_chars: u64 = 16, rango 0..=100000000;
        /// Days of the price history shown in the spend report.
        precio_historial_dias: u64 = 30, rango 0..=1000000;
        /// The mode of the hybrid: `remoto_primero` (the free providers),
        /// `local_primero`, `solo_local` or `dividido`.
        modo_hibrido: str = "remoto_primero";
    }
}

// The factory values of the section `cuota`.
//
// MEASURED (2026-12-04): one function per section, so the knobs can grow
// without a single giant json! (which would blow the recursion limit).
crate::seccion_knobs! {
    seccion_cuota, mod cuota {
        /// MEASURED (2026-12-04): these two knobs are the quota REMAINING
        /// in % (the validation below requires the saving threshold to be
        /// LOWER than the warning one, so they cannot be percentages
        /// consumed).  The guard REALLY warned at 80 % consumed (= 20 %
        /// remaining) and entered the saving mode at 90 % consumed (= 10 %
        /// remaining): the factory defaults keep those measured
        /// thresholds.
        umbral_aviso_pct: u64 = 20, rango 0..=100;
        /// Saving threshold, as the percentage of the quota CONSUMED.
        ///
        /// MEASURED (2026-12-04): same story as [`umbral_aviso`]: the knob
        /// `cuota.umbral_ahorro_pct` counts the quota REMAINING (factory value 10,
        /// the measured 90 % consumed) and the environment variable MD_QUOTA_AHORRO
        /// still wins.
        umbral_ahorro_pct: u64 = 10, rango 0..=100;
        /// The changes of configuration that the evidence proposes.
        ///
        /// Every proposal comes from a measured fact, is bounded, and never touches a
        /// key that the user edited by hand.
        presupuesto_diario_usd: f64 = 5.0, rango 0.0..=10000.0;
        /// Whether the daemon has to stop taking NEW work because of the quota.
        ///
        /// MEASURED (2026-12-04): the knob `cuota.pausar_en_ahorro` was documented
        /// but nobody read it: only the PAUSED level stopped the work.  With the
        /// knob on (its factory value is true) the SAVING level stops it too: at
        /// 90 % of the quota burned, starting a new task spends the last tokens.
        /// With the knob off, only the paused level stops the work.
        pausar_en_ahorro: bool = true;
        /// Quota consumed (in %) that pauses the provider.
        umbral_pausa_pct: f64 = 98.0, rango 0.0..=100.0;
        /// Wait for a rate limit that the provider does not date.
        cooldown_tasa_s: f64 = 900.0, rango 0.0..=10000.0;
        /// Wait when the provider does not say when it comes back.
        cooldown_s: u64 = 900, rango 0..=86400;
        /// Percent used recorded in the window of a quota error.
        error_pct: f64 = 100.0, rango 0.0..=100.0;
        /// Characters kept of the detail parsed from the quota error.
        detalle_max_chars: u64 = 160, rango 0..=100000000;
        /// Characters kept of the detail in the quota snapshot.
        snapshot_detalle_chars: u64 = 120, rango 0..=100000000;
        /// Spend allowed by the service bus in one tick, in USD.
        bus_tick_usd: f64 = 0.05, rango 0.0..=10000.0;
        /// Spend allowed by the service bus in one day, in USD.
        bus_dia_usd: f64 = 1.0, rango 0.0..=10000.0;
        /// Price assumed for a model without a published tariff, per 1K
        /// input tokens, in USD.
        precio_defecto_entrada_usd: f64 = 0.00125, rango 0.0..=10000.0;
        /// Price assumed for a model without a published tariff, per 1K
        /// output tokens, in USD.
        precio_defecto_salida_usd: f64 = 0.01, rango 0.0..=10000.0;
        /// Mobile data (in MiB) that raises the warning.
        datos_aviso_mb: u64 = 500, rango 0..=1000000;
        /// Days of the billing cycle of the mobile data.
        datos_ciclo_dias: u64 = 30, rango 0..=1000000;
        /// Percent of the mobile plan used that raises the warning.
        datos_aviso_pct: f64 = 80.0, rango 0.0..=100.0;
        /// Tolerance between the measured and the reported mobile data,
        /// in MiB.
        datos_diferencia_mib: u64 = 10, rango 0..=1000000;
    }
}

// The factory values of the section `agente`.
//
// MEASURED (2026-12-04): one function per section, so the knobs can grow
// without a single giant json! (which would blow the recursion limit).
crate::seccion_knobs! {
    seccion_agente, mod agente {
        /// MEASURED (2026-12-04): the model of the agent when the user
        /// does not choose one was a constant ("local-seere"), so the knob
        /// was decoration: the UI showed it and changing it did NOTHING.
        /// Now the engine reads it and the factory default is the value
        /// the code REALLY used.
        modelo: str = "local-seere";
        /// MEASURED (2026-12-03): these defaults are the ones that the
        /// voice REALLY used (they were hardcoded in voice_runtime.rs);
        /// now the voice reads them from here, so the UI shows the truth.
        voz: bool = false;
        /// Seconds between the ticks of the autonomous loop.
        voz_intervalo_s: u64 = 180, rango 30..=86400, por motor;
        /// Minimum seconds between two actions of the voice.
        voz_cooldown_s: u64 = 60, rango 0..=86400, por motor;
        /// Max actions of the voice per hour (a hard budget).
        voz_max_acciones_hora: u64 = 6, rango 0..=10000, por motor;
        /// Seconds that the lease of a task claimed by the voice lasts.
        voz_lease_s: u64 = 900, rango 60..=86400, por motor;
        /// Seconds of life of a peer to consider it "alive".
        voz_peer_ttl_s: u64 = 900, rango 30..=86400, por motor;
        /// MEASURED (2026-12-04): the probe of the local engine was a
        /// constant (250 ms); now the motor reads the knob and the
        /// factory default is the value the code REALLY used.
        sondeo_motor_ms: u64 = 250, rango 0..=3600000;
        /// MEASURED (2026-12-04): the chat backend of the agent loop
        /// asked for 1024 tokens; the coding engine asked for 2048.
        /// Both were constants, so they were not adjustable at all.
        max_tokens_backend: u64 = 1024, rango 0..=1000000;
        /// Core multi-turn ReAct loop operating on an explicit `SessionStore` (ideal for tests & resuming).
        max_tokens_codigo: u64 = 2048, rango 0..=1000000;
        /// MEASURED (2026-12-04): the HTTP transport of the coding engine
        /// had a hard 60 s timeout and a hard 10 s connect timeout.
        http_timeout_s: u64 = 60, rango 0..=86400;
        /// Connect timeout of the HTTP call to the provider, in seconds.
        http_conexion_timeout_s: u64 = 10, rango 0..=86400;
        /// MEASURED (2026-12-04): the offline (local SEERE) turn only
        /// showed the last 6 messages and truncated each one at 1200
        /// characters; both limits were constants.
        local_prompt_mensajes: u64 = 6, rango 0..=1000000;
        /// Characters of the prompt that the local engine receives.
        local_prompt_caracteres: u64 = 1200, rango 0..=1000000;
        /// MEASURED (2026-12-04): the coding loop had a hard ceiling of
        /// 20 turns, a hard default of 20 turns, a default of 8 turns
        /// for the code.task kind and a context budget of 64 000
        /// characters (96 000 for the code.task kind).  All of them
        /// were constants.
        codigo_max_turnos: u64 = 20, rango 0..=1000000;
        /// Max turns of the coding loop.
        codigo_max_turnos_tope: u64 = 20, rango 0..=1000000;
        /// Turns of the coding loop when the caller does not say.
        codigo_turnos_por_defecto: u64 = 8, rango 0..=1000000;
        /// Characters of the context of the coding loop.
        codigo_contexto_caracteres: u64 = 64000, rango 0..=1000000;
        /// Characters of the context that the task of the coding loop gets.
        codigo_contexto_caracteres_tarea: u64 = 96000, rango 0..=1000000;
        /// MEASURED (2026-12-04): a tool output was truncated to at
        /// least 256 characters when the context budget was squeezed.
        codigo_contexto_minimo: u64 = 256, rango 0..=1000000;
        /// MEASURED (2026-12-04): the sliding window of the context kept
        /// 512 characters in reserve for the summary of the old turns.
        codigo_contexto_reserva: u64 = 512, rango 0..=1000000;
        /// MEASURED (2026-12-04): the caps of the coding primitives
        /// (view_file, run_command, search_code, list_dir) were
        /// constants: 400 lines, 32 KiB, 16 KiB, 30/120 s, 2 MiB, 50/200
        /// results and 500 directory entries.
        ver_archivo_max_lineas: u64 = 400, rango 0..=1000000;
        /// 1-indexed windowed file reader (capped at 400 lines / 32KB).
        ver_archivo_max_bytes: u64 = 32768, rango 0..=1073741824;
        /// Executes a command via `sh -c` with timeout protection and 16KB stdout/stderr caps.
        comando_stream_max_bytes: u64 = 16384, rango 0..=1073741824;
        /// Executes a command via `sh -c` with timeout protection and 16KB stdout/stderr caps.
        comando_timeout_s: u64 = 30, rango 0..=86400;
        /// Executes a command via `sh -c` with timeout protection and 16KB stdout/stderr caps.
        comando_timeout_max_s: u64 = 120, rango 0..=86400;
        /// Ripgrep-powered recursive code search (`ignore` + `grep-searcher` + `grep-regex`)
        /// honoring `.gitignore`, skipping binary files, and streaming bounded results.
        busqueda_max_bytes_archivo: u64 = 2097152, rango 0..=2097152;
        /// Ripgrep-powered recursive code search (`ignore` + `grep-searcher` + `grep-regex`)
        /// honoring `.gitignore`, skipping binary files, and streaming bounded results.
        busqueda_resultados_por_defecto: u64 = 50, rango 0..=1000000;
        /// Ripgrep-powered recursive code search (`ignore` + `grep-searcher` + `grep-regex`)
        /// honoring `.gitignore`, skipping binary files, and streaming bounded results.
        busqueda_resultados_tope: u64 = 200, rango 0..=1000000;
        /// Lists directory entries with type (`dir`/`file`) and byte size.
        listar_dir_max_entradas: u64 = 500, rango 0..=1000000;
        /// MEASURED (2026-12-04): the compaction of the old tool outputs
        /// kept 400 characters of the head and 120 of the tail.
        tool_truncado_cabeza: u64 = 400, rango 0..=1000000;
        /// Sliding-window & tool-output compaction so context never overflows `max_chars`.
        ///
        /// Preserves:
        /// 1. Leading `System` prompt(s).
        /// 2. First `User` goal message.
        /// 3. Most recent turns (never splitting a `Tool` result from its `Assistant` tool_call).
        ///
        /// Returns `true` if compaction modified the message buffer.
        tool_truncado_cola: u64 = 120, rango 0..=1000000;
        /// MEASURED (2026-12-04): the audit trail of the tool policy kept
        /// the first 240 characters of the summary of every call.
        tool_audit_resumen_caracteres: u64 = 240, rango 0..=1000000;
        /// MEASURED (2026-12-04): the sandbox of the embedded scripts
        /// allowed 50 000 operations and the binary probe of a file read
        /// the first 4096 bytes.
        rhai_max_ops: u64 = 50000, rango 0..=1000000;
        /// 1-indexed windowed file reader (capped at 400 lines / 32KB).
        codigo_probe_bytes: u64 = 4096, rango 0..=1073741824;
        /// MEASURED (2026-12-04): the code search never walked the VCS
        /// folders, the build outputs or the dependency trees; the list
        /// was a constant, so it could not be adapted to a project.
        saltar_dirs: lista = [ ".git", ".hg", ".svn", "target", "node_modules", "dist", "build", "__pycache__" ];
        /// MEASURED (2026-12-04): the agent loop kept 500 failures in
        /// memory, showed 10 of them in the prompt, opened the circuit
        /// breaker after 3 failures, backed off 30 s (up to 900 s) and
        /// needed 1 success in half-open to close it.
        memoria_fallos_max: u64 = 500, rango 0..=1000000;
        /// Entries of the summary of failures that the prompt carries.
        resumen_fallos_max: u64 = 10, rango 0..=1000000;
        /// Failures that open the circuit breaker of the agent loop.
        breaker_umbral_fallos: u64 = 3, rango 0..=1000000;
        /// Base backoff of the circuit breaker, in seconds.
        breaker_backoff_base_s: u64 = 30, rango 0..=86400;
        /// Ceiling of the backoff of the circuit breaker, in seconds.
        breaker_backoff_max_s: u64 = 900, rango 0..=86400;
        /// Successes in half-open that close the circuit breaker.
        breaker_exitos_para_cerrar: u64 = 1, rango 0..=1000000;
        /// MEASURED (2026-12-04): the breaker only remembered the last 20
        /// recoveries (the measured window of the recovery).
        breaker_historial: u64 = 20, rango 0..=1000000;
        /// MEASURED (2026-12-04): the hard caps of a tick were 3 calls to
        /// the LLM, 4 shell spawns and a failure window of 5 ticks.
        max_llm_por_tick: u64 = 3, rango 0..=1000000;
        /// Max shell commands per tick of the agent loop.
        max_shell_por_tick: u64 = 4, rango 0..=1000000;
        /// Ticks that the agent loop looks at to count the failures.
        ventana_fallo_ticks: u64 = 5, rango 0..=1000000;
        /// MEASURED (2026-12-04): the budget of the loop was 120 000
        /// tokens, 1 USD and 120 calls per hour (the window is one hour).
        presupuesto_ventana_s: u64 = 3600, rango 0..=86400;
        /// Tokens that the agent loop may spend per hour.
        presupuesto_hora_tokens: u64 = 120000, rango 0..=1000000;
        /// Dollars that the agent loop may spend per hour.
        presupuesto_hora_usd: f64 = 1.0, rango 0.0..=10000.0;
        /// Calls to the providers that the agent loop may make per hour.
        presupuesto_hora_llamadas: u64 = 120, rango 0..=1000000;
        /// MEASURED (2026-12-04): the digest of the conversations showed
        /// at most 200 conversations, read 25 by default, summarized 40
        /// pending ones and asked the model for 400 tokens.
        digest_max_conversaciones: u64 = 200, rango 0..=1000000;
        /// Max conversations that the digest takes by default.
        digest_max_conversaciones_por_defecto: u64 = 25, rango 0..=1000000;
        /// Pending items that the digest carries.
        digest_max_pendientes: u64 = 40, rango 0..=1000000;
        /// Tokens of the summary that the model writes for the digest.
        digest_max_tokens: u64 = 400, rango 0..=1000000;
        /// MEASURED (2026-12-04): the defaults of the planner were
        /// constants: 10 search hits, 50 APKs, 12 free models, 512 KiB
        /// of scraped page and 20 000 characters of log.
        busqueda_conversaciones_limite: u64 = 10, rango 0..=1000000;
        /// Max APKs that the inventory of the agent loop walks.
        inventario_apk_limite: u64 = 50, rango 0..=1000000;
        /// Max free models that the agent loop offers.
        modelos_gratis_limite: u64 = 12, rango 0..=1000000;
        /// Max bytes that the scrape of the agent loop reads.
        scrape_max_bytes: u64 = 524288, rango 0..=1073741824;
        /// The output of a task as TEXT (for the log file): a string as is, anything
        /// else as pretty JSON, capped so a huge output does not eat the disk.
        log_max_caracteres: u64 = 20000, rango 0..=1000000;
        /// MEASURED (2026-12-04): the key of a voice action kept the
        /// first 40 characters of the text and the detail of the action
        /// kept 400.
        voz_clave_caracteres: u64 = 40, rango 0..=1000000;
        /// Characters of the detail that the voice sends with the action.
        voz_detalle_caracteres: u64 = 400, rango 0..=1000000;
        /// MEASURED (2026-12-04): the debate accepted at most 3 critics
        /// and 5 rounds, and its budget was 2 turns per step plus 4.
        debate_max_criticos: u64 = 3, rango 0..=1000000;
        /// El techo de rondas (de consejo o de revision) (the knob
        /// `agente.debate_max_rondas`).
        debate_max_rondas: u64 = 5, rango 0..=1000000;
        /// The turns the budget of the debate spends per step (the knob
        /// `agente.debate_turnos_por_paso`).
        debate_turnos_por_paso: u64 = 2, rango 0..=1000000;
        /// The extra turns the budget of the debate spends per task (the knob
        /// `agente.debate_turnos_extra`).
        debate_turnos_extra: u64 = 4, rango 0..=1000000;
        /// MEASURED (2026-12-04): the environment of the device installed
        /// packages with a 900 s timeout (120 s for the search and 1800 s
        /// for the AUR), kept the last 600 characters of the output and
        /// polled the process every 50 ms.
        entorno_timeout_instalar_s: u64 = 900, rango 0..=86400;
        /// Installs ONE command and LEARNS how it was done.
        ///
        /// The order is the efficient one: what was learned first, then the managers
        /// that really exist here (system, AUR helpers, language ecosystems) and, on
        /// Arch without a helper, the AUR by hand (git + makepkg).  When a manager
        /// does not know the package, its own search is used and the first hit is
        /// tried.  Every attempt goes into the report.
        entorno_timeout_busqueda_s: u64 = 120, rango 0..=86400;
        /// Installs ONE command and LEARNS how it was done.
        ///
        /// The order is the efficient one: what was learned first, then the managers
        /// that really exist here (system, AUR helpers, language ecosystems) and, on
        /// Arch without a helper, the AUR by hand (git + makepkg).  When a manager
        /// does not know the package, its own search is used and the first hit is
        /// tried.  Every attempt goes into the report.
        entorno_timeout_aur_s: u64 = 1800, rango 0..=86400;
        /// The tail of an output (the report stays readable).
        entorno_salida_cola_caracteres: u64 = 600, rango 0..=1000000;
        /// Runs a command with a timeout and returns `(exit code, output)`.
        entorno_sondeo_paso_ms: u64 = 50, rango 0..=3600000;
        /// MEASURED (2026-12-04): the name of a package was accepted
        /// between 2 and 60 characters.
        entorno_paquete_nombre_min: u64 = 2, rango 0..=10080;
        /// The first package of a search output.
        entorno_paquete_nombre_max: u64 = 60, rango 0..=1000000;
        /// MEASURED (2026-12-04): the search of a package manager showed
        /// 20 lines (5 for the versions, 3 for npm) and cargo searched
        /// 5 results and kept 10 lines.
        entorno_busqueda_paquetes: u64 = 20, rango 0..=1000000;
        /// The command that SEARCHES a package with a manager.
        entorno_busqueda_versiones: u64 = 5, rango 0..=1000000;
        /// The command that SEARCHES a package with a manager.
        entorno_busqueda_npm: u64 = 3, rango 0..=1000000;
        /// The command that SEARCHES a package with a manager.
        entorno_busqueda_cargo_limite: u64 = 5, rango 0..=1000000;
        /// The command that SEARCHES a package with a manager.
        entorno_busqueda_cargo_cabecera: u64 = 10, rango 0..=1000000;
        /// Seconds between two passes of the worker of the assigned tasks.
        task_worker_interval_s: u64 = 60, rango 1..=3600;
        /// Seconds a running task may hold its lease before it is reclaimed.
        task_lease_s: u64 = 900, rango 1..=86400;
        /// Largest number of providers a task may try.
        task_max_providers: u64 = 3, rango 1..=16;
        /// Calls a task may spend before it stops.
        task_budget_calls: u64 = 12, rango 1..=1000;
        /// Tokens a task may spend before it stops.
        task_budget_tokens: u64 = 120000, rango 1..=100000000;
    }
}

// The factory values of the section `delegacion`.
//
// MEASURED (2026-12-04): one function per section, so the knobs can grow
// without a single giant json! (which would blow the recursion limit).
crate::seccion_knobs! {
    seccion_delegacion, mod delegacion {
        /// The EFFECTIVE CONFIGURATION of the engine: the knobs of every account and
        /// the global ones.
        ///
        /// MEASURED (2026-12-03, movil): the view showed a "-" in every column and
        /// there was NO way to change anything: the knobs existed (they are in the
        /// state file) but nothing published them and nothing could change them.
        ciclo_min: u64 = 30, rango 1..=1440, por motor;
        /// MEASURED (2026-12-04): the delegation had NO budget of its own
        /// (it used the global provider budget), so the knob was
        /// decoration.  Now it caps the delegation (never above the
        /// global one); 0 means "no cap of its own", which is what the
        /// code REALLY did.
        presupuesto_diario_usd: f64 = 0.0, rango 0.0..=10000.0;
        /// MEASURED (2026-12-04): the engine applied its adjustments
        /// ALWAYS (the background cycle of main.rs), so the knob was
        /// decoration.  Now the engine asks first: with the knob off it
        /// does NOT change the accounts by itself.
        auto_aplicar: bool = true;
        /// MEASURED (2026-12-04): the ceiling of the daily budget of an
        /// account was a constant (25 USD): no account could declare
        /// more than that, whatever the configuration said.
        presupuesto_max_diario_usd: f64 = 25.0, rango 0.0..=10000.0;
        /// MEASURED (2026-12-04): the range of the priority of an
        /// account was a constant (plus or minus 100).
        prioridad_max: u64 = 100, rango 0..=1000000;
        /// MEASURED (2026-12-04): a delegated task was given up after 3
        /// attempts; the factor of the EWMA of the quality was 0.30 and
        /// an account without history started at 0.5.
        intentos_max: u64 = 3, rango 0..=1000000;
        /// The smoothing factor of the EWMA of the quality (the knob
        /// `delegacion.ewma_alpha`).
        ewma_alpha: f64 = 0.3, rango 0.0..=1.0;
        /// The neutral quality of an account without history (the knob
        /// `delegacion.calidad_prior`).
        calidad_prior: f64 = 0.5, rango 0.0..=1.0;
        /// MEASURED (2026-12-04): the engine recommended at most 32
        /// adjustments (so the user is not drowned) and the prompt of a
        /// delegated task was cut at 4000 characters.
        max_ajustes: u64 = 32, rango 0..=1000000;
        /// Max characters of the prompt of a delegated job.
        prompt_max_caracteres: u64 = 4000, rango 0..=1000000;
        /// MEASURED (2026-12-04): the budget of an hour was 2 000 000
        /// tokens and 600 calls, and 70 % of the tokens of a call were
        /// counted as the input.
        hora_token_limite: u64 = 2000000, rango 0..=2000000;
        /// Max calls of the delegate engine per hour.
        hora_llamada_limite: u64 = 600, rango 0..=1000000;
        /// Share of the tokens of the prompt that counts as input.
        token_split_input_ratio: f64 = 0.7, rango 0.0..=1.0;
        /// MEASURED (2026-12-04): the score of an account used fixed
        /// weights: -2000 for the local engine, at most 1000 points of
        /// quota (100 when the quota is unknown), 200 points per USD,
        /// 25 points of quality, 30 per consecutive failure and 15 per
        /// point of failure rate.
        penalizacion_local: f64 = 2000.0, rango 0.0..=10000.0;
        /// Max points of the routing score that an account may have.
        cuota_max_puntos: f64 = 1000.0, rango 0.0..=10000.0;
        /// Points that the engine assumes for a call it cannot measure.
        cuota_supuesta_puntos: f64 = 100.0, rango 0.0..=10000.0;
        /// Points that a dollar of cost costs in the routing score.
        coste_puntos_por_usd: f64 = 200.0, rango 0.0..=10000.0;
        /// Points that the quality of the answer adds to the routing score.
        calidad_puntos: f64 = 25.0, rango 0.0..=10000.0;
        /// Points that a failure subtracts from the routing score.
        fallo_puntos: f64 = 30.0, rango 0.0..=10000.0;
        /// Points that the rate of failures subtracts from the routing score.
        tasa_fallo_puntos: f64 = 15.0, rango 0.0..=10000.0;
        /// MEASURED (2026-12-04): the adjustments moved the priority by
        /// fixed steps: -15 for a bad history, +10 for a good one, -20
        /// for a paid account with a free alternative and -10 for a
        /// hybrid account; an account over its budget was halved.
        prioridad_baja_historial: u64 = 15, rango 0..=1000000;
        /// Points that the history of the account adds to its priority.
        prioridad_sube_historial: u64 = 10, rango 0..=1000000;
        /// Points that a paid account loses in the priority.
        prioridad_baja_pagada: u64 = 20, rango 0..=1000000;
        /// Points that a hybrid account loses in the priority.
        prioridad_baja_hibrida: u64 = 10, rango 0..=1000000;
        /// Share of the budget that a reduction takes away.
        presupuesto_reduccion_factor: f64 = 0.5, rango 0.0..=1.0;
    }
}

// The factory values of the section `auto_mejora`.
//
// MEASURED (2026-12-04): one function per section, so the knobs can grow
// without a single giant json! (which would blow the recursion limit).
crate::seccion_knobs! {
    seccion_auto_mejora, mod auto_mejora {
        /// Whether the auto-improvement is enabled (`auto_mejora.activo`).
        ///
        /// MEASURED (2026-12-04): the auto-improvement ALWAYS ran (the background
        /// cycle of main.rs and the `self.improve` task), so the knob was
        /// decoration: the UI showed it and switching it off did NOTHING.  Now the
        /// engine reads it: with the knob off the agent does not read its own
        /// trace and does not write a learning note.
        activo: bool = true;
        /// The changes of configuration that the evidence proposes.
        ///
        /// Every proposal comes from a measured fact, is bounded, and never touches a
        /// key that the user edited by hand.
        intervalo_min: u64 = 60, rango 5..=1440, por motor;
        /// Applies the proposals and writes them down in the journal.
        crear_config: bool = true;
        /// Applies the proposals and writes them down in the journal.
        max_cambios: u64 = 5, rango 1..=50, por motor;
        /// MEASURED (2026-12-04): the auto-improvement read the last 500
        /// entries of the journal and nothing else; now the engine reads
        /// the knob and the factory default is the value the code REALLY
        /// used.
        journal_entradas: u64 = 500, rango 0..=1000000;
        /// MEASURED (2026-12-04): the learning notes were always written
        /// under "agent/learning" of the state directory; the knob makes
        /// the place of the notes adjustable.
        directorio: str = "agent/learning";
        /// Whether the configuration can ARRIVE through Google Drive.
        ///
        /// MEASURED (2026-12-05): the tunnel of the phone was down for hours
        /// and the fleet could not do anything: Drive is the one channel that
        /// does not go through the tunnel.
        drive_config: bool = true, por motor;
        /// How often the configuration of Drive is polled, in minutes.
        drive_ciclo_min: u64 = 15, rango 1..=1440, por motor;
    }
}

// The factory values of the section `cola`.
//
// MEASURED (2026-12-04): one function per section, so the knobs can grow
// without a single giant json! (which would blow the recursion limit).
crate::seccion_knobs! {
    seccion_cola, mod cola {
        /// The deadline (in seconds) a peer may keep a task without answering.
        ///
        /// The knob `cola.lease_s` is the source of truth: it is the window of the
        /// queue, so the peer has exactly that time to answer before the task is
        /// taken back from it.
        lease_s: u64 = 300, rango 0..=86400;
        /// The cap of reassignments of the same task (the knob `cola.reintentos`).
        reintentos: u64 = 3, rango 0..=1000000;
        /// May the queue be synchronized with Drive (the knob
        /// `cola.sincronizar_drive`)?
        ///
        /// MEASURED (2026-12-04): this knob was documented and NOBODY read it: the
        /// queue ALWAYS went to Drive (and always came back from it).  Now the
        /// configuration decides: with the knob off the queue stays local (the
        /// daemon still works, it just does not share the tasks with the swarm).
        sincronizar_drive: bool = true;
        /// MEASURED (2026-12-04): a queued task was given 2 attempts and
        /// its priority was capped at 255; the journal of the queue kept
        /// 500 entries and summarized each one at 200 characters.
        max_attempts: u64 = 2, rango 0..=1000000;
        /// Max priority of a task of the queue.
        prioridad_max: u64 = 255, rango 0..=1000000;
        /// Write a journal entry.
        journal_max_entradas: u64 = 500, rango 0..=1000000;
        /// Write a journal entry.
        journal_resumen_caracteres: u64 = 200, rango 0..=1000000;
        /// MEASURED (2026-12-04): the bus worker executed at most 8
        /// orders per cycle and doubled its period in the saving mode.
        max_por_ciclo: u64 = 8, rango 0..=1000000;
        /// Factor of the period of the worker in the saving mode.
        bus_intervalo_ahorro_factor: u64 = 2, rango 0..=1000000;
        /// MEASURED (2026-12-04): the queue was synchronized to a
        /// private Drive folder (and a subfolder of it), the listing of
        /// that folder asked for 200 files and the error kept 160
        /// characters.
        drive_carpeta: str = "15FRlRwDQdAicoZcfKFOTzeWqJQMjXIC0";
        /// Subfolder of Drive that holds the queue.
        drive_subcarpeta: str = "cola-tareas";
        /// Max entries of the queue that are listed from Drive.
        drive_lista_max: u64 = 200, rango 0..=1000000;
        /// Characters of the error of the sync of Drive that are kept.
        drive_error_caracteres: u64 = 160, rango 0..=1000000;
        /// MEASURED (2026-12-04): the cron scheduler ran 2 tasks at the
        /// same time, caught up at most 10 missed runs, gave a task 3
        /// attempts with a 60 s backoff and a 300 s timeout, and vettoed
        /// the heavy tasks when the battery was under 30 % (a task that
        /// ran more than 900 s was considered a zombie).
        cron_max_concurrent: u64 = 2, rango 0..=1000000;
        /// Max runs of a cron job that are caught up at once.
        cron_max_catchup: u64 = 10, rango 0..=1000000;
        /// Max attempts of a cron job.
        cron_max_attempts: u64 = 3, rango 0..=1000000;
        /// Backoff between two attempts of a cron job, in seconds.
        cron_retry_backoff_s: u64 = 60, rango 0..=86400;
        /// Timeout of a run of a cron job, in milliseconds.
        cron_timeout_ms: u64 = 300000, rango 0..=3600000;
        /// Max runtime of a run of a cron job, in seconds.
        cron_limite_runtime_s: u64 = 900, rango 0..=86400;
        /// Whether the cron may run the heavy jobs.
        cron_permitir_pesadas: bool = true;
        /// Battery percent below which the cron stops the heavy jobs.
        cron_bateria_min_pct: u64 = 30, rango 0..=100;
        /// MEASURED (2026-12-04): the runtime of the automation read at
        /// most 16 KiB of the output of a command, waited 15 s for it,
        /// allowed 4 KiB of output and connected to the HTTP endpoint in
        /// 6 s; the errors kept 300 (200 for the notifications, 120 for
        /// the SMS).
        automation_salida_max_bytes: u64 = 16384, rango 0..=1073741824;
        /// Timeout of a shell command of the automation, in milliseconds.
        automation_shell_timeout_ms: u64 = 15000, rango 0..=3600000;
        /// Max bytes of the output of a shell command of the automation.
        automation_shell_max_bytes: u64 = 4096, rango 0..=1073741824;
        /// Connect timeout of the HTTP call of the automation, in seconds.
        automation_http_conexion_s: u64 = 6, rango 0..=86400;
        /// Characters of the error of the automation that are kept.
        automation_error_caracteres: u64 = 300, rango 0..=1000000;
        /// Characters of the error of a notification of the automation.
        automation_notif_error_caracteres: u64 = 200, rango 0..=1000000;
        /// Characters of the error of the SMS of the automation.
        automation_sms_error_caracteres: u64 = 120, rango 0..=1000000;
        /// MEASURED (2026-12-04): the SMS and the automators of the
        /// device waited 20 s, the probes of the device read 64 KiB and
        /// the timezone of the device was read with a 10 s timeout and a
        /// buffer of 128 bytes.
        automation_sms_timeout_ms: u64 = 20000, rango 0..=3600000;
        /// Max bytes that the automation reads from a file.
        automation_lectura_max_bytes: u64 = 65536, rango 0..=1073741824;
        /// Timeout of the date call of the automation, in milliseconds.
        automation_fecha_timeout_ms: u64 = 10000, rango 0..=3600000;
        /// Max bytes of the answer of the date call of the automation.
        automation_fecha_max_bytes: u64 = 128, rango 0..=1073741824;
        /// MEASURED (2026-12-04): a rule of the engine cooled down 60 s
        /// and an interval trigger fired every 60 s when the rule did not
        /// say anything else.
        regla_cooldown_s: u64 = 60, rango 0..=86400;
        /// Seconds between two evaluations of an automation rule.
        regla_intervalo_s: u64 = 60, rango 0..=86400;
    }
}

// The factory values of the section `conversations`.
//
// MEASURED (2026-12-04): one function per section, so the knobs can grow
// without a single giant json! (which would blow the recursion limit).
crate::seccion_knobs! {
    seccion_conversations, mod conversations {
        /// MEASURED (2026-12-04): the conversation hub imports every
        /// conversation the daemon can reach (the AI apps, the chats,
        /// Antigravity, the exports).  It runs from the cycle the daemon
        /// already has, so the knob is the interval between imports.
        import_enabled: bool = true;
        /// Runs the import when the configured interval has elapsed.
        ///
        /// This is the automatic part: the daemon calls it from the cycle it already
        /// has and the hub decides whether it is due.
        import_min: u64 = 30, rango 0..=1440, por motor;
        /// The options of the automatic cycle (the knobs of the daemon).
        max_per_source: u64 = 200, rango 1..=10000, por motor;
        /// The Drive folder needs the network: it is off by default so
        /// the automatic cycle never needs it.
        drive_enabled: bool = false;
        /// The exports living in a Drive folder (it needs the network).
        drive_folder: str = "drive:/MegaDaemon/conversations";
        /// The maximum number of messages that are kept per conversation.
        max_messages: u64 = 2000, rango 0..=1000000;
        /// The maximum size of an export file that is read from disk.
        max_export_bytes: u64 = 67108864, rango 0..=1073741824;
        /// The characters of an export that are read to detect its format.
        export_head_chars: u64 = 4000, rango 0..=100000000;
        /// The characters of the head of an export that are reported.
        export_head_report_chars: u64 = 200, rango 0..=100000000;
        /// The characters of the body of a message that are kept.
        message_text_chars: u64 = 2000, rango 0..=100000000;
        /// The maximum number of rows that a query of a chat database
        /// returns.
        rows_limit_max: u64 = 5000, rango 0..=1000000;
        /// The maximum number of messages of Telegram that are read.
        telegram_limit_max: u64 = 20000, rango 0..=1000000;
        /// The window of rows that is read to find the last messages of a
        /// chat of Telegram (multiplier, floor and cap).
        telegram_fetch_multiplier: u64 = 20, rango 0..=1000000;
        /// Min milliseconds that the extraction of Telegram takes.
        telegram_fetch_min: u64 = 50, rango 0..=10080;
        /// Max milliseconds that the extraction of Telegram takes.
        telegram_fetch_max: u64 = 20000, rango 0..=1000000;
        /// The maximum output of a shell command on the device.
        shell_max_output_bytes: u64 = 4194304, rango 0..=1073741824;
        /// The maximum output of a shell command of the messaging layer.
        messaging_shell_max_output_bytes: u64 = 262144, rango 0..=1073741824;
        /// The chunk of a file that is read from the device (and the
        /// timeouts of the two calls of that read).
        device_read_chunk_bytes: u64 = 4194304, rango 0..=1073741824;
        /// Timeout of the read of a file of the device, in milliseconds.
        device_read_timeout_ms: u64 = 30000, rango 0..=3600000;
        /// Timeout of the read of one chunk of the device, in milliseconds.
        device_read_chunk_timeout_ms: u64 = 120000, rango 0..=3600000;
        /// The cookies of a session that are kept.
        web_cookies_max: u64 = 40, rango 0..=1000000;
        /// MEASURED (2026-12-04, the boss): the endpoint of the browser of
        /// the device.  It is the abstract socket of Chrome
        /// (chrome_devtools_remote) or of a WebView
        /// (webview_devtools_remote_<pid>), or a TCP address
        /// (tcp:host:port) for the Chromium of the PC.  Empty: the daemon
        /// discovers the socket that is open.
        web_cdp_endpoint: str = "";
        /// The timeout of a call of the browser, in milliseconds.
        web_cdp_timeout_ms: u64 = 30000, rango 0..=3600000;
        /// The timeout of the wait of an element of the page, in milliseconds.
        web_cdp_wait_ms: u64 = 15000, rango 0..=3600000;
        /// The maximum number of attachments that are saved per page.
        web_cdp_attachments_max: u64 = 20, rango 0..=1000;
        /// The timeout and the cap of the output of the HTTP pull of the web.
        web_http_timeout_ms: u64 = 60000, rango 0..=3600000;
        /// Max bytes of the answer of the HTTP call of the web sync.
        web_http_max_output_bytes: u64 = 8388608, rango 0..=1073741824;
        /// The timeout and the cap of the output of the harvest of the
        /// sessions (the extractor runs on the device).
        web_harvest_timeout_ms: u64 = 120000, rango 0..=3600000;
        /// Max bytes of the answer of the harvest of the web sync.
        web_harvest_max_output_bytes: u64 = 524288, rango 0..=1073741824;
        /// The timeout and the cap of the output of the read of an export.
        web_export_timeout_ms: u64 = 120000, rango 0..=3600000;
        /// Max bytes of the export that the web sync ingests.
        web_export_max_output_bytes: u64 = 4194304, rango 0..=1073741824;
        /// The pages and the page size of the pull of the APIs of the web.
        chatgpt_max_pages: u64 = 500, rango 0..=1000000;
        /// Pull by API of a service. Returns (conversations, error message).
        chatgpt_page_limit: u64 = 25, rango 0..=1000000;
        /// Pull by API of a service. Returns (conversations, error message).
        claude_page_limit: u64 = 100, rango 0..=1000000;
        /// The directory where the snapshots of the messaging are left.
        snapshot_dir: str = "/data/local/tmp/megadaemon/messaging_snap";
        /// The directories of the databases of the messaging apps.
        telegram_db_dir: str = "/data/data/org.telegram.messenger/databases";
        /// The directory of the databases of WhatsApp (the knob decides it).
        whatsapp_db_dir: str = "/data/data/com.whatsapp/databases";
        /// The directory of the databases of WhatsApp Business (the knob decides it).
        whatsapp_w4b_db_dir: str = "/data/data/com.whatsapp.w4b/databases";
        /// The directory of the database of Signal (the knob decides it).
        signal_db_dir: str = "/data/data/org.thoughtcrime.securesms/app_database";
        /// The User-Agent of the web pull.
        user_agent: str = "Mozilla/5.0 (Linux; Android 14; SM-G998B) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Mobile Safari/537.36";
        /// The package of the app of Grok (the WebView of its cookies).
        grok_package: str = "ai.x.grok";
        /// MEASURED (2026-12-04, the boss): the conversations showed the
        /// number or the id of the other party.  The contacts of the phone
        /// are imported once and their names are resolved every time a
        /// conversation is read.
        contacts_enabled: bool = true;
        /// The maximum number of contacts that are imported from the phone.
        contacts_max: u64 = 20000, rango 1..=1000000;
        /// The trailing digits of a phone number that identify a contact
        /// (the country code is not always stored).
        contacts_match_digits: u64 = 9, rango 6..=15;
        /// The trailing digits of a phone number that identify a contact
        /// when the main key does not match (the key of reserve).
        ///
        /// MEASURED (2026-12-04, the phone): a number of the agenda with
        /// less digits than the main key did not match the JID of its
        /// chat.  The key of reserve is tried only when the main key does
        /// not match and only when it is not ambiguous.
        contacts_match_digits_min: u64 = 8, rango 6..=15;
        /// Whether the contact of the account of the app wins when the
        /// same number is in two contacts with different names.
        ///
        /// MEASURED (2026-12-04, the phone): 12 of the 561 numbers of the
        /// agenda are in two contacts with different names; the old index
        /// took the first one and the conversation showed a name that was
        /// not always the right one.
        contacts_prefer_account: bool = true;
        /// Whether a key that two DIFFERENT people claim is not used.
        ///
        /// MEASURED (2026-12-04, the phone): 5 chats (1 of WhatsApp and 4
        /// of Telegram) had a number that is in two contacts with the
        /// names of two different people (a shared line): the old index
        /// showed the name of the first one, which was not always the
        /// right one.  With the knob off the first one wins again.
        contacts_strict: bool = true;
        /// MEASURED (2026-12-04, A21): the audio of the conversations and
        /// the recordings are transcribed ON the device with whisper.cpp.
        /// The knob is the automatic part: the import of the hub calls the
        /// transcription when it is on.
        transcribe_enabled: bool = true;
        /// How many files one automatic run transcribes (the import of the
        /// hub never blocks for long).
        transcribe_max_per_run: u64 = 1, rango 0..=1000, por motor;
        /// The timeout of the transcription of ONE file, in milliseconds.
        transcribe_timeout_ms: u64 = 120000, rango 0..=3600000, por motor;
        /// The cap of the output of the engine (the raw bytes it prints).
        transcribe_max_output_bytes: u64 = 65536, rango 0..=1073741824, por motor;
        /// The cap of the text that is stored with the message.
        transcribe_max_chars: u64 = 20000, rango 0..=100000000, por motor;
        /// The threads the engine may use.
        transcribe_threads: u64 = 4, rango 1..=16, por motor;
        /// The binary of the engine (empty = the automatic lookup of the
        /// known paths of the phone).
        transcribe_binary: str = "";
        /// The model of the engine (empty = the automatic lookup of the
        /// known paths of the phone).
        transcribe_model: str = "";
        /// The language of the audio.
        ///
        /// MEASURED (2026-12-04, A21): the CLI of whisper.cpp defaults to
        /// "en", so the language is ALWAYS passed.  "auto" = the engine
        /// detects it (the text is NEVER translated).
        transcribe_language: str = "auto";
        /// Whether the automatic run also walks the roots of the recordings.
        ///
        /// MEASURED (2026-12-04, A21): the index of the recordings hashes
        /// EVERY file of the roots, so the automatic run does not do it (the
        /// attachments of the conversations are free: they are already in
        /// the store).  The tool transcribe_audios does it when it is asked
        /// for it.
        transcribe_recordings: bool = false;
        /// MEASURED (2026-12-04, the boss): "keep copying the files and if
        /// they delete something, keep it safe and let it show that it was
        /// deleted".  The copy of the media of the apps into the vault is
        /// CONTINUOUS: it runs from the cycle of the daemon.  The knob is
        /// the switch of the automatic part.
        attachments_sync_enabled: bool = true;
        /// The minutes between two automatic copies (0 = every cycle).
        attachments_sync_min: u64 = 30, rango 0..=1440, por motor;
        /// The bytes that ONE automatic copy may write in the vault.
        ///
        /// MEASURED (2026-12-04, the phone): the media of WhatsApp is
        /// 6.2 GB and the phone has 31 GB free: a copy without a cap would
        /// fill the state directory in a few runs.
        attachments_sync_max_bytes: u64 = 268435456, rango 0..=1073741824, por motor;
        /// The files that ONE automatic copy may write in the vault.
        attachments_sync_max_files: u64 = 500, rango 0..=100000, por motor;
        /// Whether the automatic copy also walks the recordings of the
        /// phone.
        attachments_sync_recordings: bool = true;
        /// Whether the copy notices the files that disappeared from the
        /// device (the copy stays in the vault and the sidecar is marked).
        attachments_sync_detect_deleted: bool = true;
    }
}

// The factory values of the section `drive`.
//
// MEASURED (2026-12-04): one function per section, so the knobs can grow
// without a single giant json! (which would blow the recursion limit).
// The factory values of the section `tokens` (the vault of the tokens).
crate::seccion_knobs! {
    seccion_tokens, mod tokens {
        /// How many local copies of the backup of the token vault are kept.
        copias: u64 = 5, rango 2..=50;
        /// The directory of the redundant copy of the token backup (empty =
        /// a sibling of the state directory).
        carpeta_redundante: str = "";
        /// The folder of Drive where the backup of the token vault is
        /// published (empty = My Drive).
        drive_folder_id: str = "";
    }
}

crate::seccion_knobs! {
    seccion_drive, mod drive {
        /// **Backups and Drive**: real state of the store and of the last backups.
        raiz: str = "MegaDaemon";
        /// Whether the board of the node is synchronized with Drive.
        sincronizar: bool = true;
        /// MEASURED (2026-12-04): it was "tablon" with Spanish values
        /// ("activado"/"solo_lectura"), which the language gate of the
        /// visible texts rightly refused.  The old key and its values are
        /// still accepted (see resonance.rs) so a config that has them
        /// keeps working.
        board: str = "enabled";
        /// The granularity that Google Drive requires in a resumable upload
        /// (every chunk is a multiple of this).
        chunk_granularity: u64 = 262144, rango 0..=1000000;
        /// The chunks of the native upload are this many granules.
        upload_chunk_multiplier: u64 = 64, rango 0..=1000000;
        /// The timeouts of the HTTP client of Drive.
        timeout_global_s: u64 = 900, rango 0..=86400;
        /// SHA-256 of a file (streaming, without loading the entire file into memory).
        timeout_connect_s: u64 = 20, rango 0..=86400;
        /// The backoff between two attempts of a transient error.
        backoff_base_ms: u64 = 500, rango 0..=3600000;
        /// SHA-256 of a file (streaming, without loading the entire file into memory).
        backoff_max_ms: u64 = 16000, rango 0..=3600000;
        /// SHA-256 of a file (streaming, without loading the entire file into memory).
        backoff_jitter_ms: u64 = 450, rango 0..=3600000;
        /// SHA-256 of a file (streaming, without loading the entire file into memory).
        backoff_shift_max: u64 = 5, rango 0..=1000000;
        /// The backoff of the retry of an upload.
        retry_base_ms: u64 = 250, rango 0..=3600000;
        /// Uploads a single file with exponential backoff retry on 429/5xx/transient network errors.
        retry_max_ms: u64 = 8000, rango 0..=3600000;
        /// Uploads a single file with exponential backoff retry on 429/5xx/transient network errors.
        retry_shift_max: u64 = 5, rango 0..=1000000;
        /// The folder of Drive where the tube uploads.
        tube_folder: str = "megadaemon-backup";
        /// The private folder of Drive where the board of the nodes lives.
        board_folder_id: str = "15FRlRwDQdAicoZcfKFOTzeWqJQMjXIC0";
        /// The subfolder of the board inside the private folder.
        board_subfolder: str = "tablon-resiliencia";
        /// Old name of the knob of the board; it is only read when drive.board is empty.
        tablón: str = "enabled";
    }
}

// The factory values of the section `gmail`.
//
// MEASURED (2026-12-04, the phone and the sandbox): the Gmail of the owner
// is NOT one mailbox but SEVEN (the table `accounts` of the provider of
// contacts).  Every knob of this section is read by `gmail.rs`.
crate::seccion_knobs! {
    seccion_gmail, mod gmail {
        /// The timeout of the whole HTTP request of the Gmail API.
        timeout_global_s: u64 = 60, rango 0..=86400;
        /// The timeout of the connect of the HTTP client of the Gmail API.
        timeout_connect_s: u64 = 15, rango 0..=86400;
        /// The default number of messages of a list.
        messages_default_limit: u64 = 20, rango 1..=1000000;
        /// The ceiling of the number of messages of a list.
        messages_limit_max: u64 = 200, rango 1..=1000000;
        /// The default number of hits of a search.
        search_default_limit: u64 = 20, rango 1..=1000000;
        /// The ceiling of the number of hits of a search.
        search_limit_max: u64 = 100, rango 1..=1000000;
        /// The default number of messages of an import.
        sync_default_limit: u64 = 50, rango 1..=1000000;
        /// The ceiling of the number of messages of an import.
        sync_limit_max: u64 = 500, rango 1..=1000000;
        /// The characters of the body of a message that are stored.
        body_max_chars: u64 = 20000, rango 100..=100000000;
        /// The characters of the preview of a message.
        snippet_max_chars: u64 = 400, rango 20..=100000000;
        /// The margin: the access token is renewed BEFORE it expires.
        token_renew_margin_s: u64 = 60, rango 0..=86400;
        /// The port of the loopback listener of the consent.
        consent_port: u64 = 8087, rango 1024..=65535;
        /// How long the consent waits for the owner (seconds).
        consent_timeout_s: u64 = 900, rango 60..=86400;
        /// The directory of the vault of the tokens, inside the state dir.
        vault_dir: str = "gmail";
        /// The root of the data of the apps of the device (the provider of
        /// contacts lives there: it holds the accounts of the owner).
        contacts_data_root: str = "/data/data";
        /// How long the list of the accounts of the phone is cached (seconds).
        accounts_refresh_s: u64 = 300, rango 0..=86400;
    }
}

// The factory values of the section `re`.
//
// MEASURED (2026-12-04): one function per section, so the knobs can grow
// without a single giant json! (which would blow the recursion limit).
crate::seccion_knobs! {
    seccion_re, mod re {
        /// MEASURED (2026-12-04): the Java of the Ghidra engine was
        /// ALWAYS autodetected, so the knob was decoration.  Now it
        /// decides: "auto" | "jdk" | the path of a JAVA_HOME.
        ghidra_java: str = "auto";
        /// MEASURED (2026-12-04): the timeout of ONE unit of work of the
        /// RE pipeline was a constant (20 s), so the knob was decoration.
        /// Now the engine reads it and the factory default is the value
        /// the code REALLY used.
        timeout_ms: u64 = 20000, rango 0..=3600000;
        /// MEASURED (2026-12-04): the batch analyzed the apps ONE BY ONE,
        /// so the knob was decoration.  Now it is the number of apps
        /// analyzed in parallel (1 keeps the sequential behavior).
        workers: u64 = 1, rango 0..=1000000;
        /// Maximum nodes of the BDD (`re.bdd_max_nodes`).
        ///
        /// MEASURED (2026-12-04): the ceiling was a constant (400000 nodes), so the
        /// operator could not tune how big a BDD the daemon is willing to build.
        bdd_max_nodes: u64 = 400000, rango 0..=1000000;
        /// Interprets a program and returns its trace.
        cff_max_steps: u64 = 100000, rango 0..=1000000;
        /// Candidates tried for a big key (`re.crypto_candidates_large`).
        crypto_candidates_large: u64 = 1, rango 0..=1000000;
        /// Candidates tried for a medium key (`re.crypto_candidates_medium`).
        crypto_candidates_medium: u64 = 8, rango 0..=1000000;
        /// Candidates tried for a small key (`re.crypto_candidates_small`).
        crypto_candidates_small: u64 = 12, rango 0..=1000000;
        /// Bytes of the sample used to score one key (`re.crypto_key_sample_bytes`).
        crypto_key_sample_bytes: u64 = 8192, rango 0..=1073741824;
        /// Bytes of the sample used to find the key (`re.crypto_sample_bytes`).
        ///
        /// MEASURED (2026-12-04): the sample was a constant (8 KiB), so the
        /// operator could not tune how much of the binary the key search reads.
        crypto_sample_bytes: u64 = 8192, rango 0..=1073741824;
        /// Weight of the dictionary hits in the score (`re.crypto_score_hits`).
        crypto_score_hits: f64 = 5.0, rango 0.0..=10000.0;
        /// Weight of the printable bytes in the score (`re.crypto_score_printable`).
        crypto_score_printable: f64 = 10.0, rango 0.0..=10000.0;
        /// Weight of the separators in the score (`re.crypto_score_separators`).
        crypto_score_separators: f64 = 2.0, rango 0.0..=10000.0;
        /// Key size (in bytes) that counts as small (`re.crypto_small_key_max`).
        crypto_small_key_max: u64 = 3, rango 0..=1000000;
        /// Decimals kept of the similarity scores (`re.decompiler_precision`).
        ///
        /// MEASURED (2026-12-04): the rounding was a constant (1000), so the
        /// operator could not tune the resolution of the comparison.
        decompiler_precision: f64 = 1000.0, rango 0.0..=10000.0;
        /// Minimum ratio of the audit that means a correct decoding (`re.deep_audit_min_ratio`).
        deep_audit_min_ratio: f64 = 0.99, rango 0.0..=1.0;
        /// Entropy above which an asset looks encrypted (`re.deep_entropy_threshold`).
        deep_entropy_threshold: f64 = 7.9, rango 0.0..=10000.0;
        /// Methods reported per decryptor candidate (`re.deep_max_candidate_methods`).
        deep_max_candidate_methods: u64 = 8, rango 0..=1000000;
        /// Maximum recursion depth between the methods of the DEX (`re.deep_max_depth`).
        deep_max_depth: u64 = 12, rango 0..=1000000;
        /// Maximum length of a REST path (`re.deep_max_path_len`).
        deep_max_path_len: u64 = 120, rango 0..=1000000;
        /// Registers read of one instruction (`re.deep_max_regs`).
        deep_max_regs: u64 = 4, rango 0..=1000000;
        /// Maximum steps of the interpreter (`re.deep_max_steps`).
        ///
        /// MEASURED (2026-12-04): the ceiling was a constant (200000 steps), so the
        /// operator could not tune how long the emulator runs.
        deep_max_steps: u64 = 200000, rango 0..=1000000;
        /// Minimum size of an asset that can be called encrypted (`re.deep_min_asset_bytes`).
        deep_min_asset_bytes: u64 = 512, rango 0..=1073741824;
        /// Minimum length of a REST path (`re.deep_min_path_len`).
        deep_min_path_len: u64 = 3, rango 0..=1000000;
        /// Entries tried as a maximum (`re.deobf_entradas_prueba`).
        deobf_entradas_prueba: u64 = 64, rango 0..=1000000;
        /// Encrypted strings searched as a maximum (`re.deobf_max_cadenas`).
        deobf_max_cadenas: u64 = 20, rango 0..=1000000;
        /// Minimum length of an encrypted string (`re.deobf_min_len_cifrado`).
        deobf_min_len_cifrado: u64 = 12, rango 0..=1000000;
        /// Bytes of the window that is disassembled (`re.deobf_ventana_disasm`).
        deobf_ventana_disasm: u64 = 262144, rango 0..=1000000;
        /// Basic blocks that mean a flattened flow (`re.dex_blocks_min`).
        dex_blocks_min: u64 = 12, rango 0..=10080;
        /// Branches that mean a flattened flow (`re.dex_branches_min`).
        dex_branches_min: u64 = 8, rango 0..=10080;
        /// Bonus of a candidate that is a real English word (`re.dex_english_bonus`).
        dex_english_bonus: f64 = 0.5, rango 0.0..=1.0;
        /// Bytes of the raw preview of one instruction (`re.dex_hex_preview_bytes`).
        dex_hex_preview_bytes: u64 = 32, rango 0..=1073741824;
        /// Jumps to the next instruction that mean junk code (`re.dex_junk_gotos_min`).
        dex_junk_gotos_min: u64 = 2, rango 0..=10080;
        /// Characters kept at each end of a masked secret (`re.dex_mask_edge`).
        dex_mask_edge: u64 = 4, rango 0..=1000000;
        /// Length below which a secret is fully masked (`re.dex_mask_min_len`).
        dex_mask_min_len: u64 = 12, rango 0..=1000000;
        /// Elements of one annotation read as a maximum (`re.dex_max_annotation_elements`).
        dex_max_annotation_elements: u64 = 4096, rango 0..=1000000;
        /// Max classes that the decompiler walks at once.
        dex_max_classes_decompiled: u64 = 20000, rango 0..=1000000;
        /// Encoded values read as a maximum (`re.dex_max_encoded_values`).
        dex_max_encoded_values: u64 = 4096, rango 0..=1000000;
        /// Entries of one table reserved in memory (`re.dex_max_entries_capacity`).
        dex_max_entries_capacity: u64 = 1024, rango 0..=1000000;
        /// Entries of the ID tables reserved in memory (`re.dex_max_ids_capacity`).
        dex_max_ids_capacity: u64 = 200000, rango 0..=1000000;
        /// Instructions of one method reserved in memory (`re.dex_max_insns_capacity`).
        dex_max_insns_capacity: u64 = 1048576, rango 0..=1048576;
        /// Entries of the `map_list` read as a maximum (`re.dex_max_map_entries`).
        dex_max_map_entries: u64 = 4096, rango 0..=1000000;
        /// Repeats of the same signal that are reported (`re.dex_max_signal_repeats`).
        dex_max_signal_repeats: u64 = 3, rango 0..=1000000;
        /// Max bytes of ONE string of the pool of the DEX.
        dex_max_string_bytes: u64 = 1048576, rango 0..=1073741824;
        /// Minimum length of a base64 candidate (`re.dex_min_base64_len`).
        dex_min_base64_len: u64 = 8, rango 0..=1000000;
        /// Minimum bytes of a decoded blob (`re.dex_min_decoded_bytes`).
        dex_min_decoded_bytes: u64 = 3, rango 0..=1073741824;
        /// Minimum length of an English word (`re.dex_min_english_word`).
        dex_min_english_word: u64 = 3, rango 0..=1000000;
        /// Ratio of printable bytes that means a decoded string (`re.dex_printable_ratio`).
        dex_printable_ratio: f64 = 0.9, rango 0.0..=1.0;
        /// Ratio of printable bytes that means a binary blob (`re.dex_printable_ratio_blob`).
        dex_printable_ratio_blob: f64 = 0.75, rango 0.0..=1.0;
        /// Cases of a switch that mean a lookup table (`re.dex_switch_cases_min`).
        dex_switch_cases_min: u64 = 4, rango 0..=10080;
        /// Improvement of the plaintext score that proves the XOR (`re.dex_xor_improvement`).
        dex_xor_improvement: f64 = 0.25, rango 0.0..=1.0;
        /// Entries of the APK shown in the report (`re.engine_sample_entries`).
        engine_sample_entries: u64 = 15, rango 0..=1000000;
        /// Items of each sample shown in the report (`re.engine_sample_items`).
        engine_sample_items: u64 = 10, rango 0..=1000000;
        /// Bytes probed to guess that a file is text (`re.engine_text_probe_bytes`).
        engine_text_probe_bytes: u64 = 512, rango 0..=1073741824;
        /// Characters captured from the package manager (`re.exec_max_chars`).
        exec_max_chars: u64 = 524288, rango 0..=100000000;
        /// Image base that Ghidra loads this ELF with.
        fusion_image_base: u64 = 1048576, rango 0..=1048576;
        /// Seconds that a job waits in the queue (`re.fusion_queue_wait_s`).
        fusion_queue_wait_s: u64 = 60, rango 0..=86400;
        /// Seconds that the decompiler may run (`re.fusion_timeout_s`).
        fusion_timeout_s: u64 = 1800, rango 0..=86400;
        /// Directories where a Ghidra installation is looked for
        /// (`re.ghidra_dir_candidates`).
        ghidra_dir_candidates: lista = ["/opt/ghidra", "/opt/ghidra_11.2.1_PUBLIC", "/usr/local/ghidra", "/usr/share/ghidra", "/workspace/agy-re/tools-out/ghidra_11.2.1_PUBLIC", "/data/data/com.agy.app/files/ghidra", "/data/local/ghidra"];
        /// Characters captured of the import phase (`re.ghidra_import_max_output`).
        ghidra_import_max_output: u64 = 1048576, rango 0..=1048576;
        /// Maximum heap of the JVM (`re.ghidra_max_memory`).
        ghidra_max_memory: str = "2G";
        /// Seconds that a job waits in the global queue on the phone
        /// (`re.ghidra_mobile_queue_wait_s`).
        ghidra_mobile_queue_wait_s: u64 = 30, rango 0..=86400;
        /// Milliseconds between two checks of the process (`re.ghidra_process_poll_ms`).
        ghidra_process_poll_ms: u64 = 120, rango 0..=3600000;
        /// Milliseconds between two tries of the queue (`re.ghidra_queue_poll_ms`).
        ghidra_queue_poll_ms: u64 = 150, rango 0..=3600000;
        /// Seconds that a job waits in the global queue (`re.ghidra_queue_wait_s`).
        ghidra_queue_wait_s: u64 = 60, rango 0..=86400;
        /// Characters captured of a script phase (`re.ghidra_scripts_max_output`).
        ghidra_scripts_max_output: u64 = 2097152, rango 0..=2097152;
        /// Characters of the stderr tail that the error reports (`re.ghidra_stderr_tail_chars`).
        ghidra_stderr_tail_chars: u64 = 1200, rango 0..=100000000;
        /// Seconds that one phase of Ghidra may run (`re.ghidra_timeout_s`).
        ghidra_timeout_s: u64 = 1800, rango 0..=86400;
        /// Max items of the diff of the IR that are reported.
        ir_diff_items: u64 = 3, rango 0..=1000000;
        /// Apps analyzed in a batch as a maximum (`re.max_apps`).
        max_apps: u64 = 25, rango 0..=1000000;
        /// Bytes read per app as a maximum (`re.max_bytes_por_app`).
        max_bytes_por_app: u64 = 201326592, rango 0..=201326592;
        /// Reasons shown per app in the digest (`re.max_motivos_digest`).
        max_motivos_digest: u64 = 3, rango 0..=1000000;
        /// Signals kept per app as a maximum (`re.max_senales_por_app`).
        max_senales_por_app: u64 = 12, rango 0..=1000000;
        /// Default width of the constants when the text does not say it
        /// (`re.mba_default_width`).
        mba_default_width: u64 = 32, rango 0..=1000000;
        /// Max monomials per polynomial of the canonicalization of the MBA.
        mba_max_monomials: u64 = 4096, rango 0..=1000000;
        /// Maximum width (in bits) accepted for an expression (`re.mba_max_width`).
        ///
        /// MEASURED (2026-12-04): the ceiling was a constant (64 bits), so the
        /// operator could not tune how wide an expression may be.
        mba_max_width: u64 = 64, rango 0..=1000000;
        /// Minimum points of the HIGH level (`re.nivel_alto_min`).
        nivel_alto_min: u64 = 50, rango 0..=10080;
        /// Minimum points of the CRITICAL level (`re.nivel_critico_min`).
        nivel_critico_min: u64 = 75, rango 0..=10080;
        /// Minimum points of the MEDIUM level (`re.nivel_medio_min`).
        nivel_medio_min: u64 = 28, rango 0..=10080;
        /// Maximum recursion depth of the interpretation (`re.obf_max_depth`).
        obf_max_depth: u64 = 12, rango 0..=1000000;
        /// Live branches that the walk of the obfuscation keeps at once.
        obf_max_frames: u64 = 4096, rango 0..=1000000;
        /// Maximum branches created in total (`re.obf_max_frames_total`).
        obf_max_frames_total: u64 = 200000, rango 0..=1000000;
        /// Maximum steps of the whole interpretation (`re.obf_max_steps`).
        obf_max_steps: u64 = 200000, rango 0..=1000000;
        /// Maximum steps of ONE branch (`re.obf_max_steps_per_branch`).
        obf_max_steps_per_branch: u64 = 3000000, rango 0..=3000000;
        /// Max visits admitted per offset by the walk of the obfuscation.
        obf_max_visits_per_offset: u64 = 2000000, rango 0..=2000000;
        /// Points of a sensitive app (banking, payments, security)
        /// (`re.peso_app_sensible`).
        peso_app_sensible: u64 = 20, rango 0..=1000000;
        /// Points of the attestation signal (`re.peso_attestation`).
        peso_attestation: u64 = 18, rango 0..=1000000;
        /// Points of the build props signal (`re.peso_build_props`).
        peso_build_props: u64 = 6, rango 0..=1000000;
        /// Points of the busybox signal (`re.peso_busybox`).
        peso_busybox: u64 = 5, rango 0..=1000000;
        /// Points of native code (`re.peso_codigo_nativo`).
        peso_codigo_nativo: u64 = 6, rango 0..=1000000;
        /// Points of an unknown signal family (`re.peso_desconocida`).
        peso_desconocida: u64 = 2, rango 0..=1000000;
        /// Points of a WEAK root detector (`re.peso_detector_debil`).
        peso_detector_debil: u64 = 12, rango 0..=1000000;
        /// Points of a STRONG root detector (`re.peso_detector_fuerte`).
        peso_detector_fuerte: u64 = 45, rango 0..=1000000;
        /// Points of a MEDIUM root detector (`re.peso_detector_medio`).
        peso_detector_medio: u64 = 28, rango 0..=1000000;
        /// Points of three or more signal families (`re.peso_familias_3`).
        peso_familias_3: u64 = 10, rango 0..=1000000;
        /// Points of five or more signal families (`re.peso_familias_5`).
        peso_familias_5: u64 = 16, rango 0..=1000000;
        /// Points of the getprop signal (`re.peso_getprop`).
        peso_getprop: u64 = 4, rango 0..=1000000;
        /// Points of the hook framework signal (`re.peso_hook_framework`).
        peso_hook_framework: u64 = 16, rango 0..=1000000;
        /// Points of the Magisk binary signal (`re.peso_magisk_binary`).
        peso_magisk_binary: u64 = 8, rango 0..=1000000;
        /// Points of a STRONG obfuscation (`re.peso_ofuscacion_alta`).
        peso_ofuscacion_alta: u64 = 26, rango 0..=1000000;
        /// Points of a MEDIUM obfuscation (`re.peso_ofuscacion_media`).
        peso_ofuscacion_media: u64 = 18, rango 0..=1000000;
        /// Points of a PARTIAL obfuscation (`re.peso_ofuscacion_parcial`).
        peso_ofuscacion_parcial: u64 = 8, rango 0..=1000000;
        /// Points of ten or more dangerous permissions (`re.peso_permisos_10`).
        peso_permisos_10: u64 = 15, rango 0..=1000000;
        /// Points of three or more dangerous permissions (`re.peso_permisos_3`).
        peso_permisos_3: u64 = 8, rango 0..=1000000;
        /// Points of the proc mounts signal (`re.peso_proc_mounts`).
        peso_proc_mounts: u64 = 6, rango 0..=1000000;
        /// Points of the root API signal (`re.peso_root_api`).
        peso_root_api: u64 = 12, rango 0..=1000000;
        /// Points of the root library signal (`re.peso_root_library`).
        peso_root_library: u64 = 10, rango 0..=1000000;
        /// Points of the `su` binary signal (`re.peso_su_binary`).
        peso_su_binary: u64 = 8, rango 0..=1000000;
        /// Points of the superuser app signal (`re.peso_superuser_app`).
        peso_superuser_app: u64 = 4, rango 0..=1000000;
        /// Timeout of the package manager query (`re.pm_timeout_ms`).
        pm_timeout_ms: u64 = 30000, rango 0..=3600000;
        /// Tokens of the action turn (`re.seere_action_max_tok`).
        seere_action_max_tok: u64 = 256, rango 0..=1000000;
        /// Tokens of the final turn (`re.seere_final_max_tok`).
        seere_final_max_tok: u64 = 256, rango 0..=1000000;
        /// Host of the local LLM (`re.seere_llm_host`).
        seere_llm_host: str = "127.0.0.1";
        /// Port of the local LLM (`re.seere_llm_port`).
        seere_llm_port: u64 = 8081, rango 0..=1000000;
        /// Path of the shared memory of the VLA (`re.seere_shm_path`).
        seere_shm_path: str = "/data/user/0/com.agy/files/snatcher_vla_shm.bin";
        /// Directory of the state of the engine (`re.seere_state_dir`).
        ///
        /// MEASURED (2026-12-04): the path was a constant, so the operator could
        /// not move the state of the engine.
        seere_state_dir: str = "/data/user/0/com.agy/files/megadaemon/state";
        /// Bytes under which EVERY key is tried (`re.strenc_full_keys_block_bytes`).
        strenc_full_keys_block_bytes: u64 = 262144, rango 0..=1073741824;
        /// Bytes of the block that are scanned (`re.strenc_max_bytes`).
        strenc_max_bytes: u64 = 8388608, rango 0..=1073741824;
        /// Keys tried as a maximum (`re.strenc_max_keys`).
        strenc_max_keys: u64 = 8, rango 0..=1000000;
        /// Rotations tried with the XOR keys (`re.strenc_max_rotations`).
        strenc_max_rotations: u64 = 8, rango 0..=1000000;
        /// XOR keys combined with the rotations (`re.strenc_max_xor_keys`).
        strenc_max_xor_keys: u64 = 4, rango 0..=1000000;
        /// Minimum length of a decoded string (`re.strenc_min_len`).
        strenc_min_len: u64 = 6, rango 0..=1000000;
        /// Ratio of printable bytes that a plain text needs (`re.strenc_min_printable`).
        strenc_min_printable: f64 = 0.9, rango 0.0..=1.0;
        /// Words in a row that mean that the text looks like text (`re.strenc_min_words`).
        strenc_min_words: u64 = 3, rango 0..=1000000;
        /// Default minimum length of an interesting string (`re.strings_min_len`).
        ///
        /// MEASURED (2026-12-04): the default was a constant (6), so the operator
        /// could not tune how long a string has to be to be reported.
        strings_min_len: u64 = 6, rango 0..=1000000;
        /// Ratio of obfuscated classes that means a STRONG obfuscation
        /// (`re.umbral_ofuscacion_alta`).
        umbral_ofuscacion_alta: f64 = 0.80, rango 0.0..=1.0;
        /// Ratio of obfuscated classes that means a MEDIUM obfuscation
        /// (`re.umbral_ofuscacion_media`).
        umbral_ofuscacion_media: f64 = 0.50, rango 0.0..=1.0;
        /// Ratio of obfuscated classes that means a PARTIAL obfuscation
        /// (`re.umbral_ofuscacion_parcial`).
        umbral_ofuscacion_parcial: f64 = 0.25, rango 0.0..=1.0;
        /// Dangerous permissions that mean a wide surface (`re.umbral_permisos_10`).
        umbral_permisos_10: u64 = 10, rango 0..=1000000;
        /// Dangerous permissions that mean a surface (`re.umbral_permisos_3`).
        umbral_permisos_3: u64 = 3, rango 0..=1000000;
    }
}

// The factory values of the section `tunel`.
//
// MEASURED (2026-12-04): one function per section, so the knobs can grow
// without a single giant json! (which would blow the recursion limit).
crate::seccion_knobs! {
    seccion_tunel, mod tunel {
        /// Whether the tunnels of the node are managed.
        activado: bool = true;
        /// May the daemon publish its URL OUTSIDE (the knob `tunel.publicar_url`)?
        ///
        /// MEASURED (2026-12-04): this knob was documented and NOBODY read it: the
        /// channel was ALWAYS published (a public paste and the public repository),
        /// whatever the configuration said.  Now the configuration decides: with the
        /// knob off the LOCAL state is still written (the daemon and the fleet read
        /// it) but no URL leaves the device.
        publicar_url: bool = true;
        /// MEASURED (2026-12-04): the factory default is the value the
        /// DuckDNS updater REALLY used: its loop interval was the
        /// constant 300 s (`duckdns-updater --interval` default), so
        /// wiring the knob does not change the cadence of anybody.
        duckdns_intervalo_s: u64 = 300, rango 0..=86400;
        /// MEASURED (2026-12-04): the public paste service and its fallback
        /// were constants; now the configuration decides where the URL of
        /// the channel leaves the device.
        paste_url: str = "https://paste.rs";
        /// Fallback URL of the public paste service.
        paste_url_alt: str = "https://paste.c-net.org/";
        /// MEASURED (2026-12-04): the canonical URL of the channel state
        /// was a constant plus the environment variable; now the knob
        /// decides (the environment still wins: it is applied on top).
        url_canonica: str = "https://mdtmfnc.duckdns.org/channel.json";
        /// MEASURED (2026-12-04): the timeout of the paste was the constant
        /// 12 s (short on purpose: a saturated phone must not block the
        /// watchdog, it retries later).
        paste_timeout_s: u64 = 12, rango 0..=86400;
        /// Connect timeout of the public paste service, in seconds.
        paste_connect_s: u64 = 5, rango 0..=86400;
        /// The publication of the state in the repository (the backup
        /// channel of the Contents API).
        repo_timeout_s: u64 = 20, rango 0..=86400;
        /// Connect timeout of the repository of the channel, in seconds.
        repo_connect_s: u64 = 6, rango 0..=86400;
        /// The probe of the tunnel URL (the watchdog asks the MCP route).
        sonda_timeout_s: u64 = 12, rango 0..=86400;
        /// Connect timeout of the probe of the tunnel, in seconds.
        sonda_connect_s: u64 = 5, rango 0..=86400;
        /// MEASURED (2026-12-04): the endpoint, the timeouts and the
        /// default domain of the DuckDNS updater were constants.
        duckdns_url: str = "https://www.duckdns.org/update";
        /// Timeout of the call to DuckDNS, in seconds.
        duckdns_timeout_s: u64 = 8, rango 0..=86400;
        /// Connect timeout of the call to DuckDNS, in seconds.
        duckdns_connect_s: u64 = 4, rango 0..=86400;
        /// The characters of the answer kept in the state of the updater.
        duckdns_detalle_chars: u64 = 200, rango 0..=100000000;
        /// Estado completo de DuckDNS para el dashboard: `{ok, domain, token_present,
        /// last_update, ip}`. **No incluye el token.**
        duckdns_dominio: str = "mdtmfnc.duckdns.org";
        /// The legacy files of the token and of the state of the updater.
        duckdns_token_file: str = "/data/local/tmp/megadaemon/duckdns.token";
        /// The service that tells the public IP of the phone.
        duckdns_ip_service: str = "https://api.ipify.org";
        /// MEASURED (2026-12-04): the tunnel of the phone had the port of
        /// the cockpit, the port of the legacy tunnel and the path of the
        /// cloudflared binary hardcoded.
        puerto_cockpit: u64 = 9090, rango 0..=1000000;
        /// The port of the legacy tunnel (8765).
        puerto_legacy: u64 = 8765, rango 0..=1000000;
        /// Where the cloudflared binary lives in Termux.
        cloudflared_bin: str = "/data/data/com.termux/files/usr/bin/cloudflared";
        /// The suffix of the host of a quick tunnel of Cloudflare.
        url_host_suffix: str = "trycloudflare.com";
        /// The wait of the recovery while cloudflared prints its URL.
        espera_url_s: u64 = 2, rango 0..=86400;
        /// How many times the recovery waits for the URL of the tunnel.
        espera_url_intentos: u64 = 8, rango 0..=1000000;
        /// The ports that the recovery watches on the phone.
        puertos_vigilados: lista = ["80", "3000", "3030", "8080", "8090", "8765", "9090"];
    }
}

// The factory values of the section `ui`.
//
// MEASURED (2026-12-04): one function per section, so the knobs can grow
// without a single giant json! (which would blow the recursion limit).
crate::seccion_knobs! {
    seccion_ui, mod ui {
        /// MEASURED (2026-12-04): the factory default is the value the
        /// cockpit REALLY used (it polled the active view every 30 s), so
        /// wiring the knob does not change the behavior of an instance
        /// that never touched it.
        tema: str = "auto";
        /// **UI config**: the four knobs that the web UI applies when it starts.
        ///
        /// MEASURED (2026-12-04, the boss): the `ui.*` knobs were documented in the
        /// configuration but NOBODY read them: the cockpit painted its own theme
        /// (`auto`), polled the active view every 30 s and asked for 200 log lines,
        /// whatever the daemon said.  These are the values the UI really uses, read
        /// from the effective configuration (factory + file + environment).
        auto_refresco_ms: u64 = 30000, rango 0..=3600000;
        /// **UI config**: the four knobs that the web UI applies when it starts.
        ///
        /// MEASURED (2026-12-04, the boss): the `ui.*` knobs were documented in the
        /// configuration but NOBODY read them: the cockpit painted its own theme
        /// (`auto`), polled the active view every 30 s and asked for 200 log lines,
        /// whatever the daemon said.  These are the values the UI really uses, read
        /// from the effective configuration (factory + file + environment).
        mostrar_logs: bool = true;
        /// **UI config**: the four knobs that the web UI applies when it starts.
        ///
        /// MEASURED (2026-12-04, the boss): the `ui.*` knobs were documented in the
        /// configuration but NOBODY read them: the cockpit painted its own theme
        /// (`auto`), polled the active view every 30 s and asked for 200 log lines,
        /// whatever the daemon said.  These are the values the UI really uses, read
        /// from the effective configuration (factory + file + environment).
        log_lineas: u64 = 200, rango 0..=1000000;
    }
}

/// Merges two JSON objects (the factory one with the user one).
fn fusionar(base: &mut Value, encima: &Value) {
    match (base, encima) {
        (Value::Object(b), Value::Object(e)) => {
            for (k, v) in e {
                match b.get_mut(k) {
                    Some(slot) => fusionar(slot, v),
                    None => {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (b, e) => {
            if !e.is_null() {
                *b = e.clone();
            }
        }
    }
}

/// Read the configuration file (without merging).
fn leer_fichero() -> Value {
    let ruta = ruta();
    let Ok(meta) = std::fs::metadata(&ruta) else {
        return json!({});
    };
    // The key of the cache is (mtime, size): an edit inside the same second
    // that changes the size is seen too.
    let clave = (mtime_de(&meta), meta.len());
    if let Ok(c) = CACHE.lock() {
        if let Some((k, v)) = c.as_ref() {
            if *k == clave {
                return v.clone();
            }
        }
    }
    let mut v: Value = std::fs::read_to_string(&ruta)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| json!({}));
    if let Some(o) = v.as_object_mut() {
        o.remove("$esquema");
    }
    if let Ok(mut c) = CACHE.lock() {
        *c = Some((clave, v.clone()));
    }
    v
}

/// The mtime of a file in seconds (0 when it cannot be known).
fn mtime_de(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// **Effective configuration**: factory + file + environment.
///
/// The environment wins only on keys that have a documented equivalent
/// (port, interval, thresholds...).  The rest comes out of the file.
pub fn leer() -> Value {
    (*efectiva()).clone()
}

/// The EFFECTIVE configuration, shared (cheap: an `Arc`).
///
/// MEASURED (2026-12-04, the boss: the knobs have to grow a lot): every read
/// of a knob rebuilt the whole factory and merged the file; with thousands of
/// knobs that is milliseconds per read.  It is cached until the file changes
/// (or `escribir` invalidates it).
fn efectiva() -> Arc<Value> {
    let clave = clave_fichero();
    let mut g = EFECTIVA.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((k, v)) = g.as_ref() {
        if *k == clave {
            return v.clone();
        }
    }
    let mut cfg = fabrica().clone();
    let fichero = leer_fichero();
    fusionar(&mut cfg, &fichero);
    aplicar_entorno(&mut cfg);
    let arco = Arc::new(cfg);
    *g = Some((clave, arco.clone()));
    arco
}

/// The key of the file of configuration: `(mtime, size)`; `(0, 0)` when it
/// does not exist.
fn clave_fichero() -> (u64, u64) {
    match std::fs::metadata(ruta()) {
        Ok(meta) => (mtime_de(&meta), meta.len()),
        Err(_) => (0, 0),
    }
}

/// Applies environment variables on top of the configuration (boot layer).
fn aplicar_entorno(cfg: &mut Value) {
    let set = |cfg: &mut Value, ruta: &str, v: Value| {
        let partes: Vec<&str> = ruta.split('.').collect();
        let mut cur = cfg;
        for (i, p) in partes.iter().enumerate() {
            if i == partes.len() - 1 {
                if let Some(o) = cur.as_object_mut() {
                    o.insert(p.to_string(), v);
                }
                return;
            }
            if !cur.get(*p).map(|x| x.is_object()).unwrap_or(false) {
                if let Some(o) = cur.as_object_mut() {
                    o.insert(p.to_string(), json!({}));
                }
            }
            cur = cur.get_mut(*p).unwrap();
        }
    };
    if let Ok(v) = std::env::var("MEGADAEMON_INSTANCE_NAME") {
        set(cfg, "general.nombre_instancia", json!(v));
    }
    if let Ok(v) = std::env::var("MEGADAEMON_INSTANCE_ROLE") {
        set(cfg, "general.rol", json!(v));
    }
    if let Ok(v) = std::env::var("MEGADAEMON_REQUIRE_API_KEY") {
        set(
            cfg,
            "seguridad.exigir_api_key",
            json!(!matches!(v.as_str(), "0" | "false" | "no")),
        );
    }
    if let Ok(v) = std::env::var("MEGADAEMON_RATE_MAX") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "seguridad.rate_max_peticiones", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_RATE_LOOPBACK") {
        set(
            cfg,
            "seguridad.rate_loopback",
            json!(!matches!(v.as_str(), "0" | "false" | "no")),
        );
    }
    if let Ok(v) = std::env::var("MEGADAEMON_ALLOWED_ORIGINS") {
        let lista: Vec<String> = v
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        set(cfg, "seguridad.origenes_permitidos", json!(lista));
    }
    if let Ok(v) = std::env::var("MD_AUTO_UPDATE_INTERVAL_MIN") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "auto_update.intervalo_min", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MD_NO_AUTO_UPDATE") {
        set(
            cfg,
            "auto_update.activo",
            json!(matches!(v.as_str(), "1" | "true" | "yes")),
        );
    }
    if let Ok(v) = std::env::var("MEGADAEMON_DAILY_BUDGET_USD") {
        if let Ok(n) = v.parse::<f64>() {
            set(cfg, "cuota.presupuesto_diario_usd", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_CHARGE_LIMIT_PCT") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "energia.limite_carga_pct", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_THERMAL_WARN_C") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "energia.termico_aviso_c", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_THERMAL_HARD_C") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "energia.termico_hard_c", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_THERMAL_CRIT_C") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "energia.termico_critico_c", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_RAM_FLOOR_KB") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "energia.suelo_ram_kb", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_DISK_FLOOR_KB") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "energia.suelo_disco_kb", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_VOICE") {
        set(
            cfg,
            "agente.voz",
            json!(matches!(v.as_str(), "1" | "true" | "yes")),
        );
    }
    if let Ok(v) = std::env::var("MEGADAEMON_VOICE_INTERVAL") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "agente.voz_intervalo_s", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_VOICE_COOLDOWN") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "agente.voz_cooldown_s", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_VOICE_MAX_ACTIONS_PER_HOUR") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "agente.voz_max_acciones_hora", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_MESH_STALE_SECS") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "cola.lease_s", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_CANONICAL_URL") {
        set(cfg, "tunel.url_canonica", json!(v));
    }
    if let Ok(v) = std::env::var("MD_ANTIGRAVITY_TIMEOUT") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "re.timeout_ms", json!(n));
        }
    }
    if let Ok(v) = std::env::var("MEGADAEMON_CHANNEL_INTERVAL_S") {
        if let Ok(n) = v.parse::<u64>() {
            set(cfg, "tunel.duckdns_intervalo_s", json!(n));
        }
    }
}

/// Save changes (atomic, 0600: may contain internal routes and thresholds).
pub fn escribir(cambios: &Value) -> Result<Value, String> {
    let ruta = ruta();
    // It is based on what is on disk (not the effective one): thus a variable
    // environment DOES NOT "freeze" in the file by accident.
    let mut base = leer_fichero();
    if !base.is_object() {
        base = json!({});
    }
    fusionar(&mut base, cambios);
    if let Some(o) = base.as_object_mut() {
        o.insert("$esquema".to_string(), json!(1));
    }
    let txt = serde_json::to_string_pretty(&base).map_err(|e| e.to_string())?;
    crate::util_fs::write_atomic(Path::new(&ruta), txt.as_bytes(), 0o600)
        .map_err(|e| format!("escribir {}: {e}", ruta.display()))?;
    // Invalidar cache.
    if let Ok(mut c) = CACHE.lock() {
        *c = None;
    }
    if let Ok(mut c) = EFECTIVA.lock() {
        *c = None;
    }
    Ok(leer())
}

/// Reads a value by dotted path (dividing the dots).
///
/// MEASURED (2026-12-03): this only read the TOP level, so a dotted path
/// (`agente.voz_cooldown_s`) was NEVER read: every knob that is read through
/// these getters was stuck at its default, in other words, the whole dotted
/// access of the configuration engine did not work.  Now the path is split.
pub fn valor(ruta: &str) -> Option<Value> {
    let cfg = efectiva();
    let mut cur = &*cfg;
    for p in ruta.split('.') {
        cur = cur.get(p)?;
    }
    Some(cur.clone())
}

/// Lee un `bool` por ruta punteada (con defecto).
pub fn bool_de(ruta: &str, defecto: bool) -> bool {
    valor(ruta).and_then(|v| v.as_bool()).unwrap_or(defecto)
}

/// Lee un `u64` por ruta punteada (con defecto).
pub fn u64_de(ruta: &str, defecto: u64) -> u64 {
    valor(ruta)
        .and_then(|v| v.as_u64())
        .or_else(|| valor(ruta).and_then(|v| v.as_f64()).map(|f| f as u64))
        .unwrap_or(defecto)
}

/// Lee un `f64` por ruta punteada (con defecto).
pub fn f64_de(ruta: &str, defecto: f64) -> f64 {
    valor(ruta).and_then(|v| v.as_f64()).unwrap_or(defecto)
}

/// Lee un `String` por ruta punteada (con defecto).
pub fn string_de(ruta: &str, defecto: &str) -> String {
    valor(ruta)
        .and_then(|v| v.as_str().map(|s| s.to_string()))
        .unwrap_or_else(|| defecto.to_string())
}

/// Reads an array of strings by dotted path.
pub fn vector_de(ruta: &str) -> Option<Vec<String>> {
    valor(ruta).and_then(|v| {
        v.as_array().map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
    })
}

/// Reads a key→value object by dotted path.
pub fn pares_de(ruta: &str) -> Option<std::collections::BTreeMap<String, String>> {
    valor(ruta).and_then(|v| {
        v.as_object().map(|o| {
            o.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                .collect()
        })
    })
}

/// **Report** for the UI: what is configured, what was edited and what comes from the
/// around.  This is what allows you to paint "default" vs "edited".
pub fn informe() -> Value {
    let fabrica = por_defecto();
    let fichero = leer_fichero();
    let efectivo = leer();
    let mut editado: Vec<String> = Vec::new();
    fn recorrido(base: &Value, actual: &Value, prefijo: &str, editado: &mut Vec<String>) {
        if let (Some(b), Some(a)) = (base.as_object(), actual.as_object()) {
            for (k, av) in a {
                let bv = b.get(k);
                let ruta = if prefijo.is_empty() {
                    k.clone()
                } else {
                    format!("{prefijo}.{k}")
                };
                match (bv, av) {
                    (Some(bv), av) if bv.is_object() && av.is_object() => {
                        recorrido(bv, av, &ruta, editado);
                    }
                    (Some(bv), av) if bv != av => editado.push(ruta),
                    (None, _) => editado.push(ruta),
                    _ => {}
                }
            }
        }
    }
    recorrido(&fabrica, &fichero, "", &mut editado);
    json!({
        "ok": true,
        "ruta": ruta().to_string_lossy(),
        "existe": ruta().exists(),
        "efectiva": efectivo,
        "por_defecto": fabrica,
        "editado": editado,
        "secciones": fabrica
            .as_object()
            .map(|o| o.keys().cloned().collect::<Vec<String>>())
            .unwrap_or_default(),
    })
}

/// Validate a change before saving it.
///
/// **Minimal but real** rules (measures against cell phone thresholds):
/// * ports are at 1024..65535;
/// * the thermal thresholds are ordered: warning ≤ hard ≤ critical;
/// * `modo_so` es uno de los tres valores conocidos;
/// * quota and load percentages are at 0..100.
pub fn validar(cambios: &Value) -> Result<(), String> {
    fn get<'a>(v: &'a Value, r: &str) -> Option<&'a Value> {
        let mut cur = v;
        for p in r.split('.') {
            cur = cur.get(p)?;
        }
        Some(cur)
    }
    let mut cfg = leer();
    fusionar(&mut cfg, cambios);
    // The ranges of the knobs that are DECLARED (`seccion_knobs!`).
    crate::knobs::validar_cambios(&cfg)?;

    for ruta_p in [
        "general.puerto_cockpit",
        "general.puerto_gateway",
        "general.puerto_mcp",
    ] {
        if let Some(v) = get(&cfg, ruta_p).and_then(|v| v.as_u64()) {
            if !(1024..=65535).contains(&v) {
                return Err(format!("{ruta_p} out of range (1024..65535): {v}"));
            }
        }
    }
    let aviso = get(&cfg, "energia.termico_aviso_c")
        .and_then(|v| v.as_u64())
        .unwrap_or(45);
    let hard = get(&cfg, "energia.termico_hard_c")
        .and_then(|v| v.as_u64())
        .unwrap_or(55);
    let crit = get(&cfg, "energia.termico_critico_c")
        .and_then(|v| v.as_u64())
        .unwrap_or(65);
    if !(aviso <= hard && hard <= crit) {
        return Err(format!(
            "thermal thresholds out of order: aviso({aviso}) <= hard({hard}) <= critico({crit})"
        ));
    }
    if let Some(m) = get(&cfg, "instrumentacion_agy.modo_so").and_then(|v| v.as_str()) {
        if !["falso", "in situ", "ninguno"].contains(&m) {
            return Err(format!("invalid modo_so: {m} (falso|in situ|ninguno)"));
        }
    }
    for ruta_p in [
        "energia.limite_carga_pct",
        "cuota.umbral_aviso_pct",
        "cuota.umbral_ahorro_pct",
    ] {
        if let Some(v) = get(&cfg, ruta_p).and_then(|v| v.as_u64()) {
            if v > 100 {
                return Err(format!("{ruta_p} out of range (0..100): {v}"));
            }
        }
    }
    let aw = get(&cfg, "cuota.umbral_aviso_pct")
        .and_then(|v| v.as_u64())
        .unwrap_or(15);
    let ah = get(&cfg, "cuota.umbral_ahorro_pct")
        .and_then(|v| v.as_u64())
        .unwrap_or(5);
    if ah > aw {
        return Err(format!(
            "quota: the saving threshold({ah}) is greater than the warning one({aw})"
        ));
    }
    // The knobs that the engine writes on its own must have a safe range.
    for (ruta_p, min, max) in [
        ("proveedores.timeout_s", 5u64, 600u64),
        ("auto_mejora.intervalo_min", 5u64, 1440u64),
        ("delegacion.ciclo_min", 1u64, 1440u64),
        ("auto_mejora.max_cambios", 1u64, 50u64),
        ("proveedores.reintentos", 0u64, 10u64),
        ("tuning.min_failures", 1u64, 100u64),
        ("tuning.step_pct", 5u64, 100u64),
        ("tuning.cooldown_min", 0u64, 1440u64),
        ("tuning.veto_min", 0u64, 10_080u64),
        ("tuning.timeout_max_s", 10u64, 600u64),
        ("tuning.retries_max", 0u64, 10u64),
        ("tuning.worse_margin_pct", 1u64, 100u64),
        ("tuning.window_min", 5u64, 1440u64),
        ("tuning.min_samples", 1u64, 1000u64),
        ("tuning.history_max", 10u64, 10_000u64),
        ("agente.voz_intervalo_s", 30u64, 86_400u64),
        ("agente.voz_cooldown_s", 0u64, 86_400u64),
        ("agente.voz_max_acciones_hora", 0u64, 10_000u64),
        ("agente.voz_lease_s", 60u64, 86_400u64),
        ("agente.voz_peer_ttl_s", 30u64, 86_400u64),
        ("conversations.import_min", 0u64, 1440u64),
        ("conversations.max_per_source", 1u64, 10_000u64),
    ] {
        if let Some(v) = get(&cfg, ruta_p).and_then(|v| v.as_u64()) {
            if v < min || v > max {
                return Err(format!("{ruta_p} out of range ({min}..{max}): {v}"));
            }
        }
    }
    Ok(())
}

// The knobs of the adjustments that the agent applies by itself.
//
// MEASURED (2026-12-04, the boss): "apply the improvement adjustments
// yourself instead of me doing it by hand".  Every knob here is read by
// `agent_ajustes`: the engine only changes what it can bound.
crate::seccion_knobs! {
    seccion_tuning, mod tuning {
        /// Whether the agent applies its own adjustments.
        auto_apply: bool = true;
        /// The minimum number of failures of a pattern to act.
        min_failures: u64 = 3, rango 1..=100;
        /// The step of the multiplicative adjustments (percent).
        step_pct: u64 = 25, rango 5..=100;
        /// The minimum minutes between two adjustments of the same knob.
        cooldown_min: u64 = 30, rango 0..=1440;
        /// The minutes a reverted knob is not touched again.
        veto_min: u64 = 240, rango 0..=10_080;
        /// The ceiling of the timeout of the provider (seconds).
        timeout_max_s: u64 = 180, rango 10..=600;
        /// The ceiling of the retries of the provider.
        retries_max: u64 = 5, rango 0..=10;
        /// Whether the engine rolls back a batch that made things worse.
        rollback_if_worse: bool = true;
        /// How much worse the failure rate has to get to roll back (percent).
        worse_margin_pct: u64 = 10, rango 1..=100;
        /// The window of failures that the engine looks at (minutes).
        window_min: u64 = 60, rango 5..=1440;
        /// The minimum number of finished tasks to evaluate a batch.
        min_samples: u64 = 5, rango 1..=1000;
        /// How many entries of the history are kept.
        history_max: u64 = 100, rango 10..=10_000;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_valores_de_fabrica_cubren_todas_las_secciones() {
        let d = por_defecto();
        for s in [
            "general",
            "seguridad",
            "instrumentacion_agy",
            "auto_update",
            "energia",
            "cuota",
            "agente",
            "delegacion",
            "auto_mejora",
            "proveedores",
            "cola",
            "conversations",
            "drive",
            "re",
            "tunel",
            "ui",
        ] {
            assert!(d.get(s).is_some(), "the section {s} is missing");
        }
    }

    #[test]
    fn fusionar_respeta_la_jerarquia() {
        let mut b = json!({"a": {"x": 1, "y": 2}});
        fusionar(&mut b, &json!({"a": {"y": 9, "z": 3}}));
        assert_eq!(b["a"]["x"], json!(1));
        assert_eq!(b["a"]["y"], json!(9));
        assert_eq!(b["a"]["z"], json!(3));
    }

    #[test]
    fn validar_rechaza_puertos_y_umbrales_malos() {
        assert!(validar(&json!({"general": {"puerto_cockpit": 80}})).is_err());
        assert!(validar(&json!({"energia": {"termico_aviso_c": 90}})).is_err());
        assert!(validar(&json!({"instrumentacion_agy": {"modo_so": "inventado"}})).is_err());
        assert!(validar(&json!({"cuota": {"umbral_ahorro_pct": 90}})).is_err());
        assert!(validar(&json!({"energia": {"termico_aviso_c": 40}})).is_ok());
    }

    #[test]
    fn los_umbrales_por_defecto_son_validos() {
        assert!(validar(&json!({})).is_ok());
    }

    #[test]
    fn la_fabrica_se_construye_una_sola_vez() {
        // MEASURED (2026-12-04): every read of a knob rebuilt the whole
        // factory; with thousands of knobs that is milliseconds per read.
        let _ = por_defecto();
        let antes = FABRICAS_CONSTRUIDAS.load(Ordering::Relaxed);
        for _ in 0..50 {
            let _ = u64_de("proveedores.timeout_s", 45);
            let _ = leer();
        }
        let despues = FABRICAS_CONSTRUIDAS.load(Ordering::Relaxed);
        assert_eq!(despues, antes, "the factory was rebuilt on a read");
        assert!(despues <= 1, "the factory is built once per process");
    }

    #[test]
    fn una_escritura_se_ve_en_la_siguiente_lectura() {
        let _ = escribir(&json!({"general": {"puerto_cockpit": 9191}}));
        assert_eq!(u64_de("general.puerto_cockpit", 0), 9191);
        // The file of the test is left as it was.
        let _ = escribir(&json!({"general": {"puerto_cockpit": 9090}}));
    }
}

// The factory values of the section `autorreparacion`.
//
// MEASURED (2026-12-04): the knobs of this section were read by the code and
// declared nowhere: now every one of them has its declaration, its type and its
// range.
crate::seccion_knobs! {
    seccion_autorreparacion, mod autorreparacion {
        /// Interval of the cycle of the self-repair, in minutes.
        ciclo_min: u64 = 10, rango 0..=10080;
        /// Cooldown of the self-repair after a restoration, in minutes.
        enfriamiento_min: u64 = 30, rango 0..=10080;
        /// Max restorations of the self-repair per hour.
        max_por_hora: u64 = 3, rango 0..=1000000;
        /// Interval of the cycle of the AGENTIC repair, in minutes.
        ///
        /// MEASURED (2026-12-05): the agentic layer asks the model and it
        /// costs more than the deterministic one, so its cycle is longer.
        agente_ciclo_min: u64 = 20, rango 0..=10080;
        /// How many cycles a symptom has to survive before the agent is asked.
        ///
        /// MEASURED (2026-12-05): the deterministic engine has its chance
        /// first; the agent only speaks when the known remedies failed.
        agente_escalada_veces: u64 = 2, rango 1..=1000;
        /// The model that answers the agent (empty = the local engine only).
        ///
        /// MEASURED (2026-12-05): with nothing configured the repair uses the
        /// local engine of the phone and, if it is down, it writes the
        /// evidence down for the lane instead of guessing.
        agente_modelo: str = "";
        /// The directory of the ledger of the agent (empty = the state dir).
        agente_directorio: str = "";
    }
}

// The factory values of the section `bus`.
//
// MEASURED (2026-12-04): the knobs of this section were read by the code and
// declared nowhere: now every one of them has its declaration, its type and its
// range.
crate::seccion_knobs! {
    seccion_bus, mod bus {
        /// Period of the cycle of the worker of the bus, in minutes.
        ciclo_min: u64 = 10, rango 0..=10080;
    }
}

// The factory values of the section `diagnostico`.
//
// MEASURED (2026-12-04): the knobs of this section were read by the code and
// declared nowhere: now every one of them has its declaration, its type and its
// range.
crate::seccion_knobs! {
    seccion_diagnostico, mod diagnostico {
        /// Period of the publication of the diagnostic state, in minutes.
        publicar_min: u64 = 30, rango 0..=10080;
    }
}

// The factory values of the section `telemetria`.
//
// MEASURED (2026-12-04): the knobs of this section were read by the code and
// declared nowhere: now every one of them has its declaration, its type and its
// range.
crate::seccion_knobs! {
    seccion_telemetria, mod telemetria {
        /// Period of the publication of the telemetry state, in minutes.
        publicar_min: u64 = 15, rango 0..=10080;
    }
}

// The knobs of the resurrected modules.
//
// MEASURED (2026-12-06): the 73 modules that the daemon declared and never
// used are now reachable (`modulos_vivos`). These knobs are what makes them
// SAFE to reach: the engine can switch them off, cap what they return, cap
// what they read and forbid the ones that write.
crate::seccion_knobs! {
    seccion_modulos_vivos, mod modulos_vivos {
        /// Master switch of the resurrected modules.
        habilitado: bool = true, por ambos;
        /// Maximum number of elements that a module returns in one answer.
        max_elementos: u64 = 200, rango 1..=10000, por ambos;
        /// Ceiling of the bytes of the input of a module.
        max_bytes_entrada: u64 = 1048576, rango 1024..=16777216, por ambos;
        /// Declared timeout of one operation of a module.
        timeout_ms: u64 = 2000, rango 100..=60000, por ambos;
        /// Whether the modules that WRITE may run (by default: NO).
        permitir_escrituras: bool = false, por ambos;
    }
}
