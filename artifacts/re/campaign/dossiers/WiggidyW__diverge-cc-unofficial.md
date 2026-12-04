# WiggidyW/diverge-cc-unofficial

- URL: https://github.com/WiggidyW/diverge-cc-unofficial
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 59 files

## Que es

Un agente no oficial de **Diverge** que ejecuta Claude Code: cada ejecucion se le pasa a Claude
Code, y las herramientas de Claude Code son las herramientas que el agente expone.
El README es explicito en tres cosas: no esta hecho, avalado ni soportado por Anthropic; los
terminos de Claude Code se aplican al usuario; y la imagen **no contiene Claude Code**, el agente
lo instala desde el registro de npm.
Nacio como copia del agente `cc` del repositorio de Diverge.

## Stack

- Rust; configuracion del agente por argumentos de plantilla en JSON: `model` (obligatorio),
  `tools`, `thinking`, `effort`, `dependencies`.
- **Ningun argumento es una credencial**: Claude Code inicia sesion por su cuenta.
- La instalacion de Claude Code se cachea en la **base de datos de la imagen**, no en un volumen
  compartido.
- Webhooks de control con vocabulario de permisos y reglas
  (`src/response/control/config.rs`).

## Arquitectura

- **Caché de instalacion** (`src/install/store.rs`): "las dos tablas de la cache, en la base
  de datos de la imagen"; `SCHEMA_LOCK`, `CREATE_INSTALLS`, `CREATE_CHUNKS`,
  `STATE`, `TOUCH`, con `ensure()`, `state()` y `touch()`.
- **Cobro del API** (`src/response/message/usage.rs`): "lo que la API facturo";
  `Usage`, `IterationUsage`, `ServerToolUse`, `CacheCreation`,
  `DeltaUsage`.
- **Bloqueo de ejecucion** (`src/claim.rs`): "el bloqueo de ejecucion: una ejecucion a la
  vez, y nunca un rechazo para una ejecucion"; `PHASE`, `SETTLED`, `Claim`,
  `Busy`. Y el verbo de encolado en `src/spawn/enqueue.rs` (`Closed`,
  `enqueue()`).
- **Continuacion** (`src/continuation.rs`, `11 KB`): "lo que una continuacion de
  Claude Code guarda: un sistema de ficheros"; `CONFIG_DIR`, `Continuation`,
  `ContinuationFile`.
- **Vocabulario de control** (`src/response/control/config.rs`, `13 KB`):
  `PermissionUpdate`, `PermissionRuleValue`, `PermissionBehavior`,
  `PermissionUpdateDestination`, `HookEvent`, `HookCallbackMatcher`,
  `AgentDefinition`, `AgentMcpServerSpec`, `AgentMemoryScope`, `Effort`,
  `EffortLevel`, `McpServerConfig`, `SseType`, `HttpType`,
  `SdkType`, `StdioType`, y las operaciones de reglas (`AddRulesType`,
  `ReplaceRulesType`, `RemoveRulesType`, `SetModeType`,
  `AddDirectoriesType`, `RemoveDirectoriesType`).
- **Identidad de sesion** (`src/spawn/session_id.rs`): "el id de la sesion: lo unico que
  este contenedor cachea"; `SESSION_ID`, `session_id()`, `remember()`.

## Las tres mejores ideas

1. **Instalar una vez por maquina: el primero instala, los demas desempaquetan, y los que
   arrancan a la vez esperan UN solo candado.**
   El README lo describe con precision: "Claude Code se instala una vez para cada agente de la
   imagen. El primer agente que arranca instala la ultima version de npm y guarda la instalacion
   en la base de datos de la imagen. Cada otro agente la desempaqueta y no descarga nada. Los
   agentes que arrancan juntos esperan en un candado, y solo el primero instala." Ademas se
   comprueba version nueva cada 48 horas.
   En codigo: `src/install/store.rs` tiene las tablas `CREATE_INSTALLS` y
   `CREATE_CHUNKS`, un `SCHEMA_LOCK` y `touch()` para marcar el uso.
   Por que es buena: convierte "instalar" de una operacion repetida por todos en una operacion
   unica y cacheada, con un lock real para la concurrencia. En un daemon con varios agentes (o
   con varias instancias del mismo daemon) esto es la diferencia entre una descarga por proceso y
   una descarga por maquina.
   Donde esta: `src/install/store.rs` y la logica de arranque del agente.

