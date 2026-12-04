# baiest/flowba

- URL: https://github.com/baiest/flowba
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 78 files

## Que es
Una app de escritorio local para **supervisar varias sesiones de Claude Code** desde una sola ventana: qué está haciendo cada agente, en qué proyecto, y qué necesita de ti. Una tarjeta por sesión, ordenadas por lo que te necesita; un **buzón de atención** donde quedan pendientes las peticiones de permiso, las esperas y los turnos que terminaron mientras no estabas; y la posibilidad de continuar o borrar sesiones. Todo en SQLite local, sin servidores ni telemetría.

## Stack
Rust + **Slint** (GUI declarativa) + SQLite. Arquitectura en capas: **dominio / aplicación / infraestructura / interfaz**, con puertos inyectados (la base de datos es sustituible) y un bus de eventos con observadores. Workspace pequeño: `src/domain.rs`, `src/application.rs` (+ `application/` con `ingest.rs`, `normalize.rs`, `observer.rs`, `observers.rs`, `overview.rs`, `poller.rs`, `ports.rs`, `timeline.rs`, `titles.rs`, `update.rs`, `view.rs`, `forget.rs`), `src/infrastructure.rs` (+ `sqlite.rs`, `claude_settings.rs`, `claude_titles.rs`, `hook_setup.rs`, `github_releases.rs`, `updater.rs`, `terminal.rs`, `clock.rs`, `memory.rs`, `paths.rs`, `preferences.rs`, `desktop.rs`), `src/gui.rs`. Un binario aparte: `src/bin/flowba-hook.rs`.

## Arquitectura
- El flujo es explícito en el README:
  `Claude Code ──hook (JSON on stdin)──▶ flowba-hook ──▶ SQLite ◀── Flowba (window)`
- `src/bin/flowba-hook.rs` — el hook: valida el JSON, lo normaliza y lo guarda **sin duplicados**; **nunca imprime nada y nunca falla**, para no molestar a Claude.
- `src/application/ingest.rs` + `normalize.rs` — la ingesta y la normalización de eventos; `observer.rs`/`observers.rs` — el bus de eventos con observadores; `ports.rs` — los puertos (la base de datos es un puerto intercambiable).
- `src/application/poller.rs` + `overview.rs` + `timeline.rs` + `titles.rs` — las proyecciones de lectura; la ventana lee la base **cada medio segundo** y proyecta sesiones, tarjetas y timeline.
- `src/infrastructure/hook_setup.rs` + `claude_settings.rs` — la instalación del hook en `~/.claude/settings.json`, **con copia de seguridad y sin tocar nada más**.
- `src/infrastructure/github_releases.rs` + `updater.rs` — auto-actualización con verificación SHA-256; es la única conexión a internet del producto.
- Tests por concepto en `tests/`: `ingest_observers.rs`, `normalize.rs`, `timeline_projection.rs`, `stores_contract.rs`, `hook_binary.rs`, `updater.rs`…

## Las tres mejores ideas
1. **El hook nunca imprime y nunca falla** (`src/bin/flowba-hook.rs`). Es un proceso externo invocado por Claude Code en cada evento: si escribe en stdout, ensucia la sesión del agente; si sale con código != 0, Claude lo trata como un fallo. El hook valida, normaliza, guarda sin duplicados y sale limpio. *Por qué es buena*: un integrador que no puede molestar es un integrador que se puede desplegar de verdad. *Dónde*: `src/bin/flowba-hook.rs`.
2. **Arquitectura en capas con puertos inyectados y bus de eventos con observadores** (`src/domain.rs`, `src/application/ports.rs`, `src/application/observer.rs`, `src/application/observers.rs`). La base de datos es un puerto; el hook, la UI y los observadores son adaptadores. *Por qué es buena*: permite testear la lógica de dominio sin SQLite y permite que la UI sea una proyección más (que lee cada 500 ms) y no una segunda fuente de verdad. *Dónde*: `src/application/ports.rs`, `src/application/observers.rs`.
3. **El buzón de atención: lo pendiente se ordena por necesidad, no por orden de llegada** (`src/application/overview.rs` y el concepto "attention inbox" del README). Permisos, esperas, bloqueos y turnos terminados en ausencia permanecen pendientes hasta que los atiendes; un turno largo que acaba en segundo plano hace parpadear la barra de tareas. *Por qué es buena*: es el patrón correcto para un daemon que supervisa varios agentes: la UI se ordena por **urgencia**, no por cronología. *Dónde*: `src/application/overview.rs`, la proyección en `src/application/view.rs`.

## Qué podría tomar MegaDaemon
- **El contrato "el hook no molesta"**: todos los puntos de integración de MegaDaemon con agentes externos (hooks de Claude Code, Codex, Antigravity) deberían cumplir: entrada JSON tolerante, salida limpia, código 0 siempre, idempotencia (sin duplicados). Punto de integración: el módulo de ingestión de hooks en `rust-core/src/`.
- **Proyección en vez de fuente de verdad**: la Web UI de MegaDaemon debería ser una proyección del estado del daemon (leer, no mandar). Punto de integración: la API de la Web UI en `rust-core/src/`.
- **El buzón de atención**: ordenar la UI de MegaDaemon por "qué necesita el usuario ahora" (aprobaciones pendientes, gates fallidos, sesiones bloqueadas) en vez de por orden cronológico. Punto de integración: el endpoint de "pendientes" de la Web UI y el módulo de gates de `rust-core/src/`.
- **Única conexión a internet para auto-actualización, con SHA-256**: si el daemon se actualiza solo, ese es el único tráfico saliente permitido.
- **Instalación de hooks con backup y sin tocar el resto**: cuando MegaDaemon registre sus hooks en un fichero de configuración ajeno, debe hacerlo de forma quirúrgica (backup + merge, no sobrescribir).

### Puerto directo

**Puerto directo:** `src/bin/flowba-hook.rs` (`run_hook_mode`, `ingest_stdin`, `parse_options`) -> `rust-core/src/hooks_bridge.rs`.
**Puerto directo:** `src/application/ports.rs` (`EventStore`, `AppendOutcome`, `StoreResult`) -> `rust-core/src/store_manager.rs`.
**Puerto directo:** `src/application/observers.rs` (`SessionTracker`, `DigestRecorder`, `TimelineFeed`) -> `rust-core/src/eventos.rs`.
**Puerto directo:** `src/application/overview.rs` (`build_cards`, `need_of`, `SessionCard`, `fold`) -> `rust-core/src/webui.rs`.

## Riesgos
- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).