# lkk0205/LKAI-API

- URL: https://github.com/lkk0205/LKAI-API
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-29
- Size: 462 files

## Que es

Pasarela de API LLM local (Tauri 2 + Rust + React 19) que convierte OpenAI, Anthropic, Gemini y Ollama a una unica interfaz compatible con OpenAI, para que ChatBox, NextChat, Codex, Claude Code, Qwen Code o cualquier SDK de OpenAI la usen sin cambiar nada. Pero no es un simple reenviador: cada peticion se registra completa (cuerpo, parametros, tool calls, tokens, latencia, cliente, Trace ID), y antes de salir pasa por un **motor de auditoria de seguridad** con 25 reglas, 6 niveles de riesgo y puntuacion 0-100, con cuatro politicas (solo registrar, avisar, enmascarar, bloquear). Ademas ofrece RAG con busqueda hibrida (vectores + FTS5), wiki por proyecto, un puente de herramientas locales hacia MCP, y endpoints MCP propios.

## Stack

Tauri 2 con React 19 y Vite en src/ (componentes como ChannelForm.tsx, KnowledgeConnectionPanel.tsx, MappingSection.tsx, TokenHeatmap.tsx, WebAdminGate.tsx, RouteMapCard.tsx), y el backend Rust en src-tauri/src/. Persistencia en SQLite con sqlx, migraciones con .sql, y PDFium como recurso nativo para procesar PDF (src-tauri/resources/pdfium/). Servidor HTTP con axum, streaming SSE nativo con un finalizador propio, y un cliente MCP. Documentacion de uso en lkapi_usage_guide_20260718.md y lkapi_build_complete_20260718.md.

## Arquitectura

- src-tauri/src/core/route_plan.rs - el plan de ruta: AuthRouteProfile, RouteCandidate, EndpointKind, UpstreamProtocol, GroupTier, AuthNonStreamFraming, con from_downstream_protocol, as_str, id, name, priority. El enrutado se decide con un plan declarativo, no con ifs dispersos.
- src-tauri/src/server/handlers.rs - los handlers: StreamLogContext, NativeStreamFinalizer, NativeSseUsageParser, ResponseScanBuffer, StoredNativeError, con audit_original, maybe_route_plan, auth_routeplan_rollout_enabled, row_not_found_is_authentication_failure_not_storage_error, is_key_lookup_storage_error. **La distincion entre "no existe la clave" y "fallo de almacenamiento"** es un detalle de correccion que casi nadie hace y que evita diagnosticar mal los fallos.
- src-tauri/src/endpoint_executor/driver.rs - la ejecucion: PhysicalAttemptTrace, StreamFailureMeta, SlowUpstream, RequestElapsed, StreamSnapshot, StreamLogFinalizer, con dispatch_channel_with_key_failover, budget_failure, local_failure_code, failure_kind, extract_reasoning_effort, channel_key_slots. El failover entre claves del mismo canal con traza de cada intento fisico.
- src-tauri/src/auth_provider/codex_login.rs - el login por dispositivo: CodexLogin, TauriLoginRuntime, DeviceUserCodeResponse, DeviceTokenResponse, DevicePollErrorEnvelope, con open_browser, present_device_authorization, is_cancelled, interval_seconds.
- src-tauri/src/auth_provider/codex_backend.rs - la version del cliente: ClientVersionCache, CodexProvider, con codex_user_agent, normalize_client_version, compare_client_versions, backend_root_endpoint. Se compara la version del cliente, lo que sugiere que el backend exige una version minima.
- src-tauri/src/auth_provider/service.rs - el servicio de autenticacion: AuthService, Clock, SystemClock, ResetCreditsSnapshotDto, con authenticate, authenticate_with_method, login. El reloj inyectable permite testear la renovacion de tokens.
- src-tauri/src/db/repository.rs - el repositorio: Repository, RouteFlowRow, con hour_bucket, usage_delta_from_log, cutoff_from_keep_recent_days, build_log_delete_where, build_stats_delete_where, parse_eps, channel_provider_exists. Los cortes de retencion se construyen en SQL, no en memoria.
- src-tauri/src/server/knowledge_access_tests.rs - los tests de permisos de conocimiento: wiki_only_key_can_connect_mcp_and_query_wiki, new_key_and_wiki_project_grant_each_other_by_default, scoped_wiki_tools_respect_grants_and_mcp_flag, wiki_asset_route_serves_by_token_and_rejects_traversal. El ultimo caso (rechazar el path traversal sirviendo un asset) es un test de seguridad explicito.

