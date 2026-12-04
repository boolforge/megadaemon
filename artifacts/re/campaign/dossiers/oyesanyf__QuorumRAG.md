# oyesanyf/QuorumRAG

- URL: https://github.com/oyesanyf/QuorumRAG
- License: MIT OR Apache-2.0 (en Cargo.toml; sin fichero LICENSE en la raiz) | Language: Rust | Stars: 1 | Last push: 2026-11-28
- Size: 389 files

## Que es
Un daemon de RAG (Retrieval-Augmented Generation) y RLM local-first, peer-to-peer, con Web UI estilo ChatGPT, búsqueda híbrida vectorial + texto completo co-localizada, y aplicación criptográfica de privacidad. Se instala como servicio en Windows, Linux y macOS y abre `http://127.0.0.1:3031/`.

## Stack
Rust, workspace grande. Componentes: `crates/quorum-coordinator/` (el orquestador: `coordinator.rs`, `fusion.rs`, `adaptive_rag.rs`, `answer_orchestrator.rs`, `dlp_mesh.rs`, `artemis_airgap.rs`, `dfir_consensus.rs`, `forensic_normalizer.rs`, `crypto.rs`, `hardware.rs`, `cache/`, `agentic/` (`classify.rs`, `grade.rs`, `retrieve.rs`, `rewrite.rs`, `synthesize.rs`), `langextract/`), `crates/quorum-atlaskv/` (índice jerárquico: `hierarchy.rs`, `hikvp.rs`, `kg2kv.rs`, `interop.rs`), `crates/quorum-classifier/`, `crates/quorum-contract/`, `crates/quorum-cli/`. Dependencias: **LanceDB** (denso), **Tantivy** (BM25), **libp2p** (mesh firmado con Ed25519), **Microsoft Presidio + GLiNER** + VaultGemma-1B/RedactX-v3 (DLP de PHI/PII en tres motores), Ollama (offline).

## Arquitectura
- **Búsqueda híbrida**: LanceDB denso + Tantivy BM25, fusionados con **Reciprocal Rank Fusion** y expansión de ventana del documento padre. `crates/quorum-coordinator/src/fusion.rs`: `RrfCombiner::compute_rrf_score(ranks, k)` = suma de 1/(k+r); `fuse_dense_and_sparse` con pesos por señal, k=60 y **desempate determinista** por `(score DESC, chunk_id ASC, blake3_hash ASC)`.
- **Citación 100% textual**: la síntesis (LLM y la determinista offline) verifica `slice_text.contains(&verbatim_quote)` en cada fragmento citado.
- **Mesh P2P**: consultas firmadas Ed25519 y scatter-gather entre pares, con DLP de tres motores en el "airlock".
- **Diagnóstico structured de consultas por pares**: estado, número de chunks, número de citados, timeout y bloqueos de política, visibles en la UI.
- `crates/quorum-contract/` (`forensics.rs`, `marketplace.rs`, `nimble.rs`, `rlm.rs`) — contratos; `crates/quorum-coordinator/src/agentic/` — el bucle agéntico (clasificar, reescribir, recuperar, sintetizar, calificar).
- Paquetes de servicio: .msi, .deb, .rpm, .pkg, Docker.

## Las tres mejores ideas
1. **Verificación de citas por coincidencia textual literal** (el README: "LLM synthesis and deterministic offline synthesis verify `slice_text.contains(&verbatim_quote)` on every cited excerpt"). *Por qué es buena*: convierte "el modelo dice que lo cita" en "la cita está literalmente en el texto indexado". Es la misma clase de verificación que el gate de MegaDaemon necesita para las afirmaciones del motor de auto-mejora. Punto de integración: el verificador de salidas del motor de auto-mejora en `rust-core/src/`.
2. **RRF con desempate determinista por triple** (`crates/quorum-coordinator/src/fusion.rs`: `(score DESC, chunk_id ASC, blake3_hash ASC)`). *Por qué es buena*: el `blake3_hash` como último criterio garantiza que la salida es **estable entre ejecuciones** incluso con puntuaciones empatadas; eso es lo que hace que un índice sea reproducible y sus tests no sean intermitentes. Punto de integración: el módulo de recuperación de contexto de `rust-core/src/`.
3. **Diagnóstico de consultas por pares con campos estructurados** (estado, chunks, citados, timeout, bloqueos de política; renderizado en la UI). *Por qué es buena*: cuando una respuesta distribuida falla, hay que saber *dónde* falló: qué par no respondió, qué política bloqueó. Es el mismo patrón que el "buzón durable" de agents-manager y el "diagnóstico por par" de la Web UI de MegaDaemon. Punto de integración: la API de estado de la Web UI de `rust-core/src/`.

## Qué podría tomar MegaDaemon
- **Verificación literal de las citas**: todo lo que el motor de auto-mejora de MegaDaemon afirme (un fichero, una regla, un fragmento) debería poder comprobarse contra la fuente exacta, no contra un resumen. Punto de integración: el verificador del motor de auto-mejora.
- **Desempate determinista en cualquier ranking**: en el orden de sugerencias, candidatos o skills aprendidas, usar un triple (score, id, hash del contenido) para que el resultado sea reproducible. Punto de integración: el módulo de recuperación/ranking de `rust-core/src/`.
- **Diagnóstico por origen con campos estructurados**: en la Web UI, cada resultado de una consulta distribuida debe decir de dónde vino, cuánto costó y si una política lo bloqueó.
- **DLP en el camino de entrada**: los 3 motores (Presidio + GLiNER + modelo) como idea general — filtrar PII antes de persistir o antes de enviar a un subagente. Punto de integración: el módulo de redacción/PII de `rust-core/src/`, si existe, o su creación.

### Puerto directo

*Sin permiso de copia: las rutas de abajo son la especificación a reimplementar (200-400 líneas por idea), no ficheros a copiar.*

**Puerto directo:** `crates/quorum-coordinator/src/fusion.rs` (`RrfCombiner.fuse_dense_and_sparse`, `compute_rrf_score`, `fuse_rankings_with_peers`) -> `rust-core/src/contexto.rs`.
**Puerto directo:** `crates/quorum-coordinator/src/agentic/synthesize.rs` (`repair_ungrounded_draft_deterministically`, `emit_final_answer`) -> `rust-core/src/gates.rs`.
**Puerto directo:** `crates/quorum-coordinator/src/agentic/grade.rs` (`GradeRelevanceNode.execute`) -> `rust-core/src/agent_mejora.rs`.
**Puerto directo:** `crates/quorum-coordinator/src/dlp_mesh.rs` (`MeshDlpPolicy`, `DlpEnforcementMode`) -> `rust-core/src/redact_forma.rs`.

## Riesgos
- **Reutilizacion:** sin fichero LICENSE en la raiz (no hay permiso de copia por defecto). **Puerto por reimplementacion**: son 200-400 lineas y se hace en una tarde.