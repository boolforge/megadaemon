# litongjava/deepseek-code

- URL: https://github.com/litongjava/deepseek-code
- License: unknown (sin LICENSE en la raiz; el MIT de crates/cli/LICENSE es del subcrate, no del proyecto) | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 2587 files

## Que es

Un monorepo con dos productos: **deepseek-code-cli** y **deepseek-code-desktop**. El CLI es un agente de codificación por terminal; el desktop es un cliente Tauri 2.0 con React 19. Lo interesante para MegaDaemon no es el producto (envuelve APIs de Claude, OpenAI y DeepSeek) sino el **sistema de experiencia**: una carpeta .agents/experience/ con decenas de notas cortas que documentan *bugs concretos ya resueltos* (compaction-rule-printable-width, conpty-replayed-tool-call-id, execution-lease-uses-incarnation, max-turns-wakeup-run-budget). Es un diario de experiencia del motor, versionado dentro del repo.

## Stack

- **Rust**: crates/core/ (549 rs), crates/cli/ (157 rs más 108 de tests), crates/foundation/, crates/computer-use/, crates/toolscript/, src-tauri/ (51 rs en bridge/).
- **Desktop**: Tauri 2.0 + React 19 + TypeScript 5.7 + Vite 6 + Zustand 5 + Tailwind 3.
- **Servidor interno**: Axum 0.8 (puente HTTP front-back), Tokio 1, rusqlite 0.31, reqwest 0.12, notify 6 (watcher de ficheros), diffy 0.4 (diffs), Prometheus 0.13.
- **UI rica**: xterm.js 5, KaTeX, Mermaid, recharts, highlight.js, react-markdown.
- **Vendorizado**: vendor/crossterm/ (46 rs) — dependencia terminal vendorizada, con crates/cli/LICENSE propio.
- **Build y test**: check_build.py, .config/nextest.toml, config/orchestration.toml, 108 ficheros de tests en crates/cli/tests/.

## Arquitectura

- crates/core/          dominio: sesiones, contexto, compaction, permisos, MCP, providers
- crates/cli/           comandos, TUI, background commands, compaction, memoria, SDK
- crates/foundation/    primitivas compartidas
- crates/computer-use/  control del escritorio
- crates/toolscript/    mini-lenguaje de herramientas
- src-tauri/            backend de escritorio, bridge HTTP, worker
- src/ (React)          front del desktop
- .agents/experience/   (60+ notas markdown) — memoria de experiencia del motor

El crates/core es el núcleo reusable; el CLI y el desktop son dos *fronteras* sobre el mismo núcleo. Esa separación (núcleo headless, fronteras múltiples) es la idea estructural más valiosa del repo, y encaja directamente con el criterio "la biblioteca se ejecuta en proceso y el binario es un wrapper" que ya usa crates/gates/ en MegaDaemon.

## Las tres mejores ideas

### 1. La carpeta .agents/experience/ como memoria de experiencia versionada

**La idea.** En vez de un CHANGELOG genérico, cada bug digno de recordar se convierte en un fichero markdown cuyo **nombre es el síntoma** (compact-context-queue-error-hides-validation.md, uppercase-opaque-key-env-misclassification.md, readonly-observer-exit.md, sdk-late-permission-reply.md). El nombre ES el diagnóstico. La nota vive junto al código, versionada con él.

**Por qué es buena.** Convierte el conocimiento tácito del motor en material recuperable por un agente que lee el repo: la búsqueda por nombre del síntoma es el índice. Es memoria de fallos barata de escribir y de buscar.

