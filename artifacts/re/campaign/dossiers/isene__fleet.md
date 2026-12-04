# isene/fleet

- URL: https://github.com/isene/fleet
- License: none (no LICENSE file in the tree; el README muestra un badge Unlicense) | Language: Rust | Stars: 1 | Last push: 2026-12-03T21:40:15Z
- Size: 23 files

## Que es
fleet: "mission control" de Claude Code. Una pantalla con todas las sesiones de la máquina: quién está trabajando, quién te espera, en qué workspace y con qué tamaño de contexto. Además tiene un buzón (INBOX) para las carpetas donde aterrizan los traspasos (capturas, transferencias del móvil). Forma parte de la suite de terminal Fe2O3.

## Stack
Rust (~329 KB) con módulos por función: `src/main.rs`, `src/config.rs`, `src/sessions.rs`, `src/inbox.rs`, `src/procs.rs`, `src/rollup.rs`, `src/search.rs`, `src/open.rs`, `src/done.rs`, `src/winmap.rs`. Un servidor auxiliar en Python (`server/fleet-mcp.py`, `server/checkup.py`) con sus tests (`server/test_fleet_mcp.py`, `server/test_checkup.py`). Tests de shell en `tests/bus.sh` y `tests/procs.sh`.

## Arquitectura
- `src/sessions.rs`: el descubrimiento y estado de las sesiones; `src/winmap.rs`: la correspondencia sesión ↔ ventana ↔ terminal.
- `src/inbox.rs`: el buzón de mensajes; `src/procs.rs`: procesos; `src/rollup.rs`: agregación para la pantalla.
- `server/fleet-mcp.py`: el bus de mensajes expuesto como MCP.
- `server/checkup.py`: los "check-ups" (estado de salud de las sesiones).

## Las tres mejores ideas
1. **Anti-bucle entre sesiones por diseño.** El README: "a session gets its messages once per turn, so **two sessions cannot keep answering each other**", y "fleet never types into the window you are working in, unless the message came from your phone, since then you are away from it". Por qué es buena: cuando varios agentes se comunican, el modo de fallo por defecto es la ping-pong infinita; el regla "una entrega por turno" la corta sin necesidad de un detector. DÓNDE: `src/inbox.rs` y el bus en `server/fleet-mcp.py`.
2. **Auto-despertar con límite de frecuencia explícito.** "auto-wake is set per session with `a`, **at most 4 times in 30 minutes**; a message from your phone wakes its session without it". Por qué es buena: despertar un agente cuesta tokens y puede surprising al usuario; un límite por ventana temporal, con una excepción declarada (el móvil), es una política simple y auditable. DÓNDE: `src/inbox.rs` / `server/fleet-mcp.py`.
3. **Entrega al final del turno, no en el momento.** "That session gets the message **when its turn ends**, or when fleet wakes it at its prompt." Por qué es buena: el bus no interrumpe el trabajo en curso; se entrega en un punto seguro, lo que evita corromper el estado de una sesión a mitad de respuesta. DÓNDE: `src/inbox.rs`, `src/sessions.rs`.

## Qué podría tomar MegaDaemon
- **Bus de mensajes entre subagentes con entrega al final del turno y límite de despertares**: MegaDaemon tiene `rust-core/src/agent_motor.rs` y `delegate.rs`; si dos subagentes puedenMPVertsMultiply delegarse mutuamente, necesita exactamente esta regla (una entrega por turno, máximo N despertares por ventana) para no entrar en bucle.
- **Regla "nunca escribas en la ventana que el usuario está usando"**: aplicable a la GUI de Antigravity y al bridge (`antigravity_bridge.rs`): el daemon no debe inyectar texto en un campo que el usuario pueda estar editando, salvo autorización expresa.
- **Buzón de traspasos**: la idea de una carpeta/pane donde aterrizan capturas y ficheros venidos del móvil (el flujo "móvil → daemon → agente") encaja con `rust-core/src/android.rs` y `adb_client.rs`.

- **Puerto directo:** `src/inbox.rs` (`Cache / scan / nudge / pending`) -> `rust-core/src/cola_mensajes.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `src/sessions.rs` (`Session / scan / PROC_SWEEP_SECS`) -> `rust-core/src/subagentes.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `src/winmap.rs` (`mapa sesión-ventana-terminal`) -> `rust-core/src/antigravity_bridge.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `server/fleet-mcp.py` (`bus de mensajes como MCP`) -> `rust-core/src/mcp_server.rs` (reimplementar: no hay permiso de copiar).

## Riesgos

- **Sin fichero LICENSE en el árbol: no hay cesión de derechos y por tanto NO HAY PERMISO DE COPIAR.** Las líneas de puerto de arriba son el mapa (fichero upstream :: símbolo -> módulo destino), no una orden de copia: el puerto práctico es reimplementar la idea en destino (200-400 líneas por idea).
- **23 ficheros, muy acoplado a Claude Code**: el descubrimiento de sesiones y el mapeo a ventanas son específicos de ese cliente; en MegaDaemon el equivalente es ACP (`acp_schema.rs`), donde ya se tiene el modelo de sesión.
- **Servidor Python aparte** para el bus: una pieza más en la cadena; en MegaDaemon (todo Rust) el bus debería vivir en el daemon.
- **1 estrella**: sin validación externa.
