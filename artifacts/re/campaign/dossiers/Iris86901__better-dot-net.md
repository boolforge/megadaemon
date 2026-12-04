# Iris86901/better-dot-net

- URL: https://github.com/Iris86901/better-dot-net
- License: ninguna (sin fichero LICENSE en el arbol) | Language: Rust | Stars: 3 | Last push: 2026-11-30
- Size: 315 files

## Que es

Hace que un host en la nube de ChatGPT Dot (9C10G) funcione sin parar como servidor publico:
expone puertos a traves de un VPS de 1 GiB y usa **despertares programados via MCP cada 15
minutos** para vencer el apagado automatico por inactividad de unos 20 minutos, con
auto-recuperacion como respaldo.
El dato de diseno mas interesante es el presupuesto de memoria: **~17,6 MiB de RAM**, en Rust.
El proyecto tambien expone un multiplexor de flujos binarios sobre un unico WebSocket
persistente y un almacen de proyecto con un solo escritor.

## Stack

- Rust, `17,6 MiB` de RAM; releases en GitHub; README en ingles, chino y japones.
- Reverse proxy y tunel sobre VPS; MCP para los despertares programados.
- Parametros externalizados via `BDN_MCP_CONFIG`.
- WebSocket persistente con multiplexor de flujos propio (`src/mux.rs`).

## Arquitectura

- **Politica de destino** (`src/policy.rs`): "politica de destino: bloquea privadas, loopback,
  link-local (metadatos de nube) y puertos no-web"; `BLOCKED_V4`, `BLOCKED_V6`,
  `resolve()`, `is_public_host_or_ip()`, `is_metadata_ip()`.
- **Autenticacion** (`src/auth.rs`): `COOKIE_NAME`, `COOKIE_TTL_SECS`,
  `AuthThrottle`, `Auth`, `now_secs()`, `now_ms()`.
- **Almacen de proyecto de un solo escritor** (`src/collaboration.rs`, `37 KB`):
  "pequeno almacen de proyecto con un solo escritor. El adaptador debe autenticar los IDs de
  nodo"; `MAX_MEMBERS`, `MAX_TASKS`, `DEFAULT_TASK_PAGE`, `MAX_TASK_PAGE`,
  `MAX_ARTIFACTS`, `MAX_MESSAGES`, `MAX_MESSAGE_PAGE`, `MAX_BLOB`,
  `MAX_PROJECT_BLOBS`, `STATE_LIMIT`, `TEMP_ID`, `Status`,
  `TaskArtifact`, `Task`, `TaskEntry`, `TaskPage`, `Artifact`,
  `ProjectMessage`, `ProjectStore`, `ArtifactStage`.
- **Multiplexor** (`src/mux.rs`, `44 KB`): "multiplexor de flujos binarios de alto
  rendimiento sobre un unico WebSocket persistente"; `HEADER_LEN`, `MAX_CHUNK`,
  `INIT_WINDOW`, `REPLENISH_THRESHOLD`, `MAX_STREAMS`, `OPEN_TIMEOUT`,
  `KEEPALIVE_INTERVAL`, `KEEPALIVE_TIMEOUT`.
- **DNS** (`src/dns.rs`): `TTL`, `CAPACITY`, `Resolver`.
- **Salida** (`src/egress.rs`): `Route`, `Target`.

## Las tres mejores ideas

1. **Una politica de destino que bloquea, de forma explicita, las redes privadas, el loopback,
   el link-local (metadatos de nube) y los puertos no-web.**
   `src/policy.rs` lo declara con el enumerado de rangos bloqueados (`BLOCKED_V4`,
   `BLOCKED_V6`) y las funciones `is_public_host_or_ip()` y
   `is_metadata_ip()`, aplicadas en `resolve()`.
   Por que es buena: es la defensa clasica contra SSRF y contra el robo de credenciales de
   instancia en la nube (el endpoint de metadatos de 169.254.169.254). Lo importante no es que
   exista el filtro, sino que **este al principio de la resolucion** y no despues, y que este
   escrito como politica explicita y testeable.
   Donde esta: `src/policy.rs`, aplicada en `src/egress.rs` (`Route`,
   `Target`).

2. **Despertar programado por MCP con auto-recuperacion como respaldo, y todos los parametros
   externalizados.**
   La version 0.3.0 anade dos mecanismos: "recuperacion por desconexion
   (`bdn.recovery_requested`)" y "despertares programados (`bdn.scheduled_wake`)",
   con uno-shot (`--in` / `--at`), intervalo fijo (`--every`) y cron de cinco
   campos con zona horaria (`--cron --tz`), controlables desde la CLI de Dot y desde el
   MCP de ChatGPT, con "todos los parametros de politica y de runtime externalizados via
   `BDN_MCP_CONFIG`".
   Por que es buena: es la solucion correcta a un problema de ciclo de vida real (un host que se
   apaga por inactividad) y combina tres piezas bien separadas: la intencion (despertar), la
   politica (cuando y con que parametros) y el mecanismo (auto-recuperacion si el despertar
   falla). Externalizar la configuracion permite ajustar el comportamiento sin recompilar.
   Donde esta: el nucleo MCP y el planificador; los parametros en `BDN_MCP_CONFIG`.

