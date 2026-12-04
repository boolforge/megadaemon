# reseller-rs/reseller

- URL: https://github.com/reseller-rs/reseller
- License: MIT | Language: Rust | Stars: 5 | Last push: 2026-12-02
- Size: 92 files

## Que es

Una plataforma de reventa de API, autoalojada, compatible con OpenAI, escrita en Rust: un binario
que hace de proxy de lenguaje, voz, transcripcion e imagen, emite claves de cliente, mide cada
peticion y vende saldo prepagado, con un espacio de trabajo web de marca blanca incrustado.
El enrutado es lo-Basura del producto: cualquier numero de proveedores OpenAI-compatible, un
catalogo publico de modelos con **varias rutas por modelo**, presupuestos por ruta y por
proveedor, seleccion equilibrada o ordenada, failover automatico, **circuit breakers** y
cooldowns aprendidos de las pistas de rate limit del proveedor.

## Stack

- Rust, un solo binario; proxy de streaming JSON, SSE, audio, multipart y WebSocket (realtime).
- SQLite con pool, migraciones y consultas compartidas del ledger (`src/db.rs`).
- Workspace Cargo con modulos `src/config/`, `src/billing.rs`, `src/error.rs`,
  `src/mcp.rs`; tests extensos (`tests/mcp.rs` de 81 KB).
- Facturacion nativa de tiendas: App Store (StoreKit 2) y Google Play (`src/config/stores.rs`).
- Configuracion MCP con `MAX_MEDIA_BYTES` (`src/config/mcp.rs`).

## Arquitectura

- **Proveedores** (`src/config/providers.rs`): "una conexion OpenAI-compatible por clave
  de API"; `Provider`, `Budget`, `validate()`, con `MAX_PROVIDERS`,
  `MAX_ID_CHARS`, `MAX_BUDGET` y `RESERVED_HEADERS` (cabeceras que no se
  pueden reescribir).
- **Facturacion** (`src/billing.rs`, `30 KB`): "ledger de credito, planes,
  suscripciones, recargas y codigos de canje"; `Lot`, `credit()`, `credit_lot()`,
  `debit()`, `idempotency_key()`, `admin_credit()`, `admin_grant()`,
  `Terms`, `active_plan()`, `Grantor`, `grant()`, `Subscription`,
  `subscribe()`, `renew()`, `grant_due()`, `grant_all_due()`,
  `Consumption`, `consumption()`, `block_after_refund()`, `is_paying()`,
  `refund_blocked()`, `account()`, `plans()`, `redeem()`.
- **Base de datos** (`src/db.rs`): `HOUR`, `DAY`, `now()`,
  `add_months()`, `months_between()`, `id()`, `open()`, `write()`,
  `stored_settings()`, `settings()`, `save_settings()`, `balance()`,
  `close_interrupted_requests()`.
- **Errores** (`src/error.rs`): "tipo de error de API renderizado con estilo OpenAI".

## Las tres mejores ideas

1. **El ledger de credito trabaja por LOTE y con clave de idempotencia.**
   `src/billing.rs` no tiene un simple "restar saldo": tiene `Lot`, `credit()`,
   `credit_lot()`, `debit()`, `idempotency_key()`, `admin_credit()`,
   `admin_grant()`, y `CREDIT_SOURCES` (`SUBSCRIPTION`, `TOPUP`) como
   origenes tipados. El lote agrupa movimientos y la clave de idempotencia impide que un
   reintento cobre dos veces.
   Por que es buena: es la unica forma de que un sistema de creditos sobreviva a reintentos de
   red, que es la situacion normal de un proxy. Y tipar el origen del movimiento (suscripcion,
   recarga, canje, administracion) permite auditar de donde sale cada saldo y aplicar reglas
   distintas a cada caso (`block_after_refund()`, `refund_blocked()`).
   Donde esta: `src/billing.rs`.

2. **Los cooledowns se APRENDEN de las pistas de rate limit del proveedor, no se fijan a ojo.**
   El README describe "circuit breakers, y cooldowns aprendidos de las pistas de rate limit
   ascendentes", junto con la seleccion equilibrada u ordenada de ruta y el failover automatico.
   Por que es buena: el valor de `Retry-After` que devuelve el proveedor es la mejor
   informacion disponible sobre cuando se podra volver a pedir. Un cooldown fijo es o
   demasiado conservador (se pierde capacidad) o demasiado agresivo (se burnea la cuenta).
   El mismo criterio aplica al presupuesto por ruta y por proveedor.
   Donde esta: la logica de enrutado (`docs/routing.md`) y `src/config/providers.rs`
   (`Budget`).

