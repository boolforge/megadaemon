# logicplanes/kaeso

- URL: https://github.com/logicplanes/kaeso
- License: MIT | Language: Rust | Stars: 65 | Last push: 2026-12-03
- Size: 8579 files

## Que es

Kaeso es un **gateway de IA autoalojado** en Rust: una sola API compatible con OpenAI, Anthropic,
Gemini y ElevenLabs delante de todos los proveedores y de tus propios servidores de modelos
(chat, embeddings, reranking, decisiones, imagen, video, voz, transcripcion y musica).
Incluye SSO, SCIM, roles, presupuestos, guardarrailes, rutas con alias, pools de claves, registro
de peticiones, un playground y un portal MCP. MIT, sin edicion de pago.
El problema que resuelve: el enrutado de peticiones entre proveedores y modelos con control de
presupuesto y de identidad, en tu propia infraestructura.

## Stack

- Workspace Cargo con crates: `kaeso-core`, `kaeso-server`, `kaeso-store`,
  `kaeso-codecs`, `kaeso-testkit`.
- Persistencia con PostgreSQL (`crates/kaeso-store/src/pg/`, por ejemplo
  `pg/usage_cost.rs`) y SQLite en el lado local.
- Helm y Kubernetes (topics del repo), deployment self-hosted.
- Fuzzing con `fuzz/fuzz_targets/` (por ejemplo `decode_openrouter_videos.rs`).
- Tests por crate y por servidor: `crates/kaeso-server/tests/server/`, `crates/kaeso-codecs/tests/`,
  `crates/kaeso-core/tests/supported_providers.rs`, `crates/kaeso-store/tests/custom_providers.rs`.

## Arquitectura

- **Catalogo de proveedores** (`crates/kaeso-core/src/provider.rs`, `257 KB`):
  `ProviderId` (+ `ProviderIdError`, `ID_PATTERN`, `ID_RULE`), `AuthStyle`,
  `AuthMethod`, `KeyPage`, `ServiceAccountSignIn`, `AccountSignIn`,
  `AccountScope`, `Regional`, `KeyEndpoint`, `EndpointProblem`,
  `ModelListing`, `ModelRoute`, `Provider`, `NativeDialect`, y las
  **egress por capacidad**: `RerankEgress`, `ImagesEgress`, `SpeechEgress`,
  `TranscriptionsEgress`, `VideosEgress`, `DecisionsEgress`. Lookup:
  `lookup()`, `provider()`, `known_ids()`, `ids()`, `BY_ID`, `PROVIDERS`.
- **Proveedores personalizados y dialectos** (`crates/kaeso-core/src/providers.rs`,
  `45 KB`): `GENERATION_DIALECTS`, `EMBEDDINGS_DIALECTS`, `COUNTING_DIALECTS`,
  `CustomProvider`, `Draft`, `Problem`, `ProviderRef`, `OrgProviders`,
  `CustomAuth`, `MediaApi`, `DecisionsFormat`, `ImagePlacement`.
- **Coste por proyecto** (`crates/kaeso-server/src/platform/usage_cost.rs` con
  `ProjectUsageCost`, `get_project()`, `ProjectUsageCostUpdate`,
  `update_project()`, persistido en `crates/kaeso-store/src/pg/usage_cost.rs`).
- **Banco de pruebas** (`crates/kaeso-testkit/src/mock_provider.rs`, `85 KB`):
  `MockProvider`, `Gate`, `Received`, `KEEP_RECEIVED`, `Ctx`,
  `kpp_fixtures()`.

## Las tres mejores ideas

1. **El catalogo no enumera proveedores: enumera CAPACIDADES y DIALECTOS.**
   El nucleo del enrutado son los tipos de salida (`RerankEgress`, `ImagesEgress`,
   `SpeechEgress`, `TranscriptionsEgress`, `VideosEgress`, `DecisionsEgress`)
   y el dialecto nativo de cada uno (`NativeDialect`, `GENERATION_DIALECTS`,
   `EMBEDDINGS_DIALECTS`, `COUNTING_DIALECTS`), con `ModelRoute` como la
   unidad de decision y `fetchable()` como filtro.
   Por que es buena: anadir un proveedor no es anadir una entrada a una lista, es describir que
   dialectos habla y que capacidades expone. El enrutado se hace por necesidad, no por marca.
   Es la diferencia entre un `if provider == "x"` disperso por el codigo y un catalogo que
   se puede consultar.
   Donde esta: `crates/kaeso-core/src/provider.rs` y `crates/kaeso-core/src/providers.rs`.

2. **Un proveedor falso programable con PUERTA (Gate) para poder probar el fallo.**
   `crates/kaeso-testkit/src/mock_provider.rs` define `MockProvider` con `Gate`,
   `Received`, `KEEP_RECEIVED` y `Ctx`: un proveedor de mentira que se puede
   **bloquear** en un punto concreto, registrar lo que recibio y devolver respuestas preparadas.
   Por que es buena: el camino dificil de un gateway no es el camino feliz, es el timeout en
   mitad de un stream, el 429 con `Retry-After`, la respuesta truncada. Con una puerta
   programable esos casos se testean de verdad en lugar de simularse.
   Donde esta: `crates/kaeso-testkit/src/mock_provider.rs`.

