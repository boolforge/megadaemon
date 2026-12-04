# DennisRom001/QuotaPulse

- URL: https://github.com/DennisRom001/QuotaPulse
- License: MIT | Language: Rust + TypeScript (Tauri 2) | Stars: 4 | Last push: 2026-11-25
- Size: 191 files (55 `.rs`, 38 `.tsx`, 25 `.ts`), 2,4 MB

## Que es
Monitor de cuota de IA en tiempo real para Windows, macOS y Linux: la cuota restante y la hora de reinicio de **Claude Code, ChatGPT/Codex CLI, Gemini, Cursor y LiteLLM** en una ventana pequeña o en una "cápsula" flotante. Local-first, sin telemetría. Además calcula **cuánto costaría** el tráfico con API en lugar de con suscripción, y cuánto se ahorra por las lecturas de caché.

## Stack
Tauri 2 con `src-tauri/src/` (`usage_scanners.rs`, `usage/store.rs`, `pricing.rs`, `tray.rs`, `exporter.rs`, `alert_engine`, `budgets`, `capsule`, `claude_login`) y `src-tauri/src/providers/` con un directorio por proveedor (incluido `providers/antigravity/mod.rs`). Front React (`src/components/` con `capsule/`, `charts/`, `comparison/`, `insights/`, `activity/`, `glass/`). Documentación de producto y arquitectura (`PRODUCT.md`, `ARCHITECTURE.md`, `DESIGN.md`), `.impeccable/` (checklist de calidad), `litellm-requirements.txt`, `start-litellm.bat`.

## Arquitectura
- `src-tauri/src/usage_scanners.rs` — los escáneres: `ClaudeCostSnapshot`, `ClaudeDailyUsagePoint`, `ClaudeModelDailyUsagePoint`, `CodexCostSnapshot`, `CodexDailyUsagePoint`, `CodexModelDailyUsagePoint`, con `activity_cache`/`invalidate_activity_cache`. Cada agente se lee de **sus propios ficheros locales**.
- `src-tauri/src/providers/<proveedor>/` — un descriptor por proveedor (`descriptor`, `live_fetcher`, `gemini_quota`, `gemini_api_key`, `gemini_desktop`, `antigravity_installed`): **la cuota se pide al sitio oficial de cada agente**, la descriptiva de la instalación es local.
- `src-tauri/src/pricing.rs` — el precio: `claude_rates`, `codex_rates`, `antigravity_rates`, `cache_rates`, `cache_savings_usd`, `claude_cost_usd`, `codex_cost_usd`, `antigravity_cost_usd`.
- `src-tauri/src/usage/store.rs` — el almacén: `UsageStore`, `init_schema`, `migrate`, `purge_legacy_rows`, `save_snapshot`, `get_snapshot`, `get_all_snapshots`.
- `src-tauri/src/tray.rs` — la cápsula: `TrayState`, `format_pct`, `format_reset`, `ProviderBadge`, `badge_tooltip`.
- `src-tauri/src/exporter.rs` — informes exportables en CSV, JSON y HTML (`export_report`, `render_csv`, `render_json`, `render_html`).
- `alert_engine` y `budgets` — presupuestos y alertas.

## Las tres mejores ideas
1. **El precio del subscription se compara con el precio de la API, y la caché se cuenta como ahorro.** `pricing.rs` (`cache_rates`, `cache_savings_usd`, `claude_cost_usd`, `codex_cost_usd`) convierte el consumo real en dinero. La idea: **el coste de la suscripción deja de ser invisible cuando se traduce a "esto habría costado X"**. Dónde vive: `src-tauri/src/pricing.rs`.
2. **Un descriptor por proveedor: la cuota oficial y la instalación local son dos fuentes distintas.** `providers/antigravity/mod.rs` (`descriptor`, `live_fetcher`, `gemini_quota`, `antigravity_installed`) separa "qué cuota tienes" de "qué tienes instalado". La idea: **el mismo modelo de cuota para proveedores heterogéneos, con fuentes declaradas por proveedor**. Dónde vive: `src-tauri/src/providers/`.
3. **Instantáneas con migraciones y purga de filas antiguas.** `usage/store.rs` (`migrate`, `purge_legacy_rows`, `save_snapshot`, `get_all_snapshots`) guarda el histórico como instantáneas y limpia lo que ya no aplica. La idea: **el histórico de uso es una serie de instantáneas, no un contador mutable**. Dónde vive: `src-tauri/src/usage/store.rs`.