**Dónde está.** .agents/experience/*.md (60+ ficheros), leídos por crates/cli/src/doctor_commands/experience.rs.

### 2. Compactación de contexto con umbral calculado y reintentos de ajuste al modelo

**La idea.** El presupuesto de contexto no es un número fijo: token_threshold(window, output_limit) descuenta la reserva de salida del modelo, y MAX_FIT_PASSES = 8 acota cuántas pasadas de compactación se permiten al cambiar de modelo hasta que la historia quepa en la ventana nueva.

**Por qué es buena.** Evita el error clásico de "compactar y seguir sin caber", y hace que cambiar a un modelo con ventana más pequeña sea una transición con garantía de terminación. Además separa "disparador" (Trigger) de "ejecución de la pasada" (run_pass), de modo que la UI puede distinguir por qué se compactó.

**Dónde está.** crates/cli/src/compaction.rs, crates/cli/src/context_commands.rs; tests en crates/cli/tests/sessions_misc/compaction_summary_stream/ y crates/cli/tests/diagnostics/context_accounting.rs.

### 3. Leases de ejecución con identidad de encarnación y observador de sólo lectura

**La idea.** Cuando una tarea corre en background, su ejecución se identifica no por un id sino por su *encarnación* (execution-lease-uses-incarnation.md): si el proceso muere y otro toma el relevo con el mismo id de tarea, el lease nuevo es distinguible del viejo. Además hay un "observer" de sólo lectura que puede recibir snapshots del estado y salir limpio, con relevo de cursor para reanudar la observación (resume-observer-cursor-handoff.md).

**Por qué es buena.** Es la solución a un fallo real de cualquier daemon con trabajos en segundo plano: el reinicio de un worker no debe poder "suplantar" la identidad de un trabajo en curso. MegaDaemon tiene exactamente este problema con persistent_shell.rs, job_queue.rs y supervisor.rs.

**Dónde está.** crates/cli/src/background_commands/, crates/cli/src/session.rs, crates/cli/src/session/mcp_owner.rs, crates/cli/src/worktree_startup.rs; notas .agents/experience/execution-lease-uses-incarnation.md y .agents/experience/readonly-observer-exit.md.

## Qué podría tomar MegaDaemon

**Punto de integración principal: rust-core/src/agent_mejora.rs + rust-core/src/compaction_epoch.rs + rust-core/src/job_queue.rs.**

1. **Convertir agent_mejora.rs en un consumidor de notas de experiencia.** Hoy el módulo agrupa fallos por kind y propone mejoras, pero el conocimiento estructural vive en la cabeza del equipo. El patrón de deepseek-code —un fichero markdown por bug, con el nombre como diagnóstico, versionado junto al código— es barato, recuperable por nombre y encaja con el estilo *MEASURED* que ya usa MegaDaemon en las cabeceras de sus módulos. Concretamente: **cada regresión detectada por crates/gates/ o por el journal de agent_mejora.rs genera una nota con nombre-síntoma, y el motor la consulta antes de proponer una "mejora" que ya se probó mala**.
2. **Identidad de encarnación para job_queue.rs y persistent_shell.rs.** Adoptar el patrón del lease para que un trabajo reanudado tras un crash sea distinguible del anterior. Es un cambio pequeño y de alto valor: hoy la reintentadora de supervisor.rs puede confundir un proceso zombi con el reintentado.
3. **Núcleo headless con fronteras múltiples.** MegaDaemon ya tiene rust-core/ como librería y un binario md-gates. Adoptar la **disciplina** de mantener el núcleo sin dependencias de UI permite, igual que aquí, que el CLI de terminal, la Web UI (cockpit_server.rs) y el MCP (mcp_server.rs) usen el mismo núcleo. Vale la pena blindarlo con un test que falle si el núcleo importa algo de la frontera.

**Reuso de bajo coste y alto valor**: el nombre-del-síntoma como índice. crates/gates/ ya produce hallazgos con clase y detalle (struct Hallazgo en crates/gates/src/lib.rs). Añadir un **slug estable** al hallazgo y escribirlo en agent_mejora.rs convierte el gate en un productor de notas.

**Puerto directo:**

- `crates/cli/src/compaction.rs` (`measure_continuation`) -> `rust-core/src/compaction_epoch.rs` (reimplementar: no hay permiso de copiar).
- `crates/cli/src/session/mcp_owner.rs` (`mcp_owner`) -> `rust-core/src/job_queue.rs` (reimplementar: no hay permiso de copiar).
- `crates/cli/src/memory.rs` (`memory`) -> `rust-core/src/agent_mejora.rs` (reimplementar: no hay permiso de copiar).
- `crates/cli/src/doctor_commands/experience.rs` (`experience`) -> `rust-core/src/skills.rs` (reimplementar: no hay permiso de copiar).

## Riesgos

- **No hay cesion de derechos**: el repo no tiene fichero LICENSE en la raiz, asi que **no hay permiso de copiar**. El puerto practico es **reimplementar** la idea (200-400 lineas por idea) en el modulo destino, tomando el upstream como especificacion.
- **Sin stars y sin topics**: proyecto sin tracción pública. La calidad del diseño puede ser alta, pero la **validez empírica** no está respaldada por uso real. Las notas .agents/experience/ son auto-reportadas por el propio repo.
- **Proveedor de modelos dudoso**: el repo se autodenomina "deepseek-code" pero el README dice explícitamente que **no es un producto oficial** y que envuelve APIs de terceros, con las implicaciones de licencia que eso tiene. Nada de esto es copiable.
- **Volumen de superficie**: 2587 ficheros. Las ideas son extrapolables; la base de código no es revisable en profundidad en esta tanda, y las notas de experiencia son **afirmaciones del propio repo**, no verificaciones independientes.