## Las tres mejores ideas

1. **La auditoria de seguridad con politica graduable y puntuacion.** 25 reglas, 6 niveles, 0-100 puntos, y cuatro modos (registrar, avisar, enmascarar, bloquear), aplicado a la peticion y a la respuesta. El punto clave es que el default es "solo registrar" y el endurecimiento es explicito. Es exactamente el modelo de gate que MegaDaemon tiene en gates.rs, pero aqui con politica por regla y puntuacion acumulativa.
2. **Enmascarar o bloquear tambien la respuesta, no solo la peticion.** El ResponseScanBuffer y la idea de ResponseScanBuffer / audit_original con headers indican que se escanea lo que vuelve del proveedor. Una fuga suele estar en lo que el modelo devuelve (una clave que el agente haonditionado en el prompt).
3. **Los permisos de conocimiento son por clave y por proyecto, con grant por defecto y denegacion por defecto en el ambito.** knowledge_access_tests.rs: una clave de solo wiki puede conectarse por MCP y consultar la wiki, pero no otras cosas; el servicio de assets rechaza el path traversal. Es un modelo de autorizacion por capacidad que MegaDaemon necesita en su servidor MCP.

## Qué podría tomar MegaDaemon

- rust-core/src/gates.rs + crates/gates: el modelo de reglas con severidad, puntuacion y politica por politica (registrar / avisar / enmascarar / bloquear) es la evolucion del gate de MegaDaemon.
- rust-core/src/redact_forma.rs + rust-core/src/crypto_scan.rs: el escaneo bidireccional (peticion y respuesta) para detectar secretos.
- rust-core/src/mcp_server.rs: la autorizacion por capacidad y por proyecto, con denegacion por defecto y pruebas explicitas de path traversal.
- rust-core/src/llm_gateway.rs + rust-core/src/provider_retry.rs: el plan de ruta declarativo (route_plan.rs) con failover entre claves del mismo canal y traza de cada intento fisico.

Ganancia: un gate con reglas puntuadas y politica graduable, deteccion de secretos en ambas direcciones, y autorizacion MCP por capacidad y proyecto.

**Puerto directo:**
- `src-tauri/src/core/route_plan.rs` (`as_str, from_downstream_protocol, as_str) -> `rust-core/src/gates.rs`
- `src-tauri/src/server/handlers.rs` (`is_key_lookup_storage_error, audit_original, audit_original_with_headers) -> `rust-core/src/redact_forma.rs`
- `src-tauri/src/endpoint_executor/driver.rs` (`extract_reasoning_effort, channel_key_slots, dispatch_channel_with_key_failover) -> `rust-core/src/mcp_server.rs`
- `src-tauri/src/auth_provider/codex_login.rs` (`open_browser, set_step, present_device_authorization) -> `rust-core/src/llm_gateway.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Complejidad muy alta**: 462 ficheros, 4 subsistemas (gateway, auditoria, RAG, wiki) mas MCP. Adoptar el modelo de auditoria (gates) es razonable; adoptar el producto no.
- **Migraciones de base de datos con politica de respaldo**: el README describe backups previos a la migracion y aislamiento de bases rotas (lkapi.db.broken-*). Es una buena practica que MegaDaemon deberia aplicar a su esquema.
- **Madurez**: 0 estrellas. Tomar el modelo de auditoria por reglas y el escaneo bidireccional.
