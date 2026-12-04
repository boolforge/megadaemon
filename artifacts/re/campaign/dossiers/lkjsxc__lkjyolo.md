# lkjsxc/lkjyolo

- URL: https://github.com/lkjsxc/lkjyolo
- License: Apache-2.0 | Language: Rust | Stars: 0 | Last push: 2026-11-26
- Size: 49 files (árbol HEAD; 17 en src/, 7 en docs/, 7 en plugins/, 6 en tests/)

## Que es
Base de ejecución en Rust para que ChatGPT use sus workspaces de Coder de forma lo más autonoma posible: shell arbitrario, terminal interactiva, compilaciones largas, sudo, Docker y la CLI de GitHub ya autenticada, todo a través de la conexión OAuth de Coder existente.
La arquitectura separa el cliente sin shell (el chat de ChatGPT), el gateway MCP, el workspace de Coder (con arranque automático y transporte, oculto al modelo) y el runtime local con su diario SQLite.
La prioridad de diseño es la **durabilidad**: las llamadas terminan cuando el modelo deja de mirar, pero el shell, el REPL y la compilación siguen vivos y se pueden continuar en otra llamada.
Va dirigido a quién quiere que un modelo de chat (sin terminal) pueda trabajar de verdad en un workspace remoto autenticado.

## Stack
- **Rust** (1.88 o superior) con SQLite incrustado y **rustls** para TLS; el paquete de distribucion no depende de Python, ni de toolchain de Rust, ni de OpenSSL.
- **Coder** como backend de workspace (OAuth, arranque automático y transporte).
- Motor de ejecución propio (chatgpt-exec-mcp) en versión fijada, verificada por SHA-256 (790fc217...) en la instalación; **no se sigue "latest" en tiempo de ejecución**.
- Dos motores de ejecución: tuberías nativas de Rust con stdout y stderr separados y estado real del proceso, y el motor con PTY interactiva y salida combinada.
- Endpoint HTTPS dedicado con el mismo OAuth de Coder, exp complainsiendo solo **seis herramientas** de desarrollo al modelo.
- Solo Linux x86_64 (ARM requiere compilar desde fuente y esa vía no esta verificada en hardware).

## Arquitectura
- **Idempotencia por request_id**: reenviar el mismo request_id con los mismos argumentos devuelve el resultado ya guardado y **no ejecuta el comando otra vez**; el request_id paso a ser opcional (lo asigna el servidor) y solo hace falta specifyarlo en las llamadas que se quieren recuperar por reenvio.
- **Worker durable con diario SQLite**: si la llamada a Coder se cae, el worker guarda el resultado y se recupera con la herramienta result; el diario guarda id, digest, herramienta, argumentos, estado, pid del worker, huella del worker, generación y resultado, y produce un recibo.
- **Credenciales que nunca llegan al workspace**: el gateway es "Stateless Streamable HTTP" y la promesa es explícita: "Coder credentials never reach the workspace, disk, process arguments, receipts or logs. The upstream is the same OAuth resource."
- **Verificación de propietario antes de ejecutar**: el gateway selecciona los workspaces propiedad del usuario autenticado y **verifica el id de propietario antes de la ejecución**.
- **Modelo de seis herramientas**: exec_command, write_stdin, list_sessions, read_file, apply_patch y get_result; lo demas (servicios, despliegues a producción, git destructivo, comandos que parecen leer secretos) producen **warnings no bloqueantes** en el resultado.
- **Diagnostico acotado y no reconciliador** (src/diagnostics.rs): el módulo "never opens the execution socket, starts workers, consumes session output, initializes a journal, or infers an OpenAI verdict from local records"; clasifica el estado de cada fila (queued, running, done, error, unknown) y el del resultado (parsed, absent, malformed_json, not_an_object, omitted_over_1_mib, con el recorte por SQL de los resultados de más de 1 MiB).
- **Bootstrap validado** (src/bootstrap.rs): la URL debe ser HTTPS simple, del mismo origen que el gateway, sin usuario, contrasena, query ni fragmento, con solo caracteres permitidos; el SHA-256 debe tener 64 hexadecimales; y el binario debe estar en la ruta estándar por usuario.
- **Permisos del proceso** (src/main.rs): "Set before any HTTP client threads or subprocesses exist", con umask 0o077.
- **Guardas por hash, no un sandbox** (src/files.rs): "Files use ordinary OS permissions. Hash guards prevent accidental stale edits; they are not a sandbox and do not serialize unrelated editors." Las rutas deben ser absolutas y el límite de lectura va de 1 a 262144 bytes; el listado de directorios esta acotado a 500 entradas con paginacion y marca de truncado.
- **Reinstalar no reinicia el trabajo**: reejecutar la configuración no reinicia los procesos vivos.

