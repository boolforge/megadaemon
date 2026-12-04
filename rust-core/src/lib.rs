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
pub mod acp_schema;
pub mod acp_sesion_store;
pub mod adb_client;
pub mod adb_tool;
pub mod aegis;
pub mod agent_adapters;
pub mod agent_coding;
pub mod agent_core;
pub mod agent_digest;
pub mod agent_mejora;
pub mod agent_loop;
pub mod agent_motor;
pub mod agent_voice;
pub mod agyshim;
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
pub mod api_registry;
pub mod api_key;
pub mod apk_deobfuscator;
pub mod apk_inventory;
pub mod app_intel;
pub mod argon2;
pub mod automation;
pub mod automation_bridge;
pub mod automation_runtime;
pub mod auto_config;
pub mod autorreparacion;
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
pub mod board;
pub mod board_schema;
pub mod bookmarks;
pub mod brightness;
pub mod brillo_events;
pub mod bundle;
pub mod bus_ejecutor;
pub mod cache_keepalive;
pub mod call_recorder;
pub mod capability;
pub mod capacidades;
pub mod cert_android;
pub mod cert_vault;
pub mod cfg_lifter;
pub mod channel;
pub mod cirx_rtl;
pub mod clipboard;
pub mod cockpit_doctor;
pub mod cockpit_server;
pub mod code_ast;
pub mod cola_mensajes;
pub mod comms_automation;
pub mod compaction_epoch;
pub mod config_efectiva;
pub mod contexto;
pub mod coordination;
pub mod credenciales;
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
pub mod juzgo_pasos;
pub mod deobf;
pub mod deobfuscate;
pub mod device_inventory;
pub mod devlog;
pub mod dex_decompile;
pub mod dex_origins;
pub mod diagnostico;
pub mod dict_sync;
pub mod disasm;
pub mod doctor;
pub mod drive_client;
pub mod drive_native;
pub mod drive_tube;
pub mod drive_vfs;
pub mod duckdns;
pub mod efectos;
pub mod energy_automation;
pub mod entropy;
pub mod env_introspect;
pub mod es_eid;
pub mod rescate;
// MEASURED (2026-12-01): el bus de eventos en vivo (el "broadcast" del daemon:
// la UI deja de preguntar y el daemon empuja).  Sin dependencias nuevas.
pub mod eventos;
pub mod format_oracle;
pub mod freezer;
pub mod frida_dbi;
pub mod frida_hooks;
pub mod gasto_datos;
pub mod gates;
pub mod ghidra;
pub mod git_ops;
pub mod github_connector;
pub mod go_retool;
pub mod gobook;
pub mod google_auth;
pub mod hooks_bridge;
pub mod hooks_payload;
pub mod http_transfer;
pub mod hw_mapper;
pub mod i18n;
pub mod inject;
pub mod instrumentacion_agy;
pub mod job_queue;
pub mod kaitai_imhex;
pub mod kdeconnect;
pub mod kernel_and_blocks;
pub mod lab_kit;
pub mod lan;
pub mod llm_gateway;
pub mod logs;
pub mod ls_auth;
pub mod magisk_module;
/// Plano de control de las operaciones del móvil (actualizar, verificar,
/// reparar, restaurar, recuperar) expuesto por web (cockpit) y por MCP.
pub mod mantenimiento;
pub mod mass_re;
pub mod mcp_control;
pub mod mcp_ext;
pub mod mcp_server;
pub mod mesh;
pub mod message_tree;
pub mod messaging;
pub mod meta_agent;
pub mod migration_plan;
pub mod model_catalog;
pub mod model_options;
pub mod movil;
pub mod npu_bridge;
pub mod npu_cv;
pub mod npu_nnapi;
pub mod npu_vs4l;
pub mod otp;
pub mod pattern;
pub mod pc;
pub mod peers;
pub mod persistent_shell;
pub mod pkgmgr;
pub mod plugin_data;
pub mod pointers;
pub mod power_policy;
pub mod catalogo_vivo;
pub mod price_table;
pub mod procs;
pub mod profile_analysis;
pub mod proto_regen;
pub mod protocol;
pub mod protocol_acp;
pub mod provider_catalog;
pub mod provider_retry;
pub mod providers;
pub mod quota_guard;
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
pub mod reparar_entorno;
pub mod repo_updates;
pub mod resonance;
pub mod retro_gfx;
pub mod rom_locator;
pub mod rom_migration;
pub mod root_hide;
pub mod root_intel;
pub mod root_occlusion;
pub mod root_stealth;
pub mod sandbox_linux;
pub mod script_sandbox;
pub mod scummvm_save;
pub mod secretos;
pub mod seere_v11;
pub mod self_update;
pub mod selfsigned_cert;
pub mod service_bus;
pub mod service_identity;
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
pub mod sync;
pub mod sync_chats;
pub mod sync_web;
pub mod sys;
pub mod task_scheduler;
pub mod task_sync;
pub mod telecom;
pub mod telemetria;
pub mod term_state;
pub mod tile_vram;
pub mod titanium_backup;
pub mod tool_policy;
pub mod unifier;
pub mod util_fs;
pub mod util_text;
pub mod voice_runtime;
pub mod webui;
pub mod zstd;