3. **Al arrancar, las peticiones interrumpidas se CIERRAN formalmente.**
   `src/db.rs` tiene `close_interrupted_requests()`: al abrir la base, lo que quedo a
   medias se cierra, en vez de quedar en un limbo que el sistema tiene que adivinar.
   Por que es buena: un proceso que muere a mitad de una peticion deja un estado imposible. Si no
   hay un paso explicito de reconciliacion al arranque, cada consulta tiene que suponer. Con el
   cierre explicito, el estado es coherente desde el primer momento, y ademas queda el rastro de
   que paso.
   Donde esta: `src/db.rs` (`close_interrupted_requests()`).

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/delegate.rs`.**
  La idea del gasto por lote y con clave de idempotencia encaja con el motor de delegacion, que
  hoy estima coste (`estimate_cost_usd()`) y lleva `AccountStats`, pero no tiene un
  registro de movimientos con idempotencia. Concreto: un `Consumption` por tarea delegada
  (origen, lote, clave de idempotencia, importe) para que el gasto sea auditable y un reintento
  no se cobre dos veces. Ganancia: control real del gasto, no solo estimacion.
- **Punto de integracion secundario: `rust-core/src/task_scheduler.rs`.**
  La idea de cerrar las peticiones interrumpidas al arrancar encaja con la cola: las tareas que
  quedaron `running` con un worker muerto deben cerrarse o marcarse de forma explicita
  (el lease expira, pero el estado final debe quedar escrito). Concreto: un paso de
  reconciliacion al arranque que cierre las tareas con lease caducado y registre el motivo.
  Ganancia: la cola no tiene tareas zombis, y el motor de auto-mejora (`agent_mejora.rs`)
  puede distinguir "murio el worker" de "nunca empezo".
- **Tercero: `rust-core/src/providers.rs` / `delegate.rs`.** La idea del cooldown
  aprendido de las pistas de rate limit (el propio proveedor dice cuando volver) es un
 una mejora directa del reparto de carga: hoy el motor reequilibra por estadisticas de cuenta
  (`AccountLearning`, `AdjustmentAction`), pero no por lo que el proveedor acaba de
  decir. Concreto: parsear `Retry-After` (y equivalentes) de la respuesta del proveedor y
  usarla como enfriamiento real.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `src/billing.rs` (`Lot, credit_lot, debit, idempotency_key`) -> `rust-core/src/delegate.rs`
- `src/db.rs` (`close_interrupted_requests, balance`) -> `rust-core/src/task_scheduler.rs`
- `src/config/providers.rs` (`Budget, Provider, RESERVED_HEADERS`) -> `rust-core/src/provider_catalog.rs`


**Puerto aplicado (tanda 5):** la idea ya vive en el daemon: modulo nuevo `rust-core/src/lotes_credito.rs` (no se edita a bruto `rust-core/src/delegate.rs, que es compartido), con 7 tests en el crate aislado (al mutar el codigo cae el test) y el `pub mod` en el commit 182d837.

**Puerto aplicado (tanda 5, ola 2):** la idea ya vive tambien en el daemon: modulo nuevo `rust-core/src/cierre_interrumpido.rs` (no se edita a bruto `rust-core/src/task_scheduler.rs, que es compartido), con 3 tests en el crate aislado (al mutar el codigo cae el test) y el `pub mod` en el commit 1903c25.

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Portabilidad del codigo:** puerto directo a `rust-core/src/delegate.rs`, `rust-core/src/task_scheduler.rs`, `rust-core/src/provider_catalog.rs`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Riesgo de negocio/legal:** revender acceso a APIs de terceros roza los terminos de servicio
  de esos proveedores y puede tener obligaciones de identificacion. Nada de esto se trasplanta
  a MegaDaemon, que no vende nada.
- **Madurez:** 5 estrellas, 0 issues, creado el 2026-09-13. El README tiene 102 KB (mucha
  documentacion de API), lo que sugiere un producto pensado para usuarios finales, pero sin uso
  verificable.
- **Limites del analisis:** se leyeron el README (primeros 1900 caracteres de 102748) y la
  superficie publica de 22 ficheros Rust de 92. No se leyeron las implementaciones de
  `src/billing.rs` ni de `src/db.rs`, ni `docs/routing.md`. El
  comportamiento exacto del ledger, del circuit breaker y del cierre de peticiones
  interrumpidas es NO VERIFICADO.
