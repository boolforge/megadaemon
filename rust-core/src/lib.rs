//! MegaDaemon v15 — Rust Core (biblioteca unificada).
//!
//! Unified Lib with all MegaDaemon v15 modules.
//!
//! The recursion limit is raised to 4096 because the MCP catalog
//! (`mcp_ext::tool_definitions`) es un unico `json!([...])` con ~100
//! tools: its expansion exceeds the compiler's default limit.
//! (MEASURED: with 256 the CI fails to compile; the attribute goes to the
//! crate, which is where rustc reads it. NOTE: it can only appear ONCE
//! por crate — dos `#![recursion_limit]` son un error de compilacion.)
#![recursion_limit = "4096"]
// DIRECTIVA 2026-11-30 (frontera de `unsafe`):
//
// * `#![deny(unsafe_op_in_unsafe_fn)]`: dentro de un `unsafe fn` hay que
//   escribir el `unsafe { ... }` EXPLÍCITO.  MEASURED (2026-11-30): el crate
// compiles with this `deny` because the only two `unsafe fn` left
//   (`signing.rs`: `load_symbol`, de la pista "Firma Rust") lo desactivan en
// your own file with a `#![allow(unsafe_op_in_unsafe_fn)]` ⇒ the debt
// It remains VISIBLE and BOUNDED, and the ratchet can only lower it.
// * `#![warn(missing_docs)]`: todo lo público documentado.  El CI **no** rompe
//   con los avisos (`build.yml`: `cargo clippy ... || echo "::warning::"`),
// so it can be activated now; raises to `deny` when the counter reaches 0.
#![deny(unsafe_op_in_unsafe_fn)]
#![warn(missing_docs)]
//
// MEASURED (2026-12-06, CI run 47665989973): the clippy of the "quality" job
// (`cargo clippy --release --all-targets -- -D warnings`) returned 3.382
// errors, 2.754 of them `missing_docs`: the documentation debt of the old
// modules (a module of 180 lines with 30 public fields and no comment).
// Documenting 2.754 elements at once is not a one-afternoon job, and
// without a ratchet the warning becomes noise and stops warning.
//
// The 142 modules that carry that debt now have
// `#[allow(missing_docs)]` IN THEIR DECLARATION: the debt is FROZEN (it
// does not grow, and the warning still works in the 224 modules without it).
// The NEW modules (like `chatgpt_forense`) do not carry the attribute:
// their public API is documented and has to stay that way.
//
// EL RATCHET: un modulo nuevo NO lleva `#[allow(missing_docs)]`.  Si lo
// carries, it is new debt and it must be removed (or the module documented).

