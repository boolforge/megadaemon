# youssefvdel/bionichat

- URL: https://github.com/youssefvdel/bionichat
- License: AGPL-3.0 | Language: Rust | Stars: 1 | Last push: 2026-12-02
- Size: 135 files

## Que es

"Tu propio PC, desde cualquier chat". bionichat levanta un hub local que da a una IA web
(ChatGPT, Gemini, Claude) acceso a tus ficheros, tu shell y tus skills, hablando MCP en claro.
No se instala nada en la nube: el chat llama a un enlace publico y ese enlace llega a tu PC.
App de escritorio oscura (Tauri v3 alpha + Rust, Chromium embebido via CEF) con un panel en
React + Vite + Tailwind: mapa de cada llamada a herramienta en vivo, tarjetas de proyecto,
ajustes del enlace, de los servidores y de la politica por herramienta.
Un servidor MCP propio, `core`, anuncia `core_read`, `core_write`,
`core_edit`, `core_bash` y `core_skill`; cualquiera en el formato JSON de
Anthropic se puede anadir.

## Stack

- Tauri v3 alpha + Rust; Chromium embebido via CEF; panel React + Vite + Tailwind.
- Workspace Cargo: `crates/bionichat-core` (`policy.rs`, `mcp.rs`, `hub.rs`,
  `registry.rs`, `tunnel.rs`) y `apps/desktop`.
- Cliente MCP sobre el crate `rmcp`.
- Tunel publico para el enlace; empaquetado en un zip por plataforma con Chromium incluido.
- Version 0.1.0 (`CHANGELOG.md`); verificado en Linux y Windows 11.

## Arquitectura

- **Hub** (`crates/bionichat-core/src/hub.rs`, `68 KB`): "un endpoint MCP local
  StreamableHTTP (JSON, sin SSE) que agrega..." varios servidores; `DEFAULT_PORT`,
  `ASK_TIMEOUT`, `LIVENESS_TIMEOUT`, `ActivityEntry`, `CallStart`,
  `PendingView`, `MAX_PUBLISHED_IMAGES`, `trait EventSink`, `Hub`.
- **Registro de servidores** (`crates/bionichat-core/src/registry.rs`): "la lista en disco
  de servidores MCP mas el parser del formato Anthropic"; `Transport`, `Decision`,
  `ServerSpec`, `Registry`, `load()`, `save()`, `remove()`,
  `default_specs()`, `parse_anthropic()`.
- **Politica de aprobacion** (`crates/bionichat-core/src/policy.rs`): "motor de politica de
  aprobacion. Funciones puras: dados los overrides guardados y lo que..." `key()`,
  `decision()`.
- **Cliente MCP** (`crates/bionichat-core/src/mcp.rs`): "envoltorio delgado sobre el
  cliente `rmcp`"; `CONNECT_TIMEOUT`, `ToolInfo`, `tool_info()`,
  `connect()`, `list_tools()`, `call_tool()`.
- **Tunel** (`crates/bionichat-core/src/tunnel.rs`): "el enlace publico";
  `START_TIMEOUT`, `READY_TIMEOUT`, `POLL_INTERVAL`, `TunnelInfo`,
  `Helper`, `locate()`, `TunnelManager`, `parse_public_url()`.
- **Trabajo en segundo plano**: `core_bash` devuelve un identificador de job al instante y
  despues `{"job": "<id>"}` lee el log y el codigo de salida.

## Las tres mejores ideas

1. **La politica de aprobacion es un motor de FUNCIONES PURAS.**
   `crates/bionichat-core/src/policy.rs` lo declara en su primera linea: "motor de politica
   de aprobacion. Funciones puras: dados los overrides guardados y lo [que se pide], decision".
   La API es `key()` (la clave de la regla) y `decision()` (la decision), sin estado
   global mutable.
   Por que es buena: una politica de aprobacion con estado oculto no se puede testear de forma
   exhaustiva ni razonar sobre ella. Como funcion pura, la decision depende solo de (override,
   peticion), se puede enumerar en tests y se puede **cachear**. Es el mismo criterio que
   sostiene la biblioteca de gates de MegaDaemon (`crates/gates`) y su auto-test en
   proceso (`rust-core/src/gates.rs`).
   Donde esta: `crates/bionichat-core/src/policy.rs`.

2. **El trabajo largo se referencia por identificador y se consulta despues.**
   `core_bash` puede correr en segundo plano: devuelve un job id al momento y, mas tarde,
   `{"job": "<id>"}` devuelve el log y el codigo de salida. El hub lo soporta con
   `ASK_TIMEOUT`, `LIVENESS_TIMEOUT` y `PendingView`.
   Por que es buena: una construccion larga no puede agotar el tiempo de una llamada de chat. El
   modelo recibe un identificador, sigue con lo que tenga, y cuando le interesa pregunta. Es la
   diferencia entre un chat que se congela y uno que no.
   Donde esta: el modulo de shell de `src-tauri/src/lib.rs` y la gestion de peticiones
   pendientes en `crates/bionichat-core/src/hub.rs`.

