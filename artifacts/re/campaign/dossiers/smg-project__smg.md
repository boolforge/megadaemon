# smg-project/smg

- URL: https://github.com/smg-project/smg
- License: Apache-2.0 | Language: Rust | Stars: 762 | Last push: 2026-12-03
- Size: 4876 files (3495 `.rs`, 610 `.py`, 129 `.md`), 96 MB

## Que es
"Model Gateway" de alto rendimiento: una pasarela de enrutado de modelos, agnóstica respecto al motor de inferencia. Centraliza el ciclo de vida de los workers (vLLM, SGLang, TensorRT-LLM, TokenSpeed, MLX) y los proveedores cloud (OpenAI, Anthropic, Gemini, xAI) detrás de un único endpoint compatible con las APIs de OpenAI, Anthropic y Gemini. Aporta multi-tenancy, historial de chat que no sale de la infraestructura, plugins en WebAssembly, MCP con políticas de aprobación y 90+ métricas Prometheus. El público son equipos que sirven inferencia a escala.

## Stack
Rust puro (núcleo en `model_gateway/` y crates en `crates/`: `grand_central`, `worker`, `tokenizer`, `protocols`, `symphony`, `multimodal`, `mock_worker`). gRPC con streaming (`tonic`), `axum` para HTTP, `tokio`, Prometheus + OpenTelemetry con W3C trace context, `blake3`/hashes para cachés, WASM para plugins. Bindings en Go (`bindings/golang/`) y Python (`bindings/python/`). Distribución por Docker, Helm, PyPI (`pip install smg`) y `cargo install smg`.

## Arquitectura
- `model_gateway/src/routers/` — el enrutado: `http/router.rs` (`Router`, `route_typed_request`, `select_worker_for_model`, `report_refusal`), `http/pd_router.rs` (prefill/decode disaggregado), `grpc/common/stages/` (pipeline por etapas: `worker_selection.rs`, `request_execution.rs`) y `common/placement.rs` (`WireConstraint`, `PipelinePin`, `Candidates`, `narrow_to`).
- `model_gateway/src/server.rs` — superficie HTTP (`v1_chat_completions`, `v1_completions`, `health`, `policy_explain`, `posture`).
- `crates/worker/src/load/monitor.rs` — el estado de carga y de caché por worker (`WorkerLoadManager`, `select_and_increment_lowest_dp_load`).
- `crates/tokenizer/` — tokenización nativa (`native/`: `pattern.rs`, `mod.rs`) con su banco de pruebas de conformidad.
- `crates/protocols/` — los dialectos: `responses.rs` (`ResponsesToolChoice`, `ToolSearchTool`, `ApplyPatchTool`), y mensajes de Anthropic y Gemini.
- `crates/symphony/src/grammar.rs` — gramáticas para salida estructurada (`Grammar`, `Tag`, `Bound`).
- `crates/grand_central/` — la "gran central": políticas, perfiles, series, Canary (`engine/framework.rs`).

## Las tres mejores ideas
1. **Colocar la petición donde la KV-cache ya tiene el prefijo.** El router lleva la cuenta de la caché por worker y prefiere aquel cuyo árbol radix ya contiene el prefijo del prompt, en lugar de repartir por carga ciega; además modela la presión de KV y el trabajo encolado por token. La idea general: **la afinidad del prefijo es un recurso que se puede enrutar**, no un efecto secundario. Dónde vive: `crates/worker/src/load/monitor.rs` (`WorkerLoadManager`, `dp_rank_token_loads`, `select_and_increment_lowest_dp_load`), `model_gateway/src/routers/common/placement.rs` (`narrow_to`, `PlacementFailure`).
2. **La deuda entre prefill y decode se contabiliza explícitamente.** En serving disaggregado, si el prefill falla hay que "devolver" el trabajo de decode pendiente: `request_execution.rs` lleva `PdDispatchOutcome`, `tell_prefill_failure`, `owe_decode_end`, `both_sides_failed`, `dispatch_timed_out` y `decode_guard_is_made_ahead`; `pd_router.rs` lleva `DecodeAhead` y `asked_decode_again`. La idea: **el estado distributed se modela como deuda explícita**, no como "ya veremos". Dónde vive: `model_gateway/src/routers/grpc/common/stages/request_execution.rs`, `model_gateway/src/routers/http/pd_router.rs`.
3. **Reimplementar un componente crítico y *probarlo contra la referencia*.** El tokenizer nativo (`crates/tokenizer/src/native/`) reimplica el corte de tokens y su banco de tests contiene casos etiquetados contra el comportamiento de la biblioteca de referencia (`the_digits_stage_holds_what_is_numeric_accepts`, `a_byte_without_a_token_leaves_its_pieces_to_the_model`, `stripped_added_tokens_take_their_whitespace_as_tokenizers_does`). La idea: cuando dependes de un componente externo, **no lo copies**: reimplementa su comportamiento y demuestra la equivalencia con casos que citan el comportamiento esperado. Dónde vive: `crates/tokenizer/src/native/tests.rs`, `crates/tokenizer/src/native/pattern.rs`.

