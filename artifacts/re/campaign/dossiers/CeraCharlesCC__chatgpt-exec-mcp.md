# CeraCharlesCC/chatgpt-exec-mcp

- URL: https://github.com/CeraCharlesCC/chatgpt-exec-mcp
- License: Apache-2.0 | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 112 files

## Que es

Un servidor MCP para ejecutar comandos de shell, mantener terminales con estado y coordinar
varios agentes. Habla por stdio o por socket Unix con HTTP streamable, acota la salida de los
comandos pero permite **recuperar el log completo**, trae pools de agentes opcionales y una WebUI
de depuracion limitada a loopback.
Las herramientas son cuatro: `exec_command` (ejecuta; los comandos largos siguen vivos bajo
un identificador de sesion), `write_stdin` (entrada, interrupcion o sondeo de salida
pendiente), `wait_for_exit` (esperar al proceso sin sondear la salida) y `view_image`
(opt-in, devuelve una imagen local como contenido MCP).

## Stack

- Rust 1.88 o superior; binarios Linux x86_64 en GitHub Releases; `cargo build --release --locked`.
- Configuracion en JSON absoluto (`docs/configuration.md`, `examples/minimal.json`).
- Dos transportes MCP: stdio y socket Unix con HTTP streamable.
- WebUI de depuracion **solo en loopback**.
- Tests de integracion por transporte: `tests/mcp_stdio.rs`, `tests/mcp_streamable_http.rs`,
  `tests/mcp_agent_pool_http.rs`, `tests/config_startup.rs`.

## Arquitectura

- **Configuracion** (`src/config.rs`, `23 KB`): `Config`, `AgentPoolConfig`,
  `AgentNameAllocation`, `default_agent_name_dictionary()`, y `ChildEnv` (la
  politica de entorno heredado por los hijos), con `MIN_AGENT_POOL_TTL_SECONDS` y
  `MAX_AGENT_POOL_TTL_SECONDS`.
- **Sesiones de terminal** (`src/session.rs`, `21 KB`): `Session`,
  `SessionLease`, `TerminalDelivery`, `PreparedOutput`, `OutputReference`,
  `CAPTURE_QUEUE_CHUNKS`, `CAPTURE_BATCH_CHUNKS`, `DRAIN_TIMEOUT`,
  `FORCE_DRAIN_TIMEOUT`. El identificador de sesion es legible
  (`src/session_id.rs`: `SessionId` con pares de palabras).
- **Almacen de salida** (`src/output_store.rs`, `19 KB`): `OutputStore`,
  `OutputStoreManager`, `OutputRefInfo`, `RAW_FILE`, `GC_INTERVAL`.
- **Proyeccion de salida** (`src/output_projection.rs`): `project()`, `Snapshot`,
  `Projection`, `omitted_marker()`, `read_utf8_safe_head()`,
  `read_utf8_safe_tail()`, `truncate_string_bytes()`. Y postprocesado enchufable
  (`src/output_postprocessing.rs`: `trait OutputProcessor`, `apply_processor()`).
- **Pools de agentes** (`src/agent_pool.rs`): "pools de agentes cooperativos, durables y con
  ambito de cuenta"; `AgentPoolStore`, `DEFAULT_TTL_MS`, `MAX_NAME_CHARS`,
  `ADMIN_AGENT`, con submodulos `coordinator`, `protocol`, `storage`;
  y `src/agent_pool_context.rs`.
- **Actividad** (`src/activity.rs`): "actividad reciente en memoria, con un historial
  comprimido, acotado y temporal".

## Las tres mejores ideas

1. **Salida acotada con RECUPERACION: cuando no cabe, se devuelve una referencia, no un volcado.**
   `src/output_projection.rs` recorta la salida por la **cabeza y la cola**
   (`read_utf8_safe_head()`, `read_utf8_safe_tail()`,
   `truncate_string_bytes()`) y marca lo omitido (`omitted_marker()`); el log
   integro queda en disco en `src/output_store.rs` (`OutputStore`, `RAW_FILE`)
   recuperable por `OutputRefInfo`, con un `GC_INTERVAL` que lo purga.
   Por que es buena: es la unica forma honesta de responder a un comando que imprime 40 MB.
   Cortar sin mas hides informacion critica (el error suele estar al final); recortar cabeza y
   cola con un marcador explicito conserva lo importante; y dejar el log recuperable evita
   perderlo. Es exactamente el problema de `rust-core/src/android.rs`, donde
   `root_exec()` ya tiene un tope de salida pero no un almacen de salida.
   Donde esta: `src/output_projection.rs` y `src/output_store.rs`.

2. **Terminales con vida y entrega por lotes con lease.**
   `src/session.rs` mantiene un proceso vivo entre llamadas MCP (`Session`) con un
   `SessionLease` y una `TerminalDelivery`, y la captura de la salida se hace en
   chunks con cola y lote (`CAPTURE_QUEUE_CHUNKS`, `CAPTURE_BATCH_CHUNKS`) y con
   tiempos de drenaje (`DRAIN_TIMEOUT`, `FORCE_DRAIN_TIMEOUT`).
   Por que es buena: separa "el proceso existe" de "el resultado esta". Un MCP que solo puede
   devolver al terminar no sirve para un REPL, un servidor de desarrollo o una compilacion
   larga. Y el lease evita que dos consumidores peleen por la misma salida.
   Donde esta: `src/session.rs`, `src/session_id.rs` y las herramientas
   `exec_command` / `write_stdin` / `wait_for_exit`.

