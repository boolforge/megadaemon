# JoseLuizjl/AgentRunner

- URL: https://github.com/JoseLuizjl/AgentRunner
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 163 files

## Que es

Un orquestador de agentes autonomo, local-first, que mantiene el backlog, el progreso y la
memoria de un proyecto **fuera** del agente de programacion, y conduce Claude Code, Codex o
cualquier otra CLI de agente a traves de ese backlog, tarea a tarea.
La promesa central: "cuando una sesion termina, se agota un limite de uso o se rompe, la
siguiente retoma desde lo que quedo registrado, de modo que los proyectos largos siguen
avanzando sin que escribas 'continua'".
Todo vive en un SQLite local; los agentes usan su propio inicio de sesion y Agent Runner no
envia nada a ninguna parte.

## Stack

- Rust 1.88 o superior; sin binarios precompilados todavia; Node 22+ solo para el panel opcional
  (`apps/dashboard`).
- Workspace Cargo: `crates/core`, `crates/store`, `crates/server`,
  `apps/cli`, `apps/dash`.
- SQLite para todo el estado (backlog, progreso, memoria, historial).
- CLI con `clap` y salida formateable (`apps/cli/src/output.rs`: `Format`,
  `Output`, `Style`, `table()`, `relative_time()`).
- MCP propio en la CLI (`apps/cli/src/commands/mcp.rs`: `PROTOCOL_VERSIONS`,
  `handle()`, `serve()`).

## Arquitectura

- **Tareas** (`crates/core/src/task.rs`: `Task`; y
  `crates/store/src/tasks.rs`, `39 KB`: `NewTask`, `TaskPatch`,
  `TaskFilter`, `TaskHistoryEntry`, `NewMilestone`, `NewFeature`,
  `NewRequirement`, `Requirement`). El store tiene un **parche** de tarea
  (`TaskPatch`) y un **historial** por tarea (`TaskHistoryEntry`).
- **Planificacion** (`apps/cli/src/commands/plan.rs`, `13 KB`): `run()`,
  `bootstrap()`, con `MAX_PROMPT_CHARS`.
- **Ejecucion** (`apps/cli/src/commands/task.rs`, `20 KB`): `run()`.
- **Sesiones** (`apps/cli/src/commands/session.rs`), **proveedores**
  (`apps/cli/src/commands/provider.rs`), **contexto**
  (`apps/cli/src/commands/context.rs`), **memoria**
  (`apps/cli/src/commands/memory.rs`), **integraciones**
  (`apps/cli/src/commands/integration.rs`).
- **Errores** (`apps/cli/src/error.rs`): `ErrorKind`, `CliError` (un enum de
  causas, no un string).
- **Superficie completa de comandos** (`apps/cli/src/cli.rs`, `29 KB`):
  `Cli`, `GlobalArgs`, `Command`, `WorkflowCommand`, `DataCommand`,
  `WorkspaceCommand`, `ProjectCommand`, `TaskCommand`, `DependencyCommand`,
  `FeatureCommand`, `MilestoneCommand`, `PromptCommand`, `RunCommand`,
  `ProviderCommand`, `SessionCommand`, `DaemonCommand`, `MemoryCommand`,
  `ContextCommand`, `McpCommand`, `IntegrationCommand`, `GithubCommand`,
  `RepoCommand`.
- Tests de CLI y de ejecucion (`apps/cli/tests/plan.rs`, `apps/cli/tests/execution.rs`).

## Las tres mejores ideas

1. **El veredicto de "tarea terminada" lo da el BUILD, no el informe del agente.**
   El README lo dice sin matiz: "cuando el proyecto tiene comandos de compilacion y test
   configurados, Agent Runner los ejecuta el mismo, y **ellos deciden si una tarea esta
   hecha**, no el informe del agente".
   Por que es buena: es la diferencia entre un sistema que registra intenciones y uno que
   registra hechos. Un agente dice "hecho" con frecuencia y con entusiasmo; un comando de test
   dice la verdad. Y al acoplar el estado de la tarea al resultado de un comando, el backlog
   deja de ser una lista de intenciones y pasa a ser un estado verificable, lo que ademas
   permite reanudar con criterio.
   Donde esta: la logica de ejecucion en `apps/cli/src/commands/task.rs` y de planificacion
   en `apps/cli/src/commands/plan.rs`.

