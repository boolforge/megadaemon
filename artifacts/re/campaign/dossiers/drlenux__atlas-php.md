# drlenux/atlas-php

- URL: https://github.com/drlenux/atlas-php
- License: ninguna (sin fichero LICENSE) | Language: Rust | Stars: 0 | Last push: 2026-12-01
- Size: 312 files

## Que es

"Code Atlas": construye un mapa de un proyecto PHP/Yii2 con que clases y metodos existen, quien llama a quien, de donde se leen datos y donde se escriben, y bajo que condiciones se ejecutan las operaciones. Los analizadores estan escritos en Rust y embebidos en la aplicacion. La fuente del proyecto se lee **como texto**: no hacen falta PHP CLI, Composer, el autoloader ni ejecutar la aplicacion. El agente recibe todo esto por MCP; el desarrollador ve el grafo, revisa las correcciones y consulta las metricas en el navegador. Es la traduccion de la idea de graphmind (grafo de codigo para IA) al ecosistema PHP.

## Stack

Rust con tokio y axum para el servidor HTTP (src/http.rs) y un cliente PostgreSQL propio escrito sobre libpq (src/postgres.rs con PQconnectdb, PQexecParams, PQresultStatus). El motor de analisis esta en src/plugins/php/ con un modulo de flujo de datos (src/plugins/php/flow.rs). Capa de busqueda: src/grep_search.rs con un matcher propio (literal_score, compile_matcher, is_boundary_before) y una capa de texto para MCP (src/mcp_text.rs). PostgreSQL 17 con pgvector como almacen, Ollama para el indice de Markdown, Docker Compose para el despliegue, openspec/ para la especificacion del cambio y web/ para la interfaz. Documentacion en "How works.md", code-atlas-specification.md y docs/.

## Arquitectura

- src/service.rs - la fachada de dominio: AtlasService, ReadSourceRequest, SourceSlice, EnclosingEntity, SupplementRequest, Guard, con document_hashes, store_documents, document_stats, search_documents, with_progress, indexing_progress, source_paths. El indice se actualiza de forma incremental (document_hashes) y hay un Guard de concurrencia.
- src/plugins/php/mod.rs - el analisis de PHP: PhpLanguagePlugin, FlowDelta, NodesMap, Output, FlowHost, con analyze, analyze_with_members, analyze_files, stamp_db_connections, flush_occurrences, run_flow_pass. El grafo tiene tres capas: declaraciones, herencia, llamadas, mas lecturas, escrituras, variables, parametros y ramificaciones.
- src/plugins/php/flow.rs - el analisis de flujo: Binding, Typed, Env, Scope, Call, Substitution, con analyze, analyze_with, block, record_guard, exit_kind, tainted. Detecta de donde viene un valor y si esta "tainted".
- src/mcp_text.rs - la capa de texto para MCP: index_line, without_index, omit_resolutions, state_emptied_sections, called_by_notes, called_by_none_line, tree_depth. Convierte el grafo en texto compacto con el MCP, omitiendo lo que el modelo no necesita.
- src/http.rs - el servidor: router, reindex, reset_atlas, meta, indexing, indexing_ws, indexing_ws_session, push_indexing_snapshot. Hay WebSocket para el progreso de indexado.
- src/grep_search.rs - la busqueda literal y por patron con score propio.
- src/postgres.rs - el repositorio con pgvector.
- openspec/ - la especificacion del cambio, como fuente de verdad del diseno.

## Las tres mejores ideas

1. **Analizar como texto, sin ejecutar el proyecto.** El README lo dice sin rodeos: los fuentes se leen como texto, sin PHP CLI, Composer, autoloader ni arranque de la aplicacion. Esto elimina la dependencia de un entorno de ejecucion (el clasico problema del analisis estatico de PHP) y hace el analizador portable. Es una idea general: un analizador que lee bytes es un analizador que se puede meter en un daemon.
2. **El grafo distingue "llamado por" de "no llamado por".** mcp_text.rs -> called_by_notes y called_by_none_line, y el README avisa de que una lista de llamadores vacia no prueba que el codigo no se use. Esa honestidad epistemica (el grafo sabe lo que sabe y lo que no) es exactamente lo que un agente necesita para no inventar.
3. **Correcciones del agente separadas de los resultados del analisis, con revision humana y tres niveles de confianza.** El README lo lista como funcionalidad: el agente propone parches de conocimiento, el desarrollador los revisa, y hay tres niveles de confianza. Es la separacion entre "hecho observado" y "propuesta del modelo", que es la que evita que el grafo se contamine con alucinaciones.

## Qué podría tomar MegaDaemon

- rust-core/src/code_ast.rs + rust-core/src/re_ir.rs + rust-core/src/re_engine.rs: el motor de analisis de MegaDaemon ya existe. La idea de Atlas que falta es la capa de datos: origen y destino de las escrituras, condiciones de ejecucion y "taint" de valores (flow.rs).
- rust-core/src/mcp_ext.rs equivalent (mcp_ext.rs / contexto.rs): la idea de renderizar el grafo como texto compacto omitiendo lo que el modelo no necesita, en lugar de volcar el grafo entero.
- rust-core/src/gates.rs: los tres niveles de confianza y la revision humana de las correcciones del agente son el patron para el motor de auto-mejora (agent_mejora.rs): lo que el agente aprende va a una cola de revision, no al conocimiento vivo.
- rust-core/src/hooks_bridge.rs: el WebSocket de progreso de indexado es util para la UI de MegaDaemon durante tareas largas (inventario, reindexado).

Ganancia: una capa de grafo de datos (lecturas, escrituras, condiciones, taint) sobre el motor de analisis que MegaDaemon ya tiene, renderizada de forma compacta para MCP y con las propuestas del agente sujetas a revision.

**Puerto directo:**
- `src/service.rs` (`document_hashes, store_documents, document_stats) -> `rust-core/src/code_ast.rs`
- `src/plugins/php/mod.rs` (`extensions, analyze, analyze_with_members) -> `rust-core/src/mcp_ext.rs`
- `src/plugins/php/flow.rs` (`code, unknown, tainted) -> `rust-core/src/gates.rs`
- `src/mcp_text.rs` (`index_line, without_index, omit_resolutions) -> `rust-core/src/hooks_bridge.rs`

## Riesgos

- **Reutilizacion:** sin fichero LICENSE en el repo (no hay permiso de copia por defecto). **Puerto por reimplementacion**: son 200-400 lineas y se hace en una tarde.
- **El parser de PHP es la parte fragile**: con flow.rs (taint, scopes, bindings) el codigo es estructuralmente complejo y sus errores son silenciosos (un grafo incompleto parece un grafo vacio).
- **Dependencia de infraestructura**: PostgreSQL 17 con pgvector y Ollama. Para MegaDaemon, que usa SQLite, la version con vectores exige una decision de arquitectura; la alternativa es el indice de graphmind (que es local).
- **Madurez**: 312 ficheros, 0 estrellas, y el propio README advierte de que un lista de llamadores vacia no prueba nada. Tratar el output como pista, no como veredicto.
