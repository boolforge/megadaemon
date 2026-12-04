# KarpelesLab/atelier

- URL: https://github.com/KarpelesLab/atelier
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-01T12:13:33Z
- Size: 242 files

## Que es
atelier: harness de agente de codificación en TUI, escrito en Rust y deliberadamente mínimo. Habla con APIs compatibles con OpenAI (o con tu login de ChatGPT por OAuth, o con tu CLI de Claude Code instalado), corre tools dentro del directorio del proyecto, habla MCP y **se alimenta de contexto fresco** en cada turno. Se distribuye como binario estático sin libc.

## Stack
Rust puro (~5 MB) con binario estático libc-free. Módulos: `src/agent/` (el bucle y sus facetas: `approvals.rs`, `batch.rs`, `compact.rs`, `direct.rs`, `goal.rs`, `idle.rs`, `jobs.rs`, `limit.rs`, `loops.rs`, `prompt.rs`, `query.rs`, `script.rs`, `standalone.rs`, `subagent/` con `background.rs`, `process.rs`, `worktree.rs`, `transcript.rs`, `turn_model.rs`, `window.rs`), `src/acp.rs` + `src/acp/relay.rs` + `src/acp/present.rs`, `src/claude/host.rs`, `src/agents.rs`, `src/auth.rs`, `src/config.rs`, `src/cli.rs`, `src/commands.rs`. Documentación muy repartida en `docs/` (`acp.md`, `agents.md`, `coordinator.md`, `parallelization.md`, `permissions.md`, `trust.md`, `sandbox.md`, `hooks.md`, `memory.md`, `loops.md`, `skills.md`, `scripting.md`, `sessions.md`, `oxinfer.md`, `headless.md`, `library.md`, `review.md`, `protocol.md`). `ROADMAP.md` con el plan por hitos.

## Arquitectura
- `src/agent/`: el núcleo del agente, con submódulos por capacidad (`approvals`, `limit`, `compact`, `subagent`, `worktree`).
- `src/acp.rs`, `src/acp/relay.rs`, `src/acp/present.rs`: el protocolo ACP y su presentación.
- `src/agent/subagent/`: subagentes, con `background.rs`, `process.rs` y `worktree.rs`.
- `src/claude/host.rs`: usar el CLI de Claude Code como frontend.
- `docs/`: un documento por capacidad, con `ROADMAP.md` como plan.

## Las tres mejores ideas
1. **"El agente se alimenta, no sólo se le manda": proveedores de contexto por turno.** El README lo formula así: "Per-turn context providers inject the current repo state (git status, diff, layout, and what the project's own lint/typecheck commands say after each edit) so the model reasons about **now**, not a stale snapshot". Por qué es buena: en un agente de código, el 80% de los errores vienen de razonar sobre un snapshot viejo; y los proveedores de contexto son una extensión, no una cadena de prompt fija. DÓNDE: `src/agent/prompt.rs`, `src/agent/turn_model.rs`.
2. **Instrucciones jerárquicas por directorio, con imports `@path` y alcance por directorio de trabajo.** "`AGENTS.md` (or `CLAUDE.md`, `.cursorrules`) is read from your user config **and every directory from the repository root down**, with `@path` imports; a subdirectory's file applies **once the agent works there**." Por qué es buena: las reglas se aplican donde toca y no en todas partes, lo que reduce el contexto y evita contradicciones; el "@import" da composabilidad sin duplicar texto. DÓNDE: `src/config.rs`, `docs/configuration.md#instruction-files`.
3. **Navegación por símbolo con fallback textual que declara cuál usó.** El tool `symbols` responde "where is this defined, who calls it, what is in this file" leyendo el language server del proyecto (rust-analyzer, gopls…) "and from the text when not — **saying which**". Por qué es buena: degradación honesta; el modelo sabe si la respuesta viene de un análisis real o de un grep, y puede desconfiar de ella. DÓNDE: `src/tools/` (tool `symbols`), `docs/tools.md#symbols`.

## Qué podría tomar MegaDaemon
- **Proveedores de contexto por turno** para `rust-core/src/agent_loop.rs` y `agent_digest.rs`: cada turno, inyectar el estado real (git status del repo, ficheros tocados, estado de los gates, último output del móvil) en lugar de un snapshot del inicio. Es la corrección directa del problema de "contexto rancio" en un daemon que vive en un dispositivo que cambia.
- **Instrucciones jerárquicas por directorio con @imports** para `rust-core/src/skills.rs` y `AGENTS.md`: las reglas de `/workspace/md-root/AGENTS.md` aplicarán al árbol, y un subdirectorio con su propio AGENTS.md aplicaría sólo cuando el agente trabaje allí. Encaja con el modelo de `crates/gates/` del proyecto.
- **Degradación honesta en las tools** (`tool_policy.rs`, `mcp_control.rs`): cada tool debe poder decir "esto lo obtuve del índice real" o "esto lo obtuve por búsqueda textual". Es un patrón generalizable a todas las tools del daemon.
- **`src/acp/relay.rs` y `src/acp/present.rs`**: la separación entre el protocolo ACP y su presentación es exactamente la que MegaDaemon tiene en `acp_schema.rs` y `acp_sesion_store.rs`; revisar ese módulo como referencia de diseño (no de código).
- **TUI append-only**: "One input line plus a status strip; everything else prints to the terminal scrollback and is never redrawn" — aplicable a cualquier CLI del daemon.

- **Puerto directo:** `src/agent/prompt.rs` (`system_message / turn_block / gather_turn_context / next_request`) -> `rust-core/src/agent_loop.rs`.
- **Puerto directo:** `src/acp/relay.rs` (`Relay / Child / route / answer`) -> `rust-core/src/acp_sesion_store.rs`.
- **Puerto directo:** `src/agent/subagent/worktree.rs` (`worktree por subagente`) -> `rust-core/src/subagentes.rs`.
- **Puerto directo:** `docs/configuration.md` (`ficheros de instruccion jerarquicos con imports @path`) -> `rust-core/src/skills.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Feature creep**: 242 ficheros y 25 documentos de capacidades; el README promete "deliberately small" pero el conjunto es amplio. Para MegaDaemon conviene tomar el patrón de `docs/` (un doc por capacidad) y no el resto.
- **Dependencia de CLIs externos** (Claude Code, Codex) y de language servers del lenguaje del proyecto: en un móvil Android no hay language server ⇒ la degradación textual es el caso normal, no el excepcional.
- **0 estrellas, creado en 2026-09**: sin historial público de issues; verificar antes de adoptar.
