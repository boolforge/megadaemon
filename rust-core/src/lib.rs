//! MegaDaemon v15 — Rust Core (biblioteca unificada).
//!
//! Lib unificada con todos los módulos de MegaDaemon v15.
//!
//! El limite de recursion se sube a 4096 porque el catalogo MCP
//! (`mcp_ext::tool_definitions`) es un unico `json!([...])` con ~100
//! tools: su expansion supera el limite por defecto del compilador.
//! (MEASURED: con 256 el CI falla al compilar; el atributo va a nivel de
//! crate, que es donde rustc lo lee. OJO: sólo puede aparecer UNA vez
//! por crate — dos `#![recursion_limit]` son un error de compilacion.)
#![recursion_limit = "4096"]
// DIRECTIVA 2026-11-30 (frontera de `unsafe`):
//
// * `#![deny(unsafe_op_in_unsafe_fn)]`: dentro de un `unsafe fn` hay que
//   escribir el `unsafe { ... }` EXPLÍCITO.  MEASURED (2026-11-30): el crate
//   compila con este `deny` porque los dos únicos `unsafe fn` que quedan
//   (`signing.rs`: `load_symbol`, de la pista "Firma Rust") lo desactivan en
//   su propio fichero con un `#![allow(unsafe_op_in_unsafe_fn)]` ⇒ la deuda
//   queda VISIBLE y ACOTADA, y el ratchet sólo puede bajarla.
// * `#![warn(missing_docs)]`: todo lo público documentado.  El CI **no** rompe
//   con los avisos (`build.yml`: `cargo clippy ... || echo "::warning::"`),
//   así que se puede activar ya; sube a `deny` cuando el contador llegue a 0.
#![deny(unsafe_op_in_unsafe_fn)]
#![warn(missing_docs)]

