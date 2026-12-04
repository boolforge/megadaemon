# MorseWayne/aisub2api

- URL: https://github.com/MorseWayne/aisub2api
- License: ninguna (sin fichero LICENSE) | Language: Rust | Stars: 4 | Last push: 2026-12-03
- Size: 159 files

## Que es

Gateway local en un unico binario Rust que convierte suscripciones de ChatGPT/Codex y GitHub Copilot (login OAuth, no API key) en APIs compatibles con Anthropic Messages, OpenAI Chat Completions y Responses con streaming. Incluye TUI de observabilidad, metricas persistentes en SQLite, rate limits, control de concurrencia, hot reload y modo daemon. La tesis del proyecto es explicita: no basta con reenviar HTTP, hay que preservar la semantica de protocolo de los agentes (tool calls, thinking, eventos de streaming, comportamiento de Codex).

## Stack

Workspace Rust con crates separados: aisub2api-core (tipos comunes), aisub2api-config (settings y paths), aisub2api-providers (adaptadores por proveedor), aisub2api-server (rutas HTTP y observabilidad) y aisub2api-cli (TUI y sincronizacion de configuracion de Claude Code). Dependencias: tokio, serde/serde_json, tracing + tracing-subscriber + tracing-appender. Documentacion de skills embebida en .agents/skills/ (agent-api-compatibility, codex-upstream-alignment) y en CLAUDE.md / AGENTS.md. CI en .github/workflows/ci.yml y release.yml.

## Arquitectura

- crates/aisub2api-server/src/routes.rs - la capa HTTP: check_auth, attach_client_session_metadata, attach_virtual_context_metadata, request_has_stable_client_session, check_admin_auth, health, messages, execute_messages_request. Separa auth de usuario y auth de administracion y decora cada request con metadatos de sesion.
- crates/aisub2api-server/src/downstream.rs - codificadores por protocolo: anthropic, chat_completions, responses, stream_encoder, into_normalized_events, encode_provider_error. Convierte un stream de proveedor a eventos normalizados y luego al dialecto del cliente.
- crates/aisub2api-server/src/app.rs - observabilidad viva: RequestPayloadStats, RequestObservabilityEvent, RequestObservabilitySnapshot, ActiveStreamState.
- crates/aisub2api-providers/src/chatgpt/responses.rs - la pieza mas pesada: convert_to_responses, convert_to_responses_with_context, history_payload_budget_bytes, message_compression_stats. Traduce Anthropic a Responses y mide cuanto presupuesto de historial se gasta.
- crates/aisub2api-providers/src/chatgpt/transport.rs - transporte WebSocket con fases explicitas (ChatGptWebSocketPhase), AbortOnDropStream y proxy resuelto.
- crates/aisub2api-providers/src/chatgpt/capability_cache.rs y model_identity.rs - que modelos existen, que capacidades tienen y con que identidad responden.
- crates/aisub2api-providers/src/chatgpt/sse_recovery.rs - recuperacion de streams SSE cortados.
- crates/aisub2api-providers/src/chatgpt/routing_cookie.rs - cookies de enrutamiento del upstream.
- crates/aisub2api-providers/src/http.rs - politica de reintentos con presupuesto: UpstreamRequestPolicy, UpstreamRetryBudget, SendAttemptError.
- crates/aisub2api-config/src/settings.rs - configuracion tipada (ProviderConfig, ProviderRuntimeConfig, ProviderRetryConfig, ProviderRequestConfig).
- crates/aisub2api-cli/src/tui/ - dashboard, paginas de providers/settings/system, tema, lane de responses.

## Las tres mejores ideas

