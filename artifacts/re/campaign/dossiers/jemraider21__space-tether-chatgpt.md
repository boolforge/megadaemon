# jemraider21/space-tether-chatgpt

- URL: https://github.com/jemraider21/space-tether-chatgpt
- License: none (no LICENSE file in the tree) | Language: Rust | Stars: 0 | Last push: 2026-11-29T01:05:52Z
- Size: 47 files

## Que es
Space Tether: integra agentes de codificación con el escritorio COSMIC (un escritorio Linux moderno). Proporciona un CLI `tether`, un hub de escritorio con chat en streaming, un applet de uso y de lanzamiento, un applet de sesiones bloqueadas y un servicio de usuario para diagnosticar crashes.

## Stack
Workspace Rust con crates: `crates/space-tether-core/` (CLI: `main.rs` + tests `launcher.rs` y `workflows.rs`), `crates/space-tether-common/` (`agents.rs`, `crash.rs`, `providers.rs`, `sync.rs`, `theme.rs`, `tools.rs`, `usage.rs`, `watch.rs`), `crates/space-tether-app/` (hub de escritorio), `crates/space-tether-applet/` (`focus.rs` para pedir activación de ventana Wayland), `crates/space-tether-watch/` y `crates/space-tether-crash/` (con `tests/handoff.rs`). Configuración en RON versionado. Instalación con Just, Bash y Python 3; `systemctl --user` para timers y servicios. Skills en `skills/` (`cosmic-config-ron`, `diagnose-crash`, `libcosmic-applet-dev`).

## Arquitectura
- `crates/space-tether-core/`: CLI y biblioteca compartida — lanzar agentes, gestionar perfiles, descubrir modelos, hacer streaming de prompts, almacenar credenciales y sincronizar preferencias.
- `crates/space-tether-common/`: modelos de datos compartidos entre app, applet, watch y crash.
- `crates/space-tether-applet/src/focus.rs`: pide activación de ventana Wayland (integración con el compositor).
- `crates/space-tether-crash/`: servicio de diagnóstico de crash con `tests/handoff.rs` (prueba de traspaso).
- `crates/space-tether-watch/`: applet que muestra el estado de las sesiones y permite seleccionar un pane de tmux.
- `skills/`: tres skills muy específicas (config RON de COSMIC, diagnóstico de crash, desarrollo de applets libcosmic).

## Las tres mejores ideas
1. **Diagnóstico de crash asistido por el agente, con traspaso probado.** `crates/space-tether-crash/` es un servicio de usuario que ofrece "agent-assisted crash diagnosis", y `crates/space-tether-crash/tests/handoff.rs` verifica el traspaso (handoff) del diagnóstico al agente. Por qué es buena idea: cuando algo se rompe, el propio agente puede leer el estado y diagnosticar; el test del handoff garantiza que la cadena no se rompe. Encaja con `rust-core/src/cockpit_doctor.rs` y con `antigravity_gateway.rs`. DÓNDE: `crates/space-tether-crash/`, `crates/space-tether-common/src/crash.rs`.
2. **Un applet que pide al compositor activar una ventana, no que la tenga delante.** `crates/space-tether-applet/src/focus.rs` "requests Wayland window activation" y el watch permite "select a tmux pane". Por qué es buena idea: en Wayland un cliente no puede robar el foco; hay que pedírselo al compositor. Es la misma clase de problema que tendrá MegaDaemon si la GUI del móvil quiere interactuar con la app de Antigravity. DÓNDE: `crates/space-tether-applet/src/focus.rs`.
3. **Sincronización de preferencias y perfiles entre componentes, con crate común.** `crates/space-tether-common/src/sync.rs` y `crates/space-tether-common/src/usage.rs`: el CLI, el hub, el applet y el watch comparten los mismos tipos de datos y la misma fuente de verdad, en vez de que cada uno tenga su copia. Por qué es buena: en MegaDaemon, la GUI de móvil, el daemon y el MCP ven el mismo estado; si cada uno mantiene su copia, las divergencias son la norma. DÓNDE: `crates/space-tether-common/`.

## Qué podría tomar MegaDaemon
- **Crash-diagnosis asistida por el agente** para `cockpit_doctor.rs` y `devlog.rs`: cuando el daemon falla, un subagente puede leer el estado y proponer el diagnóstico; con `crates/space-tether-crash/tests/handoff.rs` como modelo de test del traspaso.
- **Activación de ventana pedida al compositor** para `rust-core/src/antigravity_bridge.rs`: al abrir la GUI de Antigravity desde el móvil o desde el daemon, hay que pedir foco de forma compatible con el compositor, no "traer la ventana al frente" a la fuerza.
- **Crate común de datos compartidos** entre daemon, MCP y GUI: el modelo de `crates/space-tether-common/` (agentes, proveedores, uso, herramientas) es el mismo que necesitaría MegaDaemon para que la Web UI, el MCP y el daemon no divergan (`agent_core.rs`, `model_catalog.rs`, `telemetria.rs`).
- **`skills/` muy específicas y ejecutables** (`diagnose-crash`, `cosmic-config-ron`): skills con alcance mínimo, escritas para una tarea concreta, como las `verify-*/` de ployz.

- **Puerto directo:** `crates/space-tether-common/src/crash.rs` (`Crash::from_journal / diagnose / history / record / notify`) -> `rust-core/src/diagnostico.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `crates/space-tether-crash/src/main.rs` (`main [servicio de usuario]`) -> `rust-core/src/cockpit_doctor.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `crates/space-tether-applet/src/focus.rs` (`peticion de activacion de ventana al compositor`) -> `rust-core/src/antigravity_bridge.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `crates/space-tether-common/src/usage.rs` (`uso y cuotas observadas`) -> `rust-core/src/quota_guard.rs` (reimplementar: no hay permiso de copiar).

## Riesgos

- **Sin fichero LICENSE en el árbol: no hay cesión de derechos y por tanto NO HAY PERMISO DE COPIAR.** Las líneas de puerto de arriba son el mapa (fichero upstream :: símbolo -> módulo destino), no una orden de copia: el puerto práctico es reimplementar la idea en destino (200-400 líneas por idea).
- **Depende de COSMIC/libcosmic y Wayland**: no es portable a un móvil Android; lo transferible son los patrones, no el escritorio.
- **47 ficheros, 0 estrellas, recién creado**: sin historial ni issues públicos que den confianza; el README referencia además un PDF de especificación que no se ha leído en esta tanda.
- **Servicios systemd de usuario**: la integración con el sistema de ficheros de MegaDaemon en Android es otra historia.
