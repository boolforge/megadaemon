# keven-bardales/hangar

- URL: https://github.com/keven-bardales/hangar
- License: Apache-2.0 | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 503 files

## Que es

App de escritorio para correr muchos agentes de codigo en paralelo, cada uno en su carpeta o git worktree: Claude Code, Codex, OpenCode, Kimi Code, Gemini o cualquier agente de terminal que describas en la config. Una barra lateral lista cada sesion con su estado (working, waiting for you, finished), proyecto, rama y pull request. La sesion sobrevive al cierre de la ventana porque un demonio pequeno, hangard, es el dueno de cada terminal. La ventana (hangar-next) se dibuja en GPU con iced.

## Stack

Rust con iced (GUI en GPU), alacritty_terminal y interprocess como base de terminal, libc y windows-sys para lo de sistema, serde/serde_json, y un cliente HTTP propio (hangar-client) con su propio protocolo (hangar-proto). Workspace: hangar-core (dominio), hangar-next (la ventana), hangard (el demonio), hangar-editor, hangar-client, hangar-cli. Tambien apps/ con una app de telefono (Expo/React Native segun los topics). proto/ define el protocolo. Documentacion en docs/ (agents.md, agent-control.md). Apache-2.0 y MIT.

## Arquitectura

- crates/hangard/src/daemon.rs - el demonio: Out, Entry, Footer, Client, Follow, Inner, con wake_command, wake_command_in, wanted_size, restore, lock. El daemon es quien mantiene vivos los terminales; la ventana es solo un cliente.
- crates/hangar-core/src/phone.rs - el vinculo con el movil: Link, Pr, View, Notice, Session, Worktree, con set_devices, devices, revoke, has_device, set_dev_origins, set_web.
- crates/hangar-core/src/config.rs - la configuracion: PaneRecord, PaneRecordFile, LinkRecord, ViewRecord, SnoozeRecord, QuietRecord, con agent, is_empty, active, default_phone_port.
- crates/hangar-next/src/app.rs - la ventana: Handle, FilterChange, MenuItem, Message, Link, Attached, con window_size, fit_sidebar, fit_popover, fit_in_window, menu_height, cursor.
- crates/hangar-next/src/app/chat.rs - la vista de conversacion: ChatSession, Open, Scroll, ImageKey, Picture, PictureCache, con typed_for, enter_delay, settle_sending. Traduce el terminal a una conversacion legible.
- crates/hangar-editor/src/editor.rs - el editor con metricas: Metrics, OpenError, SaveError, DiskChange, DiskStamp, FindBar, con start_highlighting y DiskStamp (deteccion de cambios en disco).
- crates/hangar-client/src/lib.rs - el cliente: Run, Event, Options, Screen, ScreenState, SizeChange, con wire, endpoint, user, connect, connect_to, phone, phone_control, save_settings.

## Las tres mejores ideas

1. **El daemon posee las terminales; la ventana es un cliente.** hangard/src/daemon.rs: cada terminal la mantiene hangard, no la ventana. Se puede cerrar la ventana (o que se caiga) y volver a engancharse a los agentes que siguen corriendo. Esto es exactamente la arquitectura correcta para un daemon: la UI es desechable, el estado no. Es lo queMegaDaemon hace con su webui y su socket (daemon_socket.rs) pero con un owner explicito de cada terminal.
2. **El estado de la sesion se deduce de hooks, no de heuristicas.** El README lo dice: con los hooks de Claude Code instalados, cada sesion reporta si trabaja, si necesita a la persona o si ha terminado; para el resto se estima por actividad de pantalla. El contraste es explicito y la estimacion esta marcada como tal.
3. **El agente puede pilotar la propia app.** El comando hangar permite a un agente listar, leer, arrancar, renombrar y cerrar sesiones, y reportar su estado (docs/agent-control.md). El agente es un cliente mas de la app, con su propio protocolo (hangar-proto).

## Qué podría tomar MegaDaemon

- rust-core/src/webui.rs + rust-core/src/daemon_socket.rs: el patron de "la UI es un cliente y el daemon es el dueno del estado" ya esta en MegaDaemon, pero la leccion es que las sesiones (terminales, agentes) deben vivir en el daemon y la UI solo se engancha.
- rust-core/src/agent_motor.rs + rust-core/src/gates.rs: el estado "working / waiting for you / finished" como enum explicito, con los hooks como fuente de verdad y la heuristica marcada como degradada. MegaDaemon tiene hooks_bridge.rs y puede definir el mismo enum.
- rust-core/src/movil.rs + rust-core/src/android.rs: el vinculo con el telefono (Link, View, Notice, Worktree, revoke, set_dev_origins) y el control remoto desde el navegador del movil son ideas directamente extrapolables al caso de uso movil de MegaDaemon.
- rust-core/src/messaging.rs / protocol_acp.rs: el protocolo propio cliente-servidor (hangar-proto) es el mismo problema que resuelve el ACP en MegaDaemon.

Ganancia: sesiones de agente que sobreviven a la UI, estado de interaccion tipado con hooks como fuente de verdad, y control remoto desde el movil con el mismo protocolo.

**Puerto directo:**
- `crates/hangard/src/daemon.rs` (`message, wake_command, wake_command_in) -> `rust-core/src/webui.rs`
- `crates/hangar-core/src/phone.rs` (`now_ms, set_devices, devices) -> `rust-core/src/agent_motor.rs`
- `crates/hangar-core/src/config.rs` (`agent, is_empty, active) -> `rust-core/src/movil.rs`
- `crates/hangar-next/src/app.rs` (`window_size, fit_sidebar, fit_popover) -> `rust-core/src/messaging.rs`

## Riesgos

- **Reutilizacion:** Apache-2.0. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Madurez y alcance**: el README admite "early", que en macOS nadie lo ha usado, y que la interfaz sigue en espanol. Tratar los patrones, no el producto.
- **Doble gestion de sesiones**: si la UI y el daemon pueden ambos crear sesiones, aparecen los dobles de proceso. El diseno lo resuelve con el daemon como owner unico; cualquier adaptacion debe respetarlo.
- **Dependencia de hooks de terceros**: el estado depende de que Claude Code tenga sus hooks instalados. Es una dependencia externa que puede cambiar; hay que tener un plan B explicito (la heuristica por pantalla ya lo es).
