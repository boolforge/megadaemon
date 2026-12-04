# chnlich/charlie-bot

- URL: https://github.com/chnlich/charlie-bot
- License: MIT | Language: Rust | Stars: 8 | Last push: 2026-12-03
- Size: 2270 files (1048 `.rs`, 335 `.json`, 267 `.js`, 107 `.md`, 100 `.sh`), 77 MB

## Que es
Sistema de agentes autoalojado para trabajo real: hablas con un **agente manager**, él planifica, delega en agentes trabajadores que trabajan cada uno en un **worktree de git aislado**, y un agente revisor comprueba el resultado antes de que aterrice en la rama base con un push *fast-forward only*. Todo en tu máquina, con backends de CLI de LLM intercambiables, y se opera desde una Web UI (y desde Slack, Discord o Feishu). Lo que más importa del README es su política de autoridad: los pasos que **no deben pasar en silencio** (publicar, enviar en tu nombre, gastar dinero) requieren aprobación; los pasos reversibles **proceden** y su respuesta dice **cómo deshacerlos**.

## Stack
Rust (1.048 ficheros `.rs`) más front web (JS) y un `dev/` con 17 sub-bancos de pruebas. Configuración en `configs/`, scripts `.sh`, muchos `.json` (contratos y datos). Sin lista de dependencias publicada en el README; el proyecto se apoya en los CLIs de agentes (Claude Code, Codex, OpenCode) como backends.

## Arquitectura
- **Sesiones como árbol**: la sesión con la que hablas es un *manager*; el trabajo que no hace él lo delega en sesiones hijas (workers y revisor). El diagrama del README (`flowchart TB`) muestra manager → workers → reviewer → push a la rama base.
- **Worktrees aislados por worker** y.push `fast-forward only` para integrar: nunca se reescribe historia compartida.
- **Registro de planes**: antes de un trabajo grande, el manager presenta su enfoque como plan en el registro; los planes llevan **versiones y un registro de aprobación**.
- **Web UI** + canales de chat (Slack, Discord, Feishu).
- `dev/` — un banco de condiciones de fallo reales: `poor-network/` (54 ficheros, con un `stub/`), `local-work-guard/`, `remote-run/`, `remote-wake/` (con contenedor), `integration-selection/`, `client-readback/`, `alloc-probe/`, `improve/`, `release-lab/`, `readme-screenshots/`.

## Las tres mejores ideas
1. **Dos reglas de autoridad, y ninguna más.** "A high-consequence step becomes a *Waiting on you* item that waits for your take off, and a reversible step proceeds with its undo stated in the reply." La idea: **la decisión de pedir permiso se toma por consecuencia, no por tipo de herramienta**, y cuando se procede sin permiso, la respuesta incluye el deshacer. Dónde vive: el núcleo de orquestación (los "Waiting on you" y el plan registry) y la Web UI.
2. **El plan es un objeto versionado con su historial de aprobación.** "Plans carry versions and an approval record", y el manager puede enmendar el plan. La idea: **el trabajo grande no arranca sin un plan versionado que alguien pueda aprobar y auditar después**. Dónde vive: el *plan registry* del motor.
3. **Un banco de condiciones degradadas reales, con stub incluido.** `dev/poor-network/` (54 ficheros) simula red mala; `dev/remote-wake/` simula un contenedor que hay que despertar; `dev/local-work-guard/` y `dev/alloc-probe/` cubren fallos de asignación y de trabajo local. La idea: **las condiciones raras son las que rompen el sistema, así que se prueban con bancos dedicados y no con el caso feliz**. Dónde vive: `dev/`.

## Qué podría tomar MegaDaemon
- **La regla de dos niveles aplicada a las herramientas del daemon.** `rust-core/src/tool_policy.rs`, `crates/gates/src/` y `rust-core/src/subagentes.rs` deciden hoy qué puede hacer un subagente. Adoptar la clasificación por consecuencia ("esto publica / esto gasta / esto envía en tu nombre" → pide permiso; "esto es reversible" → procede y dice el undo) unifica la política con lo que el usuario espera. Concreto: `rust-core/src/tool_policy.rs` + `rust-core/src/alerts.rs`.
- **El registro de planes versionado para el motor de auto-mejora.** `rust-core/src/agent_mejora.rs` (`analizar()`, `aprender()`) propone cambios; un "plan de mejora" versionado con aprobación encaja con `rust-core/src/delegate.rs` (`PlanStep`, `Adjustment`) y con `rust-core/src/board.rs`. Concreto: `rust-core/src/agent_mejora.rs`.
- **Worktrees aislados por subagente.** MegaDaemon delega trabajo entre subagentes (`subagentes.rs`) y tiene `rust-core/src/git_ops.rs`: que cada worker trabaje en su worktree y se integre con fast-forward es la forma barata de paralelizar sin pisarse. Concreto: `rust-core/src/git_ops.rs` + `rust-core/src/subagentes.rs`.
- **El banco de condiciones degradadas.** MegaDaemon tiene `rust-core/src/lab_kit.rs` y `sandbox_linux.rs`: añadir "red mala", "móvil dormido" y "lectura del cliente" como escenarios de laboratorio convertiría muchas incidencias reales en tests. Concreto: `rust-core/src/lab_kit.rs`.


**Puerto directo:** `rust/crates/runtime/tasks/src/execution.rs` (`LaunchState`, `RecoveryState`, `LaunchSettlement`, `Failover`) -> `rust-core/src/subagentes.rs` (lanzamiento, asentamiento y relevo con estado de recuperación).

**Puerto directo:** `rust/crates/runtime/tasks/src/recovery.rs` (`BootMarker`, `read_boot_recovery_marker`, `reconcile_node_calls`) -> `rust-core/src/coordination.rs` (reconciliación al arrancar tras una caída).

**Puerto directo:** `rust/crates/runtime/store/src/task_tree.rs` (`NodeState`, `withheld_reason`, `StructuralBlockers`) -> `rust-core/src/board.rs` (el árbol de tareas con lo retenido y su motivo).

**Puerto directo:** `rust/crates/features/web_reply/src/status.rs` (`has_unanswered_waiting`, `effective_waiting`, `refuse_server_fields`) -> `rust-core/src/alerts.rs` (lo que espera a decisión humana, explícito y no editable por el servidor).

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`).
- **Producto personal y experimental**: 8 estrellas, sin proceso público, 2.270 ficheros con mucho JavaScript y JSON, y un `dev/` que ocupa una parte enorme del repo. Es un sistema que funciona, no una referencia de calidad.
- **Riesgo de los push y de las ramas**: aunque el push sea fast-forward-only, un worker con worktree puede dejar la rama base en un estado que nadie revisó. En MegaDaemon eso tocaría `git_ops.rs` y las puertas de `crates/gates/`.
- **Approvals como cuello de botella**: pedir aprobación por cada paso de alta consecuencia puede volver el daemon inusable si no se dimensiona bien; el repo no publica métricas de fricción.
- **Multi-canal (Slack, Discord, Feishu)**: cada canal es un protocolo y una superficie; en MegaDaemon, que ya tiene `cola_mensajes.rs` y `service_bus.rs`, el coste de mantenerlos sería alto.
