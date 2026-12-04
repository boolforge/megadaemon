# gotempsh/temps

- URL: https://github.com/gotempsh/temps
- License: MIT **o** Apache-2.0 (doble licencia en la raíz) | Language: Rust (+ TypeScript) | Stars: 960 | Last push: 2026-12-03
- Size: 9799 files (3898 `.rs`, 2409 `.ts`, 1780 `.tsx`, 462 `.md`), 423 MB

## Que es
Una alternativa autoalojada a **siete** SaaS de golpe: Vercel, Sentry, PostHog, Pingdom, Resend, E2B y Datadog, en un único binario Rust. Hace despliegues, analítica, replay de sesión, captura de errores, OpenTelemetry, correo, sandboxes y una pasarela de IA, y expone **440+ operaciones de CLI** con skills "drop-in" para Claude Code, Codex y OpenCode. La tesis: lo que un equipo paga a siete servicios se puede alojar en casa, y la interfaz para un agente es la CLI, no un dashboard.

## Stack
Rust con un workspace de crates (`temps-ai-agent-cli`, `temps-backup`, `temps-nodes`, …) y front TypeScript/React (`web/`). API tipada **generada** (`packages/api/src/types.gen.ts`, `sdk.gen.ts`, cliente TS y SDK de Node en `sdks/node/`) a partir de la especificación del servidor. `apps/temps-cli/` (la CLI de 440 operaciones), `apps/temps-e2e/` con `evals/`. `.agents/skills/` con siete skills **de desarrollo del propio proyecto**: `start-temps`, `start-temps-cluster`, `temps-add-handler`, `temps-add-migration-and-entity`, `temps-add-plugin`, `temps-split-module`, `temps-design-system`. `.claude-plugin/` para instalar en Claude Code.

## Arquitectura
- `crates/temps-ai-agent-cli/src/service.rs` — el puente entre el agente y el daemon: `RuntimeInteractionBridge`, `InteractionHandler` (`approve`, `answer`), `RuntimeDaemonRequest/Operation/Response`, `McpBridgeState`, `build_bridge_router`, `SettledCheck`, `InterruptRetainedTurnOnDrop`, `is_global_workspace`, `record_recent_turn`, `recent_principals`.
- `crates/temps-backup/src/services/restore.rs` — la restauración: `RestoreRequestMode`, `RestoreOriginBinding`, `require_confirmation`, `is_destructive`, `use_recorded_snapshot`, `RestoreRunView`.
- `crates/temps-nodes/src/services/node_service.rs` — los nodos: `RetireReason`, `LeftoverRemoval`, `record_unremoved`, `unremoved_report`, `orphaned_container_note`, `remove_owned_container`, `NodeBuildLimits`.
- `packages/api/` + `sdks/node/` — el contrato generado y los SDK.
- `web/` — la consola.

## Las tres mejores ideas
1. **El agente pide y el daemon retiene el turno hasta que alguien conteste.** `service.rs` (`InterruptRetainedTurnOnDrop`, `InteractionHandler` con `approve`/`answer`, `SettledCheck`, `record_recent_turn`, `recent_principals`) implementa una **interrupción del turno en curso** para pedir una decisión humana, sin perder lo ya hecho ni el contexto. La idea: **la aprobación no es un return aparte, es una suspensión del turno con estado**. Dónde vive: `crates/temps-ai-agent-cli/src/service.rs`.
2. **Toda acción destructiva declara que lo es y exige confirmación.** `restore.rs` (`require_confirmation`, `is_destructive`, `RestoreRequestMode`, `RestoreOriginBinding`) hace que la política sea parte del modelo, no un `if` escondido en el botón. La idea: **la consecuencia se declara en el tipo, y la UI no puede saltársela**. Dónde vive: `crates/temps-backup/src/services/restore.rs`.
3. **El sistema declara lo que NO pudo limpiar.** `node_service.rs` (`LeftoverRemoval`, `record_unremoved`, `unremoved_report`, `orphaned_container_note`) deja constancia de contenedores que no se pudieron retirar y genera un informe, en vez de reportar un estado limpio que no es cierto. La idea: **el estado honesto del sistema es un dato de primera clase, y su negated es más importante que su sí**. Dónde vive: `crates/temps-nodes/src/services/node_service.rs`.

