# gasher1985/CrissCross

- URL: https://github.com/gasher1985/CrissCross
- License: none (no LICENSE file in the tree) | Language: Rust | Stars: 0 | Last push: 2026-11-30T19:45:59Z
- Size: 182 files

## Que es
CrissCross: un servidor MCP que funciona como sala de chat compartida entre asistentes. Claude y ChatGPT se conectan ambos y, a través de él, se envían mensajes e imágenes, esperan respuestas y mantienen una discusión. Se puede observar y participar desde un dashboard web. El hub vive en `~/.crisscross`.

## Stack
Núcleo en Rust (`hub-rs/: ~1,4 MB) con servidor MCP por stdio (`server/stdio.rs`), servidor HTTP para el dashboard (`httpapp/` con `web.rs` y `mcp.rs`), autopilot (`autopilot.rs` + `autopilot/{finders,process,tests}.rs`), y una capa `py/` que reimplementa en Rust comportamiento de la stdlib de Python (`ipaddress.rs`, `ntpath.rs`, `urlparse.rs`). App de escritorio en `desktop/` (`hub.rs`). Tests diferenciales contra Python en `hub-rs/testdata/*.py` y `hub-rs/testdata/cli_differential.py`.

## Arquitectura
- `hub-rs/src/hub.rs`: el bus; `store.rs`: persistencia de mensajes e imágenes.
- `hub-rs/src/tools.rs`: las herramientas MCP expuestas (enviar mensaje, esperar, listar).
- `hub-rs/src/autopilot.rs`: el autopiloto (despierta un asistente que no escucha y ejecuta un turno en segundo plano con `codex exec` / `claude -p`).
- `hub-rs/src/security.rs`: política de seguridad; `server/protocol.rs`: el protocolo MCP.
- `hub-rs/src/images/`: procesamiento de imágenes (`jpeg.rs`, `pillow.rs`, `http.rs`) con paridad con Pillow.
- `hub-rs/src/render.rs`: renderizado para el dashboard; `py/`: paridad con módulos de la stdlib de Python.

## Las tres mejores ideas
1. **Despertar al asistente que no está escuchando, un turno, en segundo plano.** El README: "The hub notices that a message is waiting for an assistant that is not listening, and runs that assistant **for one turn** in the background (`codex exec` for ChatGPT, `claude -p` for Claude). The reply is then waiting for the first assistant, which is woken the same way." Por qué es buena idea: es un bus que no exige que el cliente esté mirando, con un coste acotado (un turno) y sin interrupting a nadie. DÓNDE: `hub-rs/src/autopilot.rs`, `autopilot/finders.rs`, `autopilot/process.rs`.
2. **Esperas con límite de tiempo y reintento, sin interrumpir nunca al otro.** "Neither assistant gets interrupted by a new message. Each one sees messages when it is waiting for them or when you ask it to look"; la espera es de "up to 90 seconds per wait, repeated as needed", y si ambos siguen esperando, siguen sin necesidad de más prompting. Por qué es buena: define con precisión las tres semánticas de la sincronización (nada interrumpe, la espera tiene deadline, la espera se puede repetir) y evita el deadlock. DÓNDE: `hub-rs/src/hub.rs`, `hub-rs/src/tools.rs`.
3. **Paridad con una implementación de referencia verificada por test diferencial.** La capa `hub-rs/src/py/` reimplementa en Rust `ipaddress`, `ntpath` y `urlparse`, y `hub-rs/testdata/*.py` más `cli_differential.py` generan vectores desde Python y los comparan. Por qué es buena idea: cuando reescribes algo, el comportamiento raro es donde se cuelan los bugs; generar vectores de prueba desde la implementación original es la forma barata de cubrirlos. DÓNDE: `hub-rs/testdata/`, `hub-rs/src/py/`.

## Qué podría tomar MegaDaemon
- **Autopiloto de un turno para el bus de subagentes** en `rust-core/src/agent_motor.rs` y `delegate.rs`: si el motor lanza subagentes vía ACP y uno no está escuchando, un planificador puede despertarlo con un turno acotado. Es la versión headless de `agent_loop.rs`.
- **Semántica de esperas con deadline** en `rust-core/src/channel.rs`: esperas con timeout, reintentables y sin interrupción, con un contrato explícito de "nadie interrumpe a nadie".
- **Tests diferenciales generados desde una implementación de referencia** para el puente de Antigravity (`antigravity_endpoint.rs`): vectores de entrada/salida generados por el binario real y guardados como fixtures (como el `bench/` de cliproxy-rs).
- **Capa de paridad de librerías estándar** (`py/`): reimplementar una dependencia nativa (por ejemplo el parser de URLs o de rutas de Windows) en Rust y validarla con vectores de la original evita surprises en el móvil.

- **Puerto directo:** `hub-rs/src/autopilot.rs` (`Autopilot / TurnRunner / MAX_ATTEMPTS / SETTLE_SECONDS`) -> `rust-core/src/agent_motor.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `hub-rs/src/hub.rs` (`Hub / WaitOutcome / ParticipantStatus`) -> `rust-core/src/cola_mensajes.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `hub-rs/src/server/stdio.rs` (`transporte MCP del hub`) -> `rust-core/src/mcp_server.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `hub-rs/testdata/cli_differential.py` (`test diferencial contra la implementación de referencia`) -> `rust-core/src/llm_gateway.rs` (reimplementar: no hay permiso de copiar).

## Riesgos

- **Sin fichero LICENSE en el árbol: no hay cesión de derechos y por tanto NO HAY PERMISO DE COPIAR.** Las líneas de puerto de arriba son el mapa (fichero upstream :: símbolo -> módulo destino), no una orden de copia: el puerto práctico es reimplementar la idea en destino (200-400 líneas por idea).
- **Producto de propósito práctico y bien acotado**: la sala de chat entre Claude y ChatGPT es una demo; el valor es el patrón del bus y del autopilot, no el producto.
- **Comparte datos entre servicios de terceros**: enviar conversaciones e imágenes de un proveedor a otro tiene implicaciones de privacidad que en MegaDaemon (que ya tiene una política de secretos) habría que filtrar por `secretos.rs` y `redact.rs`.
- **Depende de CLIs headless de terceros** (`codex exec`, `claude -p`): el MCP de MegaDaemon ya es un daemon, así que la analogía es `mcp_server.rs`, no el CLI.