## Qué podría tomar MegaDaemon
- **Traducir cuota a dinero, con el ahorro por caché como métrica.** `rust-core/src/gasto_datos.rs`, `price_table.rs` y `delegate.rs` (`price_provenance`, `pricing_stale`) ya tienen el precio con procedencia; añadir `cache_savings` (lo que ahorra la caché de prompt) haría visible el valor de la afinidad de cuenta que `dhkts1/tcr` mide. Concreto: `rust-core/src/gasto_datos.rs` + `rust-core/src/price_table.rs`.
- **Un descriptor por proveedor con fuentes declaradas.** `rust-core/src/provider_catalog.rs` y `api_registry.rs` son el sitio: para cada proveedor, "qué sé de él localmente" y "qué tengo que preguntarle". Concreto: `rust-core/src/provider_catalog.rs`.
- **Histórico como instantáneas con migración.** Concreto: `rust-core/src/state_dir.rs` + `store_manager.rs`.
- **Presupuestos y alertas con niveles.** `rust-core/src/quota_guard.rs` (`Nivel`, `umbral_aviso/ahorro/pausa`, `cooldown_tasa`) ya tiene la mecánica; la idea de "presupuesto" por periodo es el complemento. Concreto: `rust-core/src/quota_guard.rs`.


**Puerto directo:** `src-tauri/src/pricing.rs` (`cache_savings_usd`, `cache_break_even_ratio`, `per_million`) -> `rust-core/src/gasto_datos.rs` (el ahorro por caché como métrica de primera clase).

**Puerto directo:** `src-tauri/src/providers/antigravity/mod.rs` (`descriptor`, `gemini_quota`, `live_fetcher`, `collect_sources`) -> `rust-core/src/provider_catalog.rs` (un descriptor por proveedor: cuota oficial y estado local como fuentes distintas).

**Puerto directo:** `src-tauri/src/providers/claude/mod.rs` (`log_parser`, `oauth_fetcher`, `local_log_snapshot`, `snapshot_from_api`) -> `rust-core/src/providers.rs` (uso desde el log local y cuota desde la API oficial del agente).

**Puerto directo:** `src-tauri/src/usage/store.rs` (`UsageStore`, `migrate`, `save_snapshot`, `purge_legacy_rows`) -> `rust-core/src/state_dir.rs` (histórico de uso como instantáneas con migración).

**Puerto directo:** `src-tauri/src/exporter.rs` (`render_csv`, `render_json`, `render_html`, `export_report`) -> `rust-core/src/webui.rs` (informe de cuota exportable en tres formatos).

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`).
- **Dependencia de endpoints internos de proveedor**: la cuota de Claude, ChatGPT o Gemini no tiene contrato estable; el repo lo asume y por eso usa "live_fetcher" por proveedor, que se rompe sin aviso. En MegaDaemon, `model_catalog.rs` y `catalogo_vivo.rs` deben tratar esos datos como *provisionales* y marcar su antigüedad (que `delegate.rs` ya hace con `pricing_stale`).
- **Precios embebidos en el código**: `pricing.rs` lleva las tarifas; se obsolecen y, si nadie lo vigila, mienten. La regla de `price_provenance` de MegaDaemon (precio + procedencia + caducidad) es mejor que esta.
- **Producto pequeño y reciente** (4 estrellas, 191 ficheros): hay que tomar las ideas, no la implementación.
- **Coste de mantener tres plataformas** (Windows/macOS/Linux) para un widget.