3. **El pool de agentes es un recurso con TTL, con administrador y con ambito de cuenta.**
   `src/agent_pool.rs` ("pools de agentes cooperativos, durables y con ambito de cuenta")
   define `AgentPoolStore`, `DEFAULT_TTL_MS`, `MAX_NAME_CHARS`,
   `ADMIN_AGENT` y `AgentNameAllocation`, con el TTL acotado entre
   `MIN_AGENT_POOL_TTL_SECONDS` y `MAX_AGENT_POOL_TTL_SECONDS` en
   `src/config.rs`.
   Por que es buena: un pool sin caducidad se convierte en un cementerio de agentes y de
   credenciales; un pool sin ambito definido se convierte en una bolsa compartida de permisos.
   Con TTL, ambito de cuenta y un administrador explicito, el pool se autolimpia y su
   responsabilidad queda nombrada. Ademas el reparto de nombres con diccionario
   (`default_agent_name_dictionary()`) hace los logs legibles.
   Donde esta: `src/agent_pool.rs`, `src/agent_pool_context.rs`, `src/config.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/android.rs`.**
  La idea de la salida acotada con recuperacion se aplica directamente a `root_exec()`,
  que hoy corta la salida con un tope (`max_chars`) y la pierde. Concreto: un
  `OutputRef` con la referencia al log completo en `<state_dir>/exec/`, un marcador
  de omision, y unRecuperacion por id (con GC). Ganancia: se deja de perder el error final de un
  comando largo, que es justo lo que el agente necesita para diagnosticar.
- **Punto de integracion secundario: `rust-core/src/task_scheduler.rs` y `rust-core/src/job_queue.rs`.**
  La idea de las terminales persistentes con lease (proceso vivo entre llamadas, salida por
  lotes) es lo que le falta a la cola: hoy una tarea es una llamada que termina. Con un
  `SessionLease` por trabajo y un `wait_for_exit()` equivalente, se podrian lanzar
  trabajos largos (compilaciones, servers, descargas) y consultar su estado sin bloquear el
  bucle del agente. Ganancia: el agente puede hacer trabajo en segundo plano real.
- **Tercero: `rust-core/src/agent_core.rs` y `rust-core/src/mcp_ext.rs`.**
  El pool de agentes con TTL y ambito encaja con el modelo de MegaDaemon (agente maestro en el
  movil, workers en otras instancias): un "grupo de trabajo" con caducidad y con ambito de
  instancia. Concreto: al crear un grupo de subagentes, fijar el TTL y quien es su
  administrador, para que no queden zombis ni credenciales huerfanas.
- **Tambien: el postprocesado enchufable de la salida** (`trait OutputProcessor`) es
  utilizable en `rust-core/src/agent_digest.rs`: permitir que un filtro (redaccion de
  secretos, recorte de ruido, resumen de build) se aplique a la salida antes de que llegue al
  modelo, sin tocar el codigo que la produce.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `src/output_projection.rs` (`project, omitted_marker, truncate_string_bytes`) -> `rust-core/src/android.rs`
- `src/output_store.rs` (`OutputStore, OutputRefInfo, GC_INTERVAL`) -> `rust-core/src/android.rs`
- `src/session.rs` (`Session, SessionLease, TerminalDelivery`) -> `rust-core/src/task_scheduler.rs`
- `src/agent_pool.rs` (`AgentPoolStore, DEFAULT_TTL_MS`) -> `rust-core/src/task_scheduler.rs`

**Puerto aplicado (tanda 5, ola 2):** la idea ya vive en el daemon: modulo nuevo `rust-core/src/lease_tarea.rs` (no se edita a bruto `rust-core/src/task_scheduler.rs, que es compartido), con 4 tests en el crate aislado (al mutar el codigo cae el test) y el `pub mod` en el commit 1903c25.

## Riesgos

- **Licencia Apache-2.0** (fichero `LICENSE` de la raiz, leido; cabecera "Apache License Version 2.0"). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` con atribucion y aviso de cambios (NOTICE) en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Portabilidad del codigo:** puerto directo a `rust-core/src/android.rs`, `rust-core/src/task_scheduler.rs`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Riesgo de seguridad propio:** el repo expone una WebUI de depuracion (loopback) y una
  politica de entorno de hijos (`ChildEnv`). Un entorno heredado sin filtrar es la via
  clasica de filtrar tokens al subproceso. En MegaDaemon, el entorno de los subprocesos debe
  ser una lista blanca, nunca el entorno heredado.
- **Madurez:** 0 estrellas, 0 issues abiertas, creado el 2026-09-13 con push del 2026-12-03.
  Proyecto joven y sin uso: las ideas son plausibles, no probadas.
- **Limites del analisis:** se leyeron el README (4.3 KB) y la superficie publica de 22 ficheros
  Rust de 112. No se leyeron las implementaciones de `src/session.rs`, `src/output_store.rs`
  ni `src/agent_pool.rs`, ni la documentacion de configuracion. El comportamiento exacto del
  recorte, del lease y del pool es NO VERIFICADO.
