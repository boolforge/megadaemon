# husniadil/proxenos

- URL: https://github.com/husniadil/proxenos
- License: Apache-2.0 | Language: Rust | Stars: 1 | Last push: 2026-12-03
- Size: 194 files (123 `.rs`, 17 `.snap`, 12 `.md`)

## Que es
Un proxy que habla el dialecto **Anthropic Messages API** por delante y el **OpenAI Responses API** por detrás. Sirve para que Claude Code (u otro cliente que sólo habla Anthropic) pueda correr contra modelos servidos por una suscripción de ChatGPT. Es un puente de traducción de protocolo con su propio núcleo de traducción, su banco de pruebas y un empaquetado como plugin de agente.

## Stack
Rust, workspace de dos crates (`crates/core`, `crates/proxy`), edition 2024, rust-version 1.97. `axum`, `reqwest`, `tokio`, `bytes`, `clap` con derive, `directories` (rutas del sistema), `notify` (vigilancia de ficheros), `rand`. Tests con `snap` (instantáneas), `fixtures/` con dos clases (`surface/` = lo que ve el cliente, `upstream/` = lo que se envía al proveedor), `herdr-plugin/` y `skills/proxenos/`.

## Arquitectura
- `crates/core/` — el núcleo mínimo: tipos de la traducción y utilidades.
- `crates/proxy/src/` (24 ficheros) — el servidor: rutas, traducción de mensajes, herramientas, *thinking*, streaming SSE y reenvío.
- `crates/proxy/tests/` (37 ficheros) — el banco de contratos: cada par (superficie, upstream) es un caso con instantáneas.
- `fixtures/` — la mitad autoritativa de la verdad: lo que el cliente espera (`surface/`) y lo que el proveedor recibe (`upstream/`).
- `herdr-plugin/` + `skills/proxenos/` — el proxy se entrega como plugin con su skill.

## Las tres mejores ideas
1. **La traducción se define por *contratos*, no por implementación.** La idea central: el proxy no se prueba "a ojo", se prueba contra un par de fixtures (`surface/` = petición/respuesta del cliente; `upstream/` = petición/respuesta del proveedor) más instantáneas. Si el dialecto de un proveedor cambia, el fallo aparece como una diferencia en la instantánea, no como un bug del reporte de usuario. Dónde vive: `fixtures/surface/`, `fixtures/upstream/`, `crates/proxy/tests/`.
2. **Un solo núcleo y dos envoltorios.** `crates/core` (traducción pura, sin red) separado de `crates/proxy` (HTTP, streaming, configuración). La idea: la lógica que hay que probar no depende de la red, así que los tests son rápidos y deterministas. Dónde vive: `crates/core/` vs `crates/proxy/`.
3. **El proxy se entrega como plugin con su skill.** `herdr-plugin/` y `skills/proxenos/` acompañan al binario: quien lo instala recibe no sólo el ejecutable sino el procedimiento de uso. Dónde vive: `herdr-plugin/`, `skills/proxenos/`.

## Qué podría tomar MegaDaemon
- **Contratos de traducción con fixtures para el gateway.** `rust-core/src/llm_gateway.rs` traduce entre dialectos (OpenAI, Anthropic, Gemini, envelopes `v1internal`) y ya tiene tests (`rust-core/tests/llm_gateway_openai.rs`). La idea de este repo es que cada traducción tenga un par *entrada-esperada / salida-esperada* versionado en `fixtures/`, de modo que un cambio de contrato del proveedor se detecte como diferencia y no como incidencia. Concreto: `rust-core/tests/` + `rust-core/src/llm_gateway.rs`.
- **Núcleo puro separado del transporte.** El mismo corte que usa MegaDaemon entre `rust-core/src/` y la capa de red: lo que se prueba sin sockets. Concreto: `rust-core/src/llm_gateway.rs` (núcleo) frente a `rust-core/src/cockpit_server.rs`/`mcp_server.rs` (transporte).
- **Empaquetar una capacidad como plugin *con* su skill.** MegaDaemon tiene `rust-core/src/plugin_data.rs` y `skills.rs`; la idea de que el artefacto y su procedimiento de uso viajen juntos reduce el error de uso. Concreto: `rust-core/src/skills.rs`.


**Puerto directo:** `crates/core/src/translate/response.rs` (`ResponseTranslator`, `PendingCall`, `retained_reasoning`) -> `rust-core/src/llm_gateway.rs` (traducción de respuestas entre dialectos conservando el razonamiento retenido).

**Puerto directo:** `crates/core/tests/request_translation.rs` (`translate`) -> `rust-core/src/llm_gateway.rs` (banco de contrato de la traducción: un caso por regla de mapeo).

**Puerto directo:** `crates/proxy/src/catalog.rs` (`Catalog`, `highest_effort`, `is_stale_for`, `effective_window`) -> `rust-core/src/model_catalog.rs` (catálogo de modelos con esfuerzo máximo y caducidad).

**Puerto directo:** `crates/proxy/src/probe.rs` (`Probe`, `evaluate`, `Outcome`) -> `rust-core/src/doctor.rs` (sonda que evalúa el camino real y reporta el resultado con honestidad).

## Riesgos
- **Licencia Apache-2.0** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`) y su cláusula de patentes. La autenticación por CLI es específica del arnés y no se porta.
- **Uso bajo el capó que roza los términos de servicio**: el producto consiste en ejecutar un cliente de pago (Claude Code) contra la cuota de otra suscripción (ChatGPT). MegaDaemon ya tiene una directriz de honestidad del gateway y trabaja con suscripciones reales: la lección que se extrae es la **estructura del proxy** (núcleo + contrato + fixtures), no el rodeo de las credenciales.
- **Muy joven y diminuto**: 1 estrella, creado en agosto de 2026, sin issues ni comunidad. Sirve como referencia de *forma* de organizar una traducción de protocolo, no como referencia de robustez.
- **Coste de mantener fixtures**: cada cambio upstream obliga a regenerar instantáneas; si no hay revisión de esas diferencias, el banco se convierte en ruido. En MegaDaemon eso pide un gate que diff-e las instantáneas (encaja con `crates/gates/src/arnes.rs`).
