# MarsLuay/chatgpt-queue-optimizer

- URL: https://github.com/MarsLuay/chatgpt-queue-optimizer
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 120 files

## Que es

Una extension de navegador que aporta dos cosas a ChatGPT (y a Gemini y Claude, con soporte
parcial): una **cola de prompts** que se ejecutan uno detras de otro, y un optimizador que
reduce el coste de interfaz en las conversaciones largas cargando solo la ventana reciente.
El nucleo esta en Rust compilado a WASM (`rust/`), con un envoltorio de extension en
TypeScript. Chrome MV3 es el objetivo principal; Firefox 140+ se soporta con un build generado
y un instalador propio.

## Stack

- Rust -> WASM: `rust/queue_engine.rs`, `rust/queue_schema.rs`,
  `rust/optimizer_core.rs`, `rust/provider_observation.rs`,
  `rust/provider_bridge.rs`, `rust/background_controller.rs`,
  `rust/background_runtime.rs`, `rust/background_schedule.rs`.
- Build del modulo WASM con un binario Rust propio:
  `cargo run --release --manifest-path Installers/native/Cargo.toml -- build`.
- Capa de interoperabilidad con IndexedDB generada automaticamente:
  `Installers/native/src/history_store_bindings.rs` (`generate()`, `OUTPUT`).
- Manifest V3 de Chrome; empaquetado especifico por navegador; instaladores con
  diagnostico en `build/installer.log` y enlaces de ayuda en
  `build/installer-help-links.txt`.

## Arquitectura

- **ABI canonica de la cola** (`rust/queue_schema.rs`): "ABI canonico y descriptores de
  campos durables"; la constante `ABI` (version del formato), el tipo `DurableField` y
  la lista `DURABLE_FIELDS`. Es el contrato que comparten el motor y lo que persiste.
- **Motor de cola** (`rust/queue_engine.rs`, `169 KB`): con submodulos
  `browser_api`, `lite_workspace`, `queue_schema`, `background_controller`,
  `background_runtime`, `command_identity`, `recovery_effects`,
  `background_schedule`, `worker_collections`, `diagnostic_records`,
  `scheduled_transaction`, `durable_projection`, `dom_facts`,
  `diagnostic_text`, `diagnostic_walk`, `presentation_batch`, `live_state`,
  y}`final_native_policy_tests`.
- **Politica de ventana de conversacion** (`rust/optimizer_core.rs`): "politica de ventana
  de conversacion sin asignaciones para la extension"; `MIN_RECENT`, `DEFAULT_WINDOW`,
  `DEFAULT_BATCH`.
- **Observacion del proveedor** (`rust/provider_observation.rs`, `14 KB`):
  `GENERIC_PROGRESS`, `GENERIC_ERRORS`, `TURN_CACHE_LIMIT`, `TURN_PREFIX`.
  Y el puente (`rust/provider_bridge.rs`): "decisiones de cache del proveedor y observacion
  del ultimo turno"; los handles del DOM se mantienen como `static mut`.
- **Trabajo en segundo plano** (`rust/background_controller.rs`): "ejecucion en segundo
  plano, confirmacion de respuesta y politica de checkpoint"; `rust/background_schedule.rs`:
  "guardas de peticion programada y de liquidacion"; `rust/background_runtime.rs`:
  `ResponseWait`, `DispatchStage`.

## Las tres mejores ideas

1. **Un ABI de cola canonico y versionado, con la lista de campos durables declarada.**
   `rust/queue_schema.rs` define una constante `ABI` (la version del contrato), el
   tipo `DurableField` y la coleccion `DURABLE_FIELDS`. El motor de cola
   (`rust/queue_engine.rs`, con su submodulo `queue_schema`) y la capa que persiste
   comparten ese contrato, de modo que "que campos sobreviven a un reinicio" es una lista, no
   una convencion.
   Por que es buena: en cualquier sistema con estado persistente, el fallo tipico es que un
   campo nuevo se usa en el codigo pero no se persiste, o se persiste sin migrar. Con un ABI
   versionado y una lista declarativa de campos durables, ambos fallos son detectables y el
   formato se puede migrar de forma explicita.
   Donde esta: `rust/queue_schema.rs` y `rust/queue_engine.rs`.

2. **Liquidacion con confirmacion, y guardas de peticion programada.**
   `rust/background_schedule.rs` define "guardas de peticion programada y de liquidacion" y
   `rust/background_controller.rs` "ejecucion en segundo plano, confirmacion de respuesta y
   politica de checkpoint", con `DispatchStage` y `ResponseWait` en
   `rust/background_runtime.rs` y los efectos de recuperacion en `recovery_effects.rs`.
   Por que es buena: el fallo tipico del trabajo asincrono es marcar algo como hecho sin que
   haya pasado. Aqui hay etapas explicitas de despacho, una **confirmacion** de que la respuesta
   llego, y una politica de checkpoint y de recuperacion: si el navegador se cierra a mitad, el
   sistema sabe en que etapa estaba y que hacer.
   Donde esta: `rust/background_controller.rs`, `rust/background_schedule.rs`,
   `rust/background_runtime.rs`, `rust/queue_engine.rs` (submodulo
   `recovery_effects`).

