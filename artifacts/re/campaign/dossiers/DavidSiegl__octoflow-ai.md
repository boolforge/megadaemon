# DavidSiegl/octoflow-ai

- URL: https://github.com/DavidSiegl/octoflow-ai
- License: MIT **o** Apache-2.0 (doble licencia en la raíz) | Language: Rust (+ TS/React para la UI) | Stars: 3 | Last push: 2026-12-03
- Size: 648 files (233 `.rs`, 197 `.md`, 75 `.json`, 41 `.tsx`), 10 MB

## Que es
Un sistema de **relay de agentes de código**: un agente fija la especificación, otro construye, y **otro distinto revisa** el cambio desde un contexto limpio y lo devuelve, hasta un número acotado de rondas. Al final hay un pull request: aprobado, o en borrador si el revisor todavía pide cambios. Cualquier arnés sirve para cualquier papel (Antigravity CLI, Claude Code, Codex, opencode, pi). El problema que ataca está escrito en la primera línea del README: un agente que revisa su propio cambio lo revisa con el razonamiento que lo escribió, así que sus errores te llegan a ti.

## Stack
Rust en `engine/` (`src/` con 41 módulos: `acp/`, `acp_adapter/`, `checks/`, `cli/`, `env/`, `error/`, `handoff/`, `harness/`, `herdr/`, `host/`), adaptadores ACP propios (`engine/acp-adapters/claude`, `codex`), UI en `ui/` (React) y `ci/` (15 piezas). `engine/e2e/recorded/` con 49 escenarios grabados. `docs/agents/` con la documentación por agente y `docs/releases/` (179 ficheros de notas de versión).

## Arquitectura
- `engine/src/workflow.rs` — el motor del relay: `gate_switch`, `locks`, `origin`, `owner`, `proof_runs`, `quality_rounds`, `step_prompt`, `RunSettings`, `Collaborators`, y un reloj con dos caras (`monotonic`, `wall`, `zone`).
- `engine/src/state.rs` — el estado del run: `RunState`, `WatchStage`, `WatchFix`, `FixCause`, `StepVerdict`, `AgentRecord`, `UnofferedModel`, `ModelRanOn`, `TurnRecord`.
- `engine/src/host.rs` — el host real: procesos, ficheros, git, PR (`PullRequest`, `WatchedPr`, `Check`, `CheckOutcome`), y `engine/src/host/fake.rs` — **el doble**: `FakeHost`, `FakeClock`, `FakeTime`, `FakePr`, `FakeState`.
- `engine/src/serve.rs` — el servidor de ejecución con token y cierre por stdin (`stop_when_stdin_closes`).
- `engine/src/cli/` — `listing`, `doctor`, `drain` (la cola de tickets), cada uno con sus tests.
- `engine/src/acp/` — el protocolo con los agentes y sus adaptadores.

## Las tres mejores ideas
1. **El revisor ve el cambio desde un contexto limpio, y el número de rondas está acotado.** El `Reviewer` es *otra sesión de agente*, no una continuación del `Builder`: hereda el diff y la especificación, no el razonamiento que produjo el código. Y el bucle termina en un número máximo de rondas, con la salida en PR (aprobado o borrador). La idea: **la independencia del revisor es un requisito estructural, no una recomendación**. Dónde vive: `engine/src/workflow.rs` (`quality_rounds`, `step_prompt`, `gate_switch`) y `engine/src/state.rs` (`StepVerdict`).
2. **Un doble completo del host para poder probar el motor sin nada real.** `engine/src/host/fake.rs` (`FakeHost`, `FakeClock`, `FakeTime`, `FakePr`, `FakeState`, `advance`) y `engine/src/serve/tests.rs` (`fake`, `fake_polling`) permiten simular procesos, git, reloj y PR. La idea: **un motor de workflows con reloj y efectos externos inyectables se puede probar entero**, incluidos los tiempos y los reintentos. Dónde vive: `engine/src/host/fake.rs`, `engine/src/host/tests.rs`, `engine/src/cli/doctor/tests.rs`.
3. **El registro de runs con heartbeat y veredicto por paso.** `engine/src/state.rs` (`AgentRecord`, `ModelRanOn`, `UnofferedModel`, `TurnRecord`) y `engine/src/cli/listing/` (tests como `a_record_settles_to_the_same_while_only_its_heartbeat_ages`) garantizan que un run se ve "igual" salvo por su heartbeat, y que cada paso muestra su rol, su bucle y su gate de calidad. La idea: **el estado observable se diseña para que sea estable y comparable**. Dónde vive: `engine/src/state.rs` + `engine/src/cli/listing/tests.rs`.