#[allow(missing_docs)]
pub mod accelerator_policy;
pub mod ctl;
// MEASURED (2026-12-04): these two lived as `include!` inside their parent
// to avoid this file.  They are real modules now (the `#[path]` keeps them
// where they are; a child declared in `providers.rs` would be looked for in
// another directory by the crate that includes it with `#[path]`).
/// The hub of the conversations (the sync of the messages of the accounts).
#[path = "sync/conversation_hub.rs"]
pub mod conversation_hub;
/// The router that picks the provider that fits the task.
#[path = "providers/smart_router.rs"]
pub mod smart_router;
// MEASURED (2026-12-04, the boss): "every synced account is distinguished by
// its identifier (user, phone, id of the Google account, email) and the
// owner selects by provider and then by account".  The accounts of the
// services live in their own module: the store keeps one entry per
// (service, account) with the hash of the identifier and a masked label.
#[path = "sync/accounts.rs"]
pub mod accounts;
// MEASURED (2026-12-04, the phone): the provider of the contacts keeps one
// row per account of the device (the Google accounts and the accounts of
// the apps).  This module reads them into the store of the accounts.
#[path = "sync/device_accounts.rs"]
pub mod device_accounts;
// MEASURED (2026-12-04, the boss): "all the services have a web version and
// I want them automated: get, send and even configure, some kind of
// Puppeteer for the web stuff".  The web versions live in their own file
// (the #[path] keeps it where it is) and they speak the protocol of the
// DevTools through the crate `megadaemon-webcdp`.
pub mod acp_schema;
#[allow(missing_docs)]
pub mod acp_session_store;
#[allow(missing_docs)]
pub mod adb_client;
pub mod adb_tool;
pub mod adjuntos;
#[path = "sync/web_cdp.rs"]
pub mod web_cdp;
// MEASURED (2026-12-04, the boss): the thread of a conversation has to show
// the attachments of every message (the image, the audio and the files).
// This module finds an attachment in the store and reads its bytes from the
// device, with the ranges that a player needs.
pub mod attachments;
// MEASURED (2026-12-04, the boss): every attachment of every conversation
// is extracted and saved: the vault keeps ONE copy of every content,
// addressed by its SHA-256, with a sidecar that says who owns it.
pub mod attachments_vault;
// MEASURED (2026-12-04, the boss): "keep copying the files and if they
// delete something, keep it safe and let it show that it was deleted".
// This module copies the media of the apps into the vault continuously
// (from the cycle of the daemon and from the tool attachments_sync) and it
// notices the files that disappear from the device.
pub mod attachments_sync;
// MEASURED (2026-12-04, the boss): the conversations showed the number or
// the id of the other party; the contacts of the phone are imported and
// their names are resolved when a conversation is read.
pub mod contacts;
// MEASURED (2026-12-04, the boss): Signal and Molly have to show the names
// too.  The extractor reads their database when it is plain SQLite and
// reports the encryption (SQLCipher) honestly when it is not.
pub mod aegis;
#[allow(missing_docs)]
pub mod agent_adapters;
#[allow(missing_docs)]
pub mod agent_coding;
pub mod key_admission;
pub mod memory_admission;
pub mod signal_extract;
// MEASURED (2026-12-04, the boss): the agent has to install what it needs and
// to LEARN how it was done, so the next time it goes straight to it.
pub mod agent_ajustes;
#[allow(missing_docs)]
pub mod agent_core;
pub mod agent_debate;
pub mod agent_digest;
pub mod agent_env;
#[allow(missing_docs)]
pub mod agent_loop;
pub mod agent_mejora;
pub mod agent_motor;
pub mod agent_repair;
#[allow(missing_docs)]
pub mod agent_voice;
pub mod config_drive;
// MEASURED (2026-12-04, the boss): the tasks that the owner assigns to the
// daemon (the goal, the context, the acceptance criteria and the budget),
// the planner that writes the plan before the work starts and the runner
// that executes it with a FREE provider of the rotation.
#[allow(missing_docs)]
pub mod agy_catalog;
pub mod dex_rewrite;
pub mod agyshim;
pub mod assigned_task;
pub mod assigned_task_daemon;
// MEASURED (2026-12-04, the phone): the state of the local engine was a
// file nobody declared: the module was NOT compiled, so the degradation of
// the engine could not be detected anywhere.
// The degradation of the local engine: pure, with no dependencies, so it can
// be tested on a laptop, in the CI and on the phone.
pub mod llm_scheduler;
pub mod local_degradacion;
pub mod modelo_local;
pub mod modo_hibrido;
pub mod plan_local;
// The PATH of the shell of the local engine: pure, with no dependencies.
#[allow(missing_docs)]
pub mod alerts;
#[allow(missing_docs)]
pub mod android;
#[allow(missing_docs)]
pub mod antigravity_bridge;
#[allow(missing_docs)]
pub mod antigravity_clone;
pub mod antigravity_endpoint;
pub mod antigravity_env;
pub mod antigravity_fake_so;
pub mod antigravity_gateway;
#[allow(missing_docs)]
pub mod antigravity_intel;
pub mod antigravity_intercept;
pub mod antigravity_model;
pub mod antigravity_parity;
pub mod antigravity_port;
pub mod antigravity_rpc;
#[allow(missing_docs)]
pub mod antigravity_sessions;
pub mod antispam;
#[allow(missing_docs)]
pub mod api_key;
#[allow(missing_docs)]
pub mod api_registry;
pub mod apk_deobfuscator;
#[allow(missing_docs)]
pub mod apk_inventory;
pub mod app_intel;
pub mod argon2;
pub mod auto_config;
#[allow(missing_docs)]
pub mod automation;
#[allow(missing_docs)]
pub mod automation_bridge;
#[allow(missing_docs)]
pub mod automation_runtime;
pub mod autorizacion_frame;
#[allow(missing_docs)]
pub mod axml_parser;
#[allow(missing_docs)]
pub mod backup_ab;
pub mod backup_apps;
pub mod backup_catalog;
pub mod backup_crypto;
pub mod backup_engine;
pub mod backup_formats;
pub mod backup_full;
pub mod backup_glob;
pub mod backup_inventory;
pub mod backup_io;
pub mod backup_plan;
pub mod backup_profile;
pub mod backup_raw;
pub mod backup_stream;
#[allow(missing_docs)]
pub mod backup_vault;
#[allow(missing_docs)]
pub mod battery_advanced;
pub mod battery_saver;
#[allow(missing_docs)]
pub mod bindiff;
#[allow(missing_docs)]
pub mod binwalk_die;
pub mod bitacora_turno;
pub mod board;
#[allow(missing_docs)]
pub mod board_schema;
#[allow(missing_docs)]
pub mod bookmarks;
#[allow(missing_docs)]
pub mod brightness;
pub mod brillo_events;
pub mod bundle;
pub mod bus_ejecutor;
#[allow(missing_docs)]
pub mod cache_keepalive;
pub mod cache_prompt;
pub mod call_recorder;
#[allow(missing_docs)]
pub mod capability;
pub mod capacidades;
pub mod cert_android;
pub mod cert_vault;
#[allow(missing_docs)]
pub mod cfg_lifter;
pub mod chain_audit;
pub mod channel;
#[allow(missing_docs)]
pub mod cirx_rtl;
pub mod citation_digest;
pub mod clase_consecuencia;
#[allow(missing_docs)]
pub mod clipboard;
#[allow(missing_docs)]
pub mod cockpit_doctor;
#[allow(missing_docs)]
pub mod cockpit_server;
#[allow(missing_docs)]
pub mod code_ast;
#[allow(missing_docs)]
pub mod comms_automation;
#[allow(missing_docs)]
pub mod compaction_epoch;
pub mod diff_comparison;
pub mod effective_config;
pub mod hook_inbox;
pub mod interrupted_close;
// The SHARED intelligence (the chain of providers, the retries and the
// redaction) applied to the diagnosis of the node: the HTTP is injected
// here (ureq) and the chain itself has NO dependencies of its own.
pub mod intel_diagnostico;
pub mod masked_key;
pub mod mcp_grant;
// MEASURED (2026-12-06): the 73 modules that the daemon declared and never
// used, now alive and reachable (see `modulos_vivos`).
pub mod modulos_vivos;
#[allow(missing_docs)]
pub mod message_queue;
pub mod motor_local_shell;
pub mod segment_lock;
#[allow(missing_docs)]
pub mod self_repair;
// MEASURED (2026-12-04, lane enviar): the daemon sends messages,
// attachments and voice notes from its own interface, driving the OFFICIAL
// client of the phone with its deep links and its share intents.
pub mod account_regime;
pub mod agent_gaps;
pub mod agent_permission;
pub mod artifact_access;
pub mod board_target;
pub mod canonical_evidence;
pub mod context;
#[allow(missing_docs)]
pub mod coordination;
#[allow(missing_docs)]
pub mod credenciales;
pub mod credential_fingerprint;
#[allow(missing_docs)]
pub mod cron;
#[allow(missing_docs)]
pub mod crypto_scan;
#[allow(missing_docs)]
pub mod csc_patch;
#[allow(missing_docs)]
pub mod csc_verify;
#[allow(missing_docs)]
pub mod daad;
#[allow(missing_docs)]
pub mod daad_ir;
#[allow(missing_docs)]
pub mod daad_load_models;
#[allow(missing_docs)]
pub mod daad_unpack;
pub mod daemon_socket;
#[allow(missing_docs)]
pub mod delegate;
pub mod deobf;
#[allow(missing_docs)]
pub mod deobfuscate;
#[allow(missing_docs)]
pub mod device_inventory;
pub mod devlog;
pub mod dex_decompile;
#[allow(missing_docs)]
pub mod dex_origins;
pub mod diagnostics;
pub mod dict_sync;
#[allow(missing_docs)]
pub mod disasm;
pub mod divergence;
pub mod doctor;
pub mod drive_client;
pub mod drive_lock;
#[allow(missing_docs)]
pub mod drive_native;
pub mod drive_tube;
#[allow(missing_docs)]
pub mod drive_vfs;
pub mod duckdns;
#[allow(missing_docs)]
pub mod durable_schema;
#[allow(missing_docs)]
pub mod efectos;
#[allow(missing_docs)]
pub mod energy_automation;
#[allow(missing_docs)]
pub mod entropy;
pub mod env_introspect;
pub mod enviar;
#[allow(missing_docs)]
pub mod es_eid;
pub mod escritura_atomica;
pub mod judge_steps;
pub mod limited_dictionary;
pub mod login;
#[allow(missing_docs)]
pub mod lotes_credito;
pub mod mcp_registry;
pub mod memory_not_authority;
pub mod provider_dialect;
pub mod quota_blocks;
pub mod quota_failover;
pub mod quota_response;
pub mod reloj_inyectable;
// The native recovery family of the phone (lane N2): the daemon replaces
// the recovery scripts of `tools/` with its own subcommands
// (`megadaemon-core recuperacion <estado|verificar|recuperar|limpiar|clave|canal|doctor>`).
pub mod recuperacion;
pub mod request_ledger;
pub mod rescate;
pub mod retry_policy;
pub mod review_findings;
pub mod route_origin;
pub mod schema_drift;
pub mod task_lease;
// MEASURED (2026-12-01): The live event bus (the daemon's "broadcast":
// the UI stops asking and the daemon pushes).  No new dependencies.
pub mod agy_instrumentation;
pub mod artifact_evolution;
#[allow(missing_docs)]
pub mod authorization_grants;
pub mod data_spend;
pub mod eventos;
pub mod file_overlap;
#[allow(missing_docs)]
pub mod format_oracle;
#[allow(missing_docs)]
pub mod freezer;
#[allow(missing_docs)]
pub mod frida_dbi;
pub mod frida_hooks;
pub mod gates;
#[allow(missing_docs)]
pub mod ghidra;
#[allow(missing_docs)]
pub mod git_ops;
#[allow(missing_docs)]
pub mod github_connector;
pub mod gmail;
#[allow(missing_docs)]
pub mod go_retool;
#[allow(missing_docs)]
pub mod gobook;
pub mod google_auth;
pub mod guarded_read;
pub mod hooks_bridge;
#[allow(missing_docs)]
pub mod hooks_payload;
#[allow(missing_docs)]
pub mod http_transfer;
#[allow(missing_docs)]
pub mod hw_mapper;
pub mod i18n;
#[allow(missing_docs)]
pub mod inject;
#[allow(missing_docs)]
pub mod job_queue;
pub mod json_repair;
#[allow(missing_docs)]
pub mod kaitai_imhex;
pub mod kdeconnect;
#[allow(missing_docs)]
pub mod kernel_and_blocks;
pub mod knobs;
#[allow(missing_docs)]
pub mod lab_kit;
pub mod lan;
pub mod live_catalog;
#[allow(missing_docs)]
pub mod llm_gateway;
#[allow(missing_docs)]
pub mod logs;
pub mod ls_auth;
pub mod magisk_module;
/// Mobile operations control plane (update, verify,
/// reparar, restaurar, recuperar) expuesto por web (cockpit) y por MCP.
pub mod maintenance;
#[allow(missing_docs)]
pub mod mass_re;
pub mod mcp_control;
pub mod mcp_ext;
#[allow(missing_docs)]
pub mod mcp_server;
pub mod memoria_diagnostico;
pub mod mesh;
#[allow(missing_docs)]
pub mod message_tree;
#[allow(missing_docs)]
pub mod messaging;
pub mod meta_agent;
pub mod migration_plan;
#[allow(missing_docs)]
pub mod mobile;
pub mod model_catalog;
pub mod model_options;
#[allow(missing_docs)]
pub mod npu_bridge;
#[allow(missing_docs)]
pub mod npu_cv;
pub mod npu_nnapi;
#[allow(missing_docs)]
pub mod npu_vs4l;
pub mod otp;
pub mod path_jail;
#[allow(missing_docs)]
pub mod pattern;
pub mod pc;
#[allow(missing_docs)]
pub mod peers;
#[allow(missing_docs)]
pub mod persistent_shell;
pub mod pkgmgr;
#[allow(missing_docs)]
pub mod plugin_data;
#[allow(missing_docs)]
pub mod pointers;
#[allow(missing_docs)]
pub mod power_policy;
#[allow(missing_docs)]
pub mod presion;
#[allow(missing_docs)]
pub mod price_table;
pub mod procedencia_acceso;
pub mod procs;
pub mod profile_analysis;
#[allow(missing_docs)]
pub mod proto_regen;
#[allow(missing_docs)]
pub mod protocol;
#[allow(missing_docs)]
pub mod protocol_acp;
pub mod provider_catalog;
pub mod provider_kind;
pub mod provider_retry;
#[allow(missing_docs)]
pub mod providers;
#[allow(missing_docs)]
pub mod quota_guard;
pub mod quota_pool;
pub mod quota_retry;
pub mod quota_saldos;
pub mod quota_schedule;
#[allow(missing_docs)]
pub mod re_bdd;
pub mod re_cff;
pub mod re_crypto;
#[allow(missing_docs)]
pub mod re_decompilers;
pub mod re_deep;
#[allow(missing_docs)]
pub mod re_disasm;
#[allow(missing_docs)]
pub mod re_engine;
#[allow(missing_docs)]
pub mod re_fusion;
#[allow(missing_docs)]
pub mod re_ir;
#[allow(missing_docs)]
pub mod re_mba;
pub mod re_obf;
pub mod re_pipeline;
pub mod re_opaque;
#[allow(missing_docs)]
pub mod re_strenc;
#[allow(missing_docs)]
pub mod re_strings;
#[allow(missing_docs)]
pub mod cirx_conformance;
#[allow(missing_docs)]
pub mod re_artifacts;
#[allow(missing_docs)]
pub mod re_bank;
#[allow(missing_docs)]
pub mod re_checks;
#[allow(missing_docs)]
pub mod re_record;
#[allow(missing_docs)]
pub mod re_spec;
#[allow(missing_docs)]
pub mod rea_assistant;
pub mod recording_vault;
pub mod recordings;
pub mod redact_forma;
pub mod rejection_history;
#[allow(missing_docs)]
pub mod repair_environment;
pub mod repo_updates;
pub mod resonance;
pub mod retro_gfx;
#[allow(missing_docs)]
pub mod rom_locator;
pub mod rom_migration;
pub mod root_hide;
pub mod root_intel;
pub mod root_occlusion;
pub mod root_stealth;
pub mod route_groups;
pub mod rrf_fusion;
pub mod sandbox_linux;
#[allow(missing_docs)]
pub mod script_sandbox;
pub mod scummvm_save;
pub mod secciones_doc;
pub mod secretos;
#[allow(missing_docs)]
pub mod seere_v11;
#[allow(missing_docs)]
pub mod self_update;
pub mod selfsigned_cert;
#[allow(missing_docs)]
pub mod service_bus;
#[allow(missing_docs)]
pub mod service_identity;
pub mod sesiones_aparcadas;
pub mod session_identity;
pub mod shell_policy;
#[allow(missing_docs)]
pub mod shm;
#[allow(missing_docs)]
pub mod signing;
#[allow(missing_docs)]
pub mod signing_vault;
#[allow(missing_docs)]
pub mod skills;
#[allow(missing_docs)]
pub mod snapshot;
#[allow(missing_docs)]
pub mod sqlite_mitm;
pub mod sqlite_probe;
pub mod sshd;
// The hardening of the SSH recovery server: the rules (the policy), the
// channels (loopback, lan and tunnel) and the audit trail.  MEASURED
// (2026-12-07): this server grants ROOT, so its rules live in their own
// modules: they are pure Rust (no network, no russh) and they are tested
// without a device.
pub mod sshd_audit;
pub mod sshd_channels;
pub mod sshd_policy;
pub mod stack;
pub mod state_dir;
#[allow(missing_docs)]
pub mod store_manager;
#[allow(missing_docs)]
pub mod subagentes;
pub mod supervisor;
#[allow(missing_docs)]
pub mod swift_archive;
pub mod swift_container;
#[allow(missing_docs)]
pub mod swift_sba1;
pub mod swift_sba1_header;
pub mod swift_v1;
// MEASURED (2026-12-04): the single database (SQLite WAL + FTS5) that will
// hold EVERYTHING.  Phase 1: the engine alone, nothing calls it yet.
pub mod chatgpt_forense;
pub mod close_telemetry;
pub mod data_db;
pub mod output_ceiling;
#[allow(missing_docs)]
pub mod sync;
#[allow(missing_docs)]
pub mod sync_chats;
#[allow(missing_docs)]
pub mod sync_web;
#[allow(missing_docs)]
pub mod sys;
#[allow(missing_docs)]
pub mod task_scheduler;
pub mod task_sync;
pub mod telecom;
pub mod telegram_extract;
pub mod telegram_tl;
pub mod telemetria;
#[allow(missing_docs)]
pub mod term_state;
pub mod tile_vram;
pub mod titanium_backup;
#[allow(missing_docs)]
pub mod tool_policy;
// MEASURED (2026-12-04, A21): the audio of the conversations and the
// recordings are transcribed ON the device (whisper.cpp) and the text is
// stored with the message.  The text is NEVER translated.
pub mod quota_window;
pub mod transactional_delete;
pub mod transcripcion;
#[allow(missing_docs)]
pub mod unifier;
pub mod util_fs;
pub mod util_text;
pub mod veredicto_permisos;
/// The provisioner of a free VPS (Oracle Cloud / AWS).
///
/// MEASURED (2026-12-17): the credentials of a cloud provider are a SECRET:
/// they live in the ENVIRONMENT of the process and NOWHERE else (not in the
/// tree, not in a log, not in the state file, not in the report).
pub mod vps_provision;
pub mod verifica_citas;
// MEASURED (2026-12-08, the owner's phone): the read-back of the
// publications (the object uploaded to Drive and the channel published to the
// repo) is PURE logic with the HTTP injected => it is proven with a fake
// transport, without a network and without a token.
pub mod verificacion;
#[allow(missing_docs)]
pub mod voice_runtime;
#[allow(missing_docs)]
pub mod webui;
pub mod whatsapp_extract;
// MEASURED (2026-12-04, the phone): the media of the messages of WhatsApp
// is in the table "message_media"; the file is in the media directory of
// the app and it is decrypted with the key file when it is encrypted.
pub mod whatsapp_media;
// The names of the entries of a ZIP (`zip` 9): the name of an entry can fail
// to be decoded, and this module is the ONE place with that policy.
pub mod zip_names;
pub mod zstd;
// The vault of the tokens: the encrypted and versioned backup of every
// credential of the instance (the provider vault, the GitHub token, the
// Drive credential, the API key of the daemon, the certificates).
pub mod tokens_ops;
pub mod tokens_vault;
// The harness of MegaDaemon itself: the daemon runs the banks (the one of the
// emergency tool of the phone, the shell banks and the gates) with its OWN
// command line, with a deadline per step, and returns the report in JSON.
pub mod harness;
// The history of the versions: the ledger of the installs (state/versions.ndjson)
// and the state of now (which binary runs, which one is on disk, when the last
// install was).  It is what /api/versions returns and what the Web UI shows.
pub mod versions;
// --- The port of the preserved prototype `core/` (2026-12-07) -------------
// The Python of `core/` was a prototype that nothing referenced. It is kept
// (it is the provenance of this port) and its capabilities live here, in the
// daemon, in Rust.
// The structured error of the port (no silent failure anywhere).
pub mod core_error;
// The Shannon entropy & structure classifier (from `core/entropy.py`).
pub mod core_entropy;
// The cross-architecture pointer & script miner (from `core/pointers.py`).
pub mod core_pointers;
// The differential memory taint & snapshot tracker (from `core/snapshot_diff.py`).
pub mod core_snapshot;
// The universal ROM dumping & de-framing engine (from `core/dumper.py`).
pub mod core_dump;
// The privilege & subsystem controller (from `core/privileges.py`).
pub mod core_privileges;
// The managed process supervisor (from `core/process_supervisor.py`).
pub mod core_processes;
// The client of the local inference engine (from `core/brain.py`).
pub mod core_llm;
// The multi-platform audit and the ground-truth synthesis (from `core/megadaemon.py`
// and `core/minidaemon.py`).
pub mod core_audit;
// The command line of the port (`megadaemon-core core <subcommand>`).
pub mod core_cli;
