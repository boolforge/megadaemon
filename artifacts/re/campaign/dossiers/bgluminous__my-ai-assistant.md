# bgluminous/my-ai-assistant

- URL: https://github.com/bgluminous/my-ai-assistant
- License: GPL-3.0 | Language: Rust | Stars: 3 | Last push: 2026-12-01
- Size: 216 files

## Que es

App de escritorio Tauri que gestiona cuentas de Cursor, ChatGPT, Claude y OpenCode en un solo sitio: que plan tiene cada una, cuanto queda de cuota, cuando se reinicia y que tokens ha gastado cada modelo. Opcionalmente sincroniza el uso de GPT entre varias maquinas propias. Los datos de uso se quedan en el dispositivo por defecto. Sirve al caso real de quien tiene tres o cuatro cuentas y no sabe cual le queda.

## Stack

Tauri 2 (src-tauri/) con frontend web (src/), scripts de build y release en scripts/ y ci/, y tools/ con utilidades. Documentacion en docs/guide.md y docs/releases/, AGENTS.md, README en ingles y chino (README.zh-CN.md), LICENSE GPLv3 y app-icon.png. La parte de datos usa las APIs de cada herramienta: el Codex App Server para las sesiones, los ficheros de autenticacion locales para Claude y OpenCode, y la base de datos de Cursor para sus eventos de facturacion.

## Arquitectura

- src-tauri/src/accounts.rs - el modelo de cuentas: Account, AccountsFile, AccountView, AccountsView, NewAccount, AccountEdit, con hydrate_codex, skeleton_codex_auth, apply_codex_tokens, codex_last_refresh, json_str_at. El "skeleton" es un account sin credenciales, solo metadatos.
- src-tauri/src/codex_sync.rs - la sincronizacion opcional entre maquinas: SyncConfig, ConfigInput, ConfigView, SyncTrigger, RoundReceiver, SyncPhase, con portable, restore_local_fields, profile, current. Hay fases y un receptor de rondas: la sincronizacion no es un push ciego.
- src-tauri/src/usage_archive.rs - el archivo de uso: EventTuple, DeletedMeta, UsageArchive, DeletedUsageRecord, UsageSlice, DeletedUsageRecord, con archive_dir, file_path, account_lock, deleted_mutation_lock. Bloqueos separados para lectura y para mutar borrados.
- src-tauri/src/codex_local.rs - el cliente Codex local: CodexClientConfig, CodexClientView, DesktopMatcher, con current, account_id_from_token, read_local_login, local_login_of_same_account, sync_auth_json, powershell_trim, windows_store_app_id, windows_store_install_location. Detecta la app de Microsoft Store en Windows.
- src-tauri/src/cursor_local.rs - el cliente Cursor: CursorClientConfig, CursorClientView, ScanProgress, ScanState, StepResult, ProfileAction, con auth_db_path, detect_candidates, resolve_exe_path, is_cursor_process, is_cursor_running, close_cursor.
- src-tauri/src/claude_desktop.rs - la app de escritorio de Claude: Snapshot, Journal, ReopenOnFailure, con pending, store_dir, journal_path, binding_path, machine_id, owner, auth_key, write_sealed. Hay un journal: si se cierra a la mitad, se reabre.
- src-tauri/src/codex_store.rs - el almacen de sincronizacion: Record, WireRecord, RemoteRecord, Device, DeviceView, con hash, random_id, session_id, validate.
- src-tauri/src/app_update.rs - el actualizador: Preferences, Failure, View, Runtime, con new, default, runtime, action, automatic, snapshot, change, fail.

## Las tres mejores ideas

1. **Cuentas como esqueletos: metadatos sin credenciales y credenciales por separado.** accounts.rs -> skeleton_codex_auth y apply_codex_tokens: existe una cuenta "vacia" que ocupa sitio en la UI y en las cuotas sin tener material sensible. Eso permite ver el parque completo de cuentas sin que el gestor de cuentas sea un archivo de secretos. Es el patron que MegaDaemon deberia aplicar al catalogo de proveedores y claves (api_registry.rs, api_key.rs).
2. **Journal de operaciones para reabrir tras un fallo.** claude_desktop.rs -> Journal y ReopenOnFailure, con write_sealed y pending. Antes de tocar la instalacion del cliente se escribe un diario; si el proceso muere, la siguiente ejecucion sabe que hay que terminar. Patron directamente aplicable a cualquier escritura delicada del daemon (por ejemplo al aplicar un parche al puente Antigravity).
3. **Bloqueos separados para lectura y para mutar borrados.** usage_archive.rs -> account_lock y deleted_mutation_lock, con read_archive_file y load. El archivo de uso se puede consultar sin bloquear las operaciones, pero los borrados se serializan. Es concurrencia fina, pero fina de verdad: es lo que evita que el panel de uso se congele cuando el archivado corre.

## Qué podría tomar MegaDaemon

- rust-core/src/api_registry.rs + rust-core/src/api_key.rs: el patron "cuenta sin credenciales" + "credencial aparte" para el catalogo de proveedores. Permite que la UI de MegaDaemon muestre el estado de todos los proveedores sin que ese estado sea un almacen de claves.
- rust-core/src/self_update.rs + rust-core/src/repair_entorno.rs: el Journal de claude_desktop.rs es el patron correcto para escribir de forma interrumpible (actualizaciones de config, parches, migraciones de esquema de base de datos).
- rust-core/src/call_recorder.rs (equivalente en MegaDaemon: logs.rs + call_recorder.rs): el archivo de uso con corte temporal y bloqueos finos.
- rust-core/src/android.rs / movil.rs: el concepto de "cliente local" (Codex, Cursor, Claude) como adaptador con su propia deteccion de instalacion y su propio login. MegaDaemon ya tiene varios bridges; el patron unifica como se detecta cada cliente.

Ganancia: un catalogo de proveedores y clientes con metadatos separados de secretos, escrituras interrumpibles que se retoman, y un historico de consumo consultable sin bloquear.

**Puerto directo:**
- `src-tauri/src/accounts.rs` (`default_auto_refresh_token, auto_refresh_token_enabled, json_str_at) -> `rust-core/src/api_registry.rs`
- `src-tauri/src/codex_sync.rs` (`default_use_proxy, portable, restore_local_fields) -> `rust-core/src/self_update.rs`
- `src-tauri/src/usage_archive.rs` (`to_tuple, from_tuple, archive_dir) -> `rust-core/src/call_recorder.rs`
- `src-tauri/src/codex_local.rs` (`current, account_id_from_token, read_local_login) -> `rust-core/src/android.rs`

## Riesgos

- **Reutilizacion:** GPL-3.0. **Puerto directo** del fichero (el conjunto enlazado queda GPL-3.0, hay que decirlo en la licencia del daemon; el upstream trae ademas `LICENSE-EXCEPTION`).
- **Manejo de credenciales de terceros**: lee ficheros de autenticacion de Codex, la base de datos de Cursor y el binding de la app de Claude. Cualquier replica tiene que usar el keyring del SO (como hacen los demas repos de la familia) y no tocar ficheros de credenciales en claro.
- **Sincronizacion entre maquinas**: el modo "sync GPT usage across your own machines" es un servidor con datos de uso. Cifrado de transporte, autenticacion por dispositivo (codex_store.rs -> Device) y.minimizacion de datos.
- **Madurez**: 216 ficheros, 3 estrellas. Sin tags ni releases visibles en la API.
