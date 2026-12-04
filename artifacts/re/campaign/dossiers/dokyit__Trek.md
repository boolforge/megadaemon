# dokyit/Trek

- URL: https://github.com/dokyit/Trek
- License: Apache-2.0 | Language: Rust | Stars: 29 | Last push: 2026-12-03
- Size: 6100 files

## Que es

App de escritorio nativa (Rust + GPUI) para macOS, Windows y Linux que corre todos los agentes de codigo desde un unico buzon: Claude Code, Codex, OpenCode, Cursor, Copilot, modelos API y modelos locales. Tesis central: "Every agent. One trail", es decir, todos los agentes dejan un rastro comun (un trail) y se gestionan desde un solo sitio, conCompanion iPhone y control remoto desde el navegador del movil. Es el ejemplo mas serio de "un shell unico para muchos agentes" del lote.

## Stack

Rust con GPUI como toolkit de UI (gpui-base, gpui-component, gpui-kit, gpui-pre y sus forks por plataforma apple/macos/windows, mas un vendor/gpui-pre propio), app iOS en Swift, crates separados: trek-core, trek-agents, trek-app, trek-mcp, trek-ipc, trek-private, trek-test-fixtures. Persistencia con rusqlite, red con reqwest + tokio, y un servidor MCP propio (trek-mcp). Los fixtures de tests son la parte notable del repositorio: crates/trek-agents/fixtures/ contiene transcripciones reales de Claude Code y Codex (claude-plan-approval.jsonl, claude-steer-turn.jsonl, codex-permissions.jsonl, codex-subagents.jsonl, opencode-permission.jsonl...) que se usan como ground truth. whisper-rs-sys para transcripcion local.

## Arquitectura

- crates/trek-agents/src/lib.rs - el nucleo de integracion con los agentes: SessionConfig, McpServer, McpTransport, BatchHandOff, NpmShim, Decision, con stdio, http, env, is_http, strip_channel_env, mcp_servers_json, not_installed. Normaliza como se habla con cada CLI: algunos por stdio JSON-RPC, otros por HTTP, otros por shim de npm.
- crates/trek-agents/src/mock.rs - el doble de pruebas: Script, Tutor, Stop, Step, Reply, Session, con hold_wake, release_wake, lift_limit. Permite simular un agente que se bloquea, pide permiso o agota limite sin depender del CLI real.
- crates/trek-core/src/agent_update.rs - como se actualiza cada agente: Harness, Feed, Install, Source, Latest, UpdateCommand, detected_by, npm_for, winget, updates_itself.
- crates/trek-app/src/pr_card.rs - la tarjeta de plan/aprobacion en la UI: Phase, Kind, Check, CheckState, Stage, Commit, con pending, chip, summary. Traduce el estado del agente a una decision humana.
- crates/trek-app/src/composer.rs - el compositor: Draft, Editing, EditFiles, Prompt, consult_split, restate_command, consultant, find_model, consult_refusal. Permite "preguntar a otro modelo" antes de enviar.
- crates/trek-mcp/src/computer.rs - control por computer-use: Mapping, Mode, Computer, Target, Place, to_points, from_image, about, sleep.
- crates/trek-app/src/panels/browser.rs - el panel de navegador embebido, con user agent de Safari y version de plist para que las webs no se rompan.
- crates/test-fixtures/ - fake-acp.rs, fake-mcp.rs, fake-acp.jsonl: dobles de protocolo para tests end-to-end.

## Las tres mejores ideas

1. **Fixtures de transcripciones reales como ground truth.** crates/trek-agents/fixtures/ contiene decenas de .jsonl reales (Claude Code y Codex) de eventos que solo se ven en la vida real: aprobacion de plan, turno con steering, limite de uso, subagentes, cambio de permisos. Testear un orquestador contra esas capturas es lo que separa un producto que "funciona" de uno que se rompe cada vez que el proveedor cambia el formato. Es la idea mas transferible del lote.
2. **Un modelo de sesion comun que normaliza cada CLI.** trek-agents/src/lib.rs -> SessionConfig, McpServer, McpTransport, BatchHandOff y el helper strip_channel_env: el "canal" (stdio vs http) se normaliza y el resto del producto no sabe con quien habla. Es la misma abstraccion que necesita el protocol_acp de MegaDaemon.
3. **La maquina de estados de la UI para la interaccion con el agente.** pr_card.rs -> Phase, Kind, Check, CheckState, Stage, Commit, pending. El agente pasa por fases y la tarjeta de aprobacion se deriva de ellas. En vez de parsear texto libre para saber si el agente espera permiso, hay un modelo explicito.

## Qué podría tomar MegaDaemon

- rust-core/src/protocol_acp.rs + protocol_acp/ + rust-core/src/acp_schema.rs: la normalizacion de cada CLI a un modelo de sesion comun con McpTransport y Decision es exactamente el trabajo que ya hace MegaDaemon con ACP; el valor esta en el enum de transporte y en el helper que limpia variables de canal.
- rust-core/src/agent_adapters.rs: la idea de los fixtures de transcripciones reales como suite de regresion. MegaDaemon deberia guardar capturas de las conversaciones ACP reales y testear contra ellas. Es la diferencia entre "funciona hoy" y "funciona tras el proximo cambio del proveedor".
- rust-core/src/gates.rs + rust-core/src/tool_policy.rs: pr_card.rs es el mismo problema de las aprobaciones: representar el estado del agente (espera permiso, pide pregunta, termino, fallo) como fases tipadas en vez de heuristicas sobre texto.
- rust-core/src/cron.rs / task_scheduler.rs: agent_update.rs resuelve como se actualiza cada agente (npm, winget, propio). MegaDaemon ya tiene self_update.rs y repo_updates.rs; la idea de un unico registro de harnesses con su metodo de actualizacion es util para los varios bridges que mantiene.

Ganancia: un unico modelo de sesion para todos los agentes, una suite de regresion basada en capturas reales, y estados de interaccion tipados en vez de heuristicas.

**Puerto directo:**
- `crates/trek-agents/src/lib.rs` (`stdio, http, env) -> `rust-core/src/protocol_acp.rs`
- `crates/trek-agents/src/mock.rs` (`new_id, hold_wake, release_wake) -> `rust-core/src/agent_adapters.rs`
- `crates/trek-core/src/agent_update.rs` (`detected_by, npm_for, moved) -> `rust-core/src/gates.rs`
- `crates/trek-app/src/pr_card.rs` (`row_id, of_row, terminal) -> `rust-core/src/cron.rs`

## Riesgos

- **Reutilizacion:** Apache-2.0. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Superficie enorme**: 6100 ficheros (mucho vendorizado y muchos fixtures). El coste de mantenimiento de un producto asi es alto; MegaDaemon debe tomar el patron (normalizacion + fixtures), no el producto.
- **Riesgo de los fixtures**: contienen transcripciones reales de sesiones de Claude Code y Codex. Publicarlas tiene implicaciones de privacidad (nombres de ficheros, prompts, rutas). El repo asume que son anonimas; para MegaDaemon, sanear antes de commitear.
