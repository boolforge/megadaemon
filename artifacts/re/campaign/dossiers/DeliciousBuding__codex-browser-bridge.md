# DeliciousBuding/codex-browser-bridge

- URL: https://github.com/DeliciousBuding/codex-browser-bridge
- License: MIT | Language: Rust | Stars: 30 | Last push: 2026-12-01
- Size: 76 files

## Que es
Un servidor MCP y CLI para **reutilizar los runtimes ya instalados de Codex** — Browser Use (`node_repl`) y Computer Use (`cua_repl`) — desde Claude Code, Antigravity, Cursor, OpenClaw, Hermes Agent o scripts de shell. En vez de reimplementar la automatización de navegador, el bridge habla con el runtime de Codex que ya está en la máquina y expone sus superficies como herramientas MCP.

## Stack
Rust (`src/`: `cli.rs`, `lib.rs`, `logging.rs`, `main.rs`, y `src/native/` con `client.rs`, `launch.rs`, `mod.rs`, `relay.rs`, `transport.rs`). Empaquetado npm (`npm/bin/codex-browser-bridge.js`, `npm/scripts/`). Manifest de plugin de Claude Code (`.claude-plugin/plugin.json`), metadata de plugin nativo de Cursor (`.cursor-plugin/plugin.json`) y del MCP Registry (`server.json`). Tests: `tests/native_process.rs`, `tests/fixtures/native_mcp.py`, y scripts de verificación de contrato (`scripts/check-contracts.test.js`, `check-plugin-surface.js`, `check-release-contract.js`, `check-actions-pinned.js`).

## Arquitectura
- **Dos superficies separadas**, cada una con su registro MCP y su estado de worker: `--surface native-browser` (el runtime `node_repl` de Codex: `agent.browsers`, `tab.playwright`, `tab.dom_cua`) y `--surface computer` (el runtime `cua_repl`: API `cua` para ventanas de escritorio y targets de navegador unificados). Son dos servicios MCP distintos y no se mezclan.
- `src/native/launch.rs` — el descubrimiento y lanzamiento del runtime nativo; `src/native/transport.rs` — el transporte; `src/native/relay.rs` — el relay; `src/native/client.rs` — el cliente.
- `src/cli.rs` — el modo `doctor` para diagnosticar la instalación.
- "Launch discovery, host environment policy y elicitation approvals" se documentan aparte en `docs/native-computer-use.md`.
- Los scripts de `scripts/` verifican contratos en CI: superficies del plugin, contrato de release, acciones fijadas por SHA.

## Las tres mejores ideas
1. **Un bridge sobre un runtime ya instalado, en vez de una reimplementación** (`src/native/launch.rs`, `client.rs`, `transport.rs`). *Por qué es buena*: si un proveedor de agentes ya resuelve el problema difícil (automatizar un navegador real con la sesión del usuario), un bridge de 76 ficheros te da esa capacidad por 1/10 del coste — y mantiene elSurface del backend como detalle del proveedor. Punto de integración: el motor de delegación de MegaDaemon puede exponer un "bridge" a los runtimes de los agentes en lugar de hablar con cada CLI de forma ad hoc.
2. **Una superficie por runtime, con registros MCP independientes** (`--surface native-browser` vs `--surface computer`; "Browser Use and Computer Use have separate MCP registrations and worker state"). *Por qué es buena*: dos capacidades muy distintas no deben compartir estado ni un solo nombre de herramienta; si sólo tienes un runtime instalado, que el otro falle al arrancar es el comportamiento correcto y esperado. Punto de integración: el registro de herramientas/capacidades de `rust-core/src/`.
3. **Verificación de contratos en CI** (`scripts/check-contracts.test.js`, `check-plugin-surface.js`, `check-release-contract.js`, `check-actions-pinned.js`). Cada contrato (superficie del plugin, contrato de release, SHA de las acciones) tiene su comprobación. *Por qué es buena*: es la misma tesis de temper ("el harness es un programa con un contrato") aplicada a la distribución y a las integraciones. Punto de integración: el CI del repo de MegaDaemon, con checks para los contratos del gate y del motor de auto-mejora.

## Qué podría tomar MegaDaemon
- **Bridge a runtimes ajenos en vez de reimplementación**: si MegaDaemon quiere不一 capacidad que Claude Code o Codex ya resuelven (browser, computer use, LSP), un bridge MCP es mucho más barato que integrarse con cada CLI. Punto de integración: el registro de herramientas de `rust-core/src/` y el módulo MCP.
- **Una superficie por capacidad, con estado separado**: cada capacidad del daemon expone su propio registro y no comparte estado con las demás.
- **Checks de contrato en CI para el gate y el motor de auto-mejora**: si el motor aprende skills que el gate valida, el CI debería verificar el contrato de esos artefactos. Punto de integración: el CI del repo + el gate.

### Puerto directo

**Puerto directo:** `src/native/launch.rs` (`discover`, `NativeServer`, `CORE_ENV_VARS`, `NON_INHERITABLE_ENV_VARS`) -> `rust-core/src/agent_adapters.rs`.
**Puerto directo:** `src/native/transport.rs` (`OwnedProcess.spawn`, `MAX_NATIVE_FRAME_BYTES`) -> `rust-core/src/protocol.rs`.
**Puerto directo:** `src/native/relay.rs` (`TurnTracker`, `dispatch_js`, `prepare_call_meta`) -> `rust-core/src/automation_bridge.rs`.
**Puerto directo:** `src/cli.rs` (`Command`) -> `rust-core/src/mcp_server.rs`.

## Riesgos
- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).