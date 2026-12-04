# vvooki-sys/loomem

- URL: https://github.com/vvooki-sys/loomem
- License: Apache-2.0 | Language: Rust | Stars: 5 | Last push: 2026-12-03
- Size: 681 files

## Que es
Una **capa de contexto** open-source para agentes LLM: un único binario Rust servido por MCP que le da a Claude, ChatGPT, Codex o cualquier cliente MCP los hechos, decisiones e historial que necesita. Local-first, embeddings en el propio dispositivo, y recuperación híbrida (BM25 + vector + grafo). El lema es explícito: "cambia el modelo, cambia la herramienta; tu contexto te sigue".

## Stack
Rust, workspace con `loomem-core` (todo el dominio) y `loomem-server` (HTTP + MCP). RocksDB para almacenamiento (`loomem-core/src/storage.rs`), Tantivy para el índice de texto completo (`loomem-core/src/tantivy_index.rs`), embeddings locales. Servido sobre MCP con instrucciones en `loomem-server/mcp_instructions.md` y docs en `docs/mcp-tools.md`.

## Arquitectura
- `loomem-core/src/search/` — el motor de recuperación: `fusion.rs` (RRF), `query_taxonomy.rs` (`WeightVector` por tipo de consulta), `query_classifier.rs`, `signals/` (dense, lexical, recency, entity_match).
- `loomem-core/src/ambient/` — la capa "ambient": `retrieval.rs` (Layer 1), `synthesis.rs`, `cache.rs`, `marker.rs`, `types.rs`.
- `loomem-core/src/associator/` — consolidación y descubrimiento: `clustering.rs`, `graph_walk.rs`, `dream.rs`, `serendipity.rs`, `temporal.rs`, `tracking.rs`, `sap.rs`.
- `loomem-core/src/consolidation.rs` + `consolidation/graph_publication.rs` — promoción de observaciones a hechos consolidados.
- `loomem-core/src/dream*.rs` — el worker de consolidación en segundo plano: `dream.rs`, `dream_auto.rs`, `dream_pass.rs`, `dream_schedule.rs`, `dream_security.rs`, `dream_inflight.rs`.
- `loomem-core/src/crypto/` — cifrado en reposo (`at_rest.rs`, `provider.rs`); `loomem-core/src/access_audit/` — auditoría de accesos.
- `loomem-core/src/decay.rs`, `contradiction.rs`, `derived_safety.rs`, `apply_guard.rs` — gobierno del conocimiento.
- `loomem-core/src/cost_tracker.rs` + `cost_tracker/selector.rs` — coste por selector.
- `loomem-server/src/handlers/` — endpoints, entre ellos `ambient.rs` y `ambient_selection.rs`; `loomem-server/src/access_hook.rs`, `auth.rs`, `deferred.rs`, `entity_worker.rs`.

## Las tres mejores ideas
1. **"Sueño" (dream) como consolidación programada y con presupuesto** (`loomem-core/src/dream.rs`, `dream_auto.rs`, `dream_schedule.rs`, `dream_security.rs`). Un worker en segundo plano agrupa chunks por sujeto, fusiona observaciones en hechos consolidados, resuelve contradicciones y promueve a L1. Tiene `cost_cap_usd_per_run`, `auto_trigger_threshold`, `auto_cooldown_secs` (debounce de ingestas masivas) y `schedule_enabled`. *Por qué es buena*: la consolidación de memoria no puede ser síncrona (rompe el coste y la latencia) ni manual (se pudre); un proceso de fondo con coste acotado, umbral y cooldown es el diseño correcto. *Dónde*: `loomem-core/src/dream.rs`, `loomem-core/src/dream_auto.rs`.
2. **RRF con renormalización en cold-start** (`loomem-core/src/search/fusion.rs`). `score_fused(c) = Σ w_signal · 1/(k + rank_signal(c))` con k=60; los canales con puntuación toda cero no aportan nada y **su peso se renormaliza** a los canales no vacíos para que el peso total siempre sume 1. *Por qué es buena*: en un índice pequeño o recién poblado, la fusión "se divide por cero" silenciosamente y devuelve basura; la renormalización explícita mantiene la fusión coherente y está documentada en el propio módulo. *Dónde*: `loomem-core/src/search/fusion.rs`, función `fuse` con `FusionParams`.
3. **El vector de pesos por tipo de consulta como invariante explícita, no como accidente** (`loomem-core/src/search/query_taxonomy.rs` + `ambient/retrieval.rs`). El módulo documenta que el canal `graph_edge` está reservado con peso 0.0 porque la señal aún no se calcula, para que el invariante sobreviva cuando la señal llegue. *Por qué es buena*: "reservar el canal y documentar por qué está a cero" evita que alguien lo rellene sin entender las consecuencias, y deja la decisión escrita. *Dónde*: `loomem-core/src/search/query_taxonomy.rs` (`WeightVector`), `loomem-core/src/ambient/retrieval.rs`.

## Qué podría tomar MegaDaemon
- **El motor de auto-mejora**: si MegaDaemon aprende del uso, su equivalente al "sueño" es una pasada programada que consolida lo aprendido (patrones de fallo, convenciones del repo) en hechos estables. Punto de integración: el módulo de auto-mejora de `rust-core/src/`, con un worker de consolidación con `cost_cap` por pasada, umbral de disparo y cooldown. Es la idea más directamente transferible de todo el repo.
- **Capa de contexto MCP reutilizable**: MegaDaemon puede exponer su memoria como servidor MCP con herramientas de consulta, de modo que Claude Code, Codex o Antigravity consulten el mismo contexto. Punto de integración: el servidor MCP de `rust-core/src/` + el endpoint de "contexto de sesión".
- **Gobernanza del conocimiento**: `decay.rs`, `contradiction.rs`, `apply_guard.rs` y `derived_safety.rs` son el conjunto que decide *qué sigue siendo verdad* y *qué puede el agente escribir*. Un gate de auto-mejora de MegaDaemon necesita exactamente esa separación:允许 aplicar vs.權威.
- **Auditoría de accesos** (`access_audit/`): cada lectura de la memoria deja rastro. Relevante si la Web UI muestra la memoria al usuario.

### Puerto directo

**Puerto directo:** `loomem-core/src/dream.rs` (`DreamConfig`, `default_auto_trigger_threshold`, `default_auto_cooldown_secs`, `DreamResult`) -> `rust-core/src/agent_mejora.rs`.
**Puerto directo:** `loomem-core/src/search/fusion.rs` (`fuse`, `renormalize`, `RRF_K`) -> `rust-core/src/contexto.rs`.
**Puerto directo:** `loomem-core/src/search/query_taxonomy.rs` (`WeightVector.for_type`, `TIER_ZERO`, `normalize`) -> `rust-core/src/model_options.rs`.
**Puerto directo:** `loomem-core/src/apply_guard.rs` (`ApplyGuard`, `begin_section`, `checkpoint`) -> `rust-core/src/gates.rs`.


**Puerto aplicado (2026-12-04):** la pieza vive en `rust-core/src/fusion_rrf.rs`, con 16 tests propios, en el commit `b51c4b6` (etiqueta `tanda2-fusion-rrf`). Va en un modulo propio y no en `contexto.rs` porque ese modulo lo comparten varias piezas y no se edita a lo bruto. Fusion RRF: se combinan denso, lexico, entidad y reciente por el puesto y no por la magnitud, y el peso de un canal vacio se reparte entre los que si aportan.
## Riesgos
- **Reutilizacion:** Apache-2.0. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).