2. **El bloqueo de ejecucion nunca rechaza: encola.**
   `src/claim.rs` lo dice en su comentario: "el bloqueo de ejecucion: una ejecucion a la
   vez, y nunca un rechazo para una ejecucion"; con `PHASE` y `SETTLED` para saber
   en que fase va, y `src/spawn/enqueue.rs` con el verbo `enqueue()` para el caso
   de que no se pueda entrar.
   Por que es buena: un "ocupado, reintenta" pierde trabajo. Un "ocupado, encolado" no lo
   pierde, y el sistema conserva el orden. Ademas `Busy` como tipo distinto de `Claim`
   hace que "estoy ocupado" sea un estado de primera clase y no un error.
   Donde esta: `src/claim.rs` y `src/spawn/enqueue.rs`.

3. **El desglose del coste: la creacion de cache es una partida propia, no un token mas.**
   `src/response/message/usage.rs` separa `Usage`, `IterationUsage`,
   `ServerToolUse`, `CacheCreation` y `DeltaUsage`.
   Por que es buena: el cache de prompt tiene su propio precio (generalmente distinto y a veces
   gratis) y su propia semantica (se escribe una vez, se reutiliza muchas). Mezclarlo en un
   contador unico impide responder a la pregunta que de verdad importa: "cuanto me ha ahorrado
   el cache". Separarlo permite ademas mostrar el descuento, que es el argumento de venta del
   propio producto.
   Donde esta: `src/response/message/usage.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/task_scheduler.rs`.**
  La idea del candado de instalacion unica es directamente aplicable: cuando varios agentes (o
  varios procesos del daemon, o varias instancias del movil) llegan a la vez a una operacion
  cara (instalar un APK, actualizar el daemon, preparar una imagen), solo uno debe hacerlo y el
  resto debe **esperar y reutilizar**, no repetir. Concreto: un candado con nombre (por tipo de
  recurso) y una entrada de cache con el resultado, con un TTL de revalidacion.
  Ganancia: se elimina una fuente de corrupcion y de gasto de red.
- **Punto de integracion secundario: `rust-core/src/task_scheduler.rs` y `rust-core/src/job_queue.rs`.**
  La idea de "ocupado, pero encolado" ya esta en la cola de MegaDaemon (que es la idea del
  encolado), pero el matiz util es el **tipo de estado**: `Busy` frente a `Claim`, y
  las fases (`PHASE`, `SETTLED`) como dato explicito. Concreto: que el estado de la
  tarea lleve la fase (despachada, confirmada, liquidada) en vez de un unico `running`.
  Ganancia: se puede reencolar, recuperar y medir con precision.
- **Tercero: `rust-core/src/delegate.rs`.**
  La idea del desglose del coste con `CacheCreation` como partida propia encaja con el
  motor de delegacion y su `estimate_cost_usd()`: separar el coste de la escritura de
  cache del coste de la lectura, y del gasto normal, permite calcular el ahorro real, que es
  un dato que el usuario valoraria.
- **Tambien: el vocabulario de control por webhooks** (`PermissionUpdate`,
  `HookEvent`, `AgentMemoryScope`, `SetModeType`) es un buen modelo para
  `rust-core/src/tool_policy.rs` y para las reglas de permisos de las tools MCP.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `src/install/store.rs` (`ensure, state, touch, SCHEMA_LOCK`) -> `rust-core/src/self_update.rs`
- `src/claim.rs` (`Claim, Busy, PHASE, SETTLED`) -> `rust-core/src/task_scheduler.rs`
- `src/spawn/enqueue.rs` (`enqueue`) -> `rust-core/src/job_queue.rs`
- `src/response/message/usage.rs` (`Usage, CacheCreation, DeltaUsage`) -> `rust-core/src/delegate.rs`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Portabilidad del codigo:** puerto directo a `rust-core/src/self_update.rs`, `rust-core/src/task_scheduler.rs`, `rust-core/src/job_queue.rs`, `rust-core/src/delegate.rs`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Madurez: praticamente nula.** Creado el 2026-12-03, el mismo dia de esta campana, 0 estrellas,
  0 issues, y el propio README dice que es una copia de otro agente. Tomar ideas de aqui es
  tomar ideas de un borrador.
- **Riesgo de dependencia de terceros:** la estrategia entera depende de la CLI de Claude Code y
  de su registro npm. Para MegaDaemon, cuya columna vertebral es Antigravity, la idea se
  traduce al equivalente local (instalar el binario propio una vez, cachearlo y reutilizarlo).
- **Limites del analisis:** se leyeron el README (3 KB) y la superficie publica de 22 ficheros
  Rust de 59. No se leyeron las implementaciones. El comportamiento del candado y del bloqueo
  es NO VERIFICADO en detalle, aunque la descripcion del README es muy explicita.
