# leondavi/auto

- URL: https://github.com/leondavi/auto
- License: MIT | Language: Rust | Stars: 4 | Last push: 2026-12-03
- Size: 194 files

## Que es
"auto" convierte los trabajos que le das repetidamente a tu agente de IA en **comandos de una palabra**. Explicas el trabajo una vez, como un *flow*: qué hacer, tus convenciones y qué ficheros. Después, un comando corto lo ejecuta con Claude Code, GitHub Copilot, Gemini, Codex o cualquier otro CLI de agente. Funciona sobre un fichero o sobre cien, reintenta lo que falla y te dice honestamente qué pasó.

## Stack
Rust, con un layout no convencional: el código está en `src_rust/` (no `src/`), y el crate es una *mixed crate* con un `build.rs`. `src_rust/brands/` = un módulo por CLI de agente (`claude/`, `codex/`, `copilot/`, `gemini/`, `custom/`) con su `export.rs`; `src_rust/catalog/flow.rs`; `src_rust/exec/` (`budget.rs`, `denied.rs`, `live.rs`, `process.rs`, `recheck.rs`, `report.rs`, `verify.rs`); `src_rust/handover/` (`brief.rs`, `check.rs`, `driver.rs`, `git.rs`, `next.rs`, `procs.rs`, `state.rs`, `takeover.rs`); `src_rust/chain/`; `src_rust/dashboard/`; `src_rust/compare.rs`, `compose.rs`, `history.rs`, `access.rs`, `actions.rs`, `authoring.rs`.

## Arquitectura
- **Flow** (`src_rust/catalog/flow.rs`): un JSON pequeño con `description`, `prompts` (nombres de fichero en `prompts/` o texto inline — el enum `PromptRef`), `skills`, `files` (globs) y `mode`. `Mode` = `Combined` (una invocación con todos los prompts unidos) o `Sequential` (una invocación por prompt, parando al primer fallo).
- **Brands** (`src_rust/brands/`): un módulo por CLI (`claude`, `codex`, `copilot`, `gemini`, `custom`), cada uno con su `export.rs` que traduce el flow al formato nativo de ese agente (p.ej. skills de Claude). `brands/session.rs` para sesiones.
- **Exec** (`src_rust/exec/`): el runner — `budget.rs` (presupuesto), `denied.rs` (permisos denegados), `live.rs`, `process.rs`, `recheck.rs` (re-verificación), `report.rs` (informe por fichero), `verify.rs`.
- **Handover** (`src_rust/handover/`): el traspaso entre ejecuciones — `brief.rs`, `state.rs`, `next.rs`, `takeover.rs`, `git.rs`, `procs.rs`, `driver.rs`, `check.rs`.
- **Dashboard** (`src_rust/dashboard/`): `api.rs`, `http.rs`, `routes.rs`, `background.rs`.
- Flows en `flows/`, prompts en `prompts/`, skills en `skills/`; carpeta de flujos en `~/.auto`. `agent_start_here.md` es la puerta de entrada para el propio agente.

## Las tres mejores ideas
1. **El "brand" como capa de traducción por CLI de agente** (`src_rust/brands/`: `claude/`, `codex/`, `copilot/`, `gemini/`, `custom/`, cada uno con `export.rs`). Un flow es agnóstico; cada brand sabe exportar ese flow al formato nativo de su CLI. *Por qué es buena*: es un *port* (traductor) en el sentido clásico, y permite que "auto" soporte un CLI nuevo sin tocar el core. La misma idea sirve en MegaDaemon para los subagentes. *Dónde*: `src_rust/brands/mod.rs` y `src_rust/brands/<cli>/export.rs`.
2. **Reintento y re-verificación como pasos separados del flujo** (`src_rust/exec/recheck.rs`, `verify.rs`, `report.rs`, `budget.rs`, `denied.rs`). La ejecución produce un **informe por fichero con un pass/fail y su razón**, y la re-verificación es una fase explícita, no una reejecución ciega. *Por qué es buena*: "un clear pass or fail para cada fichero, con el motivo" es exactamente el contrato que un gate necesita. *Dónde*: `src_rust/exec/report.rs`, `src_rust/exec/recheck.rs`.
3. **Handover: pasar el trabajo a la siguiente ejecución con estado persistido** (`src_rust/handover/`: `brief.rs`, `state.rs`, `next.rs`, `takeover.rs`, `git.rs`, `procs.rs`). Cuando un trabajo no termina en una sesión, el *brief* y el *state* permiten que otra ejecución lo retome, con los procesos y el estado de git bajo control. *Por qué es buena*: es el patrón "handoff" que también aparece en taskboard (`handoff` a un terminal nuevo) y es indispensable para un daemon que delega trabajo largo. *Dónde*: `src_rust/handover/mod.rs`, `state.rs`.

## Qué podría tomar MegaDaemon
- **Brands para los subagentes**: si MegaDaemon delega a Claude Code, Codex y Antigravity, un traductor por backend (flow → invocación nativa) evita que el motor de delegación主线 hardcodee el formato de cada CLI. Punto de integración: `rust-core/src/` — el módulo de delegación, con un `enum AgentBrand` y un trait `BrandExporter`.
- **Pass/fail por unidad de trabajo con motivo**: cada tarea delegada debería terminar con un veredicto estructurado (fichero, tarea o subgoal) y su razón, almacenable y visible en la Web UI. Punto de integración: el verificador del motor de delegación en `rust-core/src/`.
- **Handover con estado**: el motor de auto-mejora de MegaDaemon debería poder retomar un trabajo a medio hacer tras un reinicio o un cambio de host. Punto de integración: la persistencia de tareas de `rust-core/src/`.
- **Budget por ejecución**: cada flow/ejecución con presupuesto de tokens/tiempo, y denegación explícita cuando se excede. Punto de integración: el módulo de cuotas del motor de delegación.
- **Puerta de entrada para agentes** (`agent_start_here.md`): MegaDaemon podría incluir un documento de arranque para que un agente externo (que ya sabe leer repos) entienda cómo usar el daemon. Punto de integración: docs del daemon.

### Puerto directo

**Puerto directo:** `src_rust/brands/mod.rs` (`Brand`, `Invocation`, `command_head`, `full_prompt`) -> `rust-core/src/agent_adapters.rs`.
**Puerto directo:** `src_rust/exec/report.rs` (`UnitReport`, `StepReport`, `Totals`, `failure_summary`) -> `rust-core/src/gates.rs`.
**Puerto directo:** `src_rust/exec/recheck.rs` (`Recheck`, `recheck_unit`, `FailedOn`) -> `rust-core/src/gates.rs`.
**Puerto directo:** `src_rust/handover/state.rs` (`State`, `StepResult`, `handovers_dir`) -> `rust-core/src/job_queue.rs`.

## Riesgos
- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).