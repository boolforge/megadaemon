# CHOAM-CO/codex-as-api

- URL: https://github.com/CHOAM-CO/codex-as-api
- License: Apache-2.0 | Language: Rust | Stars: 39 | Last push: 2026-11-27
- Size: 130 files

## Que es

Servidor local compatible con OpenAI y Anthropic respaldado por las credenciales OAuth de ChatGPT/Codex. Expone Responses (/v1/responses y /v1/responses/compact), Chat Completions, Messages y GET /v1/models, con SSE completo, tool calling, imagenes, razonamiento con capacidades verificadas, y un login independiente del Codex CLI (OAuth de navegador o device code). Lo excepcional del repositorio es que ofrece **tres implementaciones completas** (Python, TypeScript y Rust) con comportamiento identico, endpoints identicos y una unica especificacion de contrato.

## Stack

Tres stacks en paralelo: Python (src/codex_as_api/ con pyproject.toml y requirements.txt), TypeScript (ts/ publicado en npm) y Rust (rust/). Rust usa axum, tokio, reqwest, rusqlite y la base de datos de modelos; el tokenizador o200k esta implementado en el propio repo (o200k_tokenizer.rs) para no depender de un servicio de terceros. Documentos clave: DESIGN_DECISIONS.md (las decisiones de diseno), STANDALONE_LOGIN_PLAN.md (el plan del login independiente), RELEASES.md, THIRD_PARTY_NOTICES.md (uno por implementacion) y una carpeta de red team en .codex/red-team/proxy083/edge-cases.md.

## Arquitectura

La misma arquitectura en las tres linguajes, con los mismos nombres de modulo:
- server.rs / server.ts / server.py - el servidor HTTP y el enrutado de endpoints.
- protocol.rs - los tipos del protocolo.
- provider.rs - la capa de proveedor (la llamada real al backend de Codex).
- messages.rs - la conversion de Chat Completions a Responses.
- anthropic_adapter.rs - el adaptador Anthropic: AnthropicInternalRequest, ThinkingDisplayMode, AnthropicThinkingControls, AnthropicStreamAdapter, ConvertedRequest, con anthropic_request_to_internal, anthropic_request_to_internal_for_model, reject_explicit_null_top_level_fields, reject_unknown_fields, validate_nullable_unrepresentable_field, validate_anthropic_cache_controls, validate_message_content_cache_controls. La validacion estricta de campos desconocidos y de nulls explicitos es lo que hace que el adaptador no acepte peticiones ambiguas.
- reasoning_signature.rs - las extensiones de razonamiento de Codex, sin inventar firmas Anthropic.
- model_capabilities.rs y model_catalog.rs - el catalogo vivo: ModelInfo, ModelCatalogSnapshot, ReasoningLevel, ServiceTier, resolved_context_window, is_fresh, observe_etag, cached_snapshot. El catalogo se refresca con ETag y se cachea.
- auth.rs y browser_login.rs y device_login.rs - el login propio: ChatGPTTokenData, LoginStore, is_ascii_visible_token, expires_within_refresh_window, resolve_auth_path, jwt_claims, expiration.
- codex_config.rs y codex_version.rs - la lectura de CODEX_HOME y ~/.codex/config.toml, y la version del cliente.
- strict_json.rs - un parser JSON estricto (rechaza campos duplicados o invalidos).
- o200k_tokenizer.rs - el conteo de tokens.

## Las tres mejores ideas

1. **Tres implementaciones, un contrato.** Python, TypeScript y Rust hacen exactamente lo mismo. Eso obliga a que el comportamiento sea el contrato y no la convencion de un lenguaje, y da una forma objetiva de decidir cuando se puede portar una funcion. Es la disciplina que le falta a la mayoria de los proyectos multi-cliente, y es muy aplicable a MegaDaemon, que tiene que hablar ACP, MCP y APIs desde varias capas.
2. **El catalogo de modelos se refresca y se cachea con ETag, y las capacidades se verifican.** model_catalog.rs -> observe_etag, is_fresh, cached_snapshot y resolved_context_window; model_capabilities.rs separa la capacidad de razonamiento por modelo. La eleccion de "effort" y de ventana de contexto sale de metadatos reales, no de una constante en el codigo. Es exactamente lo que necesita model_catalog.rs y provider_catalog.rs de MegaDaemon.
3. **Validacion estricta de las peticiones entrantes.** anthropic_adapter.rs -> reject_unknown_fields, reject_explicit_null_top_level_fields y validate_nullable_unrepresentable_field, mas strict_json.rs. Un proxy que reenvia hacia el proveedor tiene que decidir que hace con lo que no entiende; la respuesta de este repo es rechazarlo, no adivinar. Es la disciplina correcta para llm_gateway.rs.

## Qué podría tomar MegaDaemon

- rust-core/src/llm_gateway.rs + rust-core/src/model_catalog.rs: el catalogo con ETag y capacidades verificadas por modelo, y el rechazo explicito de campos no soportados en vez de una traduccion best-effort.
- rust-core/src/api_registry.rs + rust-core/src/api_key.rs: el login propio con su propio almacen de credenciales, que no lee ni toca las del Codex CLI instalado (standalone login). Es la separacion correcta.
- rust-core/src/provider_retry.rs: la renovacion de tokens con ventana de expiracion (expires_within_refresh_window) antes de que expiren, no cuando ya han expirado.
- rust-core/src/protocol_acp.rs: la idea de tres implementaciones con contrato comun es el modelo que ya aplica MegaDaemon entre ACP, MCP y el protocolo propio.

Ganancia: un gateway que no adivina lo que no entiende, con capacidades de modelo verificadas y credenciales propias.

**Puerto directo:**
- `odex/config.toml` -> `rust-core/src/llm_gateway.rs`

## Riesgos

- **Reutilizacion:** Apache-2.0. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Depende del backend interno de ChatGPT/Codex**: los endpoints no son publicos y pueden cambiar; de ahi el catalogo con ETag y el trabajo de alineacion (hay skills en .agents/ sobre "codex upstream alignment").
- **Riesgo de condiciones de servicio**: convertir una suscripcion de Codex en una API es exactamente el uso que los proveedores restringen. La idea tecnica es buena; el uso comercial es discutible.
- **Triple mantenimiento**: tres implementaciones que deben comportarse igual. Cuando divergen, el contrato se rompe. Si MegaDaemon adopta la idea, una sola implementacion y tests de contrato.
