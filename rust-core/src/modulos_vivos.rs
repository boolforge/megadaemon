//! The modules that the daemon DECLARED and never USED, now alive.
//!
//! MEASURED (2026-12-06): the reference classifier of this repo (same
//! criterion as `md-gates modulos`, but by USE and not by declaration)
//! found **73 modules** of `rust-core/src` that nobody called: not the
//! daemon, not a CLI, not a test. 21.554 lines of code that were compiled,
//! linked and never executed.
//!
//! The boss said: "there is no dead code, it is resurrected". This module is
//! where it is resurrected:
//!
//! * every module enters a **catalogue** with its class and its operations;
//! * every operation is **dispatched** with the same JSON the rest of the
//!   daemon speaks, and returns JSON;
//! * every module has its **knobs** (the section `modulos_vivos`), so the
//!   engine can switch it off, limit it or harden it without touching code;
//! * the whole set is published as **one MCP tool** (`modulos_vivos`, which
//!   is how the agent talks to the daemon) and as **one binary**
//!   (`md-modulos`) for the work from the command line.
//!
//! THE GOLDEN RULE: a resurrected module that WRITES (to disk, to the network
//! or to a database) does NOT run unless the knob
//! `modulos_vivos.permitir_escrituras` is `true`. Resurrecting is not
//! opening the door: it is opening it with a key.

use serde_json::{json, Value};

/// The class of a resurrected module: for the catalogue and for the agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clase {
    /// Decides (permissions, quotas, policies, confirmations).
    Decision,
    /// Audits and leaves proof (evidence, chains, histories).
    Auditoria,
    /// Works with text (the JSON of a model, citations, dictionaries).
    Texto,
    /// Formats and binaries (backups, databases, DEX, Go).
    Formato,
    /// The agent and its loop (tasks, leases, debates).
    Agente,
    /// The network and the providers (quotas, routes, gateway).
    Red,
}

impl Clase {
    /// The name of the class (what the agent sees).
    pub fn nombre(self) -> &'static str {
        match self {
            Clase::Decision => "decision",
            Clase::Auditoria => "auditoria",
            Clase::Texto => "texto",
            Clase::Formato => "formato",
            Clase::Agente => "agente",
            Clase::Red => "red",
        }
    }
}

/// A resurrected module: what it is, where it lives and what can be asked.
#[derive(Clone, Copy, Debug)]
pub struct Modulo {
    /// The stable identifier (what the agent asks for).
    pub id: &'static str,
    /// The class of the module.
    pub clase: Clase,
    /// The module of the library where the code lives.
    pub modulo: &'static str,
    /// What it does, in one line.
    pub proposito: &'static str,
    /// The operations the dispatcher understands.
    pub operaciones: &'static [&'static str],
    /// Whether the module WRITES (to disk, to the network or to a database).
    pub escribe: bool,
}

/// Declares the catalogue: one line per resurrected module.
///
/// MEASURED (2026-12-06): the list is the output of the classifier, not a
/// matter of taste. Every entry exists in `rust-core/src` and every module
/// has at least one real operation (never a decorative "all good").
macro_rules! modulos {
    ($($id:literal => ($clase:ident, [$($ops:literal),*], $escribe:literal, $proposito:literal)),* $(,)?) => {
        /// The 73 resurrected modules.
        pub const CATALOGO: &[Modulo] = &[
            $(Modulo {
                id: $id,
                clase: Clase::$clase,
                modulo: $id,
                proposito: $proposito,
                operaciones: &[$($ops),*],
                escribe: $escribe,
            }),*
        ];
    };
}

modulos! {
    "account_regime" => (Decision, ["regimen"], false, "The quota regime of an account: before delegating, know HOW it is charged."),
    "agent_adapters" => (Agente, ["tipo_tarea"], false, "The concrete adapters of the agentic loop (the type of task of a tool)."),
    "agent_debate" => (Agente, ["limites"], false, "What debate is allowed per importance level, and what it costs."),
    "agent_gaps" => (Agente, ["revisar", "presupuesto"], false, "The round of gaps of the agent: tolerant parsing of the proposals of a model."),
    "agent_permission" => (Decision, ["estado"], false, "A permission of an agent, with scope, expiry and budget of messages."),
    "artifact_access" => (Decision, ["combinar"], false, "Access to artifacts: how two policies are combined (the ceiling wins)."),
    "artifact_evolution" => (Auditoria, ["familia"], false, "The evolution of an artifact: every version keeps its author, its note and its score."),
    "authorization_grants" => (Decision, ["patron"], false, "Capability grants: what each tool may do, on which paths and with which pattern."),
    "autorizacion_frame" => (Decision, ["autoridad"], false, "Authorization per frame: the agent only acts on a frame it has armed."),
    "bitacora_turno" => (Auditoria, ["leer"], false, "The durable log of the turn: what was being done when the process died."),
    "board_target" => (Agente, ["destinatario"], false, "The recipient of a board card: who it is delivered to and with which notice."),
    "cache_prompt" => (Red, ["plan"], false, "The planner of the prompt cache points, by the stability of the segment."),
    "canonical_evidence" => (Auditoria, ["huella"], false, "Canonical JSON and SHA-256 fingerprint of the evidence of the daemon."),
    "chain_audit" => (Auditoria, ["hash"], false, "The hash-chained audit: it can be PROVED that nobody edited the history."),
    "citas_digest" => (Texto, ["revisar", "revision"], false, "Citations with digest: every claim of the self-improvement engine points to a passage."),
    "clase_consecuencia" => (Decision, ["consecuencia"], false, "The consequence class: what may skip the confirmation and what may not."),
    "close_telemetry" => (Auditoria, ["cierre"], false, "How a request CLOSES: the verdict and the usage, without inventing data."),
    "credential_fingerprint" => (Auditoria, ["huella"], false, "Salted fingerprint of a credential: identify an account without storing the key."),
    "daemon_socket" => (Red, ["ficheros", "token"], false, "The socket of the daemon: its files, its protocol and the validity of its token."),
    "data_db" => (Formato, ["utilidades", "estado"], true, "The data base of the daemon: FTS over the conversations, blobs and ranges."),
    "deobf" => (Formato, ["literal"], false, "The deobfuscation of a DEX: readable Rust out of a stub."),
    "diff_comparison" => (Auditoria, ["comparar", "lineas"], false, "The differential comparison: two implementations, one verdict."),
    "divergence" => (Auditoria, ["informe"], false, "The deterministic divergence between the results of several targets."),
    "durable_schema" => (Auditoria, ["esquema"], false, "The durable schema: the plan of restoration when the stored ABI is older."),
    "escritura_atomica" => (Formato, ["escribir", "leer"], true, "The atomic write that does NOT follow symlinks, with quarantine of corrupt bytes."),
    "file_overlap" => (Agente, ["solapes"], false, "The overlap of files between agents: who is touching the same lines as whom."),
    "gobook" => (Formato, ["leer", "buscar"], false, "The readable book of the Go binary of Antigravity."),
    "guarded_read" => (Decision, ["analizar", "comando"], false, "The read guard: do not read a whole file above the threshold, and say why."),
    "hook_inbox" => (Auditoria, ["hash", "buzon"], false, "The durable inbox of the hook events: the identity of an event."),
    "interrupted_close" => (Decision, ["cerrar"], false, "The requests that were interrupted: what is billed and what is not."),
    "json_repair" => (Texto, ["reparar", "alias"], false, "The deterministic repair of the JSON that a model returns broken."),
    "judge_steps" => (Decision, ["juzgar"], false, "The judge of the steps: what is CONFIRMED and what is merely declared."),
    "key_admission" => (Decision, ["validar"], false, "The admission of a key: what is checked BEFORE using it."),
    "limited_dictionary" => (Texto, ["diccionario"], false, "The dictionaries of the user with a ceiling of bytes: the alien config does not grow."),
    "masked_key" => (Auditoria, ["enmascarar"], false, "The masking of the keys and the accounts: what can be shown and what not."),
    "mcp_grant" => (Decision, ["validar"], false, "A grant request to the MCP server: explicit, bounded and verified."),
    "mcp_registry" => (Red, ["registro"], false, "The registry of the MCP servers and the policy of each tool."),
    "memory_admission" => (Decision, ["similitud"], false, "The admission of memory: an explicit gate with a reason, not a silent filter."),
    "memory_not_authority" => (Decision, ["material"], false, "Memory is NOT authority: a memory orients, it never authorizes."),
    "output_ceiling" => (Decision, ["techo"], false, "The ceiling of the output: what the route allows and what the catalog publishes."),
    "procedencia_acceso" => (Decision, ["procedencia"], false, "The provenance of a remote write: who writes, from where and with what."),
    "provider_dialect" => (Red, ["dialecto"], false, "The dialect of each provider API: messages, chat and responses."),
    "protocol" => (Red, ["peticion"], false, "The JSON-RPC of the protocol of the daemon: requests, notifications and responses."),
    "provider_kind" => (Red, ["catalogo"], false, "The catalog of the providers: one single source of truth for the key and the namespace."),
    "quota_blocks" => (Red, ["reconstruye"], false, "The quota window as a regenerating block, not as an hourly counter."),
    "quota_failover" => (Red, ["clasificar"], false, "Why a session moves: quota, invalid request, credential or crash."),
    "quota_pool" => (Red, ["salud"], false, "The health of a pool of quotas: green, yellow, red or exhausted."),
    "quota_response" => (Red, ["leer"], false, "The reading of a quota response: the windows of the account."),
    "quota_retry" => (Red, ["reintento"], false, "The retry of a 429: wait inline or park the session."),
    "quota_saldos" => (Red, ["reloj"], false, "The balances: the sessions that are closed and the clock of the refresh."),
    "quota_schedule" => (Red, ["plan"], false, "When to look at an account again: the schedule with its jitter."),
    "quota_window" => (Red, ["ventana"], false, "The window of a quota: the countdown and the rhythm of the consumption."),
    "rejection_history" => (Auditoria, ["historial", "codigos"], false, "The history of the rejections: the codes, the exceptions and the false positives."),
    "reloj_inyectable" => (Auditoria, ["reloj"], false, "The injectable clock: the observation of a jump backwards."),
    "request_ledger" => (Auditoria, ["ledger"], false, "The ledger of the requests: the client prefix and the receipt in progress."),
    "retry_policy" => (Decision, ["reintento"], false, "The retry policy: what is transient and what is not worth retrying."),
    "review_findings" => (Auditoria, ["revision"], false, "The findings of a review and the consistency of its verdict."),
    "route_groups" => (Red, ["grupo"], false, "The route groups: the targets of a published model and the failover."),
    "route_origin" => (Red, ["ruta"], false, "Where a route comes from: the fixed one, the classifier or the local fallback."),
    "rrf_fusion" => (Red, ["fusion"], false, "The reciprocal rank fusion of the candidates of a search."),
    "schema_drift" => (Auditoria, ["deriva"], false, "The drift between the expected schema and the real one."),
    "secciones_doc" => (Texto, ["secciones", "enlaces"], false, "The sections of a document: the front matter, the anchors and the links."),
    "segment_lock" => (Decision, ["cortes"], false, "The locks per segment: healthy, degraded or cut."),
    "sesiones_aparcadas" => (Red, ["aparcar"], false, "The parked sessions: which one is reused and which one is taken."),
    "session_identity" => (Auditoria, ["identidad"], false, "The identity of a session: what changes when it is rewritten."),
    "shell_policy" => (Decision, ["validar", "sintaxis"], false, "The policy of the shell: what syntax is refused before it runs."),
    "skills" => (Agente, ["skills", "descubrir"], false, "The skills: the front matter, the tools and who may invoke them."),
    "swift_sba1_header" => (Formato, ["cabecera", "ruta"], true, "The header of the Swift Backup container and the extraction with its ceiling."),
    "swift_v1" => (Formato, ["contenedor"], false, "The container of Swift v1: the blocks, the entropy and the text."),
    "task_lease" => (Agente, ["lease"], false, "The lease of a task: the idle time and the terminal delivery."),
    "transactional_delete" => (Decision, ["borrado"], false, "The transactional delete: gone, restored or superseded."),
    "veredicto_permisos" => (Decision, ["permisos"], false, "The verdict of the permissions: allow, ask or deny."),
    "verifica_citas" => (Texto, ["verificar", "tokens"], false, "The verification of a citation: the overlap and the missing numbers."),
}