3. **Un almacen de proyecto con UN SOLO ESCRITOR y limites por dimension.**
   `src/collaboration.rs` es "pequeno almacen de proyecto con un solo escritor", y todos
   los limites estan declarados por dimension: `MAX_MEMBERS`, `MAX_TASKS`,
   `MAX_TASK_PAGE`, `MAX_ARTIFACTS`, `MAX_MESSAGES`, `MAX_BLOB`,
   `MAX_PROJECT_BLOBS`, `STATE_LIMIT`, mas la paginacion
   (`DEFAULT_TASK_PAGE`, `MAX_TASK_PAGE`, `MAX_MESSAGE_PAGE`).
   Por que es buena: el "un solo escritor" elimina de raiz las Lost Updates, y los limites
   separados por dimension evitan que un unico limite global tenga que ser el minimo de todo:
   un blob grande y una pagina de mensajes tienen presupuestos distintos.
   Donde esta: `src/collaboration.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: cualquier modulo de MegaDaemon que resuelva o___
  descargue una URL controlada por el agente** (`rust-core/src/agent_loop.rs`, el fetch de
  la Web UI, o el propio modulo MCP si acepta URLs).
  La idea de la politica de destino. Concreto: un modulo `url_policy.rs` (o una funcion en
  `rust-core/src/util_fs.rs`) que resuelva el host, rechace privadas, loopback,
  link-local (incluido 169.254.169.254, que en un movil tambien puede revelar informacion) y
  puertos no-web, antes de cualquier peticion. Ganancia: el daemon no puede usarse para
  alcanzar la red interna ni los servicios del propio dispositivo.
- **Punto de integracion secundario: `rust-core/src/task_scheduler.rs` y
  `rust-core/src/agent_motor.rs`.**
  La idea del despertar programado con auto-recuperacion. En un movil el daemon se duerme, se
  suspende y el sistema mata procesos; un trabajo largo se queda colgado. Concreto: un
  `scheduled_wake` equivalente (una tarea con hora de ejecucion) mas una politica de
  reintento por desconexion, y el Externalizar esos parametros en la configuracion del daemon
  (`<state_dir>/`) para poder ajustarlos sin recompilar ni desplegar.
- **Tercero: `rust-core/src/task_scheduler.rs` / `rust-core/src/job_queue.rs`.**
  La idea del almacen de un solo escritor con limites por dimension. Concreto: que la cola
  tenga limites declarados por dimension (tareas por proyecto, artefactos por tarea, tamano maximo
  de un blob, paginas) en vez de un unico limite global. Ganancia: se puede ajustar el
  presupuesto donde aprieta sin tocar lo demas.
- **Alcance del puerto:** sin fichero LICENSE no hay cesion de derechos: el puerto es la REIMPLEMENTACION del comportamiento (200-400 lineas por idea) en los modulos destino del bloque de puerto; de las citas se toman la idea y los nombres, no el codigo.

**Puerto directo:**

Sin cesion de derechos: las lineas siguientes son el mapa de QUE reproducir y DONDE, no de fichero a copiar (reimplementacion de 200-400 lineas por idea).

- `src/policy.rs` (`resolve, is_public_host_or_ip, is_metadata_ip, BLOCKED_V4`) -> `rust-core/src/util_fs.rs`
- `src/collaboration.rs` (`ProjectStore, MAX_BLOB, MAX_TASKS`) -> `rust-core/src/task_scheduler.rs`
- `src/auth.rs` (`AuthThrottle, COOKIE_TTL_SECS`) -> `rust-core/src/api_key.rs`

## Riesgos

- **Sin fichero LICENSE en el arbol: no hay cesion de derechos, no hay permiso de copiar.** El puerto practico es reimplementar: 200-400 lineas por idea, tomando la idea y el comportamiento medido de los ficheros y simbolos citados.
- **Madurez:** 3 estrellas, 0 issues, creado el 2026-11-26. Proyecto muy reciente.
- **Riesgo de naturaleza:** el producto expone un host a internet a traves de un VPS. Es una
  superficie enorme y ajena a lo que hace MegaDaemon. Lo que se toma (politica de destino,
  despertar programado, un solo escritor) es exactamente la parte que si es transferible.
- **Limites del analisis:** se leyeron el README (primeros 1400 caracteres de 14102) y la
  superficie publica de 22 ficheros Rust de 315. No se leyeron las implementaciones de
  `src/mux.rs` ni de `src/collaboration.rs`, ni la documentacion de la CLI. El
  comportamiento exacto es NO VERIFICADO.
