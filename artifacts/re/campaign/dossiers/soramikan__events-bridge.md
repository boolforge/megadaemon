# soramikan/events-bridge

- URL: https://github.com/soramikan/events-bridge
- License: ninguna (sin fichero LICENSE en el arbol) | Language: Rust | Stars: 0 | Last push: 2026-11-25
- Size: 70 files

## Que es

Un demonio en Rust que recoge eventos de Orca (T3 Code) y de GitHub (sesion completada, fallida
o esperando aprobacion; CI fallida; revision solicitada; PR fusionado), los **normaliza**, y los
entrega a ChatGPT (dots / Work) mediante webhooks firmados, siguiendo el borrador MCP Events
(SEP-3415) y el estilo de implementacion de OpenAI.
Un solo binario con tres subcomandos: `hub`, `edge` y `stdio`. Las
suscripciones, los eventos y el estado de entrega se persisten en SQLite, de modo que tras un
reinicio se reanuda desde lo no entregado. La entrega va firmada con HMAC-SHA256 (Standard
Webhooks) y con reintento de backoff exponencial.

## Stack

- Rust, un solo binario con subcomandos `hub` / `edge` / `stdio`.
- SQLite para persistir suscripciones, eventos y estado de entrega.
- MCP Streamable HTTP (`/mcp`) con `initialize` y `server/discover` publicando
  `capabilities.events`, mas las herramientas `events/list`, `events/subscribe` y
  `events/unsubscribe`.
- Standard Webhooks: firma `whsec_` con HMAC-SHA256.
- Configuracion TOML (`src/config.rs`).
- Documentacion de diseno en `docs/DESIGN.md`, `docs/ORCA-COLLECTOR.md`,
  `docs/CLAUDE-CONSUMER.md`, `docs/CHATGPT-SETUP.md`.

## Arquitectura

- **Configuracion** (`src/config.rs`, `70 KB`): `Config`, `PayloadConfig`,
  `ServerConfig`, `EdgeConfig`, `DatabaseConfig`, `AuthConfig`,
  `OAuthConfig`, `OAuthClientConfig`, `SubscriptionConfig`,
  `ConsumerFiltersConfig`, `ConsumerProfileConfig`, `resolve_consumer_profile()`,
  `DeliveryConfig`, `CollectorsConfig`, `OrcaCollectorConfig`,
  `T3CollectorConfig`, `GitHubCollectorConfig`, `LoggingConfig`, con topes
  `MAX_WEBHOOK_BODY_BYTES`, `DEFAULT_MAX_EDGE_BODY_BYTES`,
  `MAX_GITHUB_WEBHOOK_BODY_BYTES` y el enum `EventDisposition`.
- **Normalizacion de GitHub** (`src/collectors/github_state.rs`, `48 KB`):
  `FAILURE_CONCLUSIONS`, `is_failure_conclusion()`, `normalize_webhook()`,
  `normalize_webhook_with_excerpt_max_chars()`, `workflow_failed_event()`,
  `pr_merged_event()`, `review_requested_event()`, `reviewer_key()`,
  `reviewer_name()`, `bound_summary()`, `bounded_display()`, `bounded_url()`,
  `valid_identifier()`, `repository_full_name()`, `parse_actions_run_ref()`, y
  topes por campo (`MAX_SUMMARY_JSON_BYTES`, `MAX_DISPLAY_BYTES`, `MAX_URL_BYTES`,
  `MAX_IDENTIFIER_BYTES`, `MAX_EVENT_PAYLOAD_BYTES`,
  `DEFAULT_ERROR_EXCERPT_MAX_CHARS`).
- **Derivacion de eventos de T3 Code** (`src/collectors/t3_state.rs`, `35 KB`):
  `T3SourceEvent`, `T3Reducer`, `run_summary()`, `run_event_title()`,
  `approval_title()`.

## Las tres mejores ideas

1. **La verificacion del callback se hace en capas, y ninguna capa se fia de la anterior.**
   El README enumera la cadena: validacion del formato `whsec_`, HTTPS obligatorio, resolucion
   DNS limitada a direcciones publicas, **pinning de IP** y prohibicion de redirecciones, y
   confirmacion por eco de un reto firmado.
   Por que es buena: cada capa cierra un ataque distinto. El formato del secreto evita errores
   de configuracion; HTTPS evita el escucha pasivo; la IP publica evita el SSRF a la red interna;
   el pinning evita el DNS rebinding; la prohibicion de redirecciones evita el redireccion a
   un destino interno; y el reto firmado demuestra que el extremo es quien dice ser.
   Donde esta: la logica de verificacion del endpoint de callbacks y `src/config.rs`
   (`AuthConfig`, `OAuthClientConfig`).

2. **Un evento por entrega, con el cuerpo acotado, y reintento con backoff.**
   El README lo formula como "1 peticion = 1 evento" con entrega firmada y un limite de cuerpo de
   256 KiB, y reintentos con backoff exponencial ante 5xx y 429. El estado de entrega se
   persiste en SQLite, de modo que un reinicio reanuda desde lo no entregado.
   Por que es buena: un evento por entrega hace que el reintento sea idempotente por
   construccion (reintentar el mismo evento, no reintentar un lote), que el cuerpo tenga que
   caber en un limite concreto, y que el estado pendiente sobreviva al reinicio. El lote, en
   cambio, obliga a deduplicar dentro del receptor.
   Donde esta: la parte de entrega del demonio (`hub`) y `DeliveryConfig`.