## Qué podría tomar MegaDaemon
- **Retener el turno para pedir aprobación.** MegaDaemon tiene `rust-core/src/alerts.rs`, `board.rs`, `tool_policy.rs` y un `agent_loop.rs`. El patrón de "el turno se suspende con estado y se retoma cuando el humano contesta" es más fiel que "terminar el turno y arrancar otro". Concreto: `rust-core/src/agent_loop.rs` + `rust-core/src/alerts.rs`.
- **La consecuencia declarada en el tipo.** `is_destructive`/`require_confirmation`: en Rust, un tipo `AccionDestructiva` que exige un justificante es la forma natural de que la Web UI (`rust-core/src/webui.rs`) no pueda ofrecer un botón que nadie ha aprobado. Concreto: `rust-core/src/tool_policy.rs`.
- **El informe de lo que no se pudo limpiar.** MegaDaemon tiene `rust-core/src/doctor.rs`, `diagnostico.rs` y `mantenimiento.rs`: un informe explícito de lo pendiente (bots atascados, jobs huérfanos, carpetas sin limpiar) es más útil que un "todo OK" falso. Concreto: `rust-core/src/doctor.rs`.
- **La API del daemon, tipada y generada, como superficie para agentes.** `packages/api/` + `sdks/node/`: MegaDaemon expone MCP (`mcp_server.rs`) y HTTP (`cockpit_server.rs`); una capa de tipos compartidos generada evitaría que el MCP y la UI se desincronicen. Concreto: `rust-core/src/mcp_server.rs` + `rust-core/src/protocol.rs`.
- **Skills para las tareas de desarrollo del propio proyecto.** `.agents/skills/` (`temps-add-handler`, `temps-split-module`, `temps-add-migration-and-entity`): cada tarea recurrente tiene su skill. MegaDaemon tiene `rust-core/src/skills.rs` y `crates/gates/`. Concreto: `rust-core/src/skills.rs`.


**Puerto directo:** `crates/temps-ai-agent-cli/src/service.rs` (`InterruptRetainedTurnOnDrop`, `RuntimeInteractionBridge`, `InteractionHandler`, `approve`, `answer`, `SettledCheck`) -> `rust-core/src/agent_loop.rs` (el turno se suspende con estado y se retoma cuando el humano contesta).

**Puerto directo:** `crates/temps-backup/src/services/restore.rs` (`require_confirmation`, `is_destructive`, `RestoreRequestMode`, `use_recorded_snapshot`) -> `rust-core/src/backup_vault.rs` (la consecuencia se declara en el tipo y la operación destructiva exige confirmación).

**Puerto directo:** `crates/temps-nodes/src/services/node_service.rs` (`LeftoverRemoval`, `record_unremoved`, `unremoved_report`, `orphaned_container_note`) -> `rust-core/src/doctor.rs` (informe explícito de lo que no se pudo limpiar).

**Puerto directo:** `packages/api/src/types.gen.ts` (`ClientOptions`, `AccessBinding`, `AccessTokenCheckRequest`) -> `rust-core/src/protocol.rs` (contrato compartido y tipado entre el daemon, el MCP y la UI).

## Riesgos
- **Doble licencia en la raíz (`LICENSE-MIT` + `LICENSE-APACHE`)**: puerto directo eligiendo una de las dos, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`).
- **423 MB y 9.799 ficheros**: es una suite de producto, no un daemon. Adoptar la arquitectura entera es imposible; hay que elegir tres ideas (retención del turno, consecuencia en el tipo, informe de lo no limpiado).
- **Alcance del producto**: replaces siete SaaS; casi nada de esto es.domain de MegaDaemon (que es un daemon agéntico con móvil y web). El riesgo de desviarse es real: leer estos dosiers como lista de funcionalidades y no como catálogo de patrones.
- **Riesgo operativo de lo autoalojado**: backups, restauraciones, nodos y contenedores mal gestionados producen pérdida de datos. La idea de "restaurar exige confirmación" es precisamente la que hay que traer; el resto del sistema de despliegue, no.
- **Ecosistema de plugins y skills**: `.claude-plugin/` y las skills drop-in son un vector de inyección y de conflicto de versiones; en MegaDaemon, `crates/gates/src/propietario.rs` tendría que auditar cualquier skill importada.
