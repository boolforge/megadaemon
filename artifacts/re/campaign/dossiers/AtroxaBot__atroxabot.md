# AtroxaBot/atroxabot

- URL: https://github.com/AtroxaBot/atroxabot
- License: Apache-2.0 | Language: Rust | Stars: 0 | Last push: 2026-12-02
- Size: 191 files

## Que es
Una app de escritorio nativa para agentes de IA: chateas con ellos, les encargas trabajo y los llamas por voz. Tú defines los agentes (nombre, cara, instrucciones) y cada uno tiene sus propias sesiones, cada una trabajando en su carpeta o en su propio worktree de git. Un agente razona sobre una de tus **cuentas de Claude**, tu Codex, Antigravity, Grok, la API de Anthropic o cualquier gateway compatible con OpenAI, y puedes cambiar de proveedor en caliente sin perder la conversación.

## Stack
Rust puro, **dibujado en GPU sin web view ni framework de UI** (egui). Workspace: `crates/core` (motor y tipos), `crates/acp` (protocolo), `crates/claude-agent`, `crates/codex`, `crates/antigravity`, `crates/grok` (adaptadores por CLI). `crates/core/src/` incluye `engine.rs`, `acp.rs`, `agent.rs`, `client.rs`, `completions.rs`, `responses.rs`, `session.rs`, `messages.rs`, `mcp.rs`, `elicit.rs`, `git.rs`, `openai.rs`, `claude.rs`, `codex.rs`, `antigravity.rs`, `grok.rs`, `pattern.rs`, `picture.rs`, `sse.rs`, `stats.rs`, `skills/` (`archive.rs`, `fetch.rs`, `scan.rs`).

## Arquitectura
- `crates/core/src/engine.rs` — el bucle del agente: preguntar al modelo, ejecutar las herramientas que llama, devolverle los resultados, seguir hasta que conteste sin llamar a nada. El motor responde además a **tres herramientas propias**: una lista de tareas (`todo`), preguntas al usuario (`ask`) y subagentes (`agent`), que trabajan en su propia conversación, en paralelo.
- `crates/core/src/session.rs` — `Session::apply` convierte los `AgentEvent` en el transcript guardado, de modo que **una sesión de Claude Agent y una sesión contra la API se ven exactamente igual en la app**. Normalización de eventos como contrato interno.
- `crates/acp/` — cliente ACP (`machine.rs`, `parse.rs`, `process.rs`, `session.rs`), y adaptadores equivalentes en `crates/codex/` (`machine.rs`, `parse.rs`) y `crates/claude-agent/` (`parse.rs`, `session.rs`).
- `crates/core/src/skills/` — gestión de skills (`scan.rs`, `fetch.rs`, `archive.rs`).
- `crates/core/src/git.rs` — worktrees por sesión, con limpieza automática al fusionarse.

## Las tres mejores ideas
1. **Normalización de eventos: un solo tipo `AgentEvent` para todos los backends** (`crates/core/src/engine.rs` + `crates/core/src/session.rs`). Un turno se reporta siempre como la misma lista de `AgentEvent`, y `Session::apply` las convierte en el transcript guardado. Como consecuencia, la UI no distingue "sesión de Claude Agent" de "sesión contra la API". *Por qué es buena*: es la diferencia entre un motor multi-backend y un Producto con N integrations. Todo lo que hay por encima (UI, persistencia, métricas, auditoría) se escribe una vez. *Dónde*: `crates/core/src/engine.rs`, `crates/core/src/session.rs`.
2. **Herramientas propias del motor: `todo`, `ask` y `agent`** (`crates/core/src/engine.rs`, `crates/core/src/agent.rs`). El motor no sólo ejecuta herramientas del workspace: tiene un gestor de tareas, un canal para preguntar al usuario y un lanzador de subagentes que trabajan en conversaciones propias y en paralelo. *Por qué es buena*: convierte "el agente me pide permiso" y "el agente delega" en parte del *protocolo* del motor, no en convenciones del prompt. Es la base de un motor de delegación correcto. *Dónde*: `crates/core/src/engine.rs`, `crates/core/src/agent.rs`.
3. **Disciplina de prompt-cache declarada en el propio motor** (`crates/core/src/engine.rs`): el system prompt se renderiza una vez y se guarda con la sesión; la lista de herramientas no cambia dentro de una sesión; el historial **sólo se añade**, nunca se reescribe; las salidas de herramienta están acotadas; y una conversación que se acerca al límite del modelo se resume. *Por qué es buena*: son cuatro invariantes que juntos garantizan que el prompt cache del proveedor siga acertando y que el razonamiento guardado siga siendo válido. *Dónde*: `crates/core/src/engine.rs`, `crates/core/src/tools.rs`.

## Qué podría tomar MegaDaemon
- **Un `AgentEvent` normalizado para todos los backends**: es LA idea a traer. MegaDaemon habla con Claude Code, Codex, Antigravity y APIs; si cada uno emite su propio tipo de evento, la Web UI y el motor de auto-mejora se llenan de `if provider ==`. Punto de integración: el tipo de evento del motor de delegación en `rust-core/src/` + el traductor por backend.
- **Herramientas de primera clase `todo`, `ask`, `agent`**: MegaDaemon debería exponer al subagente un gestor de tareas, un canal de pregunta al usuario y un lanzador de subagentes **como herramientas del protocolo**, no como instrucciones en el prompt. Punto de integración: el registro de herramientas de `rust-core/src/` y el motor de delegación.
- **Invariantes de prompt-cache**: mismas cuatro reglas, aplicadas al ensamblador de requests de `rust-core/src/`.
- **Worktrees con limpieza automática y respeto a lo no commiteado** (`crates/core/src/git.rs`): el patrón "una sesión = un worktree; lo fusionado se limpia solo; lo no commiteado nunca se toca" es exactamente lo que hace falta cuando varios subagentes trabajan en paralelo. Punto de integración: el gestor de worktrees de `rust-core/src/`.
- **Skills con scan/fetch/archive** (`crates/core/src/skills/`): el motor de auto-mejora de MegaDaemon debería poder listar, obtener y archivar skills de forma explícita.

## Riesgos
- **Apache-2.0**: estándar.
- **"Rust puro, GPU, sin web view"**: ambitious y весь propio. La parte interesante para MegaDaemon (que tiene Web UI) es el motor, no el render.
- **Dependencia de CLIs de terceros**: `crates/claude-agent`, `crates/codex`, `crates/antigravity` parsean la salida de CLIs que cambian sin aviso. Para MegaDaemon, con su propio motor, no es una dependencia a adoptar: sólo el patrón (un adaptador por CLI, normalizado a `AgentEvent`).
- **Nombres de crates`: `crates/acp`, `crates/codex`, `crates/claude-agent` son nombres de proyecto que pueden colisionar con los registros de crates.io]; el repo es binario, no librería publicada.
- **ToS de las cuentas de suscripción**: la app permite razonar sobre cuentas de Claude/Codex/Antigravity; es el mismo terreno gris que `askcodex` y `eggpass`.