3. **Los decodificadores de respuestas de terceros tienen fuzzing y tests de tabla por dialecto.**
   El repo incluye objetivos de fuzz (`fuzz/fuzz_targets/decode_openrouter_videos.rs`) y
   tests de coste en tabla (`crates/kaeso-codecs/tests/usage_cost.rs` con la constante
   `DIALECTS`, y `crates/kaeso-server/tests/server/usage_cost.rs` con
   `SAID_BY_THE_PROVIDER`), ademas de las fronteras HTTP sinteticas
   (`crates/kaeso-server/tests/server/provider_openrouter.rs`, `provider_gemini_agent_platform.rs`).
   Por que es buena: el parseo de la respuesta de un tercero es la parte que se rompe sin
   aviso, porque el tercero cambia el formato un martes. Fuzzing mas tabla de dialectos es la
   forma barata de que el fallo aparezca en CI y no en produccion.
   Donde esta: `fuzz/`, `crates/kaeso-codecs/tests/usage_cost.rs`,
   `crates/kaeso-server/tests/server/usage_cost.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/capability.rs` y `rust-core/src/delegate.rs`.**
  La idea "catalogo por capacidades, no por marcas" es la generalizacion de lo que ya hace
  `delegate.rs` con `has_capabilities(account, task)` y
  `capacidades_del_trabajo(kind)`, y de lo que hace `capability.rs` con su catalogo
  vivo. Concreto: definir un tipo `Egress` (o `Capacidad`) por tipo de trabajo
  (chat, embeddings, rerank, imagen, voz, transripcion) y que el enrutado de
  `DelegateEngine` se haga contra ese enum, no contra nombres de proveedor. Ganancia: anadir
  un proveedor deja de ser un cambio de logica de enrutado.
- **Punto de integracion secundario: `rust-core/src/delegate.rs`.**
  La idea del proveedor falso con puerta encaja con el motor de delegacion: hoy
  `DelegateEngine` (`delegate.rs`, `4273 lineas`) decide proveedor, tokens y
  presupuesto, pero probarlo de verdad requiere llamadas reales. Con un proveedor de mentira
  programable (bloquear en un punto, responder con 429, con `Retry-After`, con cuerpo
  truncado) se podrian testear el failover, el backoff y la contabilidad de coste sin gastar un
  céntimo ni depender de la red. Ganancia: el motor de delegacion, que es la pieza mas cara y
  mas critica, deja de probarse "a ojo".
- **Tercero: `rust-core/src/apk_inventory.rs` (AXML) y `rust-core/src/llm_gateway.rs`.**
  La disciplina de fuzz + tabla de dialectos aplica a los dos parsers de terceros que tiene
  MegaDaemon: el manifiesto AXML de los APK y las respuestas JSON de los proveedores de LLM.
  Concreto: un corpus de APK reales (anonimizados) y un fuzz target sobre el parser AXML, con
  la regla de "nunca panic" verificada por el fuzzer en CI.
- **Tambien: el coste por proyecto** (`ProjectUsageCost`, `get_project()`,
  `update_project()`) es el equivalente de las `AccountStats` de
  `delegate.rs`, pero por proyecto en vez de por cuenta: asignar el gasto a la tarea que lo
  origino es lo que permite decidir si una tarea cara merece la pena.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `crates/kaeso-core/src/provider.rs` (`RerankEgress, ImagesEgress, NativeDialect, ModelRoute`) -> `rust-core/src/capability.rs`
- `crates/kaeso-testkit/src/mock_provider.rs` (`MockProvider, Gate, Received`) -> `rust-core/src/delegate.rs`
- `crates/kaeso-server/src/platform/usage_cost.rs` (`ProjectUsageCost, update_project`) -> `rust-core/src/delegate.rs`
- `fuzz/fuzz_targets/decode_openrouter_videos.rs` (`fuzz_target`, `DialectId::OpenRouterVideos`) -> `rust-core/src/apk_inventory.rs`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Portabilidad del codigo:** puerto directo a `rust-core/src/capability.rs`, `rust-core/src/delegate.rs`, `rust-core/src/apk_inventory.rs`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Madurez:** 65 estrellas, 8 issues abiertas, rama por defecto `dev` (no `main`),
  8579 ficheros. El README es larguisimo (66 KB) y hay website y documentacion propia: hay
  trabajo serio. Aun asi, la rama de desarrollo es `dev`, senal de churn alto.
- **Riesgo de alcance:** un gateway de este tamano es un proyecto de meses. Tomar ideas de un
  repo asi exige filtrar mucho: lo documentado aqui son cuatro ideas acotadas.
- **Limites del analisis:** se leyeron el README (primeros 2600 caracteres de 66847) y la
  superficie publica de 22 ficheros Rust de 8579. No se leyeron las implementaciones ni los
  ficheros de configuracion de providers. Los nombres de tipo y funcion son verificados; el
  comportamiento del enrutado, del gate y del fuzzing, NO VERIFICADO.
