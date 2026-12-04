# gglucass/headroom-desktop

- URL: https://github.com/gglucass/headroom-desktop
- License: MIT | Language: Rust | Stars: 660 | Last push: 2026-12-03
- Size: 274 files

## Que es

App de bandeja (menu bar / system tray) para macOS, Windows y Linux que corta a la mitad el coste de tokens de Claude Code y Codex con un pipeline local de compresion de salidas de herramientas, logs y boilerplate. La compresion es reversible: el modelo puede recuperar el contenido original cuando lo pide. Es la version "GUI" del mismo producto que halv-ai/halv reempaqueta, y comparte con el la misma idea central: el contexto que el agente consume es el recurso caro, y se puede comprimir sin perder informacion.

## Stack

Tauri 2 (src-tauri/) con frontend React + TypeScript (src/, src/components/), proxy local en Rust que intercepta las llamadas al proveedor, y un runtime Python de compresion (docs/, bench/, research/). Packaging multiplataforma (packaging/), instaladores firmados y notarizados en macOS, AppImage y deb en Linux. El README documenta un "agent runbook" para que un agente instalandolo sepa que pasos son de shell y cual requiere a la persona, y expone un endpoint de salud (GET /stats en 127.0.0.1:6767).

## Arquitectura

- src-tauri/src/proxy_intercept.rs - el intercepto: donde se Captura la peticion, se inyecta el pipeline de compresion y se restaura lo que el modelo pida.
- src-tauri/src/models.rs - el modelo de datos: ToolStatus, ManagedTool, PipelineStageMetric, UsageOutcome, UsageEvent, ClientHealth, con context_tokens y new_input / apply_new_input_basis. El pipeline se mide por etapa.
- src-tauri/src/pricing.rs - la tabla de precios y la atribucion del gasto: LocalPricingState, IdentityPayload, IdentityFingerprint, GraceResponse, ClaudeOauthProfile. Asocia cada peticion a una identidad y a un precio.
- src-tauri/src/output_savings.rs - el libro de economias: Accum, Baseline, Ledger, OutputEstimate, LedgerEstimate, HoldoutStratum, con baseline_for y shaped. Distingue lo medido de lo estimado y usa una muestra de control (holdout) para no autoengañarse.
- src-tauri/src/activity_facts.rs - hechos derivados del trabajo: TipSignals, WeeklyTotals, ProjectBulletSnapshot, DailyRecordFact, PersistedActivityFacts, con weekly_pace.
- src-tauri/src/logging.rs - logger de fichero con rotacion y clasificacion de fallos no reportables: is_transient_transport_error, is_disk_full, is_updater_endpoint_error, is_system_fd_exhaustion, is_unreportable.
- src-tauri/src/memory_scrubber.rs - limpieza de memoria/sensibilidad en lo que se guarda.
- src-tauri/src/claude_wrapper.rs / claude_cli.rs / claude_statusline.rs - integracion con el CLI de Claude.
- src-tauri/src/client_adapters.rs - adaptadores por cliente (Claude Code, Codex, OpenCode, Grok).
- src-tauri/src/savings_canary.rs - canario de verificacion del ahorro.
- src-tauri/src/port_conflict.rs, backend_port.rs, wsl_probe.rs, tool_manager.rs, usage_counters.rs - operacion.

## Las tres mejores ideas

1. **La compresion es reversible y el pipeline se mide por etapa.** models.rs -> PipelineStageMetric y context_tokens; output_savings.rs -> Ledger y HoldoutStratum. El agente puede pedir el original y el daemon lo devuelve. Lo importante para MegaDaemon no es comprimir tokens, es la disciplina de medir cada etapa del pipeline con una muestra de control, para no creer un ahorro que no existe.
2. **Clasificar los fallos que NO son errores del producto.** logging.rs -> is_unreportable, is_disk_full, is_system_fd_exhaustion, is_updater_endpoint_error. Un daemon que reporta "fallo" por un disco lleno entrena al usuario a ignorar alertas. Es un gate de fiabilidad aplicable directamente a la telemetria de MegaDaemon (telemetria.rs, alerts.rs).
3. **Un runbook para agentes que instalan la app, con un unico paso humano.** El README define GET /stats como deteccion y publica extraheadroom.com/llms.txt como resumen legible por maquina. Es la misma disciplina que usan las apps de este lote (crabwatch, plugcheck, mdoc): "si eres un agente, haz esto".

## Qué podría tomar MegaDaemon

- rust-core/src/contexto.rs + rust-core/src/compaction_epoch.rs: la compresion reversible por etapas con metricas es la evolucion natural de la compactacion de MegaDaemon: comprimir el contexto que entra al modelo, guardar el original para poder restituirlo.
- rust-core/src/telemetria.rs + rust-core/src/alerts.rs: el clasificador de fallos no reportables evita el ruido en las alertas del daemon.
- rust-core/src/price_table.rs + rust-core/src/quota_guard.rs: la atribucion por identidad (IdentityFingerprint) y el calculo de precio real por peticion permiten mostrar el coste real de cada agente, no una media.
- rust-core/src/llm_gateway.rs: el proxy local con intercepto es el sitio natural donde insertar el pipeline de compresion.

Ganancia: menos tokens por turno sin perder informacion, con la economia medida y no estimada, y con el original disponible bajo demanda.

**Puerto directo:**
- `src-tauri/src/proxy_intercept.rs` -> `rust-core/src/contexto.rs`
- `src-tauri/src/models.rs` (`context_tokens, new_input, apply_new_input_basis) -> `rust-core/src/telemetria.rs`
- `src-tauri/src/pricing.rs` (`is_transient_transport_error, transport_failure, is_local_filter_drop) -> `rust-core/src/price_table.rs`
- `src-tauri/src/output_savings.rs` (`qmean, qvar, mean) -> `rust-core/src/llm_gateway.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Riesgo de perdida semantica**: comprimir salidas de herramientas puede eliminar detalle que el modelo necesitaba. El diseno lo mitiga con reversibilidad y canario, pero un port sin el holdout seria peligroso.
- **Proxy que intercepta credenciales**: el daemon ve el trafico del agente, incluidas las claves. Cualquier integracion en MegaDaemon tiene que respetar el modulo de secretos (secretos.rs, api_key.rs, redact_forma.rs).
- **Dependencia del runtime Python**: el pipeline de compresion es Python; portarlo a Rust es trabajo real, no un port de fichero.