## Qué podría tomar MegaDaemon
- **Afinidad de caché en el motor de delegación.** `rust-core/src/delegate.rs` (`ProviderAccount`, `AccountStats`, `AccountLearning`, `Adjustment`) reparte trabajo entre cuentas; la idea del KV-cache es que **la cuenta que ya tiene caliente el prefijo del prompt es más barata y más rápida**. Añadir afinidad por historial (y un `Adjustment` que la favorezca) mejora coste y latencia a la vez. Concreto: "rust-core/src/delegate.rs".
- **Deuda explícita entre etapas de un turno.** El motor de auto-mejora (`rust-core/src/agent_mejora.rs`) y el subagente (`rust-core/src/subagentes.rs`) tienen fases; la idea de `tell_prefill_failure`/`owe_decode_end` se traduce en "si el modelo falla antes de la herramienta, queda registrado que la mitad de ese turno está pendiente, y el reintento lo sabe". Concreto: `rust-core/src/subagentes.rs` (`Turno`, `EstadoSubagente`).
- **Salida estructurada con gramática.** `crates/symphony/src/grammar.rs` fuerza al modelo a emitir JSON con un esquema. MegaDaemon tiene `rust-core/src/acp_schema.rs`, `code_ast.rs` y `format_oracle.rs`: una gramática de salida para las herramientas eliminaría la capa de "parsear y reintentar". Concreto: `rust-core/src/acp_schema.rs`.
- **Observabilidad con correlación de petición de punta a punta.** 90+ métricas y trazas OTel con W3C trace context propagado hasta los motores. MegaDaemon tiene `rust-core/src/telemetria.rs` y `logs.rs`: el identificador de correlación debería viajar desde la Web UI hasta el proveedor y volver en la traza. Concreto: `rust-core/src/telemetria.rs` + `rust-core/src/llm_gateway.rs`.
- **Multi-tenancy con OIDC en el plano de control** y **MCP con política de aprobación** por herramienta: aplicable a `rust-core/src/mcp_server.rs` y `rust-core/src/api_registry.rs`.


**Puerto directo:** `crates/worker/src/load/monitor.rs` (`WorkerLoadManager`, `select_and_increment_lowest_dp_load`, `dp_rank_token_loads`) -> `rust-core/src/delegate.rs` (afinidad de caché: elegir la cuenta cuyo prefijo ya está caliente).

**Puerto directo:** `model_gateway/src/routers/grpc/common/stages/request_execution.rs` (`PdDispatchOutcome`, `tell_decode_end`, `fan_out_pd_request`) -> `rust-core/src/subagentes.rs` (deuda explícita entre etapas de un turno).

**Puerto directo:** `crates/symphony/src/grammar.rs` (`Grammar`, `Bound`, `to_json`) -> `rust-core/src/acp_schema.rs` (salida del modelo forzada por gramática).

**Puerto directo:** `model_gateway/src/server.rs` (`policy_explain`, `posture`, `health_generate`) -> `rust-core/src/llm_gateway.rs` (el gateway explica su política y su postura antes de responder).

## Riesgos
- **Licencia Apache-2.0** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`) y su cláusula de patentes. El plano de serving distribuido (gRPC, Prometheus, k8s) queda fuera.
- **Dominio distinto**: SMG sirve inferencia self-hosted en clusters; MegaDaemon es un daemon agéntico con puertas propias, móvil y web. Casi todo el código de enrutado (gRPC, Prometheus, prefill/decode) es irrelevante; el valor real está en tres ideas (afinidad, deuda, conformidad) y en los patrones de observabilidad.
- **Escala desproporcionada**: 4.876 ficheros, 96 MB, bindings en Go y Python, Helm, 58 workflows. Copiar su arquitectura a MegaDaemon sería un error de proportions.
- **Riesgo de seguridad**: un gateway multi-tenant con API keys y plugins WASM es una superficie de ataque seria; en MegaDaemon, exponerlo en red exigiría el mismo nivel de cuidado que `rust-core/src/service_identity.rs` y `secretos.rs`.
- **Madurez**: 276 issues abiertas y 762 estrellas; la API cambia rápido (README con "industry-first" en varias frases). Tomar decisiones de diseño sin leer el código es prematuro.