3. **Agregacion de servidores MCP en un unico endpoint, con un bus de eventos y una vista de
   actividad en vivo.**
   `crates/bionichat-core/src/hub.rs` agrega varios servidores MCP en un endpoint local, y
   publica la actividad mediante `trait EventSink` (`ActivityEntry`, `CallStart`,
   `PendingView`, `MAX_PUBLISHED_IMAGES`), mientras el registro
   (`crates/bionichat-core/src/registry.rs`) se queda con la lista en disco
   (`ServerSpec`, `Transport`, `load/save/remove`, `parse_anthropic()`,
   `default_specs()`).
   Por que es buena: el cliente (un chat web, que no puede instalar nada) habla con un unico
   endpoint y ve un unico bus de eventos. Un chat web no puede lanzar procesos ni hablar JSON-RPC
   arbitrario; el hub le da una superficie acotada. Y tener la definicion de la superficie en
   un fichero de configuracion versionable hace que se pueda revisar antes de activarla.
   Donde esta: `crates/bionichat-core/src/hub.rs` y
   `crates/bionichat-core/src/registry.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/tool_policy.rs` + `rust-core/src/gates.rs`.**
  La idea de la politica como funciones puras es la misma que ya sostiene la biblioteca de gates.
  Concreto: que las reglas de aprobacion de herramientas y los gates del daemon sean funciones
  puras evaluables con la entrada como unico argumento, de modo que un test pueda enumerar todas
  las combinaciones (permiso, herramienta, contexto) y comprobar la decision. Ganancia: la
  politica deja de ser un bloque de codigo con estado y pasa a ser una tabla verificable.
- **Punto de integracion secundario: `rust-core/src/task_scheduler.rs` / `rust-core/src/job_queue.rs`.**
  La idea del trabajo en segundo plano referenciado por id encaja con la cola: una tarea larga
  (backup, instalacion de APK, compilacion) devuelve un identificador, y el agente vuelve mas
  tarde. Concreto: el estado `running` de la cola se accompanyaria de un `job_id`, y
  `agent_core.rs` (`execute()`) devolveria ese identificador para consultas
  posteriores. Ganancia: el bucle del agente no se bloquea esperando operaciones de minutos.
- **Tercero: `rust-core/src/mcp_server.rs` / `rust-core/src/mcp_ext.rs`.**
  La idea de agregar varios servidores en un endpoint unico, con bus de eventos y vista de
  actividad, es la que hace que la integracion con agentes externos sea manejable: en vez de
  exponer N servidores MCP distintos, el daemon expone uno que agrega y emite eventos.
  Concreto: un `EventSink` en el cockpit para que la UI vea las llamadas a herramientas en
  vivo, que es justo lo que ya hace `rust-core/src/cockpit_server.rs` con su UI movil pero
  que se puede convertir en un bus reutilizable.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `crates/bionichat-core/src/policy.rs` (`key, decision`) -> `rust-core/src/tool_policy.rs`
- `crates/bionichat-core/src/hub.rs` (`Hub, EventSink, ActivityEntry`) -> `rust-core/src/mcp_server.rs`
- `crates/bionichat-core/src/registry.rs` (`Registry, ServerSpec, parse_anthropic`) -> `rust-core/src/mcp_ext.rs`
- `crates/bionichat-core/src/mcp.rs` (`connect, list_tools, call_tool`) -> `rust-core/src/mcp_ext.rs`

**Puerto aplicado (tanda 5, ola 3):** la idea ya vive en el daemon: modulo nuevo `rust-core/src/registro_mcp.rs` (no se edita a bruto `rust-core/src/mcp_ext.rs`, que es compartido), con 6 tests en el crate aislado (al mutar el codigo cae el test) y el `pub mod` en el commit a7e3efe. Ese repo es AGPL-3.0: no hay cesion de derechos, asi que es REIMPLEMENTACION de la idea, no copia.

## Riesgos

- **Licencia AGPL-3.0** (fichero `LICENSE` de la raiz, leido; cabecera "GNU AFFERO GENERAL PUBLIC LICENSE Version 3"). Veredicto de puerto: el fichero se copia, pero el conjunto enlazado queda AGPL-3.0: hay que decirlo en la licencia del daemon.
- **Portabilidad del codigo:** puerto directo a `rust-core/src/tool_policy.rs`, `rust-core/src/mcp_server.rs`, `rust-core/src/mcp_ext.rs`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Madurez:** version 0.1.0, 1 estrella, 7 issues abiertas, creado el 2026-11-25. El propio
  README marca macOS como "untested". Pre-alpha en la practica.
- **Limites del analisis:** se leyeron el README (16 KB) y la superficie publica de 15 ficheros
  Rust de 135. No se leyeron las implementaciones de `hub.rs` (`68 KB`) ni de
  `registry.rs`, ni la politica. El comportamiento exacto es NO VERIFICADO.
