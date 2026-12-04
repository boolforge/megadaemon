# slastrina/tokenrunway

- URL: https://github.com/slastrina/tokenrunway
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-11-27
- Size: 133 files

## Que es

App de bandeja (menubar / system tray) que pone todas tus suscripciones de IA y cuentas de API en un solo sitio: cuanto queda, cuando se reinicia y si vas a tiempo de agotarlo. Un dashboard muestra donde gastan sus tokens los agentes. Claude, ChatGPT/Codex, Bedrock, Copilot, Cursor, Gemini y Grok. macOS, Windows y Linux. La novedad frente a los demas quota-dashboard es la prevision: no solo cuanto queda, sino si vas a quedarte sin margen antes de las seis.

## Stack

Workspace Rust con un crate de dominio (crates/tokenrunway-core) y la app Tauri (src-tauri/, src/). Persistencia con rusqlite, y una tabla de precios con esquema versionado que se puede reponer desde remoto (pricing.rs -> first_schema, parse_remote, bundled, with_remote, active, set_active). Frontend web con assets/ e i18n. Documentacion tecnica en SPEC.md, CHANGELOG.md, CLAUDE.md y packaging/. MIT.

## Arquitectura

- crates/tokenrunway-core/src/allowance/mod.rs - el modelo de allowance: Ctx, ProviderError, Money, Reading, Fetched, BoxFuture, con client, new, state, cause, problem, from_status, retry_after, network_error. El error de proveedor se convierte en un problema con codigo y reintento, no en una excepcion opaca.
- crates/tokenrunway-core/src/stats.rs - las estadisticas: Stats, Filter, IngestReport, Reader, H, Span, con open, open_with, in_memory, store, reprice, ingest, keeps. La palabra clave es reprice: se recalcula el coste cuando cambia la tabla de precios.
- crates/tokenrunway-core/src/store.rs - el almacen: Store, Agg, BranchPart, Call, SessionPart, SessionCall, con tokens, open, conn, init, reprice_if_needed, price_missing, cursors. El precio que falta se marca, no se inventa.
- crates/tokenrunway-core/src/pricing.rs - la tabla de precios: Price, LongContext, Table, Active, Cached, con first_schema, valid, parse_remote, bundled, with_remote, fnv. Hay una validacion del esquema y una version first_schema para migrar.
- crates/tokenrunway-core/src/rattleboard.rs - el rattleboard: PairLink, Info, Board, Note, Seen, con chip_name, status_chip, parse_pair, normalize_url, host_of. Es una vista compacta de que esta pasando ahora mismo (enlace a la sesion, estado, URL normalizada).
- crates/tokenrunway-core/src/view.rs - el modelo de vista: Status, AppView, LocalServer, LocalModel, HotSession, Tip, con defaults. La vista se deriva de un modelo, no se consulta a los proveedores.
- crates/tokenrunway-core/src/cli.rs - la salida de terminal: StatusFile, StatusSummary, StatusAccount, StatusWindow, Paint, GuardOpts, con data_dir, from_view, is_stale, wrap, bold, dim, status, money.
- src-tauri/src/commands.rs - los comandos Tauri: get_state, get_stats, get_harness, subscriptions, get_insights, get_session, get_dashboard, period_start, DashTarget.

## Las tres mejores ideas

1. **Repricear el historico cuando cambia la tabla de precios.** store.rs -> reprice_if_needed y stats.rs -> reprice, con el precio ausente marcado como price_missing. Es la decision correcta: los datos historicos se guardan como hechos (tokens, modelo, momento) y el dinero se deriva; cambiar la tabla de precios no reescribe el historico, lo reprecia. Aplicabilidad directa a price_table.rs de MegaDaemon.
2. **El error de proveedor es un objeto con causa, codigo y reintento.** allowance/mod.rs -> ProviderError con from_status, retry_after y network_error, y una funcion problem que lo traduce a algo mostrable. Es un contrato pequeno que evita el elifelse por proveedor en toda la app.
3. **La vista se deriva del modelo, no del proveedor.** view.rs -> AppView, Status, HotSession, Tip. La UI no sabe como se lee una cuota; solo sabe que hay un estado. Es la separacion que permite tener varios proveedores, varios renderizadores (menubar, dashboard, CLI) y un solo modelo.

## Qué podría tomar MegaDaemon

- rust-core/src/price_table.rs: guardar los hechos y derivar el coste (reprice), con el esquema versionado y validado (first_schema, valid). Es una mejora directa sobre una tabla de precios estatica.
- rust-core/src/quota_guard.rs: el contrato ProviderError con causa, problema y retry_after unifica los fallos de los distintos proveedores.
- rust-core/src/telemetria.rs + rust-core/src/agent_digest.rs: la derivacion de la vista a partir del modelo (AppView) y el hot session como concepto.
- rust-core/src/webui.rs: el mismo modelo puede alimentar la Web UI y la CLI sin duplicar la logica de negocio.

Ganancia: coste siempre recalculable desde los hechos, errores de proveedor con semantica uniforme, y una sola logica de negocio para varias superficies.

**Puerto directo:**
- `crates/tokenrunway-core/src/allowance/mod.rs` (`client, state, cause) -> `rust-core/src/price_table.rs`
- `crates/tokenrunway-core/src/stats.rs` (`is_empty, keeps, open) -> `rust-core/src/quota_guard.rs`
- `crates/tokenrunway-core/src/store.rs` (`tokens, open, conn) -> `rust-core/src/telemetria.rs`
- `crates/tokenrunway-core/src/pricing.rs` (`first_schema, valid, parse_remote) -> `rust-core/src/webui.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **La lectura de cuotas depende de endpoints no documentados** de cada proveedor: es el punto fragile de toda la familia. Tokenrunway lo asume y por eso trae tabla de precios versionada y cache.
- **Coste de la app cuando no hay datos**: sin lecturas correctas, el dashboard miente. El campo is_stale en cli.rs es la defensa; debe verse igual en la UI.
- **Madurez**: 133 ficheros, 1 estrella. El patron de reprice y modelo derivado es la parte que aporta.
