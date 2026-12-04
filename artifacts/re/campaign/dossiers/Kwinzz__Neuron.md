# Kwinzz/Neuron

- URL: https://github.com/Kwinzz/Neuron
- License: unknown (sin fichero LICENSE en el arbol) | Language: TypeScript | Stars: 4 | Last push: 2026-12-03
- Size: 631 files

## Que es

Una app de escritorio (Tauri + React) que conduce los **agentes de linea de comandos ya instalados en la maquina**: Claude Code, Codex, Antigravity (agy) y CLIs propios. No contiene ninguna IA: ejecuta los CLIs con las suscripciones del usuario. Chats paralelos, **memoria compartida entre agentes mediante MCP**, diffs en linea, peticiones de aprobacion, cuotas y costes, y control multipuesto: emparejar PCs o servidores Linux headless con un codigo de 6 digitos para dirigir los agentes a distancia, incluso ejecutando el CLI en un PC y sus herramientas de ficheros y terminal en otro.

## Stack

- **TypeScript** (217 .tsx + 208 .ts) para el front y la app movil; **Rust** (99 .rs) en src-tauri/ para el nucleo.
- **Mobile**: mobile/ con MobileApp.tsx, screens/{Chats,Devices,Settings}Screen.tsx y su propio src-tauri (Android).
- **Agentes**: src-tauri/src/agents/ con un modulo por agente (claude/, codex/, antigravity/, generic/), cada uno con mod.rs, parser.rs, fixtures/*.jsonl, y extras (codex/limits.rs, antigravity/quota.rs).
- **Persistencia**: src-tauri/migrations/0001_init.sql hasta 0016_subagent_graph.sql.
- **Empaquetado**: packaging/arch/PKGBUILD, packaging/linux-build-env.sh, install.sh con --update/--install/--reinstall/--uninstall.
- **UI**: components.json (shadcn), scripts/dev-isolated.mjs.

## Arquitectura

- src-tauri/src/agents/
-   catalog.rs, events.rs, file_changes.rs, access.rs, activity.rs, oneshot.rs
-   claude/   mod.rs, parser.rs, fixtures/ (background_task, bash_two_turns,
-             context_compact, local_command, permission_write, subagent, task_plan)
-   codex/    mod.rs, parser.rs, limits.rs, fixtures/ (turn_failed, turn_tools)
-   antigravity/ mod.rs, parser.rs, quota.rs, fixtures/ (define_and_invoke, quota,
-                   subagents, task_plan, two_turns)
- src-tauri/migrations/   thread_runtime, thread_effort, thread_context, tool_changes,
-                        cli_usage_logs, claude_turn_costs, remote_devices,
-                        remote_workspace, device_kind, thread_context_usage,
-                        thread_task_plan, subagent_graph
- mobile/                 la app movil (React + Tauri Android)

## Las tres mejores ideas

### 1. Un parser por agente, probado contra TRANSCRIPCIONES REALES en JSONL

**La idea.** Cada agente tiene su parser (claude/parser.rs, codex/parser.rs, antigravity/parser.rs) y, al lado, un directorio de **fixtures que son transcripciones reales**: subagent.jsonl, context_compact.jsonl, permission_write.jsonl, background_task.jsonl, bash_two_turns.jsonl, local_command.jsonl, task_plan.jsonl, turn_failed.jsonl, turn_tools.jsonl, quota.json, define_and_invoke.jsonl. Los parsers se prueban contra esas transcripciones.

**Por que es buena.** Es el antidoto contra los parsers que se inventan casos. Un parser probado contra lo que el agente **realmente emite** detecta los casos raros en el momento (un subagent que arranca, una compactacion de contexto, una peticion de permiso, un turno que falla). Y cuando el agente cambia su formato, los fixtures lo delatan al instante.

**Donde esta.**
- src-tauri/src/agents/{claude,codex,antigravity}/parser.rs
- src-tauri/src/agents/{claude,codex,antigravity}/fixtures/*.jsonl (16 fixtures con nombres autoexplicativos)
- src-tauri/src/agents/{codex,copilot...}/limits.rs y antigravity/quota.rs (los parsers de estado, tambien con fixture)

### 2. La memoria compartida entre agentes, importable desde donde el usuario ya la tiene

**La idea.** Un proyecto tiene su contexto en **.neuron/context.md** (con el estado de git), y hay una **memoria global compartida por todos los agentes** que se puede importar desde claude.ai, ChatGPT, Gemini, o desde los ficheros que el usuario ya tiene: ~/.claude/CLAUDE.md, ~/.codex/AGENTS.md, ~/.gemini/GEMINI.md. Es editable en ~/.neuron/memory.md y se sirve a los agentes por MCP.

**Por que es buena.** No inventa un formato de memoria: **adopta el que el usuario ya tiene** y lo normaliza. Con eso, la barrera de entrada es cero (el usuario ya tiene su CLAUDE.md) y el resultado es una memoria unificada entre agentes que antes eran islas. Y es editable a mano, que es la garantia de que no es una caja negra.

**Donde esta.**
- La seccion "Projects & shared memory" del README (las rutas exactas)
- src-tauri/migrations/0005_thread_context.sql (el contexto por hilo) y 0025 (el contexto por agente, en Gathr)
- El servidor MCP integrado que sirve la memoria

### 3. El emparejamiento por codigo de 6 digitos entre maquinas, con un grafo de subagentes y miniterminales vivos

**La idea.** "Pair PCs or headless Linux servers with a 6-digit code (LAN or internet). Drive agents remotely, or run Claude Code, Codex or Antigravity on one paired PC while its file & terminal tools operate on another." Y en la app local, "every chat runs in the background, tracked live in **Live threads** with a **mini-terminal per sub-agent**" (migracion 0016_subagent_graph.sql).

**Por que es buena.** La sesion con codigo corto es la forma mas simple de emparejar sin registro ni servidor. Y la idea mas interesante es la del **grafo de subagentes con un miniterminal por subagente**: el usuario ve lo que hace cada subagente en tiempo real, sin abrir ventanas. Para MegaDaemon, que ya tiene subagentes.rs y un cockpit web, es el patron exacto que falta: **la visibilidad por subagente**, no solo el estado agregado.

**Donde esta.**
- src-tauri/migrations/0009_remote_devices.sql, 0011_remote_workspace.sql, 0012_device_kind.sql, 0016_subagent_graph.sql
- mobile/screens/DevicesScreen.tsx (el emparejamiento desde el movil)
- La seccion "Multi-agent chats" del README (los Live threads)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/subagentes.rs + rust-core/src/acp_sesion_store.rs + rust-core/src/antigravity_sessions.rs + rust-core/src/cockpit_server.rs.**

1. **Los parsers probados contra transcripciones reales.** MegaDaemon ya parsea sesiones de Antigravity (antigravity_sessions.rs, antigravity_intel.rs) y tiene su propio ACP. La idea de Neuron es adoptarla como norma: **cada parser que consume la salida de un agente tiene un directorio de fixtures con transcripciones reales grabadas**, y un test por fixture. Con la actividad reciente de MegaDaemon con Antigravity (el parche del endpoint del LS, la asimilacion del upstream), esta disciplina es la que evita que un cambio de formato rompa en silencio. La forma concreta es un directorio tipo rust-core/fixtures/antigravity/*.jsonl con casos nombrados por el sintoma.
2. **El grafo de subagentes visible en el cockpit.** El grafo de subagentes (0016_subagent_graph.sql) mas el miniterminal por subagente es, para MegaDaemon, la forma de que el jefe vea **que esta haciendo cada subagente y no solo que hay N subagentes**. El cockpit (cockpit_server.rs) ya tiene el estado del motor; anadir el arbol de subagentes con su estado y su ultima salida es un endpoint nuevo con mucho valor y poco riesgo.
3. **La memoria compartida, importada del formato que el usuario ya tiene.** MegaDaemon tiene skills.rs, board.rs y notas de agent_mejora.rs, pero no una memoria global que el agente lea. La idea: **una memoria global en Markdown, servida por el MCP del daemon, importable desde los ficheros de configuracion que el usuario ya tiene**, y editable a mano. Es el equivalente del AGENTS.md/CLAUDE.md de NeuroN, y encaja con el motor de auto-mejora: las notas de aprendizaje podrian formar parte de ella.

**Extra reutilizable:** el "contexto de proyecto" (.neuron/context.md con el estado de git) es una idea pequena y muy buena: **el agente recibe, sin pedirlo, un resumen del estado del repositorio en el que trabaja**. Para MegaDaemon, cuyo dominio es el dispositivo, el equivalente es un resumen del estado del movil (bateria, espacio, rooting, version) que se inyecta en el contexto del agente.

Mecanica del puerto: sin cesion de derechos no se copia el fichero upstream; se **reimplementa** la idea en el modulo destino (200-400 lineas por idea) leyendo el upstream como especificacion y el README como documentacion de la idea.
**Puerto directo:**

- `src-tauri/src/agents/antigravity/parser.rs` (`parser`) -> `rust-core/src/antigravity_sessions.rs` (reimplementar: no hay permiso de copiar).
- `src-tauri/src/agents/antigravity/fixtures/quota.json` (`quota`) -> `rust-core/src/antigravity_sessions.rs` (reimplementar: no hay permiso de copiar).
- `src-tauri/migrations/0016_subagent_graph.sql` (`subagent_graph`) -> `rust-core/src/subagentes.rs` (reimplementar: no hay permiso de copiar).
- `src-tauri/src/agents/claude/parser.rs` (`parser`) -> `rust-core/src/agent_adapters.rs` (reimplementar: no hay permiso de copiar).

## Riesgos

- **No hay cesion de derechos**: el repo no tiene fichero LICENSE en la raiz, asi que **no hay permiso de copiar**. El puerto practico es **reimplementar** la idea (200-400 lineas por idea) en el modulo destino, tomando el upstream como especificacion.
- **4 stars, sin topics, muy reciente**: sin validacion externa.
- **Producto de escritorio Windows/Linux con una app movil**: el emparejamiento entre PCs y servidores headless es un contexto distinto del movil-tunnel-relay de MegaDaemon (que ya tiene sus problemas medidos de 403 y de key rotation).
- **Depende de la IA de otros**: Neuron no tiene modelo propio; todo su valor esta en el parseo, la orquestacion y la UI. Eso significa que sus ideas son de *integracion*, que es justamente la capa donde esta el trabajo pesado de MegaDaemon.
- **Riesgo de copiar el patron de fixtures**: la idea de fixtures con transcripciones reales es buena, pero **las transcripciones concretas son datos de terceros** y no deben reproducirse. Lo transferible es la disciplina (un directorio de fixtures por agente, con nombres por sintoma), no los ficheros.