pub mod accelerator_policy;
// MEASURED (2026-12-04): these two lived as `include!` inside their parent
// to avoid this file.  They are real modules now (the `#[path]` keeps them
// where they are; a child declared in `providers.rs` would be looked for in
// another directory by the crate that includes it with `#[path]`).
#[path = "sync/conversation_hub.rs"]
pub mod conversation_hub;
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
pub mod acp_session_store;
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
pub mod agent_adapters;
pub mod agent_coding;
pub mod key_admission;
pub mod memory_admission;
pub mod signal_extract;
// MEASURED (2026-12-04, the boss): the agent has to install what it needs and
// to LEARN how it was done, so the next time it goes straight to it.
pub mod agent_ajustes;
pub mod agent_core;
pub mod agent_debate;
pub mod agent_digest;
pub mod agent_env;
pub mod agent_loop;
pub mod agent_mejora;
pub mod agent_motor;
pub mod agent_repair;
pub mod agent_voice;
pub mod config_drive;
// MEASURED (2026-12-04, the boss): the tasks that the owner assigns to the
// daemon (the goal, the context, the acceptance criteria and the budget),
// the planner that writes the plan before the work starts and the runner
// that executes it with a FREE provider of the rotation.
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
pub mod alerts;
pub mod android;
pub mod antigravity_bridge;
pub mod antigravity_clone;
pub mod antigravity_endpoint;
pub mod antigravity_env;
pub mod antigravity_fake_so;
pub mod antigravity_gateway;
pub mod antigravity_intel;
pub mod antigravity_intercept;
pub mod antigravity_model;
pub mod antigravity_sessions;
pub mod antispam;
pub mod api_key;
pub mod api_registry;
pub mod apk_deobfuscator;
pub mod apk_inventory;
pub mod app_intel;
pub mod argon2;
pub mod auto_config;
pub mod automation;
pub mod automation_bridge;
pub mod automation_runtime;
pub mod autorizacion_frame;
pub mod axml_parser;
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
pub mod backup_vault;
pub mod battery_advanced;
pub mod battery_saver;
pub mod bindiff;
pub mod binwalk_die;
pub mod bitacora_turno;
pub mod board;
pub mod board_schema;
pub mod bookmarks;
pub mod brightness;
pub mod brillo_events;
pub mod bundle;
pub mod bus_ejecutor;
pub mod cache_keepalive;
pub mod cache_prompt;
pub mod call_recorder;
pub mod capability;
pub mod capacidades;
pub mod cert_android;
pub mod cert_vault;
pub mod cfg_lifter;
pub mod chain_audit;
pub mod channel;
pub mod cirx_rtl;
pub mod citas_digest;
pub mod clase_consecuencia;
pub mod clipboard;
pub mod cockpit_doctor;
pub mod cockpit_server;
pub mod code_ast;
pub mod comms_automation;
pub mod compaction_epoch;
pub mod diff_comparison;
pub mod effective_config;
pub mod hook_inbox;
pub mod interrupted_close;
pub mod masked_key;
pub mod mcp_grant;
pub mod message_queue;
pub mod motor_local_shell;
pub mod segment_lock;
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
pub mod coordination;
pub mod credenciales;
pub mod credential_fingerprint;
pub mod cron;
pub mod crypto_scan;
pub mod csc_patch;
pub mod csc_verify;
pub mod daad;
pub mod daad_ir;
pub mod daad_load_models;
pub mod daad_unpack;
pub mod daemon_socket;
pub mod delegate;
pub mod deobf;
pub mod deobfuscate;
pub mod device_inventory;
pub mod devlog;
pub mod dex_decompile;
pub mod dex_origins;
pub mod diagnostics;
pub mod dict_sync;
pub mod disasm;
pub mod divergence;
pub mod doctor;
pub mod drive_client;
pub mod drive_native;
pub mod drive_tube;
pub mod drive_vfs;
pub mod duckdns;
pub mod durable_schema;
pub mod efectos;
pub mod energy_automation;
pub mod entropy;
pub mod env_introspect;
pub mod enviar;
pub mod es_eid;
pub mod escritura_atomica;
pub mod judge_steps;
pub mod limited_dictionary;
pub mod login;
pub mod lotes_credito;
pub mod mcp_registry;
pub mod memory_not_authority;
pub mod provider_dialect;
pub mod quota_blocks;
pub mod quota_failover;
pub mod quota_response;
pub mod reloj_inyectable;
pub mod request_ledger;
pub mod rescate;
pub mod retry_policy;
pub mod review_findings;
pub mod route_origin;
pub mod schema_drift;
pub mod task_lease;
// MEASURED (2026-12-01): el bus de eventos en vivo (el "broadcast" del daemon:
// la UI deja de preguntar y el daemon empuja).  Sin dependencias nuevas.
pub mod agy_instrumentation;
pub mod artifact_evolution;
pub mod authorization_grants;
pub mod data_spend;
pub mod eventos;
pub mod file_overlap;
pub mod format_oracle;
pub mod freezer;
pub mod frida_dbi;
pub mod frida_hooks;
pub mod gates;
pub mod ghidra;
pub mod git_ops;
pub mod github_connector;
pub mod gmail;
pub mod go_retool;
pub mod gobook;
pub mod google_auth;
pub mod guarded_read;
pub mod hooks_bridge;
pub mod hooks_payload;
pub mod http_transfer;
pub mod hw_mapper;
pub mod i18n;
pub mod inject;
pub mod job_queue;
pub mod json_repair;
pub mod kaitai_imhex;
pub mod kdeconnect;
pub mod kernel_and_blocks;
pub mod knobs;
pub mod lab_kit;
pub mod lan;
pub mod live_catalog;
pub mod llm_gateway;
pub mod logs;
pub mod ls_auth;
pub mod magisk_module;
/// Plano de control de las operaciones del móvil (actualizar, verificar,
/// reparar, restaurar, recuperar) expuesto por web (cockpit) y por MCP.
pub mod maintenance;
pub mod mass_re;
pub mod mcp_control;
pub mod mcp_ext;
pub mod mcp_server;
pub mod memoria_diagnostico;
pub mod mesh;
pub mod message_tree;
pub mod messaging;
pub mod meta_agent;
pub mod migration_plan;
pub mod mobile;
pub mod model_catalog;
pub mod model_options;
pub mod npu_bridge;
pub mod npu_cv;
pub mod npu_nnapi;
pub mod npu_vs4l;
pub mod otp;
pub mod path_jail;
pub mod pattern;
pub mod pc;
pub mod peers;
pub mod persistent_shell;
pub mod pkgmgr;
pub mod plugin_data;
pub mod pointers;
pub mod power_policy;
pub mod presion;
pub mod price_table;
pub mod procedencia_acceso;
pub mod procs;
pub mod profile_analysis;
pub mod proto_regen;
pub mod protocol;
pub mod protocol_acp;
pub mod provider_catalog;
pub mod provider_kind;
pub mod provider_retry;
pub mod providers;
pub mod quota_guard;
pub mod quota_pool;
pub mod quota_retry;
pub mod quota_saldos;
pub mod quota_schedule;
pub mod re_bdd;
pub mod re_cff;
pub mod re_crypto;
pub mod re_decompilers;
pub mod re_deep;
pub mod re_disasm;
pub mod re_engine;
pub mod re_fusion;
pub mod re_ir;
pub mod re_mba;
pub mod re_obf;
pub mod re_opaque;
pub mod re_strenc;
pub mod re_strings;
pub mod rea_assistant;
pub mod recording_vault;
pub mod recordings;
pub mod redact_forma;
pub mod rejection_history;
pub mod repair_environment;
pub mod repo_updates;
pub mod resonance;
pub mod retro_gfx;
pub mod rom_locator;
pub mod rom_migration;
pub mod root_hide;
pub mod root_intel;
pub mod root_occlusion;
pub mod root_stealth;
pub mod route_groups;
pub mod rrf_fusion;
pub mod sandbox_linux;
pub mod script_sandbox;
pub mod scummvm_save;
pub mod secciones_doc;
pub mod secretos;
pub mod seere_v11;
pub mod self_update;
pub mod selfsigned_cert;
pub mod service_bus;
pub mod service_identity;
pub mod sesiones_aparcadas;
pub mod session_identity;
pub mod shell_policy;
pub mod shm;
pub mod signing;
pub mod signing_vault;
pub mod skills;
pub mod snapshot;
pub mod sqlite_mitm;
pub mod sqlite_probe;
pub mod sshd;
pub mod stack;
pub mod state_dir;
pub mod store_manager;
pub mod subagentes;
pub mod supervisor;
pub mod swift_archive;
pub mod swift_container;
pub mod swift_sba1;
pub mod swift_sba1_header;
pub mod swift_v1;
// MEASURED (2026-12-04): the single database (SQLite WAL + FTS5) that will
// hold EVERYTHING.  Phase 1: the engine alone, nothing calls it yet.
pub mod close_telemetry;
pub mod data_db;
pub mod output_ceiling;
pub mod sync;
pub mod sync_chats;
pub mod chatgpt_forense;
pub mod sync_web;
pub mod sys;
pub mod task_scheduler;
pub mod task_sync;
pub mod telecom;
pub mod telegram_extract;
pub mod telegram_tl;
pub mod telemetria;
pub mod term_state;
pub mod tile_vram;
pub mod titanium_backup;
pub mod tool_policy;
// MEASURED (2026-12-04, A21): the audio of the conversations and the
// recordings are transcribed ON the device (whisper.cpp) and the text is
// stored with the message.  The text is NEVER translated.
pub mod quota_window;
pub mod transactional_delete;
pub mod transcripcion;
pub mod unifier;
pub mod util_fs;
pub mod util_text;
pub mod veredicto_permisos;
pub mod verifica_citas;
pub mod voice_runtime;
pub mod webui;
pub mod whatsapp_extract;
// MEASURED (2026-12-04, the phone): the media of the messages of WhatsApp
// is in the table "message_media"; the file is in the media directory of
// the app and it is decrypted with the key file when it is encrypted.
pub mod whatsapp_media;
pub mod zstd;
// The vault of the tokens: the encrypted and versioned backup of every
// credential of the instance (the provider vault, the GitHub token, the
// Drive credential, the API key of the daemon, the certificates).
pub mod tokens_ops;
pub mod tokens_vault;
