# Eden-Sun/agents-manager

- URL: https://github.com/Eden-Sun/agents-manager
- License: MIT | Language: Rust | Stars: 2 | Last push: 2026-12-03
- Size: 3222 files

## Que es
"AG Man": una página web para llevar un equipo entero de agentes de código (Claude Code, Codex, Grok, Antigravity y *"API advisors"*) desde tu escritorio, tablet o móvil. Un daemon local ligero con UI web embebida; los CLIs corren dentro de [herdr] (un gestor de workspaces de terminal tipo tmux) y el daemon les entrega los prompts y recibe las respuestas por los **hooks nativos** de cada CLI — así obtains mensajes estructurados y tarjetas de aprobación clicables, en vez de raspar el texto de la terminal.

## Stack
Rust (daemon) + React (UI web embebida). Axum (`topics` mencionan axum). `crates/am-base/` es el crate de dominio con ~300 módulos, incluyendo `db.rs` (SQLite via sqlx), `herdr*.rs` (integración con herdr), `capture/` (claude), `quota*.rs`, `ledger.rs`, `outbox*.rs`, `db/lineage.rs`. Build con `build.rs`; CI con tests daemon-specific (`*.daemon-tests-tests.rs`).

## Arquitectura
- `crates/am-base/src/db.rs` + `db/schema_guard.rs` + `db/lineage.rs` + `db/predicates.rs` + `db/turn_guard.rs` + `db/update_restart.rs` — persistencia SQLite con guardas.
- `crates/am-base/src/herdr.rs`, `herdr_relay.rs`, `herdr_observe.rs`, `herdr_shim.rs`, `herdr_maintenance.rs`, `herdr_version.rs`, `herdr_unit.rs` — la integración con herdr (pane, RPC, split/paste, mantenimiento).
- `crates/am-base/src/capture/claude.rs` — captura estructurada de la sesión de Claude.
- `crates/am-base/src/hook_inbox.rs` — el **buzón durable** de eventos de hook (ver idea 1).
- `crates/am-base/src/quota.rs`, `quota_claude.rs`, `quota_grok.rs`, `quota_agy.rs`, `quota_conversions.rs` — cuota por host y por tipo.
- `crates/am-base/src/ledger.rs` + `release_triage/` — el "libro de promesas" (ver idea 2).
- `crates/am-base/src/outbox.rs`, `outbox_remote.rs`, `outbox_delete.rs` — bandeja de salida (outbox).
- `crates/am-base/src/remote_health.rs`, `remote_purge.rs`, `remote_trash.rs`, `hosts.rs`, `kill_guard.rs`, `child_reconcile_safety.rs` — gestión de hosts remotos por SSH y de procesos hijo.

## Las tres mejores ideas
1. **Buzón durable de hooks: "durable" separado de "semántico"** (`crates/am-base/src/hook_inbox.rs`). El patrón documentado: local → `INSERT hook_events` → `COMMIT` → responder 200 → worker → `process()`; remoto → *claim* (leer sin borrar) → INSERT → COMMIT → borrar el remoto. El 200 significa "ya está en la base de datos"; si no se puede escribir, **no se devuelve 200** y el emisor encola el body en un spool para reintento. *Por qué es buena*: el patrón anterior ("validar token → tirar a background → responder 200") tenía una ventana en la que el daemon podía morir y perder el evento; en un producto que coordina agentes, perder un "Stop" significa un turno colgado para siempre. El propio doc-comment cuenta esa historia. *Dónde*: `crates/am-base/src/hook_inbox.rs`, con `hook_cmd.rs` como emisor que hace el spool.
2. **Guardia de deriva de schema por "DB nueva" como verdad** (`crates/am-base/src/db/schema_guard.rs`). En vez de registrar a mano el DDL esperado, se crea una **DB en memoria nueva**, se le corre las mismas migraciones, y se lee su `sqlite_master` como respuesta correcta; luego se compara con la DB real. Para tablas se comparan columnas y cláusulas de constraint (no el DDL literal, porque `ALTER TABLE ADD COLUMN` reescribe el `CREATE TABLE` guardado). *Por qué es buena*: es autocomprobación: si mañana alguien añade un módulo con sus propias tablas, la guardia lo cubre automáticamente sin registrarla. *Dónde*: `crates/am-base/src/db/schema_guard.rs`, función `check_drift`.
3. **El ledger de promesas con bloqueo optimista por `version`** (`crates/am-base/src/ledger.rs`). El ledger pertenece al *proyecto*, no al bot ni al historial. La ingesta es idempotente por `(project_id, source_message_id, ordinal)`; cualquier cambio (reclamar, devolver, reasignar, cambiar estado) se hace con `version` como lock optimista, y un conflicto de versión devuelve `LedgerError::VersionConflict`. Cada cambio escribe un `ledger_events`. *Por qué es buena*: convierte "lo que el agente prometió hacer" en una entidad de primer clase con trazabilidad y concurrencia segura — exactamente lo que falta en un daemon que promete y se olvida. *Dónde*: `crates/am-base/src/ledger.rs`, `patch_item_cas`.

