# AAnakinJ/baguette

- URL: https://github.com/AAnakinJ/baguette
- License: FSL-1.1-ALv2 | Language: Rust | Stars: 0 | Last push: 2026-12-03T21:07:31Z
- Size: 202 files

## Que es
Baguette: piloto automático para Claude Code (Windows y Linux). Traduce tu petición en un brief con criterios de éxito comprobables, **enseña el coste antes de ejecutar nada**, deja que el CLI oficial trabaje dentro de tu tope, y después **demuestra** el resultado: tests, ficheros, capturas de pantalla de ordenador y móvil, y un revisor independiente. De noche puede encolar tareas y continuar cuando se reinicia la cuota.

## Stack
Rust puro con `crates/baguette-core/` como núcleo (~645 KB) y app de escritorio; frontend TypeScript. Dependencias del core: `tokio` (sync `watch`), `serde`, JSON con `json!`. Módulos: `engine/` (`grill.rs`, `spec.rs`, `verify.rs`, `quote.rs`, `budget.rs`, `task.rs`, `routing.rs`, `prompts.rs`, `reprompt.rs`, `night.rs`, `freelance.rs`), `claude/` (`auth.rs`, `runner.rs`, `stream.rs`, `history.rs`, `locate.rs`), más `guard.rs`, `timeline.rs`, `redact.rs`, `skillscan.rs`, `pricing.rs`, `secrets.rs`, `doctor.rs`. Benchmarks en `bench/` con fixtures JS y Python.

## Arquitectura
- `crates/baguette-core/src/engine/`: el motor — `grill.rs` (preguntas), `spec.rs` (criterios), `prompts.rs`, `routing.rs`, `task.rs`, `reprompt.rs`.
- `crates/baguette-core/src/engine/verify.rs`: la fase de verificación y el informe.
- `crates/baguette-core/src/budget.rs` y `quote.rs`: topes y presupuesto.
- `crates/baguette-core/src/claude/`: la ejecución contra el CLI oficial (`runner.rs`, `stream.rs`, `auth.rs`).
- `crates/baguette-core/src/guard.rs` (acciones irreversibles), `timeline.rs` (historial + undo), `redact.rs` (fuga de claves), `skillscan.rs` (antivirus de skills), `doctor.rs` (conectores).
- `crates/baguette-core/src/engine/night.rs` y `freelance.rs`: piloto nocturno y modo freelance.