## Las tres mejores ideas
1. **Idempotencia por request_id con digest de argumentos, para que un reenvio nunca ejecute dos veces.** El journal guarda un digest de la petición; repetir el mismo request_id con los mismos argumentos devuelve el resultado guardado, y el request_id se deja que lo asigne el servidor salvo que quieras recuperar una llamada concreta por reenvio. *Por que es buena:* en un agente que opera sobre una maquina real, el reenvio tras un timeout es lo normal, y sin idempotencia duplica comandos destructivos. Con esto, el modelo puede reintentar sin miedo. *Donde esta:* src/journal.rs (id, digest, estado y recibo) y el verbo result.
2. **Credenciales que no salen del gateway: nunca al disco, ni a los argumentos del proceso, ni a los recibos, ni a los logs.** El gateway es stateless y usa el mismo recurso OAuth que el upstream. *Por que es buena:* en una arquitectura de gateway remoto, el error típico es dejar la credencial en un fichero de configuración, en una línea de comandos visible con ps, o en un log que se comparte. La regla esta escrita como invariante y es verificable. *Donde esta:* el encabezado de src/gateway.rs y la separacion entre gateway y workspace.
3. **Diagnostico que observa sin reconciliar ni interpretar.** El módulo de diagnostico no abre el socket de ejecución, no arranca workers, no consume salida de sesión, no inicializa el diario y **no infiere un veredicto de OpenAI a partir de registros locales**; solo clasifica estados y recorta resultados grandes con SQL. *Por que es buena:* es la disciplina de no mirar y luego actuar sobre lo que se ha mirado; el diagnostico informa y delega la accion. Es un patrón que MegaDaemon debería aplicar en sus módulos de observacion. *Donde esta:* src/diagnostics.rs (el encabezado del módulo y las clasificaciones).

Extra: el **bootstrap con URL estrictamente validada (mismo origen, sin query ni credenciales, SHA-256 fijado y ruta por usuario estándar)** es un buen modelo para cualquier auto-instalador.

## Qué podría tomar MegaDaemon
- **rust-core/src/job_queue.rs + rust-core/src/cola_mensajes.rs + rust-core/src/acp_sesion_store.rs**: la idea de la **idempotencia por request_id con digest, y la devolucion del resultado guardado en vez de reejecutar**, es directamente aplicable a la cola de trabajos de MegaDaemon: si el daemon reinicia o el cliente reintenta, el trabajo no se duplica. Concreto: en job_queue.rs, una clave de idempotencia y un digest de argumentos, con el resultado persistido.
- **rust-core/src/secretos.rs + rust-core/src/credenciales.rs + rust-core/src/service_identity.rs**: la idea de **que la credencial nunca llegue al disco, a los argumentos del proceso, a los recibos ni a los logs** es la invariante que MegaDaemon debería escribir en los módulos que hablan con credenciales de terceros (antigravity_gateway.rs, ls_auth.rs). Concreto: en api_registry.rs, prohibido el secreto en argv; pasarlo por entorno o por fichero de credenciales con permisos.
- **rust-core/src/persistent_shell.rs**: la idea de **que el shell sobreviva a la llamada y se continue en otra** es el corazon de la utilidad de este tipo de gateway: en persistent_shell.rs, las sesiones con identificador, su salida en anillo y su estado, de modo que el agente pueda seguir una compilación larga entre turnos.
- **rust-core/src/gates.rs + rust-core/src/tool_policy.rs**: la idea de los **warnings no bloqueantes sobre operaciones sensibles** (despliegue a producción, git destructivo, lectura de ficheros de secretos) es aplicable a los gates de MegaDaemon: en lugar de bloquear o permitir, marcar la operación y que la UI lo muestre.
- **rust-core/src/telemetria.rs**: la idea del **diagnostico que no reconcilia** es un buen límite para los módulos de observacion de MegaDaemon.

**Puerto directo:**

- `src/journal.rs` (`Journal`) -> `rust-core/src/job_queue.rs`.
- `src/gateway.rs` (`RejectedCredential`) -> `rust-core/src/secretos.rs`.
- `src/diagnostics.rs` (`inspect`) -> `rust-core/src/diagnostico.rs`.

## Riesgos
- **Licencia Apache-2.0**: permiso de copia claro; **puerto directo** a rust-core/src/, con la cabecera NOTICE, el aviso de licencia y la declaracion de modificacion (patron docs/ACP_VENDOR_LICENSE.md).
- **Solo Linux x86_64 verificado**: la vía ARM se compila desde fuente y el propio README dice que no esta verificada en hardware. En un proyecto multiplataforma como MegaDaemon, esto importa.
- **Dependencia de Coder y de su OAuth**: el workspace remoto es el punto único de fallo y el proveedor de la autorizacion.
- **La promesa de credenciales sin fugas es una invariante, no una garantia**: hay que auditar el camino completo (argv, entorno, /proc, logs, recibos, volcados de core).
- **0 estrellas, push reciente**: sin adopción; el valor esta en los tres patrones (idempotencia, credenciales que no viajan, diagnostico que no reconcilia).
