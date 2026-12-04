# Ivan091/headwork

- URL: https://github.com/Ivan091/headwork
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 591 files

## Que es

Orquestador de sesiones de Claude Code: un unico binario Rust que mantiene el estado, el ciclo de vida y las reglas de todas las sesiones en un solo almacen, y **aplica las reglas en codigo** en vez de en prompt. Es un trabajo en curso (el README lo dice), pero su valor es precisely la idea: las reglas de un equipo de agentes deben ser un artefacto ejecutable y auditable, no prosa que cada agente reinterpreta.

## Stack

Workspace Rust con crates: headwork-core (nucleo de dominio), headwork-store (persistencia), headwork-adapters (adaptadores de entorno) y headwork (binario y operaciones). Persistencia con SQL (migrations/, .sql) y un dashboard web estatico propio (dash/ con app.js, kanban.js, backlog.js, history.js, untangle.js y Cytoscape vendido en dash/vendor/). Reglas de agente en Markdown puro (rules/lead.md, rules/orchestrator.md, rules/worker.md, rules/explorer.md, rules/reviewer.md). Documentacion de diseño en docs/ con un arbol de decisiones datado: docs/decisions/2026-11-25-*.md, 2026-11-26-*.md. Plugins de Claude Code en plugin/ y .claude-plugin/. Toolchain fijado con rust-toolchain.toml, clippy.toml estricto (nursery, pedantic, unwrap_in_result, todo) y githooks.

## Arquitectura

- crates/core/src/guard/ - el corazon: guard/mod.rs, guard/ask.rs, guard/grants.rs, guard/heavy.rs, guard/merge_ask.rs, guard/shell.rs, guard/stop.rs, guard/worktree_add.rs, guard/epic_merge.rs, guard/backlog_cli.rs, guard/dash_write.rs, guard/paths.rs. Un gate por operacion peligrosa, cada uno con su via de pregunta y su denegacion tipada.
- crates/core/src/graph/ - el grafo de trabajo: graph/build.rs y graph/mod.rs, con proptest-regressions en crates/core/proptest-regressions/graph/tests.txt. Es la parte con tests de property: el grafo se genera aleatoriamente y se comprueba la invariante.
- crates/core/src/backlog/ - el backlog como grafo: analysis.rs, deps.rs, epic.rs, integration.rs, named.rs, outputs.rs, refine.rs, relation.rs, resume.rs, status.rs.
- crates/core/src/admission.rs - la politica de admision: cuando un trabajo entra al grafo y con que presupuesto.
- crates/core/src/lifecycle.rs, exit.rs, night.rs, leftover.rs, clean.rs - ciclo de vida de las sesiones, apagado, tareas nocturnas y limpieza.
- crates/core/src/config.rs + config_layers.rs - configuracion por capas (por eso el nombre del crate de otro repo "config_layers").
- crates/adapters/src/gate.rs - el gate de ejecucion: NativeProcess, Liveness, SystemLiveness, Probe, env_from_process, watch_interrupts, native y git_bash. Detecta si el proceso del agente sigue vivo y distingu Native de Git Bash (Windows).
- crates/adapters/src/host/cmux.rs y host/wmux.rs - adaptadores a multiplexores de terminal (cmux y wmux), con fixtures JSON de sus APIs.
- crates/adapters/src/worktree.rs, branch_diff.rs, branches.rs, git.rs, trust.rs, release.rs, ssh.rs, disk.rs, notes.rs - adaptadores de git y sistema.
- crates/headwork/src/ops/ - las operaciones ejecutables: dash.rs (arrancar el dashboard), dash_write.rs (escribir en el dashboard con token y Refused), mcp.rs (servidor MCP con Identity y ToolDef), tick.rs (el latido del orquestador con TickReport y Run), update.rs (migraciones con UpdateLock), backlog.rs.
- rules/*.md - las reglas, en Markdown, una por rol.

## Las tres mejores ideas

1. **Las reglas se ejecutan, no se escriben.** El nombre del propio crate es gate.rs y hay un gate por operacion (guard/shell.rs, guard/merge_ask.rs, guard/worktree_add.rs, guard/stop.rs). Cada uno produce un Refused cuando algo no cuadra. La idea: un equipo de agentes necesita un unico sitio donde las reglas se aplican de forma uniforme, y ese sitio debe ser codigo.
2. **Decisiones registradas como artefactos datados.** docs/decisions/2026-11-25-gates-in-headwork.md, 2026-11-26-check-takes-cpu-slots.md, etc. Cada decision es un fichero con fecha y motivo. Es la forma mas barata de hacer que un daemon sea auditable: no hace falta una BD de ADR, hace falta un directorio con una convencion.
3. **El dashboard tiene un token y una via de escritura autenticada.** crates/headwork/src/ops/dash_write.rs -> Token, OpenTarget, WritePath, ItemVerb, WriteHeaders, Refused, save_token, page_url. Un dashboard abierto en un navegador local no es una superficie de escritura libre: cada escritura pasa por token y devuelve Refused si algo no cuadra. Es exactamente el patron que MegaDaemon necesita en webui.rs para exponer su UI.

## Qué podría tomar MegaDaemon

- rust-core/src/gates.rs + crates/gates: el patron de un gate por operacion con resultado tipado (permitido / negado / pregunta) es la evolucion natural del gate unico de MegaDaemon.
- rust-core/src/webui.rs: la escritura autenticada del dashboard (token + verbos + Refused) evita que la UI sea una puerta abierta al daemon.
- rust-core/src/docs/ (o el equivalente): el arbol docs/decisions/ con fecha es barato y encaja con la disciplina del proyecto: cada decision estructural de MegaDaemon deja un ADR.
- rust-core/src/agent_motor.rs: el patron de graph/ con proptest (generar grafos aleatorios y comprobar la invariante) es una forma objetiva de testear el planificador de tareas.

Ganancia: reglas de equipo ejecutables y auditables, y una UI que no puede escribir en el daemon sin credencial.

**Puerto directo:**
- `guard/shell.rs` -> `rust-core/src/gates.rs`
- `guard/merge_ask.rs` -> `rust-core/src/gates.rs`
- `crates/headwork/src/ops/dash_write.rs` (`random, parse, hex) -> `rust-core/src/agent_motor.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **En obra**: el README es de tres lineas y dice "Work in progress". Hay que tomar ideas, no depender del repo.
- **Superficie de shell**: guard/shell.rs y el gate de proceso ejecutan comandos de agentes. Cualquier adaptacion a MegaDaemon debe pasar por tool_policy.rs y gates.rs, nunca por atajo.
- **Riesgo de plugin**: plugin/ y .claude-plugin/ implies que el binario carga comportamiento de terceros. Es una superficie de codigo remoto; en MegaDaemon tiene que pasar por el gate de capabilities.