## Las tres mejores ideas
1. **Tope de presupuesto con tres veredicto y tope efectivo.** En `budget.rs`, `CapCheck` es un enum con tres estados: `Ok { effective_cap_usd }`, `Warn { reason, effective_cap_usd }` ("el coste probable cabe, el pesimista puede tocar el tope") y `Blocked { reason, remaining_usd }` ("no permitido empezar"). `Caps` distingue `per_task_usd`/`per_day_usd`/`per_month_usd` y `Caps::for_entitlements` recorta los topes que la licencia no permite; `effective_cap()` toma **el más estricto** entre el tope de la tarea y lo que queda del día/mes. Por qué es buena: el gate no es un booleano sino un estado con razón y número, que se puede explicar al usuario y auditar. DÓNDE: `crates/baguette-core/src/budget.rs` (`Caps`, `CapCheck`, `effective_cap`).
2. **Verificación con evidencia y un flag `proven` que exige repetición.** En `engine/verify.rs`, cada criterio se convierte en un `ReportItem` con `status` ∈ {Passed, Failed, **NeedsApproval**, **Manual**, Error} y un `evidence`; el campo `proven` sólo es true "si el fallo es más que una opinión: el revisor nombró la línea defectuosa y está en el fichero, o una segunda mirada encontró el mismo defecto". El `Verdict` final distingue Success/Partial/Failure/**Pending**, y el informe registra qué abrió y buscó el revisor (`judge_steps`), el coste del juez y los tokens que leyó de caché (`judge_warm`). Por qué es buena: separa "el modelo dice que está bien" de "hay evidencia", y distingue explícitamente lo que necesita al usuario. DÓNDE: `crates/baguette-core/src/engine/verify.rs` (`ReportItem.proven`, `ItemStatus`, `Verdict`).
3. **Preguntar sólo lo que cambia el resultado, y no repetir la misma pregunta en el proyecto.** El README: "**Grill** — Only the questions that change the result, never twice in the same project." Por qué es buena: convierte el interrogatorio inicial en un presupuesto de atención del usuario, con memoria de lo ya preguntado a nivel de proyecto. DÓNDE: `crates/baguette-core/src/engine/grill.rs`, con el estado por proyecto en `engine/project.rs`.

## Qué podría tomar MegaDaemon
- **CapCheck de tres estados para `rust-core/src/quota_guard.rs`**: no un booleano "se puede", sino {Ok con tope efectivo, Warn con motivo y tope, Blocked con lo que queda}. Encaja de forma natural con la telemetría de `telemetria.rs` y con un gate de `gates.rs` que pueda explicar *por qué* bloquea.
- **Fase de verificación con evidencia y `proven` para `rust-core/src/agent_mejora.rs`**: antes de aceptar una auto-mejora (o de dar por buena una tarea delegada), exigir un criterio comprobable con evidencia (un test que pasa, un fichero con la línea exacta, una segunda ejecución con el mismo defecto). El campo `proven` es un buen modelo para "esto no es una opinión".
- **`NeedsApproval` / `Manual` como estados de primera clase** en el verificador de MegaDaemon: una comprobación que requiere acción humana no es un fallo, es un estado distinto con su propia cola. Enlaza con `gates.rs` y con la UI.
- **Guard de acciones irreversibles + timeline con undo** (`guard.rs`, `timeline.rs`) y **redact** (`redact.rs`): MegaDaemon tiene `rust-core/src/antispam.rs`, `tool_policy.rs` y `backup_ab.rs`; el patrón de "acción irreversible requiere permiso explícito, y cada acción deja una entrada que se puede deshacer" es directamente aplicable.
- **`skillscan.rs` (antivirus de skills)**: antes de que MegaDaemon ejecute una skill o un MCP de terceros, escanearla. Encaja con `rust-core/src/skills.rs` y `mcp_control.rs`.

- **Puerto directo:** `crates/baguette-core/src/budget.rs` (`Caps / CapCheck / effective_cap`) -> `rust-core/src/quota_guard.rs`.
- **Puerto directo:** `crates/baguette-core/src/engine/verify.rs` (`ReportItem / ItemStatus / Verdict`) -> `rust-core/src/agent_mejora.rs`.
- **Puerto directo:** `crates/baguette-core/src/engine/verify.rs` (`proven [evidencia exigida]`) -> `rust-core/src/gates.rs`.
- **Puerto directo:** `crates/baguette-core/src/engine/grill.rs` (`preguntas que cambian el resultado`) -> `rust-core/src/agent_loop.rs`.

## Riesgos

- **FSL-1.1-ALv2 (source-available, no OSI):** uso con condiciones, hay que leer el fichero antes de portar (vuelve a Apache-2.0 a los dos años).
- **Producto comercial en fase early access** (0 estrellas, creado hace días): las ideas están sin validar por usuarios reales; el propio README lo dice ("every feature is free").
- **Dependencia del CLI oficial de Claude Code**: el motor ejecuta `claude`; en MegaDaemon la analogía es el ACP (`agent_adapters.rs`), no el CLI de Anthropic: la idea (brief → ejecutar con tope → verificar con evidencia) se traslada, el código no.
- **El "juez" que verifica consume tokens y puede leer caché ajena** (`judge_warm`): cualquier revisión automática hereda ese coste; en MegaDaemon hay que presupuestarlo en `quota_guard.rs`.