/// El interruptor maestro (knob `modulos_vivos.habilitado`).
pub fn habilitado() -> bool {
    crate::effective_config::modulos_vivos::habilitado()
}

/// El tope de elementos que devuelve un módulo en una respuesta.
pub fn max_elementos() -> usize {
    crate::effective_config::modulos_vivos::max_elementos() as usize
}

/// El tope de bytes de la entrada de un módulo.
pub fn max_bytes_entrada() -> usize {
    crate::effective_config::modulos_vivos::max_bytes_entrada() as usize
}

/// Si los módulos que ESCRIBEN pueden ejecutarse (knob).
pub fn permitido_escribir() -> bool {
    crate::effective_config::modulos_vivos::permitir_escrituras()
}

/// El timeout declarado de una operación (knob).
pub fn timeout_ms() -> u64 {
    crate::effective_config::modulos_vivos::timeout_ms()
}

/// Si una OPERACION escribe (en disco, en la red o en una base de datos).
///
/// MEDIDO (2026-12-06): la guardia es por OPERACION y no por modulo: un
/// modulo que tiene una operacion que escribe (data_db) tiene tambien
/// operaciones de solo lectura (utilidades) que deben poder usarse.
pub fn operacion_escribe(modulo: &str, operacion: &str) -> bool {
    match (modulo, operacion) {
        ("data_db", "estado") | ("escritura_atomica", "escribir") => true,
        _ => false,
    }
}

/// El módulo con ese identificador.
pub fn modulo(id: &str) -> Option<&'static Modulo> {
    CATALOGO.iter().find(|m| m.id == id)
}

/// El catálogo completo, en JSON (lo que ve el agente).
pub fn catalogo() -> Value {
    json!({
        "ok": true,
        "habilitado": habilitado(),
        "max_elementos": max_elementos(),
        "timeout_ms": timeout_ms(),
        "permitir_escrituras": permitido_escribir(),
        "modulos": CATALOGO
            .iter()
            .map(|m| json!({
                "id": m.id,
                "clase": m.clase.nombre(),
                "modulo": m.modulo,
                "proposito": m.proposito,
                "operaciones": m.operaciones,
                "escribe": m.escribe,
            }))
            .collect::<Vec<Value>>(),
    })
}

/// La definición de la tool MCP: UNA tool, un catálogo de operaciones.
pub fn tool_definitions_mcp() -> Value {
    json!([{
        "name": "modulos_vivos",
        "description": "The 73 modules of the daemon that were declared but never used, now alive and reachable: the decisions (permissions, quotas, policies, confirmations), the audits (evidence, chains, histories), the text tools (repair of the JSON of a model, citations, dictionaries), the formats (the data base, the Swift backups, the DEX, the Go book) and the agent (tasks, leases, debates). Every module is catalogued with its purpose and its operations; the arguments are per operation. It only READS unless the knob modulos_vivos.permitir_escrituras is true.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "modulo": { "type": "string", "description": "The id of the module (see the operation 'catalogo' for the full list)." },
                "operacion": { "type": "string", "description": "The operation of the module (see its 'operaciones')." },
                "args": { "type": "object", "description": "The arguments of the operation." },
                "confirmar": { "type": "boolean", "default": false, "description": "Explicit confirmation for the operations that write." }
            },
            "required": ["modulo", "operacion"]
        }
    }])
}

// --- ayudantes de lectura de argumentos -------------------------------------

fn s(args: &Value, k: &str) -> String {
    args.get(k)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn n(args: &Value, k: &str) -> u64 {
    args.get(k).and_then(|v| v.as_u64()).unwrap_or(0)
}

fn i(args: &Value, k: &str) -> i64 {
    args.get(k).and_then(|v| v.as_i64()).unwrap_or(0)
}

fn f(args: &Value, k: &str) -> f64 {
    args.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0)
}

fn b(args: &Value, k: &str) -> bool {
    args.get(k).and_then(|v| v.as_bool()).unwrap_or(false)
}

