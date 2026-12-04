# tom758258/orchestrator-tool

- URL: https://github.com/tom758258/orchestrator-tool
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-30
- Size: 426 files

## Que es
Orchestrator Tool: una herramienta de ejecución de workflows para Windows, escrita en Rust, que coordina **programas externos independientes** mediante plantillas reutilizables. Tiene un Core compartido, una CLI de ingeniería y diagnóstico, y una app de escritorio Tauri 2 (la interfaz principal para autorar y ejecutar workflows; la CLI no edita ni ejecuta workflows). Coordina programas externos, no drivers de instrumentación: es una herramienta de ejecución, no una base de datos de historial de pruebas.

## Stack
Rust (Core y CLI en el crate raíz: `src/lib.rs` y `src/main.rs`) + Tauri 2 con React/TypeScript en `apps/desktop/`. Documentación como contratos: `docs/contracts/scopes-integration.md`, `docs/contracts/template-schema.md`, `docs/architecture/overview.md`, `docs/architecture/external-tool-boundary.md`, `docs/core/`, `docs/cli/`, `docs/desktop/`, `docs/help/` (ayuda offline bilingüe).

## Arquitectura
- `src/lib.rs` — el Core: validación de plantillas, ejecución de workflows, configuración local, ciclo de vida de procesos externos y de workers, adaptadores y resultados.
- `src/main.rs` — la CLI: descubrimiento de comandos, inspección de herramientas, diagnóstico de configuración y comprobaciones de workers **sobre el Core**; explícitamente no es un runner de workflows.
- `apps/desktop/` — frontend React/TS + crate Tauri; los comandos Tauri son **la frontera de la aplicación**.
- Un workflow compone Tool Actions, expresiones, `If`, `For`, `While`, Output Pages y procesamiento de String/Byte/Array.
- Separación explícita: los **Templates** son portables; el estado de runtime, las rutas de EXE externos y los recursos vivos se guardan **aparte**.
- Modos: Simulation y Live. La simulación no hace I/O físico; Live exige recursos configurados explícitos y confirmación del operador.
- **Readback verificado**: los ajustes de un osciloscopio se releen y se verifican; un readback fallido o distinto **falla** el Setup o el Step afectado.

## Las tres mejores ideas
1. **"Las plantillas son portables; el runtime no"** (README: "keep runtime results, external EXE paths and Live Resources separate from portable Templates"). *Por qué es buena*: una plantilla se puede compartir, versionar y revisar sin filtrar rutas ni credenciales de una máquina concreta. Es el mismo principio que "el estado de runtime separado del contrato" de temper, y aplica directamente a MegaDaemon: los flujos de delegación que el motor de auto-mejora aprende deberían ser portables y no contener estado de una ejecución. Punto de integración: el formato de flujo/prompt del motor de auto-mejora en `rust-core/src/`.
2. **Readback verificado: un ajuste se relee y se compara; si no coincide, el paso falla** (`docs/contracts/scopes-integration.md`, sección "settings readback"). *Por qué es buena*: el patrón "aplicar un ajuste y comprobar que se aplicó" convierte un fire-and-forget en un paso verificable. En MegaDaemon: cuando el daemon aplica una política o un permiso, debería releer el estado y comprobarlo. Punto de integración: el módulo de gates de `rust-core/src/`.
3. **Simulation / Live con confirmación explícita del operador** (README). La simulación no toca el mundo real; el modo Live exige recursos configurados y confirmación. *Por qué es buena*: una demarcación explícita entre "probar el flujo" y "actuar sobre el mundo", con la frontera en el dato del template, no en el criterio del programador. Punto de integración: el módulo de ejecución de herramientas de `rust-core/src/` (y su modo de ensayo).

## Qué podría tomar MegaDaemon
- **Flujos portables separados del estado de ejecución**: el motor de auto-mejora de MegaDaemon debería guardar los flujos aprendidos sin el estado de ninguna ejecución concreta. Punto de integración: el almacén de flujos/prompts del motor de auto-mejora en `rust-core/src/`.
- **Readback verificado en los gates**: tras aplicar un permiso o una regla, releer y comprobar. Punto de integración: el módulo de gates.
- **Simulation vs Live**: los subagentes de MegaDaemon deberían poder ejecutarse en modo simulado (sin efectos) para probar un flujo de delegación. Punto de integración: el motor de delegación.
- **La CLI como diagnóstico, no como mutador**: separar "la UI es donde se ejecuta" de "la CLI es donde se diagnostica" evita dos caminos de escritura sobre el mismo estado. Punto de integración: el CLI de `rust-core/src/`.
- **Contratos en `docs/contracts/`: cada contrato (formato de template, readback) con su fichero. Punto de integración: la documentación de arquitectura del repo.

### Puerto directo

**Puerto directo:** `src/executor.rs` (`execute_workflow`, `execute_workflow_with_events`, `ExecutionResult`, `ControlFlow`) -> `rust-core/src/agent_loop.rs`.
**Puerto directo:** `src/data_context.rs` (`DataContext`, `resolve`, `set_step_output`, `variable_scope`) -> `rust-core/src/contexto.rs`.
**Puerto directo:** `src/config.rs` (`Config`, `set_live_resource_with_identity`, `live_resource_identities`) -> `rust-core/src/auto_config.rs`.
**Puerto directo:** `src/main.rs` (`doctor`, `tools_worker_check`, `dispatch`) -> `rust-core/src/doctor.rs`.

## Riesgos
- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).