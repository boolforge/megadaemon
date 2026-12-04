# Caffrey-Li/ankou-app

- URL: https://github.com/Caffrey-Li/ankou-app
- License: Apache-2.0 | Language: Rust | Stars: 0 | Last push: 2026-11-30
- Size: 340 files

## Que es

"安扣助手" (Ankou): app de escritorio multiplataforma (Tauri 2 + Rust + React/TypeScript) que da una vista unificada del uso y las cuotas de las herramientas de IA locales, permite el **handoff de contexto** entre conversaciones largas (te avisa cuando el contexto se llena, genera un resumen y lo pasa a una conversacion nueva), y ofrece limpieza de espacio segura en disco. Todo local, con la API key solo en el keychain del sistema. Soporta ChatGPT/Codex, Claude (escritorio y Code), Cursor, DeepSeek, Antigravity, WorkBuddy/CodeBuddy, Grok Bot, Gemini y Muse.

## Stack

Tauri 2 con un crate de dominio (crates/core) y otro de adaptadores por herramienta (crates/adapters: antigravity, claude, codex, cursor, dsh, grokbot, workbuddy), la capa de app en app/ (comandos IPC, ventanas, bandeja, actualizaciones) y el frontend React en ui/ con tests automatizados. El build es npm ci / npm run tauri dev / cargo test --workspace --locked. La gestion de objetos y el proceso de revision por fases estan documentados en una serie de ficheros PLAN-M2..M6 y REVIEW-M0..M6-prep, que es la forma del repo de dejar constancia de cada milestone.

## Arquitectura

- crates/core/src/guard.rs - el guardia de permisos: ToolId, Capability, GrantId, PathScope, Grant, FileMeta, con is_write, to_hex, from_hex, io_kind_text, io_err, now. **Es la pieza central**: cada ruta que se lee o se borra pasa por un Grant emitido para una capacidad concreta y un ambito (PathScope).
- crates/core/src/space.rs - el escaner de espacio: SpaceClass, CleanEntry, Scan, SpaceError, RunningView, Trasher, con cleanup_patterns, ui_entry, scan_label, classify, scan, canonical_bytes, content_changed. La comprobacion content_changed antes de borrar evita destruir algo que ha cambiado desde el escaneo.
- crates/core/src/store.rs - el almacen: SummaryMode, Appearance, Settings, GrantStatus, ToolPresence, StoredGrant, con open_with_offset, local_today, offset_secs, guard.
- crates/core/src/sysdata.rs - el inventario: Side, Action, Base, Filter, Item, ItemState, con item, plain_name, keeps, measure, allocated, root_path, real_dir. Hay una lista de lo que NO se toca (protected).
- crates/core/src/present.rs - la capa de presentacion: RecordAccess, UsageFacts, UsageCard, UsageDay, UsageDetail, UsagePage, con present_usage, total_reason, balance_card, month_start, range_label, counted_detail, gap_detail. Separa el dato del formato, y explica los huecos ("gap_detail").
- app/src/handoff.rs - el handoff de contexto: ConversationRow, SourceStatus, Auth, ServerAttempt, LocalRead, ConversationPage, con codex_status, bot_status, conversation_auth, list_conversations, prepare_handoff, begin_summary, send_summary, prepare_deeplink. Hay lectura local y envio opcional a un servidor.
- app/src/collect.rs - la recoleccion: RefreshKind, ServerProbe, LiveServer, End, DsBotSource, HarnessSessions, con due, start, refresh_skipped, spawn_refresh, start_manual.
- app/src/icons.rs - la resolucion de iconos por aplicacion: ToolIcon, Located, con locate, exact_named_app, app_with_bundle_id, assemble.

## Las tres mejores ideas

1. **El Guardia: cada ruta, una capacidad y un ambito.** guard.rs -> Capability, GrantId, PathScope, Grant. El acceso a ficheros no es "leer o borrar", es "esta operacion concreta sobre este path". Los ficheros de credenciales (auth.json, .credentials*, models.json) se rechazan, los enlaces simbolicos fuera de raiz se rechazan y los directorios no autorizados se rechazan. Es el patron mas completo del lote para "limpiar disco sin destruir nada", y aplica de lleno a MegaDaemon.
2. **La limpieza verifica que el contenido no ha cambiado.** space.rs -> content_changed y canonical_bytes: antes de borrar, se comprueba que el fichero es el mismo que se escaneo. Es la diferencia entre "limpiar" y "borrar lo que ha cambiado".
3. **La presentacion explica los huecos.** present.rs -> gap_detail y counted_detail: la vista no solo muestra el total, explica por que hay un hueco en los datos (por ejemplo, un dia en el que la app no estaba abierta). Es honestidad en la UI, y es lo que evita que el usuario tome decisiones sobre datos incompletos sin saberlo.

## Qué podría tomar MegaDaemon

- rust-core/src/capability.rs + rust-core/src/capacidades.rs + rust-core/src/secretos.rs: el modelo Capability + Grant + PathScope es la forma correcta de que el daemon diga "puedo hacer esto aqui" y de denegar el resto. Es la evolucion natural del gate de MegaDaemon.
- rust-core/src/crypto_scan.rs + rust-core/src/backup_engine.rs: la limpieza con verificacion de contenido y lista de lo protegido.
- rust-core/src/contexto.rs: el handoff de contexto (avisar cuando se llena, resumir y continuar en otro sitio) es un caso de uso real de la compactacion de MegaDaemon (compaction_epoch.rs), resuelto como producto y no solo como mecanismo.
- rust-core/src/telemetria.rs: la idea de "explicar los huecos" en los datos de uso.

Ganancia: un modelo de permisos por capacidad y ambito, una limpieza que nunca borra lo que no escaneo, y datos de uso que explican sus propias lagunas.

**Puerto directo:**
- `crates/core/src/guard.rs` (`Capability, Grant, PathScope, ConfirmToken, is_write, to_hex, from_hex) -> `rust-core/src/authorization_grants.rs` (YA TRASPLANTADO: 12 tests, crate aislado validado; destino anunciado capability.rs)
- `crates/core/src/space.rs` (`cleanup_patterns, ui_entry, scan_label) -> `rust-core/src/crypto_scan.rs`
- `crates/core/src/store.rs` (`open, open_with_offset, local_today) -> `rust-core/src/contexto.rs`
- `crates/core/src/sysdata.rs` (`item, plain_name, keeps) -> `rust-core/src/telemetria.rs`

## Riesgos

- **Reutilizacion:** Apache-2.0. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Borrar ficheros de otros programas**: por bien implementado que sea el guardia, la app borra caches de herramientas de terceros. Un fallo de clasificacion (SpaceClass) destruye trabajo del usuario. El diseno (protected + content_changed + doble confirmacion) es lo que hay que replicar, no solo el codigo.
- **Superficie grande de integracion**: siete adaptadores de herramientas distintas. Cada uno es un punto de rotura.
- **Madurez**: 0 estrellas, y el propio repo publica sus REVIEWS por milestone, lo cual es transparente pero indica que la revision final no ha ocurrido.
