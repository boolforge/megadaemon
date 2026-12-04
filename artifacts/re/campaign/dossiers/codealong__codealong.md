# codealong/codealong

- URL: https://github.com/codealong/codealong
- License: Apache-2.0 | Language: Rust (+ TypeScript/React, Tauri) | Stars: 78 | Last push: 2026-12-03
- Size: 1870 files (437 `.rs`, 441 `.js`, 420 `.ts`, 203 `.tsx`, 125 `.css`), 173 MB

## Que es
"Todos los agentes de código que ejecutas, en una ventana": una app libre para macOS y Linux que reúne Claude Code, Codex, OpenCode, **Antigravity** y Cursor, en todas tus cuentas y máquinas. Desde la muesca del MacBook se responde a lo que un agente pregunta (un push, una pregunta, una PR ya revisada) y se arranca trabajo desde cualquier app, en la cuenta que tenga sitio. Funciona **al lado** de los agentes que ya usas: en tu terminal y en sus apps de escritorio. El público es el equipo que ya tiene muchas suscripciones y quiere un único punto de control.

## Stack
Tauri con el motor en `src-tauri/crates/engine/src/` (ACP, Claude, Antigravity, peers, horarios) y front `src/` con `src/wire/types.ts` para el protocolo con la UI. `.claude/rules/` con **31 reglas** del proyecto, `.claude/skills/release/`, `plugin/` con skills de usuario (`codealong`, `coordinate`, `meetings`, `orchestrate`, `visualize`) y `plugin/hooks/`. `design/`, `docs/`, `scripts/` (28) y `public/logos/`.

## Arquitectura
- `src-tauri/crates/engine/src/acp.rs` + `acp/steer.rs` + `acp/handover.rs` — el núcleo ACP: **dirigir** una sesión en curso (`steer`) y **entregarla** a otro actor (`handover`).
- `src-tauri/crates/engine/src/autoreview.rs` — revisión automática de pull requests.
- `src-tauri/crates/engine/src/antigravity/mod.rs` — soporte de Antigravity como un más de los agentes.
- `src-tauri/crates/engine/src/peers.rs` — agentes en distintas máquinas.
- `src-tauri/crates/engine/src/schedules/runner.rs` — trabajo programado.
- `src-tauri/crates/engine/src/claude/transcript.rs` — lectura de la transcripción de Claude.
- `src-tauri/crates/engine/src/start.rs`, `send.rs`, `config.rs` — arranque, envío y configuración.
- `src/wire/types.ts` — el contrato entre el motor y la interfaz.

## Las tres mejores ideas
1. **Dirigir y entregar sesiones en vez de sólo observarlas.** `acp/steer.rs` (inyectar una instrucción en un turno que ya está corriendo) y `acp/handover.rs` (pasar la sesión a otro agente) son primitivas de primer nivel. La idea: **un orquestador que sólo lanza y espera es un orquestador ciego; el control del turno en curso es lo que lo hace útil**. Dónde vive: `src-tauri/crates/engine/src/acp/`.
2. **La pregunta del agente se responde desde la muesca, sin cambiar de ventana.** El flujo de "lo que espera a tu decisión" (push permitido, pregunta respondida, PR aprobada) resuelto desde una superficie siempre visible. La idea: **la cola de decisiones del agente es un objeto de primera clase de la UI**. Dónde vive: `src/` + `src/wire/types.ts`.
3. **Skills de orquestación como producto.** `plugin/skills/` incluye `coordinate`, `orchestrate`, `meetings` y `visualize`: las tareas de coordinar agentes son *habilidades* que el usuario puede activar, no funciones escondidas. La idea: **el orquestador se explica mediante skills que el usuario puede leer y editar**. Dónde vive: `plugin/skills/`.

## Qué podría tomar MegaDaemon
- **Steer: dirigir un turno en curso.** `rust-core/src/agent_loop.rs` y `subagentes.rs` ejecutan turnos; poder inyectar una instrucción en un turno que ya está en marcha (sin matarlo) es una capacidad que MegaDaemon no tiene y que el móvil necesitaría. Concreto: `rust-core/src/agent_loop.rs` + `rust-core/src/subagentes.rs`.
- **Comparar el soporte de Antigravity.** `src-tauri/crates/engine/src/antigravity/mod.rs` es una implementación externa de lo que MegaDaemon hace en `rust-core/src/antigravity_bridge.rs`, `antigravity_endpoint.rs` y `antigravity_gateway.rs`: sirve como segundo par de ojos para el diseño (qué falta, qué está mejor resuelto). Concreto: `rust-core/src/antigravity_bridge.rs`.
- **La cola de decisiones como objeto de UI.** Concreto: `rust-core/src/board.rs`, `alerts.rs` y `webui.rs`.
- **Habilidades de orquestación distribuidas al usuario.** Concreto: `rust-core/src/skills.rs` + `plugin_data.rs`.
- **Agentes en distintas máquinas con horarios.** Concreto: `rust-core/src/mesh.rs` + `task_scheduler.rs`.


**Puerto directo:** `src-tauri/crates/engine/src/acp/steer.rs` (`can_steer_prompt`, `SteerMode`, `SteerFlight`, `RollbackHandle`) -> `rust-core/src/agent_loop.rs` (dirigir un turno en curso y poder revertir el desvío).

**Puerto directo:** `src-tauri/crates/engine/src/acp/handover.rs` (`HandedSession`, `abort_pickup_for_handover`, `any_running`) -> `rust-core/src/subagentes.rs` (entregar una sesión a otro agente con lo pendiente a la vista).

**Puerto directo:** `src-tauri/crates/engine/src/autoreview.rs` (`execute`, `verify`, `gave_way`, `made_way`) -> `rust-core/src/agent_mejora.rs` (revisión automática con verificación y cesión de paso).

**Puerto directo:** `src-tauri/crates/engine/src/send.rs` (`Sender`, `tell`, `carry_on_hosted`, `reaches_stopped`) -> `rust-core/src/messaging.rs` (enviar a un agente que está parado, con reintento).

**Puerto directo:** `src-tauri/crates/engine/src/board/overlays.rs` (`has_question`, `is_question`, `apply_move_ask`) -> `rust-core/src/board.rs` (la cola de decisiones del agente como objeto de la UI).

## Riesgos
- **Licencia Apache-2.0** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`) y su cláusula de patentes.
- **Producto comercial en fase temprana**: 78 estrellas, 173 MB (mucho asset), 85 KB de README (!), 31 reglas `.claude/` y 28 scripts. La documentación es enorme; el núcleo útil es `src-tauri/crates/engine/`.
- **Riesgo de superficie**: una app que habla con Claude Code, Codex, OpenCode, Antigravity y Cursor depende del comportamiento de cinco arneses que cambian sin aviso. Es la misma fragilidad que `rust-core/src/protocol_acp/`.
- **Duplicación con lo que ya hace MegaDaemon**: MegaDaemon ya tiene daemon, Web UI, móvil, enjambre y delegación. **El riesgo mayor de esta campaña es duplicar sistemas**: lo applicable es `steer` y la cola de decisiones, no una segunda app orquestadora.
- **Licencias de terceros en los agentes soportados**: la app integra herramientas con sus propias licencias; eso no se hereda al tomar ideas.