## Qué podría tomar MegaDaemon
- **Buzón durable para eventos de hook**: es LA idea más transferible de este repo y de la tanda. En MegaDaemon, los hooks de subagentes (Claude Code, Codex) y los eventos de la Web UI deberían entrar por un spool transaccional: escribir primero, confirmar después, reintentar con idempotencia. Punto de integración: el módulo de ingestión de eventos de `rust-core/src/` (el que hoy probablemente hace "recibir y procesar").
- **Guardia de deriva de schema**: MegaDaemon tiene gates; una gate de schema de su base SQLite detectaría en el arranque que un módulo nuevo no migró una tabla. Punto de integración: el módulo de persistencia de `rust-core/src/`.
- **Ledger de promesas con versionado optimista**: el motor de auto-mejora de MegaDaemon promete acciones ("voy a corregir el fichero X"); un ledger las rastrea, evita duplicados y detecta conflictos cuando varios agentes tocan lo mismo. Punto de integración: el motor de auto-mejora / gestor de tareas en `rust-core/src/`.
- **Cuota por host con clave scopada** (`crates/am-base/src/quota.rs`): "bare on local, `<host>/…` remote" para que el statusLine de un bot remoto no aterrice en la fila local. Aplicable a la Web UI de MegaDaemon si distrae agentes en hosts distintos.
- **Pollers con presupuesto**: leer el statusLine de un pane es un `pane.read` barato (60 s) frente al RPC de app-server (300 s), y el propio repo documenta que la app-server mentía con el porcentaje. La idea: **eligi el cheapest signal que da la verdad**.

### Puerto directo

**Puerto directo:** `crates/am-base/src/hook_inbox.rs` (`dedupe_key`, `Accepted.accept`, `Pending.pending`) -> `rust-core/src/hooks_bridge.rs`.
**Puerto directo:** `crates/am-base/src/db/schema_guard.rs` (`check_drift_with`, `constraint_defs`, `normalize_sql`) -> `rust-core/src/store_manager.rs`.
**Puerto directo:** `crates/am-base/src/ledger.rs` (`LedgerItem`, `LedgerPatchOp`, `LedgerError::VersionConflict`) -> `rust-core/src/task_sync.rs`.
**Puerto directo:** `crates/am-base/src/quota.rs` (`quota_key`, `probe_lock`, `CODEX_PANE_POLL`) -> `rust-core/src/quota_guard.rs`.


**Puerto aplicado (2026-12-04):** la pieza vive en `rust-core/src/buzon_hooks.rs`, con 12 tests propios, en el commit `55264aae` (etiqueta `tanda2-buzon-hooks`). Va en un modulo propio y no en `hooks_bridge.rs` porque ese modulo lo comparten varias piezas y no se edita a lo bruto. Identidad de los eventos de hook: la llave de deduplicacion usa la marca del EMISOR y no la de llegada (si no, cada reenvio seria un evento nuevo), los eventos que se repiten dentro del mismo turno llevan discriminador propio y, sin identidad reconocible, el evento se acepta siempre.

**Puerto aplicado (2026-12-04, 2o puerto):** la pieza vive en `rust-core/src/deriva_schema.rs`, con 16 tests propios, en el commit `6d67aeb2` (etiqueta `tanda2-deriva-schema`). Va en un modulo propio y no en `store_manager.rs` porque ese modulo lo comparten varias piezas y no se edita a lo bruto. Guarda del esquema: la deriva se compara por columnas (no por el texto de creacion, que `ALTER TABLE` reescribe) y la huella del esquema esta clavada en el historico de versiones, asi que cambiar el esquema obliga a subir la version.
## Riesgos
- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).