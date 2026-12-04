# jeremychone/rust-genai

- URL: https://github.com/jeremychone/rust-genai
- License: MIT OR Apache-2.0 | Language: Rust | Stars: 960 | Last push: 2026-12-03T21:52:22Z
- Size: 386 files

## Que es
genai: librería Rust que da una API única y ergonomica para acceder a proveedores de IA **en su protocolo nativo** (no una abstracción minimalista que degrade todo a OpenAI): Anthropic, OpenAI (Chat y Responses), Gemini (y su Interactions API), xAI, Ollama (local y cloud), Groq, Bedrock, Vertex, Copilot y ~40 adaptadores más. Publicada en crates.io como `genai` (0.7 estable, 0.8-alpha).

## Stack
Rust puro (`1,7 MB), sin async runtime propio: la API es async y agnóstica. `Cargo.toml` con `rustfmt.toml`. `dev/specs/` contiene las especificaciones por subsystem (`spec-adapter.md`, `spec-chat.md`, `spec-client.md`, `spec-tool.md`, `spec-common.md`, `spec-opencode-go.md`, `spec-webc.md`). `docs/for-llm/api-reference-for-llm.md`: la referencia de API redactada *para modelos de lenguaje*. `examples/` con más de 40 ejecutables numerados (c00…c25, e01, x99). `docs/migration/` con las guías de cada salto de versión mayor.

## Arquitectura
- `src/adapter/adapter_kind.rs`: el enum `AdapterKind` — la lista canónica de adaptadores, con el comentario de cada variante que declara su relación con los demás ("Reuse some of the OpenAI adapter behavior, customize some").
- `src/adapter/adapter_types.rs`, `src/adapter/adapters/`: la implementación por adaptador, con sub-módulos por proveedor (`anthropic/` con `adapter_impl.rs`, `ant_model.rs`, `ant_reasoning.rs`, `streamer.rs`; `baidu/`; `bedrock/` con `adapter_api.rs`, `adapter_sigv4.rs`, `converse.rs`).
- Resolución de modelo → adaptador: modelos comunes por nombre ("gpt-6-luna", "claude-…", "gemini-…") eligen adaptador automáticamente; el namespace "[nombre]::[modelo]" fuerza uno (`qwen_cloud::qwen3.8-max`).
- Adaptadores "genai_n" para endpoints OpenAI-compatibles propios, configurados por `GENAI_{n}_ENDPOINT` / `GENAI_{n}_API_KEY`.
- `docs/otel.md`: integración de OpenTelemetry.

## Las tres mejores ideas
1. **Enum canónico de adaptadores + resolución explícita por namespace.** `src/adapter/adapter_kind.rs` define `AdapterKind` con ~40 variantes, y la resolución de modelo tiene dos modos: por nombre (se deduce el adaptador) o forzado con el namespace "[namespace]::[modelo]". Por qué es buena: el enum es la **fuente única de verdad** y, a la vez, el punto de extensión; y el namespace da al usuario una salida (custom endpoints sin fork) sin ensuciar el catálogo. DÓNDE: `src/adapter/adapter_kind.rs`, `src/adapter/adapter_types.rs`, `examples/c06-target-resolver.rs`.
2. **Herencia declarada entre adaptadores: "OpenAI base + lo que cambia".** Los comentarios del enum lo dicen: "For fireworks.ai, mostly OpenAI", "Together AI (Mostly uses OpenAI-compatible protocol)", "Reuse some of the OpenAI adapter behavior, customize some (e.g., normalize thinking budget)". Por qué es buena: evita el antipatrón de 40 implementaciones completas y mantiene el coste de añadir un proveedor en decenas de líneas, sin perder la specialist de cada protocolo nativo. DÓNDE: `src/adapter/adapters/*/mod.rs` (p. ej. la familia `anthropic/` con `adapter_shared.rs` y `adapter_impl.rs`).
3. **Especificaciones por subsistema y una referencia de API escrita para LLMs.** `dev/specs/spec-adapter.md`, `spec-chat.md`, `spec-client.md`, `spec-tool.md`, `spec-common.md` y `docs/for-llm/api-reference-for-llm.md`. Por qué es buena: cuando un agente (o una persona) va a usar la librería, la referencia existe en un formato que un LLM puede leer y usar directamente; y la especificación escrita antes del código fija el contrato. DÓNDE: `dev/specs/` y `docs/for-llm/api-reference-for-llm.md`.

## Qué podría tomar MegaDaemon
- **AdapterKind como catálogo único de `rust-core/src/provider_catalog.rs`**: un enum de tipos de proveedor (Anthropic, OpenAI-Chat, OpenAI-Responses, Gemini, Antigravity, Bedrock…) con resolución por nombre de modelo y override por namespace, más un `AdapterKind` → adaptador. Esto unifica hoy el catálogo con `llm_gateway.rs` y con `antigravity_endpoint.rs`, que son caminos separados.
- **Familia "OpenAI base + overrides"** en `llm_gateway.rs`: los proveedores que hablan "casi OpenAI" (DeepSeek, Kimi, GLM, OpenRouter, ZAI) no deberían tener su propio pipeline completo; basta un adaptador que reutiliza la base y sobrescribe lo específico.
- **Referencia de API para LLMs** en `rust-core/src/skills.rs` y `mcp_control.rs`: el servidor MCP de MegaDaemon debería publicar una referencia de sus herramientas redactada para modelos (qué hace cada tool, cuándo usarla, cuándo no), en un fichero versionado; es lo que convierte un catálogo de herramientas en algo que un agente usa bien.
- **Adaptadores genéricos N configurables por entorno** (`GENAI_{n}_ENDPOINT`): el mismo mecanismo para que un usuario registre su propio endpoint compatible con OpenAI en `api_registry.rs` sin tocar el catálogo.
- **`docs/migration/`** como precedente: documentar los saltos de versión de la API pública de MegaDaemon (gates, hooks, MCP) para que los clientes externos no se rompan en silencio.

- **Puerto directo:** `src/adapter/adapter_kind.rs` (`AdapterKind`) -> `rust-core/src/provider_catalog.rs`.
- **Puerto directo:** `src/adapter/adapter_kind.rs` (`adapter_kind_str_maps`) -> `rust-core/src/provider_catalog.rs`.
- **Puerto directo:** `src/adapter/adapters/anthropic/adapter_shared.rs` (`base compartida de familia`) -> `rust-core/src/llm_gateway.rs`.
- **Puerto directo:** `docs/for-llm/api-reference-for-llm.md` (`referencia de API para LLM`) -> `rust-core/src/skills.rs`.

## Riesgos

- **MIT OR Apache-2.0:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Es una librería, no un daemon**: encaja en la capa de proveedores, pero MegaDaemon tiene capas que la librería no cubre (gates, delegación, sesiones).
- **Superficie grande**: 40 adaptadores significan 40 superficies de bugs; el "namespace" y el fallback genérico son el mitigation, pero cada proveedor nativo requiere mantener su streaming y su reasoning round-trip (`examples/c11-openai-resp-reasoning-roundtrip.rs` es el test que lo revela).
- **Dependencia de crates.io**: si MegaDaemon adoptase la librería entera, ataría su versión de API a la de genai; lo recomendable es reimplementar el *patrón* (enum + namespace + base OpenAI) en `provider_catalog.rs`.

## Puertos ya en codigo (tanda 6)

**Puerto aplicado**: SI. Estas ideas ya estan DENTRO de rust-core, adaptadas
y con su test (el bloque de Puerto directo de arriba es el mapa; aqui esta
el codigo):

| modulo trasplantado | simbolos | test | upstream | commit |
|---|---|---|---|---|
| `rust-core/src/kind_proveedor.rs` | `KindProveedor / MAPA / desde_clave / desde_modelo / por_prefijo` | `la_clave_y_el_texto_van_y_vienen_para_todo_el_catalogo / el_namespace_manda_sobre_el_prefijo_del_nombre / un_modelo_desconocido_cae_en_el_proveedor_local` | jeremychone/rust-genai: src/adapter/adapter_kind.rs | `9db0aa41` (etiqueta `tanda6-ola4`) |

Licencia dual en el upstream (MIT OR Apache-2.0): se aplica la MIT, con su
aviso en `docs/PORTES-TANDA6-LICENCIAS.md`.

Validacion: crate AISLADO (`#[path]` al fichero real) con `cargo test --offline --lib`.
Nunca `cargo` contra `rust-core` (tumba el nodo por OOM).

