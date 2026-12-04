# shahbaz242630/zaaheen

- URL: https://github.com/shahbaz242630/zaaheen
- License: custom (prohibe copiar) | Language: Rust | Stars: 0 | Last push: 2026-12-01
- Size: 867 files

## Que es

"Una memoria para todas tus apps de IA": una app de escritorio que da a Claude, Cursor, ChatGPT y cualquier cliente MCP una unica memoria privada y duradera sobre ti. Las memorias se guardan cifradas en tu propio ordenador y nunca se suben; la cuenta de Zaaheen solo sirve para iniciar sesion y cobrar suscripcion. Los modelos que encuentran y ordenan las memorias corren en local, sin IA online. Se publica el codigo precisamente para que cualquiera pueda comprobar como se tratan los datos.

## Stack

Workspace Rust con crates bien separados: vault-cli (la CLI), vault-storage (persistencia), vault-retrieval (busqueda), vault-consolidator (consolidacion), y mas. Tauri 2 (tauri, tauri-build, tauri-plugin-dialog, tauri-plugin-updater) con el crate apple-native-keyring-store para el keychain de macOS y keyring-core. Almacenes: rusqlite para el metadatos, **lancedb** (lance-core, lance-io, lancedb, arrow-array, arrow-schema) para los vectores y **duckdb** para consultas analiticas, mas object_store. Modelos locales: llama-cpp-2 (LLM local) y ort (ONNX Runtime) con tokenizers. Criptografia: blake3, dryoc, subtle, sha2, getrandom. MCP con rmcp. Seguridad de releases con minisign-verify. deny.toml para auditar dependencias, rust-toolchain.toml y un pipeline con gitleaks y gitleaksignore.

## Arquitectura

- crates/vault-storage/src/metadata_store.rs - los hechos con metadatos: MemoryFilter, MetadataStore, con lock, open, open_existing, open_blocking, create_memory, get_memory, update_memory, delete_memory. El lock es explicito.
- crates/vault-storage/src/vector_store.rs - el indice vectorial: VectorStore, LanceVectorStore, con upsert, bulk_upsert, delete, search, count, contains, dimension, validate_readable.
- crates/vault-storage/src/graph_store.rs - el grafo: GraphStore, DuckDbGraphStore, GraphSeal, EntitySnap, TraversalOptions, con create_entity, create_relationship, relationships_for_entity, traverse, supersede_relationship. **supersede_relationship** es la clave: las relaciones se versionan, no se borran.
- crates/vault-storage/src/cascading.rs - la degradacion controlada: DegradedMode, CascadePayloadV1, StorageBackend, Ack, con open_with_at_rest_key, flush_graph, assemble, degraded, metadata, vector_store, graph_store. Si un subsistema falla, el vault entra en modo degradado con un *ack* explicito, no se rompe en silencio.
- crates/vault-retrieval/src/structured_read_pipeline.rs - la lectura con criterios: ReadQuery, StructuredReadResponse, RelevantFact, HealthInfo, HealthStatus, HealthWarning, con with_reranker, with_relevance_gate, with_max_candidates. El **relevance_gate** descarta lo que no es suficientemente relevante.
- crates/vault-consolidator/src/consolidator.rs - la consolidacion: Consolidator, ConsolidationReport, EnrichmentReport, ConflictReview, con run_at, consolidation_watermark, advance_consolidation_watermark, capture_checkpoint. Una marca de agua: solo se consolida lo que ha cambiado.
- crates/vault-consolidator/src/phases/contradiction.rs - la deteccion de contradicciones: PairVerdict, StaleSide, PromptBody, detect_pair_contradiction, detect_contradiction_nary, stale_by_recency, judge_candidate_pairs. Detecta que dos memorias se contradicen y cual es mas reciente.
- crates/vault-cli/src/main.rs - la CLI con comandos: init, erase_vault, consolidate, checkpoint, mcp, agent. Los comandos de borrado y de consolidate estan ahi, no escondidos.

## Las tres mejores ideas

1. **La memoria es un grafo con relaciones versionadas, no una lista de textos.** graph_store.rs -> create_relationship, traverse y supersede_relationship: cuando una memoria cambia, la relacion vieja se marca como sustituida en vez de borrarse. Eso hace auditable por que el agente creo una contradiccion y por que la resolvio de una manera y no de otra.
2. **La consolidacion tiene marca de agua y checkpoints.** consolidator.rs -> consolidation_watermark, advance_consolidation_watermark y capture_checkpoint: solo se reconsolida lo nuevo, y hay un punto de retorno si el proceso se interrumpe. Es la diferencia entre un motor de memoria que escala y uno que se degrada con el tiempo.
3. **El vault degrada de forma explícita y lo dice.** cascading.rs -> DegradedMode, Ack y el estado de salud de cada subsistema (vector_store, graph_store, metadata). Si el indice vectorial no arranca, el sistema lo declara y sigue sirviendo lo que puede, en vez de fallar en silencio. El retrieval tambien tiene HealthWarning.

## Qué podría tomar MegaDaemon

- rust-core/src/contexto.rs + rust-core/src/message_tree.rs: el grafo con relaciones versionadas es una forma superior de modelar la memoria del daemon. Lo que se sabe y lo que se ha corregido quedan enlazados.
- rust-core/src/agent_mejora.rs: el motor de auto-mejora de MegaDaemon es, en esencia, un consolidador de memoria. Adoptar la marca de agua (solo reprocesar lo nuevo), el checkpoint y la deteccion de contradicciones (phases/contradiction.rs) es un salto directo de calidad.
- rust-core/src/dao / almacenamiento (buscar el modulo equivalente): el modo degradado explicito con Ack, util para que el daemon siga operando cuando un subsistema falla.
- rust-core/src/mcp_server.rs: el comando mcp de la vault es un servidor MCP de memoria que cualquier cliente puede usar. El patron de "la memoria se sirve por MCP, no por un SDK propietario" es el que quiere el README.

Ganancia: memoria con relaciones versionadas, consolidacion incremental con checkpoints, deteccion de contradicciones entre recuerdos, y degradacion declarada en vez de silenciosa.

**Puerto directo:**
- `crates/vault-storage/src/metadata_store.rs` (`lock, open, open_existing) -> `rust-core/src/contexto.rs`
- `crates/vault-storage/src/vector_store.rs` (`upsert, bulk_upsert, delete) -> `rust-core/src/agent_mejora.rs`
- `crates/vault-storage/src/graph_store.rs` (`create_entity, flush, get_entity) -> `rust-core/src/mcp_server.rs`
- `crates/vault-storage/src/cascading.rs` (`is_degraded, open_with_at_rest_key, flush_graph) -> `rust-core/src/mcp_server.rs`

## Riesgos

- **Reutilizacion:** licencia propia que dice explicitamente que no se copia. **Puerto por reimplementacion** del modelo (son 4 crates pequenos).
- **Doble motor de datos**: rusqlite + lancedb + duckdb es mucho peso para un daemon. La version con vectores obliga a decidir la arquitectura.
- **Modelos locales incrustados**: llama-cpp-2 y ort hacen el binario enorme y la compilacion lenta; en MegaDaemon (que va al movil) eso es un problema real.
- **Coste de la consolidacion**: detectar contradicciones con un LLM local es lento. La marca de agua lo hace viable, pero exige diseno desde el principio.
