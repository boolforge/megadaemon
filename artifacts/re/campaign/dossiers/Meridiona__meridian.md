# Meridiona/meridian

- URL: https://github.com/Meridiona/meridian
- License: PolyForm-Strict-1.0.0 (source-available) | Language: Rust | Stars: 415 | Last push: 2026-12-01
- Size: 1009 files

## Que es

Daemon local que reconstruye tu jornada a partir de lo que realmente paso en pantalla: una linea de tiempo que puedes rebobinar como si fuera una grabacion, un resumen diario de lo que lograste y lo que te distrajo, y un worklog redactado para pegar en Jira (y para publicar en los trackers que tu elijas, con aprobacion previa). Todo en una base de datos cifrada en tu maquina. El caso de uso es el de quien trabaja en tickets y no recuerda que hizo.

## Stack

Rust con tokio, sqlx y libsqlite3-sys para la persistencia, reqwest para los proveedores de LLM, y candle-core / candle-nn / candle-transformers para el modelo local de embeddings o resumen (mas tokenizers). OpenTelemetry completo (opentelemetry, opentelemetry-otlp, opentelemetry-http, opentelemetry-proto, opentelemetry-semantic-conventions) para trazas. keyring para el keychain, shellexpand y dirs para rutas, sha2 para hashes, mimalloc como asignador, tar y tempfile para la instalacion del backend. App de bandeja en Rust con Tauri (tray/src-tauri/). La parte de web es React/TypeScript (ui/). Documentacion en docs/ y ops/, con ARCHITECTURE.md, CLAUDE.md, .releaserc.json para releases automaticos.

## Arquitectura

La separacion clave es entre el **core** (biblioteca, sin UI) y el **tray** (la app de bandeja). Hay dos binarios: el daemon de background y el tray.
- src/main.rs - el daemon: main, recover_from_corruption, etl_tick, fresh_db, CorruptionRecheck. La recuperacion ante corrupcion es explicita: detectada, el daemon la repara, limpia el aviso que habia publicado y se limita a reintentar cada cierto tiempo (recheck escalonado).
- meridian-core/src/db_crypto.rs - la base de datos cifrada: validate_key_hex, open_pool_with_key, open_pool_with_key_lazy, open_pool_with_key_readonly, is_plaintext_sqlite, plaintext_state. Se puede abrir en solo lectura y se detecta el estado plaintext. La clave no sale del dispositivo.
- src/llm/detect.rs - el descubrimiento del proveedor de LLM: candidate_dirs, detect, detect_all_with_cache, provider_display_name, in_use_provider_health, classify_provider_health, ProviderStatus, InUseProviderHealth.
- src/telemetry_spool/redact.rs - la redaccion de las trazas: redact_and_filter, redact_logs, redact_traces, log_is_error, log_is_noise, span_is_error, scrub_span_status, strip_span_children. Distingue "esto es un error" de "esto es ruido" antes de decidir que enviar.
- src/pm_worklog/generate.rs - la redaccion del worklog: Candidate, PostedTarget, ApproveResult, WorkstreamReport, ParsedMatch, ParsedAnswer, generate, approve, recorded_targets, build_user_prompt. Hay un flujo explicito generar -> revisar -> aprobar -> publicar.
- tray/src-tauri/src/commands/integrations.rs - las integraciones: IntegrationsResponse, DisconnectBody, SaveTokenBody, AzureDiscoverBody, GithubProjectOption, con missing_required, oauth_file_exists, oauth_error_path, connected_from_env.
- tray/src-tauri/src/backend_install.rs - la instalacion del backend: sha256_hex_of, ensure_backend_installed, stop_daemon_for_migration, wait_for_db_unheld, parse_lsof_holders, may_swap_database. **Espera a que nadie tenga la base de datos abierta** antes de migrarla.
- tray/src-tauri/src/repair_boot.rs - la reparacion al arrancar: Probe, Verdict, RepairFailure, KeyTrust, record_probe_verdict, may_set_the_database_aside.

## Las tres mejores ideas

1. **La migracion espera a que la base de datos este libre.** backend_install.rs -> wait_for_db_unheld, wait_for_path_unheld, parse_lsof_holders, may_swap_database y stop_daemon_for_migration. Antes de migrar o sustituir el fichero de base de datos, comprueba que ningun proceso lo tiene abierto (usando lsof) y frena al daemon. Es la clase de detalle que separa una app fiable de una que corrompe datos en el momento de actualizar.
2. **La corrupcion se maneja como un estado de primera clase con reintento escalonado.** main.rs -> recover_from_corruption, CorruptionRecheck, fresh_db: el daemon detecta la corrupcion, la repara, limpia el aviso que habia publicado y no reintenta en bucle sino con backoff. La combinacion de "repara" + "no mienta sobre el estado" (limpia el aviso) es un detalle de honestidad operacional.
3. **La redaccion distingue error de ruido antes de enviar.** telemetry_spool/redact.rs -> log_is_error, log_is_noise, span_is_error, scrub_span_status, strip_span_children. No se manda todo y se filtra luego: se decide en la frontera que merece salir. Aplicable directo a la telemetria de MegaDaemon (telemetria.rs).

## Qué podría tomar MegaDaemon

- rust-core/src/self_update.rs + rust-core/src/repair_entorno.rs + la migracion de esquema: el patron de "esperar a que el recurso este libre, luego migrar, luego verificar" es lo que necesita MegaDaemon cuando actualiza su base de datos o sus configs en caliente.
- rust-core/src/telemetria.rs + rust-core/src/alerts.rs: la clasificacion error/ruido en la frontera de salida.
- rust-core/src/agent_digest.rs: el flujo generar -> revisar -> aprobar -> publicar (generate.rs) es el mismo ciclo que el motor de auto-mejora de MegaDaemon necesita para cualquier salida que vaya a una persona o a un sistema externo.
- rust-core/src/llm_gateway.rs + rust-core/src/provider_catalog.rs: el descubrimiento de proveedores con cache y el estado de salud del proveedor en uso (detect_all_with_cache, in_use_provider_health).

Ganancia: actualizaciones y migraciones seguras sobre un recurso vivo, telemetria limpia y sin ruido, y un ciclo de aprobacion antes de que nada salga del daemon.

**Puerto directo:**
- `src/main.rs` (`main, recover_from_corruption, etl_tick) -> `rust-core/src/self_update.rs`
- `meridian-core/src/db_crypto.rs` (`validate_key_hex, key_pragma, open_pool_with_key) -> `rust-core/src/telemetria.rs`
- `src/llm/detect.rs` (`candidate_dirs, detect, detect_all_with_cache) -> `rust-core/src/agent_digest.rs`
- `src/telemetry_spool/redact.rs` (`redact_and_filter, redact_logs, redact_traces) -> `rust-core/src/llm_gateway.rs`

## Riesgos

- **Reutilizacion:** PolyForm Strict 1.0.0 (source-available, no OSI). **Puerto por reimplementacion**: el motor es pequeno y la idea es lo que se lleva.
- **Privacidad, la misma-area con la idea**: el producto graba la pantalla del usuario. Aunque se cifre en local, es un producto de vigilancia consented y con diagnosticos opt-out. Para MegaDaemon, que ya captura el movil (adb_client.rs, device_inventory.rs), la leccion practica es: cifrado en reposo, redaccion en la frontera y apagado explicito.
- **Dependencias pesadas**: candle (ML), opentelemetry completo, sqlx. El coste de build y de binario es alto para un daemon que va al movil.
- **Complejidad del sistema de ficheros de la bandeja**: hay varios binarios y una migracion entre ellos; cualquier cambio de version tiene que atravesar esa frontera.