## Qué podría tomar MegaDaemon
- **Un revisor con contexto fresco para el motor de auto-mejora.** `rust-core/src/agent_mejora.rs` (`analizar()`, `aprender()`) y `crates/gates/src/` evalúan los cambios; aplicar el patrón octoflow (otro subagente, sin el razonamiento del autor, con rondas acotadas y veredicto por paso) reduce el riesgo de autoengaño del motor. Concreto: `rust-core/src/subagentes.rs` + `rust-core/src/agent_mejora.rs`.
- **Relés con roles y cuentas distintas.** `engine/src/workflow.rs` (`Collaborators`, `proof_rounds`) reparte roles; `rust-core/src/delegate.rs` (`DelegationTask`, `PlanStep`, `AccountStats`) es el sitio donde un mega daemon podría definir "este paso lo hace una cuenta con contexto limpio, aquél otro". Concreto: `rust-core/src/delegate.rs`.
- **Dobles del host para testear el motor.** MegaDaemon tiene `rust-core/tests/` con muchos tests; un `FakeHost` para reloj, procesos, git y ADB permitiría probar `agent_loop.rs`, `delegation.rs` y `coordination.rs` sin hardware. Concreto: `rust-core/tests/` + `rust-core/src/persistent_shell.rs`.
- **Adaptadores ACP por arnés.** `engine/acp-adapters/claude` y `codex` con un `acp_adapter` común: encaja con `rust-core/src/protocol_acp/` y `acp_schema.rs`. Concreto: `rust-core/src/protocol_acp/`.
- **Veredicto por paso con heartbeat.** Concreto: `rust-core/src/devlog.rs` + `rust-core/src/subagentes.rs`.


**Puerto directo:** `engine/src/workflow.rs` (`quality_rounds`, `step_prompt`, `RunSettings`, `Collaborators`) -> `rust-core/src/subagentes.rs` (relay de roles con rondas acotadas y veredicto por paso).

**Puerto directo:** `engine/src/host/fake.rs` (`FakeHost`, `FakeClock`, `FakePr`, `FakeState`) -> `rust-core/src/movil/mock.rs` (doble de host con reloj, git y PR para probar el motor entero sin nada real).

**Puerto directo:** `engine/src/state.rs` (`RunState`, `StepVerdict`, `AgentRecord`, `ModelRanOn`) -> `rust-core/src/devlog.rs` (estado observable y estable, con heartbeat).

**Puerto directo:** `engine/src/acp/tests.rs` (`Fixture`, `Human`) -> `rust-core/src/protocol_acp/sesion.rs` (banco de contrato ACP con fixtures de agente).

## Riesgos
- **Doble licencia en la raíz (`LICENSE-MIT` + `LICENSE-APACHE`)**: puerto directo eligiendo una de las dos, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`).
- **Producto joven**: 3 estrellas, push de hace horas, y `docs/releases/` con 179 ficheros de notas de versión (mucho churn). Tomar decisiones de diseño de un sistema que cambia cada día es arriesgado.
- **Coste y complejidad del relay**: encadenar N agentes significa N sesiones, N-contextos y N costes; para MegaDaemon, con su `quota_guard.rs`, eso es un problema de gasto además de de diseño.
- **Riesgo de los adaptadores ACP**: dependen del comportamiento real de Claude Code y Codex (`engine/src/acp/tests.rs` tiene fixtures muy específicos). Cualquier cosa que dependa de la forma de hablar de un arnés cambia sin aviso.
- **Volumen de documentación y releases**: 197 `.md`; el repo prioriza la narrativa casi tanto como el código. Para el dosier de MegaDaemon, la lección es "documentar el porqué", pero el coste de mantenimiento es real.
