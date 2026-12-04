# slhaf/AgenticGPT

- URL: https://github.com/slhaf/AgenticGPT
- License: MIT | Language: Rust | Stars: 6 | Last push: 2026-11-26
- Size: 1290 files, 30 MB

## Que es
Agente de ejecución local para Linux que conecta ChatGPT con máquinas Linux para operaciones de fichero, ejecución de comandos, skills, trabajo de navegador y eventos locales, y expone además un **Hub** en Rust para el acceso controlado a ChatGPT Actions y Apps vía MCP. Funciona en tres modos: **Standalone** (cada máquina entra por su propio túnel MCP seguro, sin hub, sin VPS y sin puertos de entrada), **Local** (socket Unix, para desarrollo y automatización) y **Hub** (un punto de entrada para varias máquinas, Actions personalizadas y registro centralizado de ejecuciones). El público es quien quiere que un asistente de escritorio del hosting ejecute cosas en su propia máquina, con control.

## Stack
Rust en `crates/`: `agentic-gpt` (el agente) y `agentic-gpt-hub` (el hub). `Cross.toml` para compilación cruzada, `rust-toolchain.toml` fijado, `openapi/`, `docs/`, `AGENTS.md`, `.planning/`, `console/`, `experimental/`, `tests/`, `vendor/`, `licenses/`. `rmcp` para MCP con transporte stdio.

## Arquitectura
- `crates/agentic-gpt/src/ingress/stdio_server.rs` — el servidor MCP por stdio: `AgentMcpServer`, `BrowserAuditContext`, `HumanResponseState`, `HumanTerminalState`, `HumanTerminalTracker`.
- `crates/agentic-gpt-hub/src/ingress/mcp/mcp_server.rs` — el hub: `AgenticMcpServer`, con límites por defecto (`default_process_wait_seconds`, `default_standard_wait_seconds`, `default_process_list_limit`).
- `crates/agentic-gpt/src/process/managed.rs` — la concurrencia: `McpConcurrency`, `McpConcurrencyPermit`, `capacity_rejection`, `resolved_process_limit`, `validated_group`, con `Drop` que devuelve el permiso.
- `crates/agentic-gpt/src/config/config.rs` — `RuntimeMode`, `mcp_servers`, `ToolNamespace`, `secret`, `email`.
- `crates/agentic-gpt/src/files/file_ops.rs` — `file_authorization`, `file_binary`, `FileImageBlock`, `inject_external_change`, `inject_commit_failure` (inyección de fallos para probar).
- `crates/agentic-gpt/src/ui/config_tui/` — una TUI de configuración.

## Las tres mejores ideas
1. **La concurrencia MCP se limita con un permiso que se devuelve al soltarlo.** `process/managed.rs`: `McpConcurrency`, `McpConcurrencyPermit` (con `Drop` que lo libera), `capacity_rejection`, `resolved_process_limit`, `validated_group`. La idea: **el límite de recursos se modela como un permiso con RAII**, de modo que no se puede agotar por forgetting una liberación. Dónde vive: `crates/agentic-gpt/src/process/managed.rs`.
2. **El estado humano dentro del protocolo, con eventos que esperan su turno.** `ingress/stdio_server.rs` (`HumanResponseState`, `HumanTerminalState`, `HumanTerminalTracker`) y los tests `external_injection_waits_for_the_next_public_panel_exposure`, `event_api_business_errors_keep_their_code_and_include_the_panel`, `targetless_hub_listing_keeps_events_for_targeted_calls`. La idea: **un evento externo (o una pregunta) no se pierde ni se muestra fuera de contexto: espera a su panel público**. Dónde vive: `crates/agentic-gpt/src/ingress/stdio_server.rs`.
3. **Inyección de fallos determinista para probar los caminos duros.** `files/file_ops.rs` (`inject_external_change`, `inject_commit_failure`, `should_inject_commit_failure`): simula que el fichero cambió por fuera o que el commit falla. La idea: **los fallos que dependen del entorno se prueban con una inyección explícita, no confiando en la suerte**. Dónde vive: `crates/agentic-gpt/src/files/file_ops.rs`.

## Qué podría tomar MegaDaemon
- **Permisos de concurrencia con RAII.** `rust-core/src/subagentes.rs`, `job_queue.rs` y `mcp_server.rs` ejecutan cosas en paralelo; un `McpConcurrencyPermit` con `Drop` es el patrón correcto para no agotar recursos. Concreto: `rust-core/src/subagentes.rs` + `rust-core/src/job_queue.rs`.
- **El evento externo espera a su panel.** Concreto: `rust-core/src/messaging.rs` + `cola_mensajes.rs`.
- **Inyección de fallos en el acceso a ficheros y al commit.** MegaDaemon mueve ficheros entre host y móvil (`rust-core/src/movil/`, `backup_io.rs`, `backup_engine.rs`): probar el "el fichero cambió por debajo" es esencial. Concreto: `rust-core/src/backup_engine.rs`.
- **Tres modos de despliegue con el mismo núcleo.** Concreto: `rust-core/src/daemon_socket.rs` + `service_bus.rs`.
- **Límites por defecto en el servidor MCP** (`default_process_wait_seconds`, `default_process_list_limit`): todo con un tope por defecto, no opcional. Concreto: `rust-core/src/mcp_server.rs`.


**Puerto directo:** `crates/agentic-gpt/src/process/managed.rs` (`McpConcurrency`, `McpConcurrencyPermit`, `capacity_rejection`, `resolved_process_limit`) -> `rust-core/src/job_queue.rs` (permiso de concurrencia con RAII que se devuelve al soltarlo).

**Puerto directo:** `crates/agentic-gpt/src/ingress/stdio_server.rs` (`AgentMcpServer`, `HumanResponseState`, `HumanTerminalTracker`, `BrowserAuditContext`) -> `rust-core/src/messaging.rs` (estado humano dentro del protocolo: el evento espera a su panel).

**Puerto directo:** `crates/agentic-gpt/src/files/file_ops.rs` (`file_authorization`, `inject_external_change`, `inject_commit_failure`) -> `rust-core/src/backup_engine.rs` (autorización por fichero e inyección de fallos para probar los caminos duros).

**Puerto directo:** `crates/agentic-gpt/src/config/config.rs` (`RuntimeMode`, `ToolNamespace`, `mcp_servers`) -> `rust-core/src/mcp_control.rs` (modo de ejecución y espacios de nombres por herramienta).

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`).
- **Superficie de ejecución remota**: un daemon al que un asistente de escritorio puede pedir que ejecute comandos en tu máquina es un objetivo de alto valor. El repo lo reconoce (modo Standalone sin puertos de entrada, túnel seguro, `file_authorization`, `ToolNamespace`), pero en MegaDaemon eso exige el nivel de `rust-core/src/tool_policy.rs`, `sandbox_linux.rs` y `secretos.rs`, y muy probablemente `crates/gates/src/propietario.rs` revisándolo.
- **Producto joven** (6 estrellas, 1.290 ficheros) y con `vendor/` y `experimental/`: hay que separar lo estable de lo experimental antes de tomar nada.
- **Dependencia de `rmcp` y del ecosistema MCP**: la API cambia; el versionado de `Cargo.lock` importa.
- **Licencias de terceros en `licenses/` y `vendor/`**: revisar antes de cualquier reuso.
