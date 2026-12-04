# WindustH/wish-core

- URL: https://github.com/WindustH/wish-core
- License: MIT | Language: Rust | Stars: 18 | Last push: 2026-12-02
- Size: 791 files

## Que es

Harness de agente de IA en un unico binario Rust con almacenamiento embebido y una interfaz web propia (wish-web, repo hermano) pensada para movil y escritorio. wish arranca un servidor local en 127.0.0.1:8790 y se maneja desde el navegador o desde el telefono. Es un "harness" en el sentido del ecosistema: el runtime que ejecuta el agente, con sesiones, herramientas, MCP y terminal.

## Stack

Rust puro con un stack de servidor: axum + hyper + hyper-util para HTTP, tokio y tokio-util para async, tokio-tungstenite para WebSocket, sse-stream para server-sent events, reqwest para clientes, rusqlite para persistencia. Integraciones notables: rmcp (el SDK de Model Context Protocol) para hablar MCP como cliente y servidor, portable-pty + process-wrap para terminales, chromiumoxide para automatizar un navegador, lopdf e image para PDF e imagenes, imara-diff para diffs, russh para SSH, ssh, zip, lru, flate2, hmac, sha2 y windows-sys. Documentacion manual completa embebida en el ejecutable (wish docs, wish docs search). config.example.json y resources/ con recursos empaquetados.

## Arquitectura

La separacion clave es entre "aplicacion" (casos de uso) y "task/runtime" (ejecucion), con "storage" debajo.

- src/client.rs - el cliente de proveedor: Client, Stream, CodeAgentIdentity, responses_socket, with_alternate, retry_classifier, with_retry_policies, with_attempt_observer, get_model_use_protocol. La identidad del agente de codigo viaja con cada peticion, y el clasificador de reintentos decide que fallo es reintentable.
- src/application/session.rs y session_queries.rs - el modelo de sesion: Descriptor, CreateSession, SessionSlot, SessionQuery, Page, GenerationView, StructurePage, con stamp, open, can_unload, check_revision, touch, describe. La **revision** de un descriptor es un control de concurrencia optimista: si otro actor toco la sesion, la escritura se rechaza.
- src/application/session/tools.rs - la publicacion de herramientas: BlobPublication, PublishedOutcome, SessionTools, con execute_published, retain_publication, clear_publications. Una herramienta se publica de forma explicita y queda registrada.
- src/application/mcp.rs - la configuracion MCP: McpConfig, McpTransport, McpScope, McpServerConfig, McpFailure, Caller, con validate y resolve. El **scope** (por quien se puede llamar) es un concepto de primera clase.
- src/task/runtime.rs - el runtime de tareas: TaskManager, ActiveWork, Runtime, Registry, Foreground, PendingCapture, con terminal, connected_terminal, get_execution, is_running. Hay un registro de ejecuciones vivas.
- src/task/terminal.rs - el terminal: TerminalSettings, Persistence, TerminalRequest, TerminalSnapshot, TerminalOutput, Input, con start, attach, detach. La terminal persiste entre reconexiones.
- src/storage/management/sessions.rs - la gestion en almacen: SessionScope, RelationshipInfo, SessionFilter, RecordPage, ConversationRow, con parent_filter, direction, session_source, revision, records.

## Las tres mejores ideas

1. **Revision optimista en los descriptores de sesion.** session.rs -> check_revision: cualquier escritor compara la revision que leyo con la actual antes de escribir, y si alguien cambio por medio, la operacion se rechaza en vez de pisar. En un daemon donde varios agentes y varias pestanas escriben en el mismo estado, esto es la diferencia entre un sistema coherente y uno corrupto.
2. **El scope MCP como concepto de primera clase.** application/mcp.rs -> McpScope y Caller, con validate y resolve: se decide quien puede invocar cada servidor MCP y en que ambito, no solo si el servidor arranca. Es el patron que MegaDaemon necesita cuando expone mcp_server.rs a varios clientes a la vez.
3. **El manual completo va dentro del ejecutable.** wish docs, wish docs search: la documentacion offline buscable sin servidor ni red. Es un detalle pequeno pero muy buena idea para un daemon que se instala en maquinas sin salida a internet.

## Qué podría tomar MegaDaemon

- rust-core/src/acp_sesion_store.rs + rust-core/src/sync.rs: el patron de revision optimista para evitar escrituras perdidas es directamente aplicable al store de sesiones ACP de MegaDaemon.
- rust-core/src/mcp_server.rs + rust-core/src/mcp_control.rs: McpScope y Caller dan el modelo de permisos por cliente MCP. MegaDaemon expone mcp_server.rs a varios clientes (Claude Code, Codex, GUI): necesita exactamente este scope.
- rust-core/src/coordination.rs: el Registry de ActiveWork con get_execution e is_running evita doble ejecucion de la misma tarea. Aplicable a job_queue.rs y task_scheduler.rs.
- rust-core/src/docs o similar: la idea de manual offline embebido y buscable (wish docs search) es de bajo coste y alto valor para un daemon que se despliega en el movil o en redes cerradas.

Ganancia: escrituras coherentes bajo concurrencia, permisos MCP por cliente, y un registro de tareas vivas que impide dobles ejecuciones.

**Puerto directo:**
- `src/client.rs` (`responses_socket, with_alternate, retry_classifier) -> `rust-core/src/acp_sesion_store.rs`
- `src/application/session.rs` (`stamp, open, can_unload) -> `rust-core/src/mcp_server.rs`
- `src/application/session/tools.rs` (`specifications, execute_published, retain_publication) -> `rust-core/src/coordination.rs`
- `src/application/mcp.rs` (`default_idle_timeout, default_timeout, validate) -> `rust-core/src/coordination.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **El repo de la UI es otro**: wish-core es el harness; la interfaz (wish-web) vive aparte. Cualquier evaluacion de UX exige mirar el otro repo.
- **Riesgo de la terminal persistente**: portable-pty + persistencia de terminal significa que el daemon guarda sesiones de shell con su historia. Eso es material sensible (puede contener secretos escritos a mano) y hay que cifrarlo o ignorarlo (secretos.rs).
- **Multiples deps pesados**: chromiumoxide embebe un navegador, lopdf procesa PDF. Para un daemon que corre en el movil, el build tiene que ser modulable; en MegaDaemon eso significa features de Cargo bien separadas.
