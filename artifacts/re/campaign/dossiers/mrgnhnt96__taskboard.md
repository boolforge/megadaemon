# mrgnhnt96/taskboard

- URL: https://github.com/mrgnhnt96/taskboard
- License: unknown (sin LICENSE en la raiz; el unico del arbol es vendor/gpui-base/, vendorizado) | Language: Rust | Stars: 1 | Last push: 2026-12-03
- Size: 1088 files

## Que es
Una app nativa de macOS (Rust + GPUI) que es un **tablero de tareas para sesiones de Claude Code** que corren en la terminal Midna. Muestra qué está haciendo cada terminal de Claude y guarda el trabajo en cola: tareas, objetivos (grupos ordenados de tareas) y un backlog de issues que los agentes encontraron por el camino. Arranca terminales de Claude para las tareas encoladas, les da un *handoff* (todo lo que una terminal nueva necesita para retomar) y un plugin de Claude Code reporta turnos, commits, checkpoints, preguntas y resultados al tablero. Si una terminal se cierra antes de terminar, la siguiente continúa desde el contexto guardado.

## Stack
Rust + GPUI (vía `gpui-kit`). Workspace de tres piezas: `crates/taskboardd` (daemon), `crates/taskboard-cli` (la CLI `tb`), `crates/taskboard-app` (la ventana). SQLite para el estado. Plugin de Claude Code en `plugin/` (hooks, shim `bin/tb`, skill `task-board`). El daemon corre como LaunchAgent en `127.0.0.1:8792/tasks/api`. MacOS.

## Arquitectura
- `crates/taskboardd` — el daemon: SQLite, la API JSON, el runner que arranca terminales, y el sync con Midna. La app lo lanza como LaunchAgent, así que sigue funcionando con la ventana cerrada.
- `crates/taskboard-cli` — `tb`: la CLI para agentes (`tb` dentro de sesiones de Claude), los hooks (`tb hook <Event>`) y la status line (`tb statusline`).
- `crates/taskboard-app` — la ventana: board, goals, backlog, sessions, paneles de tarea e issue, formularios, horas de trabajo. `ui/recap/` para el recapitulado; `ui/goal/` (waves, pool, review, lists, attached).
- Docs como contratos: `docs/API.md`, `docs/HOOKS.md` (comandos del usuario que corren en cada paso y pueden parar o saltar un paso), `docs/STREAM.md` (eventos de trabajo que se postean: PR, build, push, Jira), `docs/REVIEW-PROTOCOL.md` (contrato con el revisor pre-PR del proyecto), `docs/RELEASING.md`, `docs/CUTOVER.md`, `docs/PARITY.md` (auditoría de la app contra el board web que reemplaza, con los tests que sostienen cada comportamiento).
- Todo lo específico vive en `~/.config/taskboard/config.toml`: sin nombres, hosts ni ids de Jira compilados.

## Las tres mejores ideas
1. **El handoff como contrato explícito de reanudación** (`crates/taskboardd`, el runner; documentado en el README). Cada tarea encolada lleva un *handoff*: todo lo que una terminal nueva necesita para retomarla. Si una terminal muere, la siguiente continúa desde el contexto guardado. *Por qué es buena*: la reanudación entre agentes es el punto donde los daemons suelen perder el trabajo; convertir el handoff en un artefacto explícito (no en estado implícito) es la solución. *Dónde*: el runner de `crates/taskboardd` y `crates/taskboard-cli/src/` (`client.rs`, `hook.rs`).
2. **Hooks del usuario en cada paso del flujo, con capacidad de parar o saltar** (`docs/HOOKS.md`, `hooks.json`). El board ejecuta los comandos del usuario en cada transición del flujo y un hook puede detener o saltarse el paso. *Por qué es buena*: convierte el flujo de trabajo en algo programable por el usuario sin tocar el daemon, y cada paso es un punto de control observable. *Dónde*: `crates/taskboard-cli/src/hook.rs` + el dispatcher de `docs/HOOKS.md`.
3. **Paridad auditada: cada comportamiento de la UI está sostenido por un test** (`docs/PARITY.md` + `crates/taskboard-app/src/parity.rs`). El README explica que el repo es una reescritura Rust de una herramienta Python previa y que `PARITY.md` es la auditoría de la app contra el board web que reemplaza, con los tests que mantienen cada comportamiento. *Por qué es buena*: es una forma de hacer una reescritura sin perder comportamiento, y de dejar la prueba de la equivalencia en el repo. *Dónde*: `crates/taskboard-app/src/parity.rs`, `docs/PARITY.md`.

## Qué podría tomar MegaDaemon
- **Handoff explícito para retomar tareas**: cuando el motor de delegación de MegaDaemon lance un subagente y éste se caiga o se reinicie el daemon, el trabajo debería poder continuar desde un handoff persistido, no desde cero. Punto de integración: el gestor de tareas del motor de delegación en `rust-core/src/`.
- **Hooks de usuario por paso del flujo**: el gate de MegaDaemon debería permitir al usuario enganchar sus propias comprobaciones (lint, tests, un script propio) en cada transición: "antes de aplicar esta mejora, ejecuta esto". Punto de integración: el módulo de gates de `rust-core/src/`.
- **Contrato de revisión independiente (`docs/REVIEW-PROTOCOL.md`)**: un protocolo explícito entre el daemon y el revisor de código del proyecto, con roles separados. Para el motor de auto-mejora de MegaDaemon, esto es exactamente la separación "el agente que propone vs. el verificador que valida". Punto de integración: el módulo de auto-mejora y su gate.
- **Configuración 100% externa**: nada de nombres de repos ni hosts compilados. Punto de integración: el módulo de configuración de `rust-core/src/`.
- **Daemon como servicio, UI como cliente**: la app es sólo un cliente del daemon; el daemon sobrevive a la ventana cerrada. Es el mismo modelo que MegaDaemon (daemon + Web UI). La lección: **el daemon debe ser útil sin UI** — útil para un agente, para un cron, para otro host.

### Puerto directo

*Sin permiso de copia: las rutas de abajo son la especificación a reimplementar (200-400 líneas por idea), no ficheros a copiar.*

**Puerto directo:** `crates/taskboard-cli/src/hook.rs` (`CONTEXT_EVENTS`, `MAX_CONTEXT`, `MAX_REPLY`) -> `rust-core/src/hooks_bridge.rs`.
**Puerto directo:** `crates/taskboard-cli/src/client.rs` (`spool_write`, `spool_claimed`, `request_progress`) -> `rust-core/src/hooks_bridge.rs`.
**Puerto directo:** `crates/taskboardd/src/prhost/limit.rs` (`HostConfig`, `default_budget`, `WRITE_LINE`, `READ_WINDOW_SECS`) -> `rust-core/src/quota_guard.rs`.
**Puerto directo:** `crates/taskboard-app/src/parity.rs` (`Golden`, `Recording`, `frozen_now`) -> `rust-core/src/board.rs`.

## Riesgos
- **Reutilizacion:** sin fichero LICENSE en la raiz (no hay permiso de copia por defecto). **Puerto por reimplementacion**: son 200-400 lineas y se hace en una tarde.