3. **Politica de ventana sin asignaciones y observacion generica del proveedor.**
   `rust/optimizer_core.rs` implementa la ventana de conversacion "sin asignaciones" (sin
   asignar memoria) con `MIN_RECENT`, `DEFAULT_WINDOW` y `DEFAULT_BATCH`, y
   `rust/provider_observation.rs` define marcadores genericos (`GENERIC_PROGRESS`,
   `GENERIC_ERRORS`) para observar el avance de **cualquier** proveedor con las mismas
   reglas, mas una cache de turnos con `TURN_CACHE_LIMIT` y `TURN_PREFIX`.
   Por que es buena: dos cosas. Una: la politica de ventana se decide con una politica y un
   presupuesto, no con lo que quepa en memoria; el limite es explicito. Dos: observar el avance
   de forma generica (progreso / errores) permite la misma logica para ChatGPT, Gemini y Claude,
   que es lo que hace posible una extension que soporta varios.
   Donde esta: `rust/optimizer_core.rs`, `rust/provider_observation.rs`,
   `rust/provider_bridge.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/task_scheduler.rs`.**
  La idea del ABI versionado con campos durables declarados encaja con el journal del
  planificador, que es NDJSON y cuya forma ha ido creciendo. Concreto: una constante de
  version del formato del journal y una lista de campos durables por tipo de `Task`, mas
  una comprobacion de que lo que se escribe esta en esa lista. Ganancia: las migraciones dejan
  de ser un acto de fe y los campos olvidados se detectan.
- **Punto de integracion secundario: `rust-core/src/task_scheduler.rs` y `rust-core/src/job_queue.rs`.**
  La liquidacion con confirmacion (etapas de despacho, confirmacion de respuesta, checkpoint y
  efectos de recuperacion) es mas precisa que el modelo actual de estados
  (`pending/claimed/running/done/failed`). Concreto: separar `done` de
  `confirmed`, con un estado intermedio y una regla de recuperacion que reintente solo
  lo que no llego a confirmarse. Ganancia: se elimina la clase de tareas "hechas" que en
  realidad se perdieron, tipica en un movil que se duerme.
- **Tercero: `rust-core/src/llm_gateway.rs` y `rust-core/src/agent_digest.rs`.**
  La observacion generica de proveedor (progreso / errores, con cache de turnos acotada) es el
  patron que necesita el gateway, que hoy habla con Gemini, OpenAI y otros. Concreto: una
  capa de observacion que traduzca cada proveedor a los mismos dos o tres eventos (avanza,
  error, turno cerrado), de modo que el resto del daemon no sepa quien esta hablando.
  La idea de "sin asignaciones" aplica a la cache de contexto del movil, donde la memoria es
  el recurso escaso.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `rust/queue_schema.rs` (`ABI, DurableField, DURABLE_FIELDS`) -> `rust-core/src/task_scheduler.rs`
- `rust/background_controller.rs` (`confirmacion de respuesta y politica de checkpoint`) -> `rust-core/src/task_scheduler.rs`
- `rust/background_schedule.rs` (`cpo_background_schedule_guard`) -> `rust-core/src/task_scheduler.rs`
- `rust/optimizer_core.rs` (`MIN_RECENT, DEFAULT_WINDOW, DEFAULT_BATCH`) -> `rust-core/src/llm_gateway.rs`


**Puerto aplicado (tanda 5):** la idea ya vive en el daemon: modulo nuevo `rust-core/src/esquema_durable.rs` (no se edita a bruto `rust-core/src/task_scheduler.rs, que es compartido), con 6 tests en el crate aislado (al mutar el codigo cae el test) y el `pub mod` en el commit 182d837.

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Portabilidad del codigo:** puerto directo a `rust-core/src/task_scheduler.rs`, `rust-core/src/llm_gateway.rs`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Madurez:** 0 estrellas, 0 issues, creado el 2026-05-05 con push del 2026-12-03. El README es
  enorme (46 KB) y muy detallado, lo que sugiere un proyecto mantido con ganas, pero sin uso
  verificable.
- **Riesgo tecnico: un modulo de 169 KB** (`rust/queue_engine.rs`) con `static mut`
  declarado (el propio repo lo admite en `provider_bridge.rs`: "los handles del DOM se
  mantienen como static mut"). Es una superficie de datos inseguros que no hay que replicar.
- **Limites del analisis:** se leyeron el README (primeros 2300 caracteres de 46171) y la
  superficie publica de 22 ficheros Rust de 120. No se leyeron las implementaciones del motor ni
  de los modulos de segundo plano. El comportamiento exacto es NO VERIFICADO.