3. **Normalizar con un tope POR CAMPO y un conjunto cerrado de "esto es un fallo".**
   `src/collectors/github_state.rs` no aplica un limite global: cada campo tiene el suyo
   (`bound_summary()`, `bounded_display()`, `bounded_url()`,
   `valid_identifier()`, `MAX_DISPLAY_BYTES`, `MAX_URL_BYTES`,
   `MAX_IDENTIFIER_BYTES`, `MAX_EVENT_PAYLOAD_BYTES`), y el criterio de fallo es un
   **conjunto cerrado** (`FAILURE_CONCLUSIONS` + `is_failure_conclusion()`) en vez
   de una heuristica. Ademas hay variantes con parametro
   (`normalize_webhook_with_excerpt_max_chars()`,
   `workflow_failed_event_with_excerpt_max_chars()`).
   Por que es buena: un limite global obliga a elegir el minimo y penaliza todo; un limite por
   campo expresa la politica real ("el titulo puede ser largo, la URL no"). Y un conjunto
   cerrado de conclusiones de fallo evita depender de una cadena de texto libre del proveedor.
   Donde esta: `src/collectors/github_state.rs` y `src/collectors/t3_state.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/cockpit_server.rs` y cualquier endpoint
  que reciba eventos.**
  La cadena de verificacion de callbacks es lo que necesita cualquier superficie HTTP del daemon
  que acepte peticiones de fuera (el cockpit, el puente MITM, los webhooks de Antigravity).
  Concreto: fail-closed ya existe (`X-Seere-Auth-Token`, token 0600); lo que se anade es
  la capa de SSRF: si el endpoint acepta una URL de destino (por ejemplo "notificar a este
  webhook"), hay que resolverla, comprobar que es publica, fijar la IP y prohibir redirecciones.
  Ganancia: el daemon no se convierte en un proxy hacia la red interna del movil.
- **Punto de integracion secundario: `rust-core/src/alerts.rs`.**
  El formato de evento normalizado con tope por campo y con un conjunto cerrado de "esto es un
  fallo" encaja con el modulo de alertas, que ya declara formato estable y parseable con
  severidad, origen, instante y detalle. Concreto: que el catalogo de eventos del daemon tenga
  la misma disciplina: un nombre por evento, un conjunto cerrado de condiciones, y limites
  por campo. Ganancia: las alertas dejan de ser texto libre y se pueden filtrar y agrupar.
- **Tercero: `rust-core/src/task_scheduler.rs`.** La idea de "un evento por entrega, con
  estado de entrega persistido" encaja con la cola: cada tarea que deba notificar a un cliente
  externo (por ejemplo el cockpit o un canal de mensajeria) es un evento con estado de entrega
  propio, reintento con backoff y reanudacion tras reinicio. Ya existe
  `rust-core/src/messaging.rs` con su buzon de sincronizacion: la idea anade la
  verificacion de que la entrega llego.
- **Tambien: la idea de reducir eventos a un`EventDisposition`** (enum de disposicion) y de
 )`resolve_consumer_profile()`, que resuelve el perfil de un consumidor: cada consumidor
  recibe un subconjunto. En MegaDaemon, el cockpit y el MCP verian subconjuntos distintos del
  mismo estado.
- **Alcance del puerto:** sin fichero LICENSE no hay cesion de derechos: el puerto es la REIMPLEMENTACION del comportamiento (200-400 lineas por idea) en los modulos destino del bloque de puerto; de las citas se toman la idea y los nombres, no el codigo.

**Puerto directo:**

Sin cesion de derechos: las lineas siguientes son el mapa de QUE reproducir y DONDE, no de fichero a copiar (reimplementacion de 200-400 lineas por idea).

- `src/collectors/github_state.rs` (`normalize_webhook, bound_summary, bounded_url, is_failure_conclusion`) -> `rust-core/src/alerts.rs`
- `src/collectors/t3_state.rs` (`T3Reducer, run_event_title`) -> `rust-core/src/task_scheduler.rs`
- `src/config.rs` (`MAX_WEBHOOK_BODY_BYTES, EventDisposition`) -> `rust-core/src/capability.rs`

## Riesgos

- **Sin fichero LICENSE en el arbol: no hay cesion de derechos, no hay permiso de copiar.** El puerto practico es reimplementar: 200-400 lineas por idea, tomando la idea y el comportamiento medido de los ficheros y simbolos citados.
- **Portabilidad del codigo:** sin permiso de copiar; lo que se lleva es una reimplementacion de 200-400 lineas por idea hacia `rust-core/src/alerts.rs`, `rust-core/src/task_scheduler.rs`, `rust-core/src/capability.rs`. Lo que se cita (fichero y simbolo) es la guia de QUE reproducir y DONDE, no codigo a copiar.
- **Madurez:** 0 estrellas, 0 issues, creado el 2026-11-15 con push del 2026-11-25. Proyecto
  muy reciente y sin uso.
- **Limites del analisis:** se leyeron el README (6.5 KB, en japones) y la superficie publica de 22
  ficheros Rust de 70. No se leyeron las implementaciones de `src/config.rs` (`70 KB`)
  ni de los colectores, ni `docs/DESIGN.md`. La cadena de verificacion de callbacks es
  verificada por el README; su implementacion es NO VERIFICADA.
