```bash
# onyx-dot-app/onyx

- URL: https://github.com/onyx-dot-app/onyx
- License: NOASSERTION (la API de GitHub no devuelve SPDX; el README declara MIT) | Language: Python | Stars: 33647 | Last push: 2026-12-03
- Size: 11939 files

## Que es
Plataforma de contexto y RAG auto-alojada: indexa y expone conocimiento de mas de 50 aplicaciones (GitHub, Slack, Google Drive, Jira, Confluence...) y lo sirve a LLMs, agentes y busqueda, con permisos heredados de la fuente. El README de 2026 lo reposiciona como "la capa de contexto de tu equipo y de tus agentes", no como un chat mas. Publica backend Python (FastAPI), web Next.js, CLI, app de escritorio Tauri, cliente movil, microVM (sandbox de Go) y widget. Es, con diferencia, el repositorio mas grande del lote: 11939 ficheros y 33k estrellas.

## Stack
Backend Python: FastAPI en backend/onyx/server/, PostgreSQL (via SQLAlchemy en backend/onyx/db/), Redis como cola y cache (backend/onyx/redis/), OpenSearch o Postgres para el indice (backend/onyx/document_index/opensearch/), embeddings y reranking, Celery/tareas en background (backend/onyx/background/periodic_poller.py). Web en Next.js/React (web/), escritorio en Rust + Tauri (desktop/src-tauri/), microVM aislada en Go (microvm/ con protos sandboxd y hostagent en .proto). Terraform para despliegue (terraform-provider-onyx/), Docker y Helm. CI y permisos de contribucion bien的样子 documentados (contributor_ip_assignment/, .github/, CODEOWNERS).

## Arquitectura
El backend esta partido en modulos con una frontera clara: ingestion, indexado y serving.

- backend/onyx/connectors/ - 1281 ficheros: un conector por fuente, con factory.py, interfaces.py, credentials_provider.py, credential_families.py, field_policy.py, planning_rule.py + planning_rule_registry.py, config_diff.py y config_hash.py. El planning_rule es la idea clave: cada conector declara como se van a(planning) sus Syncs, y el sistema decide si es necesario reindexar.
- backend/onyx/indexing/ - pipeline de indexado con chunkers por tipo: chunking/document_chunker.py, chunking/section_chunker.py, chunking/tabular_section_chunker/ (hojas de calculo y tablas), chunking/image_section_chunker.py, chunking/text_section_chunker.py, chunk_batch_store.py, document_push.py.
- backend/onyx/document_index/ - capa de acceso al indice con factory.py e interfaces.py, y una implementacion OpenSearch con benchmark de cuantizacion propio (opensearch/QUANTIZATION_BENCHMARK.md).
- backend/onyx/chat/ - 35 modulos: agent.py, agent_stream.py, process_message.py, renderer.py, citation_processor.py, checkpoint.py, run_store.py, persistence.py, restoration.py, stream_buffer.py, session_naming.py, incognito.py.
- backend/onyx/kg/ - grafo de conocimiento con definiciones de entidades (kg_default_entity_definitions.py) y reset del indice.
- backend/onyx/deep_research/ - flujo de investigacion multi-paso.
- backend/onyx/microvm/ y backend/onyx/sandbox_proxy/ - ejecucion aislada.
- backend/onyx/redis/ - la cola: redis_connector.py, redis_docprocessing.py, redis_document_set.py, redis_hierarchy.py.
- backend/onyx/background/periodic_poller.py - el planificador que dispara las sincronizaciones.
- backend/onyx/skills/, /tools/, /hooks/, /external_apps/, /integrations/, /federated_connectors/, /secondary_llm_flows/, /scheduled_tasks/, /feature_flags/, /evals/ - capacidades transversales.
- backend/onyx/access/ y backend/onyx/auth/ - permisos y autenticacion.

## Las tres mejores ideas

1. **Conectores con "planning rule" declarativa.** En backend/onyx/connectors/planning_rule.py y planning_rule_registry.py, cada conector declara como se decide si sus datos cambiaron; config_diff.py y config_hash.py detectan cambios de configuracion. La consecuencia practica: reindexar solo cuando hay motivo, no "por si acaso". Es el patron que necesita cualquier daemon con muchos fuses (MegaDaemon tiene device_inventory.rs y repo_updates.rs).
2. **Chunking por tipo de documento, no por tamano fijo.** El indice de chunking/ tiene un chunker distinto para texto, secciones, tablas y hojas de calculo (tabular_section_chunker/ con cell_values.py y workbook_chunks.py) y para imagenes. La calidad del RAG depende mas de esto que del modelo de embeddings.
3. **El indice es una interfaz, no una implementacion.** backend/onyx/document_index/factory.py + interfaces.py, con OpenSearch como una implementacion mas (y el benchmark de cuantizacion midiendo si merece la pena). Permite cambiar de motor de busqueda sin tocar el resto del sistema, y es la forma correcta de hacer que un daemon pueda operar con y sin indice.

## Que podria tomar MegaDaemon

- rust-core/src/daad.rs / daad_ir.rs + rust-core/src/catalogo_vivo.rs: el patron connector + planning rule encaja con el catalogo vivo de MegaDaemon: cada fuente (un APK, un repo, un dispositivo) declara como se sondea y cuando hay que refrescar.
- rust-core/src/contexto.rs + rust-core/src/message_tree.rs: la idea de servir "el contexto ya filtrado" en vez de obligar al agente a buscar (el README lo dice: en lugar de un agente que busca entre MCP y quema miles de tokens, Onyx devuelve el ground truth filtrado) es exactamente lo que el motor de delegacion de MegaDaemon deberia optimizar.
- rust-core/src/indexing no existe todavia, pero rust-core/src/re_bdd.rs / re_cff.rs / re_engine.rs ya hacen indexing estructural: el modelo "interfaz de indice + multiples backends" es la forma de crecer hacia busqueda vectorial sin reescribir.
- rust-core/src/evals: Onyx tiene un modulo evals/ con evaluacion de calidad de respuesta. MegaDaemon tiene gates, no evals de calidad semantica.

Ganancia: pasar de "el agente busca" a "el daemon entrega el contexto con permisos ya resueltos", que es la mayor palanca de coste que ofrece Onyx.

## Riesgos

- **Licencia ambigua**: la API devuelve NOASSERTION aunque el README declara MIT. Hay que leer LICENSE y el fichero de excepciones antes de tomar nada; ademas Onyx usa multiples subdirectorios con licencias propias (desktop, mobile, microvm, terraform provider). Regla: revisar por subproyecto.
- **Escala y complejidad**: 11939 ficheros, 1281 solo de conectores, Python mas TypeScript mas Go mas Rust. No es un modelo a copiar, es un modelo a estudiar por piezas.
- **Dependencias pesadas**: PostgreSQL + Redis + OpenSearch + microVM. MegaDaemon es un daemon con SQLite: adoptar el diseno conceptual (planning rules, index como interfaz) sin adoptar la infraestructura.
- **Riesgo de permisos**: el producto trata datos de empresa con permisos heredados. Si MegaDaemon conecta sus fuentes, el modelo de permisos debe ser de deny-by-default por fuente, igual que el access/ de Onyx.
```

