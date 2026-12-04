# sikalosstef/crabwatch

- URL: https://github.com/sikalosstef/crabwatch
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-12-03
- Size: 27 files

## Que es

Overlay pixel-art siempre encima que muestra que estan haciendo tus sesiones de Claude Code (un cangrejo), Codex CLI o ChatGPT (un pulpo) y Gemini CLI (un gato). Cada criatura muestra que hace (un dibujo distinto por tipo de herramienta: Excel, CAD, git, tests, busqueda web, navegador...), que esta tocando (el fichero, el comando o la consulta), en que problema esta (el paso actual de la lista de tareas o el prompt que le diste), el progreso y cuanto lleva trabajando. Un borde parpadea cuando ha terminado, te pregunta algo, necesita permiso o ha pegado contra un limite de uso. 27 ficheros, un binario, 10 MB de RAM en Windows.

## Stack

Rust puro con eframe (egui) para el overlay, serde para el estado, y winresource para los recursos de Windows en el ejecutable. Render por software (sin GPU). Sin dependencias de red: se comunica con los agentes por ficheros de estado que escriben los hooks. install.ps1 e install.sh para instalar y registrar los hooks. Sprite sheet en assets/ y documentacion en docs/.

## Arquitectura

- src/state.rs - el modelo: Activity, Step, Agent, Session, Window, Usage, con word, is_working, needs_you, from_tool, classify, steps_view, task. La funcion from_tool clasifica la herramienta activa (Excel, CAD, git, tests, web) y de ahi sale el dibujo.
- src/render.rs - el render por software: Canvas, Align, Pen, Eyes, Mouth, Arms, con new, scaled, edge, raw, raw_rect, put, rect, to_premul. Se dibuja pixel a pixel, con premultiplicacion para el canal alfa.
- src/overlay.rs - la ventana y el bucle: Drag, App, TrayMsg, con clock_ms, stage, start_tray_thread, start_watchdog, with_app, first_run, run, tick. El watchdog revive el overlay si se cae.
- src/hook.rs - la integracion con los agentes: run, maybe_launch_overlay, normalize, statusline, until, s, trunc, compact. Los hooks de Claude Code, Codex y Gemini escriben un fichero de estado y el overlay lo lee.
- src/install.rs - el instalador: Agent, AgentStatus, install_dir, installed_exe, present, command, handler, exe_cmd. Guarda una copia de cada fichero de hooks antes de modificarlo.
- src/config.rs - la configuracion: Corner, Layout, Config, con load, save, dir.
- src/settings_ui.rs - la ventana de ajustes: Tab, SettingsApp, crab_icon, apply_backdrop.
- src/win.rs - Windows: SetPreferredAppMode, AllowDarkModeForWindow, FlushMenuThemes, Monitor, Dib.

## Las tres mejores ideas

1. **Los hooks escriben un fichero de estado y el overlay lo lee.** No hay socket, ni pipe, ni integracion profunda: los agentes notifican por el canal que ya traen de serie (los hooks de Claude Code, Codex y Gemini) y el overlay observa. Es el patron de integracion de menor acoplamiento posible, y por eso funciona con tres agentes distintos sin tocar ninguno.
2. **El watchdog revive el overlay.** overlay.rs -> start_watchdog y tick: si el proceso del overlay muere, otro lo relanza. En algo que va a estar horas en pantalla, la autosuficiencia es la diferencia entre un juguete y una herramienta.
3. **El estado se ve de reojo: un marco por criatura y un borde que parpadea cuando el agente necesita a la persona.** Es una codificacion de estado de alta densidad: el usuario no necesita leer nada, solo necesita notar el parpadeo.

## Qué podría tomar MegaDaemon

- rust-core/src/hooks_bridge.rs: el patron de "el agente notifica por hook y el observador lee el estado" es una forma de construir la UI de estado de MegaDaemon (por ejemplo, un indicador de que un subagente espera permiso) sin acoplar el daemon al CLI.
- rust-core/src/agent_motor.rs: el estado como enum explicito (working / needs_you / finished / blocked), que aqui se ve codificado en arte. MegaDaemon lo necesita como requisito en gates.rs.
- rust-core/src/movil.rs: el mismo overlay se podria portar a la pantalla de Android del movil con el bridge que ya existe (adb_client.rs, android.rs). La idea del estado visible sin leer es especialmente util en un movil.

Ganancia: un canal de estado de agentes de coste cero (hooks que escriben estado) y una vista de "necesita a la persona" que no exige leer nada.

**Puerto directo:**
- `src/state.rs` (`word, is_working, needs_you) -> `rust-core/src/hooks_bridge.rs`
- `src/render.rs` (`scaled, edge, raw) -> `rust-core/src/agent_motor.rs`
- `src/overlay.rs` (`clock_ms, stage, start_tray_thread) -> `rust-core/src/movil.rs`
- `src/hook.rs` (`maybe_launch_overlay, normalize, statusline) -> `rust-core/src/movil.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Dependencia de los ficheros de hooks de terceros**: se modifican los settings de Claude Code, Codex y Gemini. El instalador hace backup antes, lo cual es la practica correcta y hay que replicarla (backup_engine.rs).
- **Riesgo de lectura de ficheros de credenciales**: si un hook escribe el prompt del usuario o el comando con secretos, el overlay lo muestra. Habria que redactar (redact_forma.rs).
- **Madurez**: 27 ficheros, 1 estrella, sin tests visibles. Es un proyecto pequeno y bien enfocado: el valor esta en la idea de la integracion por hooks, no en el codigo.
