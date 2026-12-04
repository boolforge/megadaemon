# mattliu-mygit/whooper

- URL: https://github.com/mattliu-mygit/whooper
- License: unknown (sin fichero LICENSE) | Language: Rust | Stars: 1 | Last push: 2026-12-03
- Size: 239 files

## Que es
Whooper es un **agente de revisión de PRs**: encuentra las pull requests que a un usuario le toca revisar o volver a revisar, y las revierte con ejecuciones de agentes de código (Claude Code, Devin o Codex CLI). Lee las peticiones de revisión en GitHub y las "asks" de un canal de Slack, revisa cada PR en una ejecución **en sandbox**, y conserva los hallazgos y un borrador de review para que el usuario lo publique. **No publica nada por su cuenta**: `bin/whooper submit` publica una review construida con los hallazgos que el usuario eligió.

## Stack
Rust (1.88+), un único programa `bin/whooper` con un subcomando por operación (`status`, `run`, `submit`). Dependencias del entorno: `gh` autenticado, `slackdump` autenticado, el CLI de cada IA configurada, `git`, `docker`. Opcionales: `gopls` (enlaza el código Go cambiado con sus llamadores usando las herramientas de Go, no por búsqueda de nombres), `gremlins` (comprueba si los tests detectan un cambio pequeño en las líneas Go tocadas), `go` (mide qué líneas Go cambiadas no ejecutó ningún test), `node` (mide JS/TS cambiado con Vitest/Jest y enlaza con los llamadores usando el TypeScript instalado). Frontend web propio en `page/` (TypeScript + Vite) para la vista de diffs y los comentarios. Configuración en `~/.config/whooper/config.toml` (XDG), estado en `~/.local/state/whooper`, cachés en `~/.cache/whooper`.

## Arquitectura
- `src/agent/` — un módulo por IA: `claude.rs`, `codex.rs`, `devin.rs`, `mod.rs`.
- `src/ask.rs`, `ask_read.rs`, `ask_trees.rs`, `ask_workspace.rs` — las "asks" (peticiones de revisión) y su árbol.
- `src/checkouts.rs`, `src/clean.rs`, `src/cache.rs`, `src/carried.rs`, `src/connections.rs`, `src/config.rs`, `src/description.rs` — el resto del dominio.
- `page/src/` — el visor de diffs: `patch.ts`, `regions.ts`, `stacks.ts`, `narrowFold.ts`, `lineWindows.ts`, `review/` (`commentBox.ts`, `findText.ts`, `selection.ts`, `views.ts`, `memory.ts`).
- `examples/config.example.toml`, `examples/setup.example.sh`, `examples/teardown.example.sh`, `examples/repo-notes.example.md` — todo lo configurable está fuera del código, por repositorio.
- Clones parciales: `git clone --filter=blob:none --no-checkout`, con el contenido descargado sólo cuando un checkout lo necesita.
- El binario se instala con un `mv` atómico (`bin/.whooper.new` → `bin/whooper`), seguro mientras la revisión está en curso.

## Las tres mejores ideas
1. **"No publica nada por su cuenta": el agente propone, el usuario envía** (`bin/whooper submit` publica **una** review con los hallazgos que el usuario eligió; el agente con acceso completo publica o empuja sólo cuando el usuario se lo pide en la conversación). *Por qué es buena*: separa la capacidad del agente de la acción, con un punto de decision humano explícito. Es exactamente el modelo de gate que MegaDaemon necesita para acciones irreversibles. Punto de integración: el módulo de gates de `rust-core/src/` y el flujo de "aplicar" del motor de auto-mejora.
2. **Medir la cobertura de tests de las líneas cambiadas, y no sólo "pasaron los tests"** (`gremlins` muta las líneas Go tocadas para ver si los tests lo notan; `go` mide qué líneas cambiadas no ejecutó ningún test; `node`+Vitest/Jest lo mismo en JS/TS). *Por qué es buena*: "los tests pasan" no dice nada sobre si los tests *cubren* el cambio. Es una forma de "gate de calidad" mucho más fuerte que el status code de un test runner. Punto de integración: el motor de auto-mejora de MegaDaemon, que debería poder exigir "el cambio tiene test que lo detecta" antes de proponerlo. Es la idea más transferible del repo.
3. **Enlazar el código cambiado con sus llamadores usando las herramientas del lenguaje, no por búsqueda de nombres** (`gopls` para Go; el TypeScript instalado del propio paquete para JS/TS, con degradación explícita a búsqueda de nombres cuando el paquete usa TypeScript 7 sin API de JavaScript — y la review *lo dice*). *Por qué es buena*: usa el análisis real del compilador y declara cuándo no pudo usarlo. Punto de integración: el módulo de análisis de cambios de `rust-core/src/` (para Rust, el propio compilador en vez de búsqueda textual).

## Qué podría tomar MegaDaemon
- **Gate de "publicar/aplicar" separado de "proponer"**: el motor de auto-mejora de MegaDaemon debería producir una *propuesta* (diff + razonamiento) y que un paso explícito y elegido por el usuario la aplique. Punto de integración: el flujo de aplicación del motor de auto-mejora y el gate de `rust-core/src/`.
- **Cobertura de tests del cambio, no sólo el resultado del test runner**: como criterio de aceptación de una mejora aprendida. Punto de integración: el verificador del motor de auto-mejora en `rust-core/src/`.
- **Enlazado de símbolos con las herramientas del lenguaje** en vez de grep. Punto de integración: el módulo de "changes" del motor de auto-mejora.
- **Todo configurable por repositorio en ficheros externos** (`config.toml` + `setup.sh`/`teardown.sh`/`repo-notes.md` por repo). Punto de integración: el módulo de configuración de `rust-core/src/`.
- **Clones parciales (`--filter=blob:none --no-checkout`):** eficiencia de disco para muchos repos. Aplicable si MegaDaemon trabaja sobre muchos repositorios.
- **Instalación atómica del binario**: un daemon que se actualiza mientras trabaja no debe dejar un binario a medias.

### Puerto directo

*Sin permiso de copia: las rutas de abajo son la especificación a reimplementar (200-400 líneas por idea), no ficheros a copiar.*

**Puerto directo:** `src/agent/mod.rs` (`Agent`, `from_name`, `ALL`, `Job`) -> `rust-core/src/agent_adapters.rs`.
**Puerto directo:** `src/checkouts.rs` (`Slot`, `take`, `worktrees`, `clean`) -> `rust-core/src/git_ops.rs`.
**Puerto directo:** `src/config.rs` (`JOBS`, `REVIEW_PARALLEL`, `MAX_REVIEW_PARALLEL`, `xdg_dir`) -> `rust-core/src/auto_config.rs`.
**Puerto directo:** `src/ask.rs` (`AskRun`, `run_ask`, `child_groups`) -> `rust-core/src/cola_mensajes.rs`.

## Riesgos
- **Reutilizacion:** sin fichero LICENSE en la raiz (no hay permiso de copia por defecto). **Puerto por reimplementacion**: son 200-400 lineas y se hace en una tarde.