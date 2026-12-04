# amxv/slingring

- URL: https://github.com/amxv/slingring
- License: Apache-2.0 | Language: Rust | Stars: 1 | Last push: 2026-12-01
- Size: 134 files

## Que es
Slingring delega tareas de ChatGPT **desde cualquier agente**. Abre un navegador aislado y headless en tu Mac o Linux, envía el prompt, y devuelve un enlace de ChatGPT cuando la tarea arranca; tu agente puede usar ese enlace para redirigir la tarea más tarde. Sin API key de OpenAI, sin raspar respuestas, sin workspace de agente aparte: Slingring presenta la tarea y ChatGPT hace el trabajo.

## Stack
Rust. Workspace: núcleo en `src/` (`browser.rs`, `browser_helper.rs`, `browser_linux.rs`, `browser_stock.rs` + `browser_stock/group.rs`, `guardian.rs`, `receipt.rs`, `cli.rs`, `core_cli.rs`, `daemon.rs`, `queue.rs`, `mcp.rs`, `mcp_sdk.rs`, `relay.rs`, `service.rs`, `service_linux.rs`, `config.rs`, `profiles.rs`, `login.rs`, `login_macos.rs`, `native.rs`, `model.rs`, `dependencies.rs`, `diagnostics.rs`) y un relay en TypeScript en `relay/src/index.ts`. Extensión de navegador. Docs en `docs/src/` (Astro). macOS arm64 o Linux x86-64 con glibc 2.39+, Chrome instalado.

## Arquitectura
- **Dos interfaces, un mismo backend**: CLI para agentes locales (`slingring new-task`, `slingring send-message`, `slingring pause-task`, `slingring jobs --request-id ID --json`) y MCP para agentes remotos (`new_task`, `send_message`, `pause_task`, `get_job_status`), con las peticiones remotas pasando por un relay en tu propia cuenta de Cloudflare.
- `src/queue.rs` — la cola de tareas; `src/browser_stock.rs` — la automatización con un Chrome "stock" y sub-componentes: `group.rs` (ventanas/grupos), `guardian.rs` (supervisión), `receipt.rs` (recibo de la operación).
- `src/daemon.rs` + `src/service.rs` + `src/service_linux.rs` — el servicio local; en Linux, unidad systemd de usuario opcional y explícita.
- **Recuperación por request-id, nunca repitiendo una escritura**: `slingring jobs --request-id ID --json`; el README dice "never by repeating a write".
- Devuelve la **URL** de la conversación, no la respuesta; y **nunca reintenta automáticamente** un envío incierto.

## Las tres mejores ideas
1. **Idempotencia por request-id y prohibición de repetir escrituras** (`src/queue.rs` + el subcomando `jobs`; "Recover pending or uncertain operations with `slingring jobs --request-id ID --json`, never by repeating a write"). *Por qué es buena*: si un envío queda "incierto" (el navegador murió a mitad), repetirlo duplica la tarea. La operación incierto se **consulta** por id. Es el patrón correcto para cualquier acción con efecto externo en un daemon. Punto de integración: el módulo de ejecución de herramientas de `rust-core/src/` y su cola de acciones.
2. **El agente recibe una URL, no el resultado**: Slingring delega la tarea a ChatGPT y devuelve el enlace; el agente dirige el trabajo a distancia con ese enlace. *Por qué es buena*: delega la *ejecución* y conserva la *supervisión*, sin arrastrar la respuesta al contexto del agente. Punto de integración: el modelo de "handoff" de tarea del motor de delegación en `rust-core/src/`.
3. **Nunca reintentar automáticamente un envío incierto** (README explícito). *Por qué es buena*: la diferencia entre "no pasó nada" y "pasó dos veces" no se puede distinguir sin idempotencia; la política conservative correcta es no reintentar y dejar que el agente pregunte por el estado. Punto de integración: la política de reintentos del motor de delegación en `rust-core/src/`.

## Qué podría tomar MegaDaemon
- **request-id + consulta de estado en vez de reintento**: todas las acciones con efecto externo del motor de delegación (lanzar un subagente, escribir un fichero, enviar un mensaje) deberían llevar un id de petición y una forma de consultar su estado. Punto de integración: el ejecutor de herramientas y la cola de `rust-core/src/`.
- **Delegar ejecución, retener supervisión**: el modelo de "handoff" (URL/handle en vez de resultado) para el trabajo largo. Punto de integración: el gestor de tareas en `rust-core/src/`.
- **Relay propio para agentes remotos**: la capacidad de que un agente externo (nube) dispare trabajo en la máquina del usuario, con la autoridad confinada a un relay que el usuario controla. Punto de integración: el canal de ejecución remota de `rust-core/src/`.

### Puerto directo

**Puerto directo:** `src/queue.rs` (`Job`, `recovery_status`, `submission_operation`, `Backend.run_authorized`) -> `rust-core/src/job_queue.rs`.
**Puerto directo:** `src/mcp.rs` (`valid_request_id`, `status_tool`, `request_id_schema`) -> `rust-core/src/mcp_server.rs`.
**Puerto directo:** `src/browser.rs` (`RunnerProblem`, `connect`, `ChatTarget`) -> `rust-core/src/automation_bridge.rs`.
**Puerto directo:** `src/relay.rs` (`serve_socket`, `Blocked`, `FinishAfterDisconnect`) -> `rust-core/src/automation_bridge.rs`.

## Riesgos
- **Reutilizacion:** Apache-2.0. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).