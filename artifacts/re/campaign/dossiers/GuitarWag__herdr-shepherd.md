# GuitarWag/herdr-shepherd

- URL: https://github.com/GuitarWag/herdr-shepherd
- License: MIT | Language: Rust | Stars: 3 | Last push: 2026-12-03
- Size: 43 files

## Que es
Un orquestador de equipos de agentes: corre Claude Code, Codex, pi y opencode **como equipo**. Le das un objetivo al *boss*; él delega en *workers*, cada uno en su propia sesión de terminal. El board muestra quién está trabajando, permite leer sus pantallas y enviarles mensajes.

## Stack
Rust (43 ficheros), macOS y Linux. Depende de [herdr] (gestor de workspaces de terminal tipo tmux) para las sesiones; opcionalmente [clitasks] para un tablero de tareas compartido. Un **agent skill** empaquetado en `skills/herdr-shepherd/SKILL.md` que enseña a cada sesión a encontrar a sus compañeros y comunicarse. `src/`: `board.rs`, `cli.rs`, `compose.rs`, `install.rs`, `interactive.rs`, `join.rs`, `launcher.rs`, `mail.rs`, `process.rs`, `template.rs`, `view.rs`.

## Arquitectura
- `src/main.rs` — el dispatcher: decide entre `view` (visor) y el board interactivo; `package_root()` localiza el skill empaquetado subiendo hasta 3 niveles desde el ejecutable y **falla si el skill no está** ("Keep the binary and skill in the package").
- `src/launcher.rs` — lanza el equipo: un boss y N workers, cada uno con su propio tipo de agente (`claude`, `codex`, `pi`, `opencode`) y su nombre (`auth-boss`, `auth-w1`, `auth-w2`).
- `src/mail.rs` — el buzón entre sesiones: el mecanismo por el que los agentes se comunican.
- `src/board.rs` + `src/view.rs` — la interfaz: el board muestra quién trabaja, permite leer pantallas y enviar mensajes.
- `src/template.rs` — plantillas de equipo en `~/.config/herdr-shepherd/templates.yaml` (`repo`, `base`, `boss`, `workers`), y arranque en un worktree nuevo con `--template`/`--branch-name`/`--destination`.
- `src/compose.rs` — compone el equipo; `src/join.rs`, `src/process.rs`, `src/install.rs`.

## Las tres mejores ideas
1. **El bus de comunicación entre agentes es un buzón, no un pipeline** (`src/mail.rs`). El jefe asigna, el worker informa; ambos se localizan y se escriben. *Por qué es buena*: un buzón desacopla completamente a los emisores de los receptores, permite que un worker más lento no bloquee al jefe, y hace que la topología de equipo sea cambiante sin rehacer nada. *Dónde*: `src/mail.rs`.
2. **El rol del jefe es explícito y su trabajo es delegar, no ejecutar** (el README: "The boss breaks down your request, assigns work, and checks the results"; el skill se lo enseña a cada sesión). *Por qué es buena*: el jefe es un *rol*, no un componente de código: es el mismo prompt con permisos y herramientas distintos, y se puede instanciar en cualquier CLI. Es la forma más barata de construir un motor de delegación multi-agente. *Dónde*: `skills/herdr-shepherd/SKILL.md` + `src/launcher.rs` (asignación de roles).
3. **El binario y su skill se considera un paquete: si el skill falta, el programa no arranca** (`package_root()` en `src/main.rs`). *Por qué es buena*: convierte "el agente no sabe comportarse" en un fallo ruidoso en el arranque, en vez de un agente tonto en silencio. Es un pattern de "fail loud" directamente aplicable a MegaDaemon. *Dónde*: `src/main.rs`, función `package_root()`.

## Qué podría tomar MegaDaemon
- **Bus de correo entre agentes**: el motor de delegación de MegaDaemon debería tener un buzón (una cola por agente o por proyecto) en vez de llamadas directas bloqueantes entre subagentes. Punto de integración: el módulo de delegación en `rust-core/src/`.
- **El jefe como rol**: el "delegador" de MegaDaemon puede ser un rol de agente con su propio prompt y sus propias herramientas, en vez de una función especial del daemon. Punto de integración: el motor de delegación y el registro de roles de `rust-core/src/`.
- **Fail loud cuando falta un componente del paquete**: si el motor de auto-mejora depende de ficheros de skills/prompts, su ausencia debe ser un error de arranque con mensaje explícito, no un agente degradado en silencio. Punto de integración: el arranque de `rust-core/src/`.
- **Plantillas de equipo declaradas en YAML** (`src/template.rs`): un equipo (repo, base, boss, workers) es un fichero; con templating se puede lanzar un equipo conocido con un comando. Punto de integración: la configuración del motor de delegación.

## Riesgos
- **MIT**: libre.
- **43 ficheros**: muy pequeño y focused. La calidad de la idea excede a la del código.
- **Dependencia fuerte de herdr** (proyecto externo) para las sesiones de terminal: el modelo "cada agente = un pane de tmux" es特定. MegaDaemon gestiona sus propios procesos: la idea del buzón y del rol se transfieren, la topología de panes no.
- **Todos los agentes en la misma carpeta por defecto**: el README lo advierte (dar ficheros distintos a los workers que editan). Es la misma tensión worktree-vs-compartido que en atroxabot y wisp — **MegaDaemon debería resolverlo con worktrees por defecto**.
- **El skill como mecanismo de comportamiento**: si el comportamiento del "boss" depende de un prompt empaquetado, su calidad y su control son los de ese prompt. Para MegaDaemon, las *reglas* del jefe deberían estar en código cuando sean un gate.
