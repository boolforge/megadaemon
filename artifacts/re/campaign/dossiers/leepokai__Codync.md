# leepokai/Codync

- URL: https://github.com/leepokai/Codync
- License: Apache-2.0 | Language: Rust (host) + TypeScript/Electron (desktop) + Swift (iOS) + Kotlin (Android) | Stars: 2601 | Last push: 2026-12-03
- Size: 5326 files (1163 `.png`, 752 `.rs`, 715 `.ts`, 551 `.swift`, 506 `.kt`, 294 `.tsx`), 119 MB

## Que es
La alternativa libre a Grok Bot: **tú traes tu agente y tu suscripción** (Claude Code, Codex, Gemini CLI, Cursor, Copilot y 40 más) y los conviertes en compañeros con los que se habla desde el móvil. Todo corre en tu propio ordenador y se opera por ACP. Hay app de escritorio, app nativa de iOS (Swift), de Android (Kotlin) y una TUI. El público es quien ya paga una suscripción de agente y quiere esa misma capacidad en el teléfono sin pagar otro SaaS.

## Stack
Host en Rust (`host/`), escritorio en Electron + TypeScript (`apps/desktop/`), iOS en Swift con proyecto Xcode (`apps/Codync.xcodeproj`), Android en Kotlin. Publicada en App Store, Homebrew y releases propias. `.claude/skills/` con 16 skills **de diseño de producto** (`apple-design`, `mobile-native`, `write-swift`, `prototype`, `pick-ui-library`, `review-animations`, `improve-animations`, `product-launch-film`, `animate`, `ask-sonner`…) y `.agents/skills/after-change/`. 21 workflows de CI, `.githooks/` propios.

## Arquitectura
- `host/src/chat/work/` — el trabajo del bot: `mod.rs`, `tasks.rs`, `dispatch.rs` y `worktree.rs` (cada trabajo en su worktree).
- `host/src/workflows/` — la capa de workflows: `run.rs`, `script_run.rs`, `script_parse.rs` (workflows declarados como guiones que se parsean y ejecutan).
- `host/src/agent/bot/turn.rs` — el turno del bot (la unidad de conversación con un agente).
- `host/src/tui/manage/threads.rs` — la gestión de hilos desde la terminal.
- `apps/desktop/src/renderer/store/bot-store.ts` — el estado en el cliente.

## Las tres mejores ideas
1. **El host en Rust y las apps como clientes finos.** El host (`host/`) habla ACP con los agentes y expone la lógica; el escritorio (Electron), iOS (Swift), Android (Kotlin) y la TUI son clientes. La idea: **el daemon es el producto y las aplicaciones son vistas**, lo que permite que el mismo agente esté en el teléfono sin duplicar la lógica. Dónde vive: `host/` frente a `apps/`.
2. **Los workflows como guiones que se parsean, no como código imperativo.** `host/src/workflows/script_parse.rs` y `script_run.rs`: un workflow es un guion declarativo que el host parsea y ejecuta. La idea: **los flujos del agente son datos, y por eso se pueden listar, versionar y validar**. Dónde vive: `host/src/workflows/`.
3. **Skills de producto, no sólo de código.** `.claude/skills/` incluye `apple-design`, `mobile-native`, `prototype`, `pick-ui-library`, `review-animations` y `product-launch-film`: criterios de diseño y de interfaz convertidos en skills ejecutables. La idea: **el conocimiento de diseño también se empaqueta y se versiona como código**. Dónde vive: `.claude/skills/`.

## Qué podría tomar MegaDaemon
- **La misma división: daemon con lógica, clientes finos.** MegaDaemon tiene `rust-core/` (el daemon) y `web/` (la UI web) y `rust-core/src/movil/` (el móvil). Adoptar explícitamente "el host es el producto, las apps son clientes" consolidaría esa frontera y facilitaría añadir un cliente nativo. Concreto: `rust-core/src/` y `rust-core/src/movil/`.
- **Los flujos del daemon como guiones declarativos.** MegaDaemon tiene `rust-core/src/task_scheduler.rs`, `cron.rs`, `job_queue.rs` y `message_tree.rs`: que los flujos de auto-mejora y de delegación se puedan listar, validar y versionar como datos es una mejora grande de operabilidad. Concreto: `rust-core/src/task_scheduler.rs` + `rust-core/src/job_queue.rs`.
- **Skills de producto y de interfaz.** MegaDaemon tiene `rust-core/src/skills.rs` y `i18n/`: empaquetar criterios de diseño de la Web UI como skills permitiría que el agente build de UI respete el estilo del proyecto. Concreto: `rust-core/src/skills.rs` + `rust-core/src/webui.rs`.
- **Trabajo en worktree por tarea.** Concreto: `rust-core/src/git_ops.rs` + `rust-core/src/subagentes.rs`.


**Puerto directo:** `host/src/workflows/script_parse.rs` (`check`, `Checked`, `Step`) -> `rust-core/src/task_scheduler.rs` (los flujos del agente como guiones declarativos que se parsean y versionan).

**Puerto directo:** `host/src/chat/work/worktree.rs` (`Worktree`, `Place`, `PlaceChoice`) -> `rust-core/src/git_ops.rs` (cada trabajo de agente en su worktree).

**Puerto directo:** `host/src/chat/work/tasks.rs` (`Status`, `Approval`, `thread_of_task`) -> `rust-core/src/subagentes.rs` (cola de trabajo del bot con estado por tarea).

**Puerto directo:** `host/src/agent/bot/turn.rs` (`hear_thread`, `work_in`, `written_to_thread`) -> `rust-core/src/agent_loop.rs` (unidad de conversación con un agente).

## Riesgos
- **Licencia Apache-2.0** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`) y su cláusula de patentes. El repo trae además un `NOTICE` que hay que conservar en la atribución.
- **Cuatro plataformas y un producto comercial**: 5.326 ficheros, 119 MB (1.163 PNG de recursos), 2.601 estrellas, app en App Store y Homebrew. La escala no es la de MegaDaemon; copiar la estructura (Electron + iOS + Android + TUI) sería una decisión de producto, no de ingeniería.
- **El valor está en el host, no en las apps**: el 80 % de lo interesante es `host/src/`; el resto son clientes y recursos.
- **Riesgo de Superpowers**: la app se presenta como alternativa a un producto de otra empresa (Grok Bot) y se compara con otros (Muse, Dots); hay que comprobar que las similitudes de nombre, copy e interfaz no infringen marca. El gate de PI de MegaDaemon (`crates/gates/src/propietario.rs`) debe tener esto en cuenta si se toma algo de aquí.
- **ACP como dependencia de facto**: todo el producto asume que los CLIs de agentes hablan ACP y se comportan igual. Es la misma fragilidad que ya tiene `rust-core/src/protocol_acp/`.