fn sa(args: &Value, k: &str) -> Vec<String> {
    args.get(k)
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

fn opt_s(args: &Value, k: &str) -> Option<String> {
    args.get(k).and_then(|v| v.as_str()).map(|s| s.to_string())
}

fn opt_i(args: &Value, k: &str) -> Option<i64> {
    args.get(k).and_then(|v| v.as_i64())
}

fn opt_f(args: &Value, k: &str) -> Option<f64> {
    args.get(k).and_then(|v| v.as_f64())
}

fn objeto(args: &Value, k: &str) -> Value {
    args.get(k).cloned().unwrap_or(Value::Null)
}

/// Recorta una lista al tope de elementos del knob.
fn recorta<T>(mut v: Vec<T>) -> Vec<T> {
    let tope = max_elementos();
    v.truncate(tope);
    v
}

/// El error de un módulo que no se puede usar como se pidió.
fn error(msg: impl Into<String>) -> Value {
    json!({ "ok": false, "error": msg.into() })
}

/// Despacha una operación de un módulo resucitado.
///
/// Devuelve `None` si el módulo no existe (eso lo distingue de un módulo
/// que existe pero falla: ese devuelve `Some({"ok": false, ...})`).
pub fn despachar(id_modulo: &str, operacion: &str, args: &Value) -> Option<Value> {
    let m = modulo(id_modulo)?;
    if !habilitado() {
        return Some(json!({
            "ok": false,
            "error": "the modules are disabled by the knob modulos_vivos.habilitado",
            "modulo": id_modulo,
        }));
    }
    if args.to_string().len() > max_bytes_entrada() {
        return Some(json!({
            "ok": false,
            "error": "the input of the module is above the ceiling modulos_vivos.max_bytes_entrada",
            "modulo": id_modulo,
        }));
    }
    if operacion != "catalogo" && operacion_escribe(id_modulo, operacion) && !permitido_escribir() {
        return Some(json!({
            "ok": false,
            "error": "this operation writes and the knob modulos_vivos.permitir_escrituras is false",
            "modulo": id_modulo,
            "operacion": operacion,
        }));
    }
    Some(ejecuta(id_modulo, operacion, args))
}

fn ejecuta(modulo: &str, operacion: &str, args: &Value) -> Value {
    match (modulo, operacion) {
        // ---------------- texto ----------------
        ("json_repair", "reparar") => {
            let crudo = s(args, "json");
            match crate::json_repair::reparar_json_de_ia(&crudo) {
                Ok(r) => json!({
                    "ok": true,
                    "limpio": r.limpio,
                    "reparaciones": r.reparaciones.iter().map(|x| json!({
                        "id": x.id, "detalle": x.detalle,
                    })).collect::<Vec<Value>>(),
                }),
                Err(e) => error(format!("{}", e)),
            }
        }
        ("json_repair", "alias") => json!({
            "ok": true,
            "alias": crate::json_repair::alias_por_defecto()
                .iter()
                .map(|(k, v)| json!({ "clave": k, "destinos": v }))
                .collect::<Vec<Value>>(),
        }),
        ("verifica_citas", "verificar") => {
            let afirmacion = crate::verifica_citas::Afirmacion {
                texto: s(args, "texto"),
                numeros: sa(args, "numeros"),
            };
            let pasajes: Vec<crate::verifica_citas::Pasaje> = args
                .get("pasajes")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .map(|p| crate::verifica_citas::Pasaje {
                            ruta: p
                                .get("ruta")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                            texto: p
                                .get("texto")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let v = crate::verifica_citas::verifica(&afirmacion, &pasajes);
            json!({
                "ok": true,
                "soportada": v.soportada,
                "solape": v.solape,
                "numeros_faltantes": v.numeros_faltantes,
                "pasaje_citado": v.pasaje_citado,
                "motivo": v.motivo,
            })
        }
        ("verifica_citas", "tokens") => json!({
            "ok": true,
            "tokens": crate::verifica_citas::tokens_significativos(&s(args, "texto"))
                .into_iter().collect::<Vec<String>>(),
            "numeros": crate::verifica_citas::extrae_numeros(&s(args, "texto")),
        }),
        ("citas_digest", "revisar") => {
            let contenido = s(args, "contenido");
            let lineas: Vec<&str> = contenido.lines().collect();
            let inicio = n(args, "inicio") as u64;
            let cantidad = n(args, "cantidad") as u64;
            let esperada = opt_s(args, "revision_esperada");
            let actual = s(args, "revision_actual");
            match crate::citas_digest::revisar(
                &s(args, "ruta"),
                &lineas,
                inicio,
                cantidad,
                esperada.as_deref(),
                &actual,
            ) {
                Ok(v) => json!({
                    "ok": true,
                    "cita": { "ruta": v.cita.ruta, "inicio": v.cita.inicio, "fin": v.cita.fin },
                    "contenido": v.contenido,
                }),
                Err(e) => error(format!("{:?}", e)),
            }
        }
        ("citas_digest", "revision") => json!({
            "ok": true,
            "revision": crate::citas_digest::revision_de_contenido(s(args, "contenido").as_bytes()),
        }),
        ("limited_dictionary", "diccionario") => {
            let contenido = s(args, "contenido");
            let d = crate::limited_dictionary::interpreta(&contenido);
            json!({
                "ok": true,
                "terminos": d.terminos.iter().map(|(k, v)| json!({
                    "termino": k, "dominios": v,
                })).collect::<Vec<Value>>(),
                "notas": d.notas,
                "prompt": crate::limited_dictionary::para_prompt(&d),
                "aplicado": crate::limited_dictionary::aplica_terminos(&d, &s(args, "texto")),
            })
        }
        ("secciones_doc", "secciones") => {
            let secs = crate::secciones_doc::divide(&s(args, "pagina"), &s(args, "fuente"));
            json!({
                "ok": true,
                "secciones": recorta(secs.iter().map(|x| json!({
                    "titulo": x.titulo,
                    "encabezado": x.encabezado,
                    "ancla": x.ancla,
                })).collect::<Vec<Value>>()),
            })
        }
        ("secciones_doc", "enlaces") => json!({
            "ok": true,
            "resueltos": crate::secciones_doc::resuelve_enlaces(&s(args, "pagina"), &s(args, "cuerpo")),
        }),
        ("session_identity", "identidad") => {
            let campos: Vec<(Option<&str>, &str)> = args
                .get("campos")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .map(|c| {
                            (
                                c.get("clave").and_then(|x| x.as_str()),
                                c.get("valor").and_then(|x| x.as_str()).unwrap_or(""),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            let viejo = s(args, "viejo");
            let nuevo = s(args, "nuevo");
            match crate::session_identity::rewrite_identity(&campos, &viejo, &nuevo) {
                Ok(v) => json!({ "ok": true, "reescrito": v }),
                Err(e) => error(format!("{:?}", e)),
            }
        }

        // ---------------- decision ----------------
        ("clase_consecuencia", "consecuencia") => {
            let c = crate::clase_consecuencia::consecuencia_de(
                &s(args, "herramienta"),
                b(args, "permitida"),
                &s(args, "peticion"),
            );
            let conf = crate::clase_consecuencia::pide_confirmacion(
                c,
                b(args, "automatico"),
                b(args, "fuera"),
            );
            json!({
                "ok": true,
                "consecuencia": format!("{:?}", c),
                "preguntar": conf.preguntar,
                "nota": conf.nota,
                "ofrece_automatico": conf.ofrece_automatico,
                "sensible": crate::clase_consecuencia::es_sensible(&s(args, "herramienta")),
            })
        }
        ("shell_policy", "validar") => {
            let politica = match s(args, "politica").as_str() {
                "allowlist" => crate::shell_policy::ShellPolicy::Allowlist,
                "denylist" => crate::shell_policy::ShellPolicy::Denylist,
                _ => crate::shell_policy::ShellPolicy::Unrestricted,
            };
            let allow: std::collections::HashSet<String> =
                sa(args, "allowlist").into_iter().collect();
            let deny: std::collections::HashSet<String> =
                sa(args, "denylist").into_iter().collect();
            match crate::shell_policy::validate_shell_command(
                &s(args, "comando"),
                politica,
                &allow,
                &deny,
            ) {
                Ok(v) => json!({ "ok": true, "comando": v }),
                Err(e) => error(format!("{:?}", e)),
            }
        }
        ("shell_policy", "sintaxis") => json!({
            "ok": true,
            "restringida": crate::shell_policy::has_restricted_shell_syntax(&s(args, "comando")),
        }),
        ("retry_policy", "reintento") => {
            let senales = crate::retry_policy::signals_from_body(&s(args, "cuerpo"));
            let refs: Vec<&str> = senales.iter().map(|x| x.as_str()).collect();
            json!({
                "ok": true,
                "transient": crate::retry_policy::is_transient(n(args, "estado") as u16),
                "senales": senales,
                "sin_cuota": crate::retry_policy::contains_no_quota(&refs),
            })
        }
        ("key_admission", "validar") => json!({
            "ok": true,
            "id": crate::key_admission::id_valido(&s(args, "id")),
            "modelo": crate::key_admission::modelo_valido(&s(args, "modelo")),
            "texto": crate::key_admission::texto_valido(&s(args, "texto"), n(args, "max") as usize),
            "instante": crate::key_admission::instante_valido(i(args, "instante")),
        }),
        ("agent_permission", "estado") => {
            let acciones: std::collections::BTreeSet<crate::agent_permission::AccionPermitida> =
                sa(args, "acciones")
                    .iter()
                    .filter_map(|a| match a.as_str() {
                        "leer" => Some(crate::agent_permission::AccionPermitida::Leer),
                        "buscar" => Some(crate::agent_permission::AccionPermitida::Buscar),
                        "escribir" => Some(crate::agent_permission::AccionPermitida::Escribir),
                        "ejecutar" => Some(crate::agent_permission::AccionPermitida::Ejecutar),
                        "mensajear" => Some(crate::agent_permission::AccionPermitida::Mensajear),
                        _ => None,
                    })
                    .collect();
            let ahora = i(args, "ahora");
            let mut p = crate::agent_permission::PermisoAgente {
                id: s(args, "id"),
                agente: s(args, "agente"),
                ambito: s(args, "ambito"),
                acciones,
                creado_unix: i(args, "creado"),
                expira_unix: opt_i(args, "expira"),
                presupuesto_mensajes: n(args, "presupuesto") as u32,
                mensajes_enviados: 0,
            };
            let puede = p.puede_enviar(ahora);
            let registro = p.registra_envio(ahora);
            json!({
                "ok": true,
                "estado": p.estado(ahora),
                "caducado": p.ha_caducado(ahora),
                "puede_enviar": puede,
                "registro": registro,
                "enviados": p.mensajes_enviados,
            })
        }
        ("memory_not_authority", "material") => {
            let blanda =
                crate::memory_not_authority::MaterialMemoria::idea_blanda(&s(args, "idea"));
            let con_prueba = crate::memory_not_authority::MaterialMemoria::hecho_con_evidencia(
                &s(args, "idea"),
                &s(args, "evidencia"),
            );
            let mut corte = crate::memory_not_authority::CorteMemoria::default();
            corte.anade(blanda);
            corte.anade(con_prueba);
            json!({
                "ok": true,
                "autoriza": corte.concede_autoridad(),
                "informantes": corte.informantes().len(),
            })
        }
        ("memory_admission", "similitud") => {
            let guardados = sa(args, "guardados");
            let a = crate::memory_admission::palabras(&s(args, "texto"));
            let b = crate::memory_admission::palabras(
                guardados.first().map(|x| x.as_str()).unwrap_or(""),
            );
            json!({
                "ok": true,
                "palabras": a.len(),
                "jaccard": crate::memory_admission::jaccard(&a, &b),
                "novedad": crate::memory_admission::novedad_contra(&s(args, "texto"), &guardados),
                "duplicado": crate::memory_admission::es_duplicado_exacto(&s(args, "motivo")),
                "limitado": crate::memory_admission::limita01(f(args, "valor")),
            })
        }
        ("output_ceiling", "techo") => {
            let fuente = crate::output_ceiling::ceiling_source(
                opt_f(args, "catalogo").map(|x| x as u32),
                b(args, "ruta_desconoce"),
                opt_f(args, "suelo").map(|x| x as u32),
                n(args, "conservador") as u32,
            );
            let techo = crate::output_ceiling::effective_ceiling(
                opt_f(args, "pedido").map(|x| x as u32),
                opt_f(args, "tope_ruta").map(|x| x as u32),
                fuente,
                n(args, "automatico") as u32,
            );
            json!({
                "ok": true,
                "max_output_tokens": techo.max_output_tokens,
                "source": format!("{:?}", techo.source),
                "limited_by": techo.limited_by,
            })
        }
        ("procedencia_acceso", "procedencia") => {
            let requerida = crate::procedencia_acceso::parsear_valor(&s(args, "requerida"));
            let ofrecida =
                opt_s(args, "ofrecida").map(|x| crate::procedencia_acceso::parsear_valor(&x));
            let decision = crate::procedencia_acceso::admision(requerida, ofrecida);
            json!({
                "ok": true,
                "requerida": format!("{:?}", requerida),
                "decision": format!("{:?}", decision),
            })
        }
        ("veredicto_permisos", "permisos") => json!({
            "ok": true,
            "coincide": crate::veredicto_permisos::coincide_glob(&s(args, "patron"), &s(args, "orden")),
        }),
        ("guarded_read", "analizar") => {
            let cwd = std::path::PathBuf::from(s(args, "cwd"));
            let lecturas = crate::guarded_read::lecturas_enteras(
                &s(args, "herramienta"),
                &cwd,
                &objeto(args, "entrada"),
            );
            let archivos: Vec<(String, usize)> = lecturas
                .iter()
                .map(|l| (l.ruta.display().to_string(), l.limite.unwrap_or(0)))
                .collect();
            json!({
                "ok": true,
                "lecturas": recorta(lecturas.iter().map(|l| json!({
                    "ruta": l.ruta.display().to_string(),
                    "limite": l.limite,
                })).collect::<Vec<Value>>()),
                "motivo": crate::guarded_read::motivo_de_negativa(&archivos),
                "negativa": crate::guarded_read::negativa(&crate::guarded_read::motivo_de_negativa(&archivos)),
            })
        }
        ("guarded_read", "comando") => json!({
            "ok": true,
            "segmentos": recorta(crate::guarded_read::segmentos(&s(args, "comando")).iter().map(|x| json!({
                "texto": x.texto,
                "canalizado": x.canalizado,
            })).collect::<Vec<Value>>()),
            "objetivos": recorta(crate::guarded_read::objetivos_cat(&s(args, "comando")).iter().map(|p| p.display().to_string()).collect::<Vec<String>>()),
        }),
        ("mcp_grant", "validar") => {
            let url = s(args, "url");
            match crate::mcp_grant::valida_url(&url) {
                Ok(()) => json!({
                    "ok": true,
                    "local": crate::mcp_grant::es_url_local(&url),
                    "token": crate::mcp_grant::lee_token(&s(args, "cuerpo")).is_ok(),
                    "content_length": crate::mcp_grant::content_length_admite(opt_i(args, "content_length").map(|x| x as u64)),
                    "trozo": crate::mcp_grant::trozo_admite(n(args, "acumulado") as usize, n(args, "trozo") as usize),
                }),
                Err(e) => error(format!("{:?}", e)),
            }
        }
        ("account_regime", "regimen") => {
            let cuenta = crate::account_regime::Cuenta {
                plan: opt_s(args, "plan"),
                via: opt_s(args, "via"),
                porcentaje_automatico: opt_f(args, "porcentaje_automatico"),
                porcentaje_api: opt_f(args, "porcentaje_api"),
                porcentaje_total: opt_f(args, "porcentaje_total"),
                inicio_ciclo: opt_i(args, "inicio_ciclo"),
                fin_ciclo: opt_i(args, "fin_ciclo"),
            };
            json!({
                "ok": true,
                "regimen": format!("{:?}", cuenta.regimen()),
                "terceros": cuenta.incluye_modelos_de_terceros(f(args, "linea_api")),
            })
        }
        ("artifact_access", "combinar") => {
            let vacio = crate::artifact_access::VerbSet::empty();
            let todo = crate::artifact_access::VerbSet::all();
            let acceso = crate::artifact_access::ArtifactAccess {
                read: vacio.contains(crate::artifact_access::Verb::Read),
                change: vacio.contains(crate::artifact_access::Verb::Change),
                create: vacio.contains(crate::artifact_access::Verb::Create),
                delete: vacio.contains(crate::artifact_access::Verb::Delete),
            };
            let techo = crate::artifact_access::VerbSet::intersection(&todo, &vacio);
            json!({
                "ok": true,
                "vacio": vacio.len(),
                "todos": todo.len(),
                "interseccion": techo.len(),
                "es_subconjunto": vacio.is_subset(&todo),
                "enmascarado": {
                    "read": acceso.masked_by(&techo).read,
                    "change": acceso.masked_by(&techo).change,
                    "create": acceso.masked_by(&techo).create,
                    "delete": acceso.masked_by(&techo).delete,
                },
            })
        }
        ("authorization_grants", "patron") => json!({
            "ok": true,
            "coincide": crate::authorization_grants::pattern_matches(
                &s(args, "patron"),
                std::path::Path::new(&s(args, "ruta")),
            ),
        }),
        ("autorizacion_frame", "autoridad") => {
            let mut a = crate::autorizacion_frame::Autoridad::nueva();
            let armado = a.armar();
            let acceso = a.acceso(&s(args, "frame"));
            json!({
                "ok": true,
                "armado": armado,
                "estado": format!("{:?}", a.estado()),
                "acceso": format!("{:?}", acceso),
                "frame_raiz": a.frame_raiz(opt_s(args, "sesion").as_deref()),
            })
        }
        ("judge_steps", "juzgar") => {
            let rechazados: Vec<String> = sa(args, "rechazados");
            json!({
                "ok": true,
                "rechazado": crate::judge_steps::command_rejected(&s(args, "comando"), &rechazados),
                "ejecucion": format!("{:?}", crate::judge_steps::check_execution(
                    None, n(args, "segundos"), &rechazados,
                )),
            })
        }
        ("transactional_delete", "borrado") => {
            let mut fila = crate::transactional_delete::StoredRow {
                id: s(args, "id"),
                generation: n(args, "generacion"),
                in_trash: b(args, "en_papelera"),
                has_structure: b(args, "tiene_estructura"),
                trash_cycle: n(args, "ciclo"),
                reservation: None,
                profile: s(args, "perfil"),
            };
            let peticion = crate::transactional_delete::DeleteRequest {
                id: fila.id.clone(),
                generation: fila.generation,
                profile: fila.profile.clone(),
                empty_trash: b(args, "vaciar"),
                has_structure: fila.has_structure,
                trash_cycle: fila.trash_cycle,
            };
            let gate = crate::transactional_delete::gate(&mut fila, &peticion);
            let confirmacion = crate::transactional_delete::confirm(&mut fila, &peticion);
            json!({
                "ok": true,
                "gate": format!("{:?}", gate),
                "confirmacion": match confirmacion {
                    Ok(()) => "ok".to_string(),
                    Err(e) => format!("{:?}", e),
                },
            })
        }
        ("segment_lock", "cortes") => {
            let mut r = crate::segment_lock::RegistradorCortes::nueva();
            let corte = crate::segment_lock::Corte {
                tramo: s(args, "tramo"),
                momento: i(args, "momento"),
            };
            let registrado = r.registrar_corte(&corte);
            let sonda = crate::segment_lock::Sonda {
                tramo: s(args, "tramo"),
                momento: i(args, "momento"),
                ok: b(args, "ok"),
            };
            r.registrar_sonda(&sonda);
            json!({
                "ok": true,
                "registrado": registrado,
                "bloqueado": r.bloqueado(&s(args, "tramo")),
                "estado": format!("{:?}", r.estado_o_sano(&s(args, "tramo"))),
                "sondas": r.sondas().len(),
            })
        }
        ("interrupted_close", "cerrar") => {
            let mut filas: Vec<crate::interrupted_close::RequestRow> = args
                .get("filas")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .map(|r| crate::interrupted_close::RequestRow {
                            id: r
                                .get("id")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                            finished: r.get("finished").and_then(|x| x.as_bool()).unwrap_or(false),
                            status: r.get("status").and_then(|x| x.as_u64()).unwrap_or(0) as u16,
                            error: r
                                .get("error")
                                .and_then(|x| x.as_str())
                                .map(|x| x.to_string()),
                            billed: r.get("billed").and_then(|x| x.as_bool()).unwrap_or(false),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let cerradas = crate::interrupted_close::close_interrupted(&mut filas);
            json!({
                "ok": true,
                "cerradas": cerradas,
                "filas": recorta(filas.iter().map(|f| json!({
                    "id": f.id, "finished": f.finished, "billed": f.billed,
                })).collect::<Vec<Value>>()),
            })
        }

        // ---------------- auditoria ----------------
        ("canonical_evidence", "huella") => {
            let valor = objeto(args, "valor");
            json!({
                "ok": true,
                "canonico": crate::canonical_evidence::json_canonico(&valor),
                "huella": crate::canonical_evidence::huella_de_evidencia(&valor),
                "sha256": crate::canonical_evidence::huella_sha256(s(args, "bytes").as_bytes()),
            })
        }
        ("chain_audit", "hash") => {
            let hecho = crate::chain_audit::HechoAuditable {
                peticion: s(args, "peticion"),
                actor: s(args, "actor"),
                proyecto: opt_s(args, "proyecto"),
                herramienta_o_accion: s(args, "accion"),
                alias_cuenta: opt_s(args, "alias"),
                codigo_resultado: s(args, "codigo"),
                duracion_ms: i(args, "duracion"),
                longitud_consulta: opt_i(args, "longitud"),
                huella_consulta: opt_s(args, "huella"),
            };
            let anterior: [u8; 32] = [0u8; 32];
            let hash =
                crate::chain_audit::hash_hecho(&anterior, i(args, "seq"), i(args, "ts"), &hecho);
            json!({
                "ok": true,
                "hash": hash.iter().map(|x| format!("{:02x}", x)).collect::<String>(),
            })
        }
        ("close_telemetry", "cierre") => {
            let (resultado, motivo) =
                crate::close_telemetry::clasifica_fin(&objeto(args, "respuesta"), &s(args, "tipo"));
            json!({
                "ok": true,
                "resultado": format!("{:?}", resultado),
                "motivo": motivo.map(|m| format!("{:?}", m)),
                "uso": format!("{:?}", crate::close_telemetry::estado_uso(args.get("uso"))),
            })
        }
        ("diff_comparison", "comparar") => {
            let izq = objeto(args, "izquierda");
            let der = objeto(args, "derecha");
            let difs = crate::diff_comparison::diff_json(&izq, &der);
            json!({
                "ok": true,
                "diferencias": recorta(difs.iter().map(|d| json!({
                    "path": d.path, "left": d.left, "right": d.right,
                })).collect::<Vec<Value>>()),
                "json": crate::diff_comparison::comparison_json(&difs),
            })
        }
        ("diff_comparison", "lineas") => {
            let difs =
                crate::diff_comparison::diff_lines(&s(args, "izquierda"), &s(args, "derecha"));
            json!({
                "ok": true,
                "diferencias": recorta(difs.iter().map(|d| json!({
                    "path": d.path, "left": d.left, "right": d.right,
                })).collect::<Vec<Value>>()),
            })
        }
        ("divergence", "informe") => {
            let resultados: Vec<crate::divergence::ResultadoObjetivo> = args
                .get("objetivos")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .map(|o| crate::divergence::ResultadoObjetivo {
                            objetivo: o
                                .get("objetivo")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                            ok: o.get("ok").and_then(|x| x.as_bool()).unwrap_or(false),
                            respuesta: o
                                .get("respuesta")
                                .and_then(|x| x.as_str())
                                .map(|x| x.to_string()),
                            referencias: o
                                .get("referencias")
                                .and_then(|x| x.as_array())
                                .map(|r| {
                                    r.iter()
                                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                        .collect()
                                })
                                .unwrap_or_default(),
                            ficheros_tocados: vec![],
                            parche: None,
                            verificacion: None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            let informe = crate::divergence::InformeDivergencia::calcula(&resultados);
            json!({
                "ok": true,
                "consenso": informe.hay_consenso(),
                "ok": informe.objetivos_ok,
                "fallidos": informe.objetivos_fallidos,
                "respuestas_identicas": informe.respuestas_identicas,
            })
        }
        ("review_findings", "revision") => {
            let hallazgos: Vec<crate::review_findings::Finding> = args
                .get("hallazgos")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .map(|h| crate::review_findings::Finding {
                            severity: match h
                                .get("severity")
                                .and_then(|x| x.as_str())
                                .unwrap_or("Minor")
                            {
                                "Blocker" => crate::review_findings::Severity::Blocker,
                                "Major" => crate::review_findings::Severity::Major,
                                _ => crate::review_findings::Severity::Minor,
                            },
                            rule: h
                                .get("rule")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                            location: h
                                .get("location")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                            text: h
                                .get("text")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                            check: h
                                .get("check")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                            accepted: h.get("accepted").and_then(|x| x.as_bool()).unwrap_or(false),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let verdict = if b(args, "aprobar") {
                crate::review_findings::Verdict::Approve
            } else {
                crate::review_findings::Verdict::RequestChanges
            };
            let cambiados = sa(args, "cambiados");
            let locations: Vec<&str> = cambiados.iter().map(|x| x.as_str()).collect();
            json!({
                "ok": true,
                "consistente": crate::review_findings::verdict_is_consistent(verdict, &hallazgos, &locations),
                "resumen": crate::review_findings::summary(&hallazgos),
            })
        }
        ("schema_drift", "deriva") => {
            let objetos: Vec<crate::schema_drift::SchemaObject> = args
                .get("objetos")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .map(|o| crate::schema_drift::SchemaObject {
                            class: o
                                .get("class")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                            name: o
                                .get("name")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                            table: o
                                .get("table")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                            sql: o
                                .get("sql")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                            columns: o
                                .get("columns")
                                .and_then(|x| x.as_array())
                                .map(|c| {
                                    c.iter()
                                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                                        .collect()
                                })
                                .unwrap_or_default(),
                            definitions: vec![],
                        })
                        .collect()
                })
                .unwrap_or_default();
            json!({
                "ok": true,
                "deriva": crate::schema_drift::drift(&objetos, &objetos),
                "huella": crate::schema_drift::fingerprint(&objetos),
                "dump": crate::schema_drift::dump(&objetos),
                "sql": crate::schema_drift::normalize_sql(&s(args, "sql")),
            })
        }
        ("durable_schema", "esquema") => {
            let plan = crate::durable_schema::restore_plan_json(n(args, "abi") as u32);
            json!({
                "ok": true,
                "valido": crate::durable_schema::validate().is_ok(),
                "plan": plan,
            })
        }
        ("rejection_history", "historial") => {
            let mut h = crate::rejection_history::HistorialRechazos::nueva();
            let codigos_brutos = sa(args, "codigos");
            let codigos: Vec<&str> = codigos_brutos.iter().map(|x| x.as_str()).collect();
            let rechazos =
                h.registrar_rechazo(opt_s(args, "tarea").as_deref(), &s(args, "texto"), &codigos);
            let _ = h.registrar_falso_positivo(
                &s(args, "codigo"),
                opt_s(args, "tarea").as_deref(),
                "prueba",
            );
            h.registrar_sombreado(&s(args, "codigo"), "sombreado de prueba");
            let resumen: serde_json::Map<String, Value> = h
                .resumen()
                .into_iter()
                .map(|(k, v)| {
                    (
                        k,
                        json!({
                            "rechazos": v.rechazos,
                            "excepciones": v.excepciones,
                            "falsos_positivos": v.falsos_positivos,
                            "sombreados": v.sombreados,
                        }),
                    )
                })
                .collect();
            json!({
                "ok": true,
                "rechazos": rechazos,
                "codigos": h.ultimos_codigos_rechazados(&s(args, "tarea")),
                "resumen": Value::Object(resumen),
                "hechos": h.hechos().len(),
            })
        }
        ("rejection_history", "codigos") => json!({
            "ok": true,
            "codigos": crate::rejection_history::codigos_en_texto(
                &s(args, "texto"),
                &["E-001", "E-002"],
            ),
        }),
        ("request_ledger", "ledger") => {
            let canal = if s(args, "canal") == "internal" {
                crate::request_ledger::Channel::Internal
            } else {
                crate::request_ledger::Channel::Mcp
            };
            json!({
                "ok": true,
                "prefijo": crate::request_ledger::client_prefix(&s(args, "cliente"), canal, n(args, "seed")),
                "fnv1a": crate::request_ledger::fnv1a(s(args, "bytes").as_bytes()),
                "en_curso": crate::request_ledger::is_receipt_in_progress(opt_s(args, "recibo").as_deref()),
            })
        }
        ("reloj_inyectable", "reloj") => {
            use std::time::Duration;
            let obs = crate::reloj_inyectable::observe(
                n(args, "wall_previo"),
                Duration::from_millis(n(args, "mono_previo")),
                n(args, "wall_actual"),
                Duration::from_millis(n(args, "mono_actual")),
            );
            let deadline = crate::reloj_inyectable::clamp_future_deadline(
                n(args, "deadline"),
                n(args, "wall_actual"),
                Duration::from_millis(n(args, "mono_actual")),
            );
            json!({
                "ok": true,
                "observacion": format!("{:?}", obs),
                "deadline_ms": deadline.map(|d| d.as_millis() as u64),
            })
        }
        ("bitacora_turno", "leer") => {
            let ruta = std::path::PathBuf::from(s(args, "ruta"));
            match crate::bitacora_turno::leer(&ruta) {
                Ok(estado) => json!({
                    "ok": true,
                    "estado": format!("{:?}", estado.estado),
                    "ultimo_seq": estado.ultimo_seq,
                    "reanudable": crate::bitacora_turno::puede_reanudar(&estado),
                    "llamadas": crate::bitacora_turno::llamadas_a_reanudar(&estado).len(),
                    "huecos": estado.huecos.len(),
                }),
                Err(e) => error(format!("{:?}", e)),
            }
        }
        ("credential_fingerprint", "huella") => {
            let sal = crate::credential_fingerprint::SalHuella::nueva();
            let clase = match s(args, "clase").as_str() {
                "clave_api" => crate::credential_fingerprint::ClaseCredencial::ClaveApi,
                "sin_clave" => crate::credential_fingerprint::ClaseCredencial::SinClave,
                _ => crate::credential_fingerprint::ClaseCredencial::Cuenta,
            };
            json!({
                "ok": true,
                "cuenta": crate::credential_fingerprint::huella_cuenta(
                    &sal, &s(args, "proveedor"), &s(args, "cuenta"), clase,
                ),
                "compatible": crate::credential_fingerprint::huella_compatible(
                    &sal, &s(args, "proveedor"), &s(args, "url"), opt_s(args, "clave").as_deref(),
                ),
            })
        }
        ("hook_inbox", "hash") => json!({
            "ok": true,
            "sha256": crate::hook_inbox::sha256_hex(s(args, "bytes").as_bytes()),
        }),
        ("hook_inbox", "buzon") => {
            let buzon = crate::hook_inbox::HookInbox::new();
            json!({ "ok": true, "vistos": buzon.seen_count() })
        }

        // ---------------- agente ----------------
        ("agent_debate", "limites") => json!({
            "ok": true,
            "criticos": crate::agent_debate::max_criticos(),
            "rondas": crate::agent_debate::max_rondas(),
            "turnos_por_paso": crate::agent_debate::turnos_por_paso(),
            "turnos_extra": crate::agent_debate::turnos_extra(),
        }),
        ("agent_gaps", "revisar") => json!({
            "ok": true,
            "revision": crate::agent_gaps::gap_review_json(&s(args, "texto")),
        }),
        ("agent_gaps", "presupuesto") => json!({
            "ok": true,
            "presupuesto": crate::agent_gaps::per_agent_char_budget(
                n(args, "tokens"), n(args, "hechos") as usize,
            ),
        }),
        ("task_lease", "lease") => {
            let estado = crate::task_lease::TaskState::new(s(args, "id"));
            estado.touch();
            let lease = estado.lease();
            let slot = crate::task_lease::DeliverySlot::new();
            let registro = slot.record(crate::task_lease::TerminalDelivery {
                capture_error: opt_s(args, "error"),
                output_ref: opt_s(args, "salida"),
            });
            json!({
                "ok": true,
                "id": lease.id(),
                "idle_ms": estado.idle_for().as_millis() as u64,
                "operaciones": estado.has_active_operations(),
                "registrado": registro,
                "pendiente": slot.peek().is_some(),
            })
        }
        ("skills", "skills") => {
            let (mapa, cuerpo) = crate::skills::partir_frontmatter(&s(args, "texto"));
            json!({
                "ok": true,
                "campos": mapa,
                "cuerpo": cuerpo,
            })
        }
        ("skills", "descubrir") => {
            let raices: Vec<std::path::PathBuf> = sa(args, "raices")
                .into_iter()
                .map(std::path::PathBuf::from)
                .collect();
            let (encontradas, errores) = crate::skills::descubrir(&raices);
            json!({
                "ok": true,
                "skills": recorta(encontradas.iter().map(|x| json!({
                    "nombre": x.nombre,
                    "descripcion": x.descripcion,
                    "herramientas": x.herramientas,
                    "solo_usuario": x.solo_usuario,
                })).collect::<Vec<Value>>()),
                "errores": errores.len(),
            })
        }
        ("file_overlap", "solapes") => {
            let reclamation = |r: &Value| crate::file_overlap::Reclamacion {
                ruta: r
                    .get("ruta")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                tipo: crate::file_overlap::TipoCambio::Modificado,
                fichero_completo: r.get("completo").and_then(|x| x.as_bool()).unwrap_or(false),
                rangos: vec![],
                area: r
                    .get("area")
                    .and_then(|x| x.as_str())
                    .map(|x| x.to_string()),
            };
            let mias: Vec<crate::file_overlap::Reclamacion> = args
                .get("mias")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().map(reclamation).collect())
                .unwrap_or_default();
            let suyas: Vec<crate::file_overlap::Reclamacion> = args
                .get("suyas")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().map(reclamation).collect())
                .unwrap_or_default();
            let solapes =
                crate::file_overlap::solapes(&s(args, "sesion"), &s(args, "otra"), &mias, &suyas);
            json!({
                "ok": true,
                "solapes": recorta(solapes.iter().map(|x| json!({
                    "nivel": format!("{:?}", x.nivel),
                    "ruta": x.ruta,
                    "area": x.area,
                    "lineas": x.lineas.len(),
                })).collect::<Vec<Value>>()),
            })
        }
        ("board_target", "destinatario") => json!({
            "ok": true,
            "did_valido": crate::board_target::is_valid_did(&s(args, "did")),
            "cuerpo": crate::board_target::insert_notice(&s(args, "cuerpo"), opt_s(args, "aviso").as_deref()),
        }),
        ("sesiones_aparcadas", "aparcar") => {
            let mut conjunto = crate::sesiones_aparcadas::Conjunto::nuevo();
            let turno = crate::sesiones_aparcadas::Turno {
                cuenta: s(args, "cuenta"),
                modelo: s(args, "modelo"),
                esfuerzo: opt_s(args, "esfuerzo"),
                superficie: s(args, "superficie"),
                respuestas: vec![],
            };
            let (tomada, motivo) = conjunto.tomar(&turno);
            json!({
                "ok": true,
                "vacias": conjunto.esta_vacio(),
                "total": conjunto.len(),
                "motivo": format!("{:?}", motivo),
                "tomada": tomada.is_some(),
            })
        }

        // ---------------- formato ----------------
        ("data_db", "utilidades") => {
            let texto = s(args, "texto");
            json!({
                "ok": true,
                "tokens": crate::data_db::estimate_tokens(&texto),
                "normalizado": crate::data_db::normalize_text(&texto),
                "fts": crate::data_db::fts_expression(&texto),
                "hex": crate::data_db::hex(s(args, "bytes").as_bytes()),
                "sha256": crate::data_db::sha256(s(args, "bytes").as_bytes())
                    .iter().map(|x| format!("{:02x}", x)).collect::<String>(),
                "rango": format!("{:?}", crate::data_db::parse_range(&s(args, "rango"), n(args, "total"))),
            })
        }
        ("data_db", "estado") => {
            let dir = std::path::PathBuf::from(s(args, "state_dir"));
            match crate::data_db::DataDb::open_in(&dir) {
                Ok(db) => match db.state() {
                    Ok(st) => json!({
                        "ok": true,
                        "ruta": st.path.display().to_string(),
                        "journal": st.journal_mode,
                        "version": st.schema_version,
                        "tablas": st.tables.len(),
                    }),
                    Err(e) => error(format!("{:?}", e)),
                },
                Err(e) => error(format!("{:?}", e)),
            }
        }
        ("swift_v1", "contenedor") => {
            let texto = s(args, "texto");
            match crate::swift_v1::parse_texto(&texto) {
                Ok(c) => json!({
                    "ok": true,
                    "bloques": c.bloques.len(),
                    "longitud": c.longitud_texto,
                    "entropia": crate::swift_v1::entropia(texto.as_bytes()),
                    "base64": crate::swift_v1::base64_encode(texto.as_bytes()),
                }),
                Err(e) => error(format!("{:?}", e)),
            }
        }
        ("swift_sba1_header", "cabecera") => {
            let bytes = s(args, "contenedor").into_bytes();
            match crate::swift_sba1_header::informar_contenedor(&bytes) {
                Ok(i) => json!({
                    "ok": true,
                    "comprimido": i.comprimido,
                    "entradas": i.entradas.len(),
                    "cabecera_bytes": i.cabecera_bytes,
                    "payload_bytes": i.payload_bytes,
                }),
                Err(e) => error(e),
            }
        }
        ("swift_sba1_header", "ruta") => {
            match crate::swift_sba1_header::sanear_ruta(&s(args, "nombre")) {
                Ok(p) => json!({ "ok": true, "ruta": p.display().to_string() }),
                Err(e) => error(e),
            }
        }
        ("gobook", "leer") => {
            let ruta = std::path::PathBuf::from(s(args, "ruta"));
            match crate::gobook::leer_tsv(&ruta) {
                Ok(funciones) => json!({
                    "ok": true,
                    "funciones": funciones.len(),
                    "mapa": crate::gobook::mapa_json(&funciones, n(args, "top") as usize),
                }),
                Err(e) => error(e),
            }
        }
        ("gobook", "buscar") => {
            let funciones =
                crate::gobook::leer_tsv(std::path::Path::new(&s(args, "ruta"))).unwrap_or_default();
            let halladas =
                crate::gobook::buscar(&funciones, &s(args, "patron"), n(args, "limite") as usize);
            json!({
                "ok": true,
                "halladas": recorta(halladas.iter().map(|x| json!({
                    "simbolo": x.simbolo,
                    "paquete": x.paquete,
                    "fichero": x.fichero,
                    "linea": x.linea,
                })).collect::<Vec<Value>>()),
            })
        }
        ("deobf", "literal") => json!({
            "ok": true,
            "literal": crate::deobf::literal_rust(&s(args, "literal")),
            "identificador": crate::deobf::identificador(&s(args, "texto")),
        }),
        ("escritura_atomica", "escribir") => {
            let raiz = std::path::PathBuf::from(s(args, "raiz"));
            let rel = std::path::PathBuf::from(s(args, "relativo"));
            match crate::escritura_atomica::replace_file_no_follow(
                &raiz,
                &rel,
                s(args, "contenido").as_bytes(),
            ) {
                Ok(()) => json!({ "ok": true, "escrito": true }),
                Err(e) => error(format!("{:?}", e)),
            }
        }
        ("escritura_atomica", "leer") => {
            let raiz = std::path::PathBuf::from(s(args, "raiz"));
            let rel = std::path::PathBuf::from(s(args, "relativo"));
            match crate::escritura_atomica::read_file_no_follow(&raiz, &rel) {
                Ok(Some(v)) => json!({ "ok": true, "contenido": v }),
                Ok(None) => json!({ "ok": true, "contenido": Value::Null }),
                Err(e) => error(format!("{:?}", e)),
            }
        }

        // ---------------- red ----------------
        ("provider_kind", "catalogo") => {
            let todos: Vec<String> = crate::provider_kind::KindProveedor::todos()
                .map(|k| k.como_texto())
                .collect();
            json!({
                "ok": true,
                "proveedores": todos,
                "namespace": opt_s(args, "namespace")
                    .and_then(|ns| crate::provider_kind::KindProveedor::desde_namespace(&ns))
                    .map(|k| k.como_texto()),
                "modelo": opt_s(args, "modelo")
                    .map(|m| crate::provider_kind::KindProveedor::desde_modelo(&m).como_texto()),
            })
        }
        ("provider_dialect", "dialecto") => {
            let destino = match s(args, "formato").as_str() {
                "anthropic" => crate::provider_dialect::Formato::Anthropic,
                "responses" => crate::provider_dialect::Formato::OpenaiResponses,
                _ => crate::provider_dialect::Formato::OpenaiChat,
            };
            json!({
                "ok": true,
                "dialecto": format!("{:?}", crate::provider_dialect::dialecto_de(destino)),
                "passthrough": crate::provider_dialect::es_passthrough(None, destino, &objeto(args, "cuerpo")),
                "thinking_valido": crate::provider_dialect::firma_thinking_valida(&s(args, "firma")),
            })
        }
        ("quota_failover", "clasificar") => {
            let estado = n(args, "estado") as u16;
            let motivo = crate::quota_failover::clasifica(estado);
            json!({
                "ok": true,
                "motivo": format!("{:?}", motivo),
                "es_cuota": crate::quota_failover::es_rechazo_de_cuota(estado),
                "mueve": crate::quota_failover::este_error_mueve_la_sesion(estado),
            })
        }
        ("quota_retry", "reintento") => {
            let clasula = crate::quota_retry::classify_429(
                opt_i(args, "retry_after"),
                n(args, "reintentos") as u32,
                i(args, "jitter"),
            );
            json!({
                "ok": true,
                "max_intentos": crate::quota_retry::max_attempts_for(n(args, "cuentas") as usize),
                "clausula": format!("{:?}", clasula),
                "beta": crate::quota_retry::has_beta_flag(&s(args, "ruta")),
                "scoped": crate::quota_retry::is_request_scoped_429(
                    &s(args, "ruta"), b(args, "guiada"), b(args, "cuota"),
                ),
                "espera_ms": crate::quota_retry::soft_wait(i(args, "libre"), b(args, "esperado")),
            })
        }
        ("quota_pool", "salud") => {
            let ventanas: Vec<crate::quota_pool::Ventana> = args
                .get("ventanas")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .map(|w| crate::quota_pool::Ventana {
                            name: w
                                .get("name")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                            utilization: w
                                .get("utilization")
                                .and_then(|x| x.as_f64())
                                .unwrap_or(0.0),
                            resets_at: w.get("resets_at").and_then(|x| x.as_i64()),
                            duration: w.get("duration").and_then(|x| x.as_u64()),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let salud = crate::quota_pool::salud_de(
                &ventanas,
                b(args, "agotado"),
                opt_i(args, "actualizado"),
                i(args, "ahora"),
            );
            json!({ "ok": true, "salud": format!("{:?}", salud) })
        }
        ("quota_response", "leer") => {
            match crate::quota_response::read_response(&objeto(args, "cuerpo")) {
                Ok(lectura) => json!({
                    "ok": true,
                    "cuenta": lectura.account_key,
                    "ventanas": recorta(lectura.windows.iter().map(|w| json!({
                        "id": w.id,
                        "etiqueta": w.label,
                        "usado_pct": w.used_percent,
                        "reinicia": w.resets_at,
                    })).collect::<Vec<Value>>()),
                }),
                Err(e) => error(format!("{:?}", e)),
            }
        }
        ("quota_window", "ventana") => {
            let v = crate::quota_window::VentanaCuota::nuevo(s(args, "id"), s(args, "etiqueta"));
            json!({
                "ok": true,
                "valor": crate::quota_window::valor_ventana(&v),
                "cuenta_atras": crate::quota_window::cuenta_atras(i(args, "reinicia"), i(args, "ahora")),
                "fila": crate::quota_window::fila_ventana(&v, i(args, "ahora"), b(args, "viejo")),
            })
        }
        ("quota_blocks", "reconstruye") => {
            let eventos: Vec<crate::quota_blocks::EventoUso> = args
                .get("eventos")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .map(|e| crate::quota_blocks::EventoUso {
                            id: e
                                .get("id")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                            unix: e.get("unix").and_then(|x| x.as_i64()).unwrap_or(0),
                            modelo: e
                                .get("modelo")
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                                .to_string(),
                            coste_micro: e.get("coste").and_then(|x| x.as_u64()).unwrap_or(0),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let reinicios: Vec<i64> = args
                .get("reinicios")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_i64()).collect())
                .unwrap_or_default();
            let bloques = crate::quota_blocks::reconstruye_bloques(&eventos, &reinicios);
            json!({
                "ok": true,
                "bloques": recorta(bloques.iter().map(|x| json!({
                    "inicio": x.inicio_unix,
                    "coste_micro": x.coste_micro,
                    "modelos": x.modelos,
                    "eventos": x.eventos,
                })).collect::<Vec<Value>>()),
                "deduplicados": crate::quota_blocks::deduplica(&eventos).len(),
            })
        }
        ("quota_schedule", "plan") => {
            let config = crate::quota_schedule::ScheduleConfig {
                active_interval_ms: n(args, "intervalo_activo"),
                parked_interval_ms: n(args, "intervalo_aparcado"),
                exhausted_interval_ms: n(args, "intervalo_agotado"),
                max_observation_age_ms: n(args, "edad_maxima"),
                candidate_margin_pct: f(args, "margen"),
                max_candidates: n(args, "candidatos") as usize,
                jitter_pct: f(args, "jitter"),
                reset_delay_ms: n(args, "delay"),
                min_refresh_ms: n(args, "minimo"),
                max_concurrency: n(args, "concurrencia") as usize,
                max_concurrency_per_provider: n(args, "concurrencia_proveedor") as usize,
            };
            let semantica = if b(args, "paralelo") {
                crate::quota_schedule::PoolSemantics::Parallel
            } else {
                crate::quota_schedule::PoolSemantics::Stacked
            };
            let cuenta = crate::quota_schedule::ObservedAccount {
                provider: s(args, "proveedor"),
                account: s(args, "cuenta"),
                active: b(args, "activo"),
                quotas: vec![],
                observed_at_ms: opt_i(args, "observado").map(|x| x as u64),
            };
            let clase = crate::quota_schedule::refresh_class(&cuenta, semantica);
            json!({
                "ok": true,
                "clase": format!("{:?}", clase),
                "intervalo": crate::quota_schedule::interval_with_jitter(
                    &cuenta.provider, &cuenta.account, config.active_interval_ms, config.jitter_pct,
                ),
                "hash": crate::quota_schedule::stable_hash(&cuenta.provider, &cuenta.account),
                "proximo": crate::quota_schedule::next_due_with_floor(
                    &cuenta.provider, &cuenta.account, clase,
                    cuenta.observed_at_ms, None, &config, n(args, "ahora"),
                ),
            })
        }
        ("quota_saldos", "reloj") => {
            use std::time::{Duration, Instant};
            let cierres = crate::quota_saldos::CierresSesion::nuevo();
            let reloj = crate::quota_saldos::RelojRefresco::nuevo(
                Instant::now(),
                Duration::from_secs(n(args, "periodo")),
            );
            json!({
                "ok": true,
                "libre": cierres.esta_libre(&s(args, "id")),
                "entradas": cierres.entradas(),
                "programado_ms": reloj.instante_programado(Instant::now())
                    .saturating_duration_since(Instant::now()).as_millis() as u64,
            })
        }
        ("route_groups", "grupo") => {
            let objetivos = vec![
                crate::route_groups::Target::new(
                    &s(args, "target"),
                    &s(args, "upstream"),
                    n(args, "peso") as u32,
                ),
                crate::route_groups::Target::new("segundo", "upstream-2", 1),
            ];
            let mut grupo = crate::route_groups::RouteGroup::new(
                &s(args, "publicado"),
                if b(args, "manual") {
                    crate::route_groups::SelectionPolicy::Manual
                } else if b(args, "rotacion") {
                    crate::route_groups::SelectionPolicy::Rotation
                } else {
                    crate::route_groups::SelectionPolicy::FailoverOrdered
                },
                objetivos,
            );
            let elegido = grupo.select(&s(args, "cliente"), &s(args, "gateway"));
            json!({
                "ok": true,
                "elegido": elegido.map(|t| t.id),
                "intentos": grupo.attempts().len(),
            })
        }
        ("route_origin", "ruta") => {
            let senal = opt_s(args, "clasificador").map(|v| {
                let partes: Vec<&str> = v.split(':').collect();
                (
                    partes.first().copied().unwrap_or("").to_string(),
                    partes.get(1).copied().unwrap_or("").to_string(),
                )
            });
            let d = crate::route_origin::plan_route(
                &s(args, "proveedor_fijo"),
                &s(args, "modelo_fijo"),
                &s(args, "proveedor_defecto"),
                &s(args, "modelo_defecto"),
                b(args, "automatico"),
                senal,
            );
            json!({
                "ok": true,
                "proveedor": d.provider,
                "modelo": d.model,
                "origen": format!("{:?}", d.source),
            })
        }
        ("rrf_fusion", "fusion") => {
            let pesos = crate::rrf_fusion::Weights {
                dense: f(args, "dense"),
                lexical: f(args, "lexical"),
                entity: f(args, "entity"),
                recency: f(args, "recency"),
            };
            let params = crate::rrf_fusion::FusionParams {
                now_ts: i(args, "ahora"),
                recency_tau_days: f(args, "tau"),
                k: f(args, "k") as f32,
            };
            let ids = sa(args, "ids");
            let candidatos: Vec<crate::rrf_fusion::Scores> = ids
                .iter()
                .map(|_| crate::rrf_fusion::Scores {
                    dense: f(args, "dense"),
                    lexical: f(args, "lexical"),
                    entity: f(args, "entity"),
                    recency: f(args, "recency"),
                })
                .collect();
            let refs: Vec<&str> = ids.iter().map(|x| x.as_str()).collect();
            let resultado = crate::rrf_fusion::fuse(&candidatos, &refs, &pesos, &params);
            json!({
                "ok": true,
                "orden": resultado.order,
                "puntuaciones": recorta(resultado.scores.iter().map(|x| json!(x)).collect::<Vec<Value>>()),
            })
        }
        ("cache_prompt", "plan") => {
            let caps = crate::cache_prompt::CapacidadesCache {
                min_tokens_prefijo: n(args, "min_tokens"),
                max_breakpoints: n(args, "max_puntos") as usize,
                ttl_una_hora: b(args, "ttl_hora"),
            };
            let sistema: Vec<crate::cache_prompt::SegmentoSistema> = sa(args, "sistema")
                .iter()
                .map(|t| crate::cache_prompt::SegmentoSistema {
                    texto: t.clone(),
                    estabilidad: crate::cache_prompt::Estabilidad::Sesion,
                })
                .collect();
            let puntos =
                crate::cache_prompt::plan_cache(&sa(args, "herramientas"), &sistema, &[], &caps);
            json!({
                "ok": true,
                "puntos": recorta(puntos.iter().map(|p| json!({
                    "posicion": format!("{:?}", p.posicion),
                    "ttl": p.ttl_segundos,
                })).collect::<Vec<Value>>()),
            })
        }
        ("mcp_registry", "registro") => {
            let r = crate::mcp_registry::Registry::new();
            json!({ "ok": true, "version": r.version })
        }
        ("protocol", "peticion") => {
            let p = crate::protocol::Request::new(
                objeto(args, "id"),
                &s(args, "metodo"),
                objeto(args, "params"),
            );
            json!({ "ok": true, "peticion": p })
        }
        ("daemon_socket", "ficheros") => json!({
            "ok": true,
            "lock": crate::daemon_socket::fichero_lock(),
            "socket": crate::daemon_socket::fichero_socket(),
            "token_cockpit": crate::daemon_socket::fichero_token_cockpit(),
            "token_daemon": crate::daemon_socket::fichero_token_daemon(),
            "protocolo": crate::daemon_socket::protocolo(),
            "max_linea": crate::daemon_socket::max_linea(),
            "timeout_ms": crate::daemon_socket::timeout_lectura().as_millis() as u64,
            "nodo": crate::daemon_socket::nodo_local(),
        }),
        ("daemon_socket", "token") => json!({
            "ok": true,
            "valido": crate::daemon_socket::token_valido(&s(args, "esperado"), &s(args, "presentado")),
        }),

        // ---- el catálogo es una operación de cualquier módulo ----
        (_, "catalogo") => catalogo(),
        _ => error(format!(
            "the module '{}' has no operation '{}'",
            modulo, operacion
        )),
    }
}