2. **Sesion nueva por tarea, con un brief de contexto compacto.**
   "En ese modo, cada tarea recibe una sesion nueva con un brief de contexto compacto"; lo
   unfinished se continua en una sesion nueva, los fallos se reintentan **con su salida**, y los
   limites de uso pausan la ejecucion hasta que el proveedor se reinicia.
   Por que es buena: el contexto se mantiene pequeno y util (solo lo de esta tarea), lo que
   reduce el gasto y evita que el agente arrastre el ruido de la tarea anterior. Y las tres
   reglas de continuidad (continuar, reintentar con la salida, pausar por limite) son la
   Politica de un planificador robusto, no un detalle.
   Donde esta: `apps/cli/src/commands/task.rs`, `apps/cli/src/commands/session.rs` y
   `apps/cli/src/commands/context.rs`.

3. **El parche y el historial por tarea: el estado se modifica por parches y cada cambio queda
   anotado.**
   `crates/store/src/tasks.rs` define `TaskPatch` (un parche de tarea) y
   `TaskHistoryEntry` (una entrada de historial por tarea), ademas de `TaskFilter`
   para consultar.
   Por que es buena: un parche evita el problema de lasLost Updates (dos partes del sistema
   modifican la misma tarea y una pisa a la otra), y el historial convierte la tarea en un
   objeto auditable: se puede ver que se hizo, en que orden y por que. Es lo que permite
   "retomar desde lo que quedo registrado" de forma fiable.
   Donde esta: `crates/store/src/tasks.rs` (`TaskPatch`, `TaskHistoryEntry`).

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/task_scheduler.rs`.**
  La idea de que el comando de verificacion decida el estado de la tarea es la mejora de mayor
  impacto posible para el planificador de MegaDaemon. Concreto: un `kind` de tarea puede
  declarar un comando de comprobacion (por ejemplo `pm list packages` para una
  instalacion, o el test del modulo), y la transicion a `done` exige que ese comando pase.
  El estado pasa a ser un hecho medido, no un reporte. Ganancia: el backlog del daemon deja de
  mentir, que es la base para que el motor de auto-mejora (`agent_mejora.rs`) aprenda
  algo cierto.
- **Punto de integracion secundario: `rust-core/src/agent_loop.rs` y `rust-core/src/agent_core.rs`.**
  La idea de la sesion nueva con brief compacto por tarea encaja con el bucle del agente: cada
  tarea se ejecuta con un contexto minimo (el objetivo, los ficheros relevantes, el estado
  previo), y el resultado se vuelca al estado antes de la siguiente. Ganancia: menos tokens por
  tarea y menos contaminacion entre tareas.
- **Tercero: `rust-core/src/task_scheduler.rs` y `rust-core/src/delegate.rs`.**
  El parche por tarea (`TaskPatch`) y el historial (`TaskHistoryEntry`) encajan con la
  cola: hoy el estado de la tarea es un enum y unos campos. Con un parche, cada agente modifica
  solo lo suyo, y con historial, el daemon puede explicar por que una tarea quedo como quedo.
  Y la regla "los limites de uso pausan la ejecucion hasta que el proveedor se reinicia" es
  exactamente la politica que necesita `delegate.rs` (que ya distingue `is_free_model()`
  y `tier_is_free()`).
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `crates/store/src/tasks.rs` (`TaskPatch, TaskHistoryEntry, TaskFilter`) -> `rust-core/src/task_scheduler.rs`
- `apps/cli/src/commands/task.rs` (`parse_fields, readiness_label, render_view`) -> `rust-core/src/task_scheduler.rs`
- `apps/cli/src/commands/plan.rs` (`bootstrap, MAX_PROMPT_CHARS`) -> `rust-core/src/agent_core.rs`
- `apps/cli/src/error.rs` (`ErrorKind, CliError`) -> `rust-core/src/gates.rs`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Madurez:** 0 estrellas, 4 issues, creado el 2026-11-30, **sin binarios precompilados**
  todavia. Proyecto en construccion. Las ideas son buenas; la implementacion es un borrador.
- **Riesgo de dependencia de CLIs de terceros:** el repositorio conduce Claude Code y Codex como
  procesos externos. Para MegaDaemon la idea se traduce al equivalente propio (el daemon como
  orquestador, con su propio bucle), no a la integracion con CLIs.
- **Limites del analisis:** se leyeron el README (4.4 KB) y la superficie publica de 22 ficheros
  Rust de 163. No se leyeron las implementaciones de `crates/store/src/tasks.rs`
  (`39 KB`) ni de los comandos. El comportamiento exacto de la ejecucion y de la
  verificacion es NO VERIFICADO, aunque el README lo describe con mucho detalle.
