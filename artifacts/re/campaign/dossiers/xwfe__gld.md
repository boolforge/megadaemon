# xwfe/gld

- URL: https://github.com/xwfe/gld
- License: Apache-2.0 | Language: Rust | Stars: 0 | Last push: 2026-11-30
- Size: 552 files

## Que es

"GPT local development using ChatGPT web chat": hace que ChatGPT, Claude Code, Cursor y Codex
lean, modifiquen y ejecuten codigo de **los proyectos de tu propio ordenador**. No importa
cuantos proyectos tengas: cada cliente de IA configura **una sola conexion**, y la IA nombra el
proyecto en cada llamada.
El repo es un sistema de espacios de trabajo por proyecto ("lista los comandos que el proyecto
tiene escritos y los pasos que la CI ejecuta de verdad, para que no tenga que adivinar como
construir ni como probar"), con hub, nodos, proxy y un ejecutor de tareas delegadas.
El README es honesto con el riesgo: "los comandos que ejecuta la IA se ejecutan con tu cuenta.
gld intercepta los comandos peligrosos y limita los directorios que puede tocar, pero **no es un
sandbox**".

## Stack

- Rust, workspace con `crates/cli`, `crates/core`, `crates/protocol`,
  `crates/runtime`, `crates/agent`.
- Hub y nodos con proxy propio (`crates/core/src/nodes/proxy.rs`) y tunel CONNECT.
- Estado por tarea en `GLD_HOME/agents/<id proyecto>/<id tarea>/`.
- Documentacion propia: `docs/security.md`, `docs/concepts.md`, `task_plan.md`.

## Arquitectura

- **Criterio de secreto unico** (`crates/runtime/src/redaction.rs`, `12 KB`): "el
  criterio de secreto que comparten el filtrado de variables de entorno y la desensibilizacion
  del texto de los comandos"; `looks_like_secret_name()`, `redact_text()`, con la
  constante `SECRET_NAME`.
- **Configuracion compartida** (`crates/protocol/src/config.rs`, `13 KB`): "datos de
  configuracion compartidos y valores por defecto deterministas para las generaciones de IPC y
  ejecucion"; `FrpProfile`, `ProxyConfig`, `GlobalGatewayConfig`,
  `WorkSessionLimits`, `HubConfig`, `normalize_tool_profile()`,
  `deserialize_tool_profile()`, y la constante `RETIRED_COMPAT_PROFILE`.
- **Proxy de nodos** (`crates/core/src/nodes/proxy.rs`): "el emparejamiento y la conexion
  larga comparten una unica decision de proxy"; `Proxy`, `ProxyError`,
  `for_hub()`, con `PROXY_VARIABLES`, `BYPASS_VARIABLES`,
  `MAX_RESPONSE_HEADER`.
- **Expediente de la tarea delegada** (`crates/agent/src/store.rs`, `12 KB`):
  "el registro de las tareas delegadas"; `TASK_FILE`, `PROMPT_FILE`,
  `STDOUT_FILE`, `STDERR_FILE`, `RESULT_FILE`, `DIFF_FILE`,
  `State`, `Review`, `AgentTask`, `TaskGrant`, `FileStat`,
  `root()`, `task_dir()`, `valid_id()`, `read()`, `write()`.
- **Uso** (`crates/core/src/usage.rs`): `BYTES_PER_ESTIMATED_TOKEN`,
  `ServiceUsage`, `ServiceUsageStats`.

## Las tres mejores ideas

1. **Un unico criterio de "esto es un secreto", compartido por dos usos distintos.**
   `crates/runtime/src/redaction.rs` lo declara: "el criterio de secreto que comparten el
   filtrado de variables de entorno y la desensibilizacion del texto de los comandos", con
   `looks_like_secret_name()` y `redact_text()`.
   Por que es buena: en cualquier sistema con secretos hay dos filtrados: el de lo que se
   **hereda** (variables de entorno) y el de lo que se **cuenta** (texto de logs y de comandos).
   Si cada uno tiene su propio predicado, el conjunto de secretos filtrados no es el mismo, y
   un nombre que uno filtraba se le escapa al otro. Un solo predicado garantiza coherencia y
   hace que la lista de secretos sea auditable en un solo sitio.
   Donde esta: `crates/runtime/src/redaction.rs`.

2. **El perfil de herramientas se NORMALIZA al cargar, y los perfiles retirados se declaran en
   vez de borrarse.**
   `crates/protocol/src/config.rs` tiene `normalize_tool_profile()`,
   `deserialize_tool_profile()` y la constante `RETIRED_COMPAT_PROFILE`.
   Por que es buena: normalizar al cargar significa que el resto del sistema solo ve el
   vocabulario canonico, y no tiene que defenderse de tres formas de escribir lo mismo. Y
   nombrar un perfil retirado (en vez de borrarlo) permite seguir aceptando configuraciones
   antiguas sin reactivarlos, que es la forma correcta de migrar un formato de configuracion
   sin romper a los usuarios.
   Donde esta: `crates/protocol/src/config.rs`.

3. **Cada tarea delegada deja un EXPEDIENTE en disco, con un fichero por aspecto.**
   `crates/agent/src/store.rs` define la convencion
   `GLD_HOME/agents/<id de proyecto>/<id de tarea>/` con `TASK_FILE` (la tarea),
   `PROMPT_FILE` (la peticion), `STDOUT_FILE` y `STDERR_FILE` (la salida),
   `RESULT_FILE` (el resultado) y `DIFF_FILE` (el diff), mas `State`,
   `Review`, `TaskGrant` y `FileStat`, con `valid_id()` para validar
   identificadores.
   Por que es buena: convierte "el agente hizo algo" en un artefacto inspeccionable por una
   persona, sin depender del historial de la sesion. El expediente sobrevive a la sesion, se
   puede revisar (el `Review`), y se puede automatizar (el `DIFF_FILE` es lo que
   se revisa). El identificador validado evita que una ruta malformada escape del directorio.
   Donde esta: `crates/agent/src/store.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `crates/redact` + `rust-core/src/api_key.rs` +
  `rust-core/src/android.rs`.**
  La idea del criterio unico de secreto. Concreto: un unico modulo que decide si un nombre de
  variable de entorno o una cadena de texto contiene algo sensible, usado tanto al construir el
  entorno de un subproceso (`root_exec()` en `android.rs`) como al redactar logs y
  trazas (`llm_gateway.rs: anotar_traza()`, `audit.ndjson`). Ganancia: el conjunto
  de secretos protegidos es el mismo en los dos caminos, y se puede auditar en un solo sitio.
- **Punto de integracion secundario: `rust-core/src/agent_mejora.rs`.**
  La idea del expediente por tarea. Concreto: en lugar de una nota markdown suelta, cada tarea
  que el daemon ejecuta deja un directorio con los mismos ficheros: la peticion, la salida, el
  resultado y el diff. La nota de aprendizaje se derivaria de ahi (y el motor de gates podria
  verificar el expediente). Ganancia: "por que el agente hizo esto" deja de depender de la
  sesion.
- **Tercero: `rust-core/src/tool_policy.rs`.**
  La idea de normalizar el perfil de herramientas al cargar y de declarar los perfiles
  retirados. Concreto: un `normalize_tool_profile()` que de a todos los perfiles un
  vocabulario unico, y un registro de los perfiles que el daemon ya no acepta (para explicar el
  motivo en vez de ignorar la opcion).
- **Tambien: `crates/core/src/nodes/proxy.rs`** ("el emparejamiento y la conexion larga
  comparten una unica decision de proxy") es un recordatorio util: cuando dos caminos de
  codigo distintos toman la misma decision, esa decision debe ser una sola funcion.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `crates/runtime/src/redaction.rs` (`looks_like_secret_name, redact_text`) -> `crates/redact/src/lib.rs`
- `crates/protocol/src/config.rs` (`normalize_tool_profile, deserialize_tool_profile, RETIRED_COMPAT_PROFILE`) -> `rust-core/src/tool_policy.rs`
- `crates/agent/src/store.rs` (`AgentTask, TASK_FILE, PROMPT_FILE, RESULT_FILE, DIFF_FILE`) -> `rust-core/src/agent_mejora.rs`
- `crates/core/src/nodes/proxy.rs` (`Proxy, for_hub`) -> `rust-core/src/android.rs`

## Riesgos

- **Licencia Apache-2.0** (fichero `LICENSE` de la raiz, leido; cabecera "Apache License Version 2.0"). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` con atribucion y aviso de cambios (NOTICE) en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Riesgo de seguridad propio, y grande:** el propio README avisa de que **no es un sandbox**:
  los comandos se ejecutan con la cuenta del usuario. MegaDaemon tiene una posicion mas
  estricta y mejor definida (root con timeout, `sh_quote()`, auditoria, confirmacion
  destructiva), asi que cualquier idea que se tome debe entrar por esas vias, nunca por el
  camino de "ejecuta y ya". La idea del expediente y del criterio de secreto si se trasplantan
  bien.
- **Madurez:** 0 estrellas, 0 issues, creado el 2026-09-04. Ademas el README esta escrito en
  chino y empieza con una nota de estado interna ("D18"), lo que sugiere un proyecto en curso
  con su propio sistema de tickets.
- **Limites del analisis:** se leyeron el README (4.3 KB) y la superficie publica de 22 ficheros
  Rust de 552. No se leyeron las implementaciones ni `docs/security.md` ni
  `docs/concepts.md`, que son precisamente los documentosinteresting. El comportamiento
  exacto es NO VERIFICADO.
