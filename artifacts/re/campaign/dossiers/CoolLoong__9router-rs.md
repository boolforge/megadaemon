# CoolLoong/9router-rs

- URL: https://github.com/CoolLoong/9router-rs
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-28
- Size: 1064 files

## Que es

Un gateway de IA autoalojado en Rust: cualquier CLI de codificacion (Claude Code, Codex, Cursor, Cline, OpenClaw) apunta a un endpoint local y el gateway decide que cuenta y que modelo responden. El origen es un proyecto Node (decolua/9router); este repo es la migracion a Rust hecha con rust-anything, y conserva el dashboard JS con la logica migrada. Tres caracteristicas: fallback en tres niveles (suscripcion -> barato -> gratis), enrutado multi-cuenta con cuota, y el "RTK Token Saver", que comprime el contenido de los resultados de herramienta (git diff, grep, ls) para ahorrar 20-40% de tokens.

## Stack

- **Rust** (412 .rs) con un nucleo en src/ y crates de puerto en crates/*-rs/.
- **Dashboard**: Next.js (React) en dashboard/, compilado por dashboard/build.mjs y embebido en el binario.
- **Datos**: SQLite (crates/sqlite-schema-rs), cachés de cuota en disco, ficheros de credenciales por proveedor.
- **Build**: Dockerfile, build.rs, npm --prefix dashboard para el front.
- **Benchmark**: tools/benchmark/ con datos por ronda (JSON) y gráficos SVG; se compara contra el upstream Node 0.5.119 con 1000 peticiones no-streaming por ronda, concurrencia 8.
- **Migracion**: cada crate *-rs tiene src/lib.rs (nucleo), src/js.rs (shim de compatibilidad para el dashboard), src/port.rs (la frontera) y a veces src/utf16.rs (las rarezas de JS: UTF-16, ropes, indices).

## Arquitectura

- src/                        nucleo del gateway
-   smart_router.rs           la decision de enrutado
-   rtk_compression.rs        compresion del contenido de tool_result
-   rtk_filters.rs, rtk_git.rs  que se filtra y como se resume un diff
-   translator_api.rs         traduccion entre formatos de API
-   translator_gemini.rs, translator_vertex.rs, translator_send.rs
-   translated_sse.rs         el SSE ya traducido
-   account_quota.rs, account_quota_parse.rs
-   quota_<proveedor>.rs      un lector de cuota POR proveedor (antigravity, codebuddy,
-                             commandcode, cursor, grok_cli, kimi, kiro, ollama_cloud,
-                             qoder, xiaomi_mimo, ...) + quota_reset.rs, quota_auto_ping.rs,
-                             quota_ping_schedule.rs, quota_key_readers.rs, quota_plan_readers.rs
-   antigravity_oauth.rs, antigravity_transport.rs, antigravity_quota_cache.rs
-   anthropic_request.rs, anthropic_tokens.rs, anthropic_upstream.rs
-   chat_accounts.rs, kiro_session.rs, mimo_account.rs
-   web_gateway.rs, dashboard_session.rs, background_tokens.rs
- crates/
-   provider-capabilities-rs/  QUE PUEDE HACER CADA PROVEEDOR (json + api.rs)
-   gateway-model-resolver-rs/ resolucion de alias de modelo (provider-aliases.json)
-   provider-response-rs/       respuestas por proveedor (provider-index.json)
-   chat-account-rules-rs/, key-access-rs/, router-health-rs/, model-markers-rs/
-   anthropic-token-count-rs/, gemini-model-list-rs/, sqlite-schema-rs/
-   js-json-codec/              codec JSON compatible con el dashboard JS

## Las tres mejores ideas

### 1. La migracion JS -> Rust con shim de compatibilidad por modulo

**La idea.** En vez de reescribir el proyecto entero, cada modulo se porta a Rust como un crate independiente con una frontera explicita: lib.rs con la logica pura, port.rs que declara la interfaz, y js.rs que expone la misma logica al dashboard JavaScript que sigue vivo. Los ficheros de datos (provider-capabilities.json, provider-aliases.json, provider-index.json, catalog.json) quedan como JSON para que ambos lados los lean.

**Por que es buena.** Permite migrar por incrementos sin romper el front, y deja el comportamiento antigo verificable contra el nuevo: los dos lados consumen el mismo JSON. Es la forma mas barata de hacer una reescritura de alto riesgo.

**Donde esta.**
- crates/provider-capabilities-rs/src/{lib.rs,js.rs,port.rs,api.rs} + provider-capabilities.json
- crates/gateway-model-resolver-rs/src/{lib.rs,js.rs,port.rs,utf16.rs} + provider-aliases.json
- crates/provider-response-rs/src/{lib.rs,js.rs,port.rs} + provider-index.json
- crates/chat-account-rules-rs, key-access-rs, router-health-rs, model-markers-rs, anthropic-token-count-rs, gemini-model-list-rs, sqlite-schema-rs: mismo patron

### 2. Las capacidades del proveedor como DATO, con un indice por respuesta

**La idea.** Lo que un proveedor puede hacer (tool calls, thinking, vision, streaming, limites) no esta en el codigo: esta en un JSON (provider-capabilities.json) que la logica consume. Y las respuestas de cada proveedor se localizan mediante un indice (provider-index.json) en vez de una cadena de if/else por proveedor.

**Por que es buena.** Anadir un proveedor es anadir un fichero de datos, no un caso nuevo en el codigo. Y el indice hace que el "que hacer con esta respuesta" sea una busqueda y no una cadena.

**Donde esta.**
- crates/provider-capabilities-rs/src/provider-capabilities.json y api.rs
- crates/provider-response-rs/provider-index.json
- crates/gemini-model-list-rs/catalog.json

### 3. La compresion del contenido de tool_result (el RTK Token Saver) como modulo propio

**La idea.** El gasto real de un agente de codificacion no esta en el prompt: esta en los resultados de las herramientas (diffs, listados, salidas de grep). Hay un modulo dedicado que decide que se comprime y como, con filtros por tipo y un tratamiento especifico para git (rtk_git.rs), mas un contador de tokens propio (anthropic_tokens.rs, background_tokens.rs).

**Por que es buena.** Ataca el coste en el sitio donde se produce, no con un recorte general del contexto. Y al ser un modulo aislado con su propio par de medidas, se puede medir el ahorro antes/despues.

**Donde esta.**
- src/rtk_compression.rs, src/rtk_filters.rs, src/rtk_git.rs
- src/anthropic_tokens.rs, src/background_tokens.rs, crates/anthropic-token-count-rs/

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/llm_gateway.rs + rust-core/src/provider_catalog.rs + rust-core/src/provider_retry.rs + rust-core/src/quota_guard.rs.**

1. **Capacidades de proveedor como dato.** provider_catalog.rs de MegaDaemon es el sitio natural: si las capacidades (soporta tool calls, soporta thinking, ventana de contexto, admite streaming, formato de error) pasan a ser **datos** en un fichero declarativo, el gateway puede elegir proveedor segun la tarea sin codigo nuevo por proveedor. Es el mismo patron que ya usan protocol_acp.rs y acp_schema.rs (esquema vendorizado y estable) en MegaDaemon.
2. **El patron de puerto + shim para el dashboard.** MegaDaemon tiene un cockpit HTML (web/cockpit_v2.html) y un servidor (cockpit_server.rs). Si parte de la logica del gateway se extrae a un modulo con frontera (port.rs) y una vista web (js.rs o el HTML), se puede migrar el cockpit a Rust sin romperlo. Y al revés: sirve para el binario md-gates, que ya es un wrapper sobre crates/gates.
3. **Compresion del contenido de herramienta, medida.** El motor de MegaDaemon spends tokens en salidas de adb, dumps de DEX, listados de APK y logs. Un modulo equivalente a rtk_compression.rs, aplicado a las salidas de herramienta MAS voluminosas (y solo a esas), con el ahorro medido antes/despues, es una ganancia directa de coste. Encaja con quota_guard.rs, que ya sabe cuanto queda y avisa antes de que se corte.

**Extra reutilizable:** un lector de cuota POR proveedor (los una decena de ficheros quota_*.rs de 9router) es exactamente lo que necesita quota_guard.rs de MegaDaemon, que hoy parsea errores de cuota pero no consulta la cuota por cuenta antes de delegar. La idea: **consultar la cuota antes de enrutar, no descubrirla al recibir un 429**.

**Puerto directo:**

- `crates/provider-capabilities-rs/src/api.rs` (`model_capabilities`) -> `rust-core/src/provider_catalog.rs`.
- `crates/gateway-model-resolver-rs/src/port.rs` (`resolve_provider_alias`) -> `rust-core/src/llm_gateway.rs`.
- `src/rtk_compression.rs` (`compress`) -> `rust-core/src/contexto.rs`.
- `src/quota_antigravity.rs` (`CACHE_TTL`) -> `rust-core/src/quota_guard.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Es una migracion, no un producto derivado de cero**: el repo declara que viene de decolua/9router (Node) y hace susceptible el upstream baseline. Eso significa que **la licencia del upstream tambien importa**: hay que verificar la licencia de decolua/9router antes de tomar cualquier idea que ya existia ahi. Es una cadena de dependencias que el dosier no puede cerrar.
- **0 stars, sin topics, reciente**: la calidad del codigo es alta (hay benchmark con datos), pero la adopcion real no esta medida.
- **Riesgo de las credenciales de suscripcion**: usar cuentas de suscripcion (Claude, ChatGPT) a traves de un gateway puede violar los terminos del proveedor. OpenGateway lo avisa explicitamente en su README; 9router-rs no lo hace con la misma claridad. Para MegaDaemon, que ya enruta a cuentas gratuitas (delegate.rs), esto no es un detalle menor: es un riesgo de suspension de cuentas.
- **El RTK comprime salida de herramienta**: comprimir puede perder informacion. En un dominio como el de MegaDaemon (decompilacion, evidencia forense), perder bytes de un dump es perder evidencia. La idea solo es aceptable con un modo "sin comprimir" para salidas con valor probatorio.