1. **Stream unico normalizado y codificadores por dialecto.** En downstream.rs, into_normalized_events crea una representacion intermedia de eventos y luego anthropic / chat_completions / responses la serializan. Anadir un protocolo (por ejemplo Responses v4 o un dialecto de proveedor nuevo) es escribir un codificador, no reescribir el pipeline. Es el patron que ya necesita el llm_gateway.rs de MegaDaemon para hablar con Claude Code, Codex y APIs abiertas a la vez.
2. **Presupuesto de historial explicito y medido.** convert_to_responses_inner calcula history_payload_budget_bytes y produce message_compression_stats y block_compression_stats: el gateway sabe cuanto contexto historico consume y puede compactar antes de que el upstream corte la respuesta. Referencia directa para compaction_epoch.rs de MegaDaemon.
3. **Metadatos de sesion cliente pegados al request.** attach_client_session_metadata y request_has_stable_client_session dan identidad de cliente estable a cada peticion, lo que permite deduplicacion y trazabilidad entre multiples IDEs. Conecta con el service_identity.rs y el protocol_acp de MegaDaemon.

## Qué podría tomar MegaDaemon

- rust-core/src/llm_gateway.rs + rust-core/src/providers.rs: adoptar el evento normalizado intermedio y un codificador por dialecto de entrada (Anthropic Messages, OpenAI Chat, Responses, ACP). Consecuencia practica: el motor de delegacion deja de conocer el proveedor.
- rust-core/src/compaction_epoch.rs + rust-core/src/contexto.rs: el presupuesto de historial con metricas (history_payload_budget_bytes) es el mecanismo que falta para que la compactacion sea una decision informada y no un temporizador.
- rust-core/src/provider_retry.rs: la politica de reintentos con presupuesto explicito (UpstreamRetryBudget) evita el retry storm cuando el upstream esta saturado.
- rust-core/src/quota_guard.rs: el gate de cuota por proveedor con capability cache.

Ganancia: un unico pipeline de gateway que habla el idioma de cada cliente (Claude Code, Codex, APIs propias) con metricas de coste de contexto y reintentos que no se degradan en cascada.

**Puerto directo:**
- `crates/aisub2api-server/src/routes.rs` (`check_auth, attach_client_session_metadata, attach_virtual_context_metadata) -> `rust-core/src/llm_gateway.rs`
- `crates/aisub2api-server/src/downstream.rs` (`anthropic, chat_completions, responses) -> `rust-core/src/compaction_epoch.rs`
- `crates/aisub2api-server/src/app.rs` (`record_tool_result, add_event, finalize) -> `rust-core/src/provider_retry.rs`
- `crates/aisub2api-providers/src/chatgpt/responses.rs` -> `rust-core/src/quota_guard.rs`
- `crates/aisub2api-providers/src/http.rs` (`should_retry_result, should_retry_status, is_non_retryable_rate_limit_headers, is_non_retryable_rate_limit_error_body`) -> `rust-core/src/politica_reintento.rs` (YA TRASPLANTADO: 11 tests, crate aislado validado; destino anunciado task_scheduler.rs)

## Riesgos

- **Reutilizacion:** sin fichero LICENSE en el repo (no hay permiso de copia por defecto). **Puerto por reimplementacion**: son 200-400 lineas y se hace en una tarde.
- **Dependencia de credenciales de suscripcion ajenas**: el valor central es convertir suscripciones en APIs. Eso es, en la practica, un bypass de los limites de uso del proveedor. Riesgo de cuenta (revocacion) y riesgo de contenido de las condiciones de servicio. MegaDaemon no debe depender de esta tactica; si se toma la idea, que sea el patron de adaptador multi-proveedor, no el uso de credenciales ajenas.
- **Complejidad de los streams**: el codigo de transport.rs y sse_recovery.rs es dificil de depurar y muy sensible a cambios del upstream. Cualquier reimplementacion empieza por tests de contrato con capturas reales de eventos.
- **Riesgo de fuga de credenciales**: la gestion de OAuth en chatgpt/auth.rs maneja tokens; hay que auditar que nunca se escriben en logs (el propio repo tiene una skill de compatibilidad como referencia de disciplina).
