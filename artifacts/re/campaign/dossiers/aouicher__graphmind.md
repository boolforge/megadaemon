# aouicher/graphmind

- URL: https://github.com/aouicher/graphmind
- License: MIT | Language: Rust | Stars: 219 | Last push: 2026-12-03
- Size: 259 files

## Que es

"Inteligencia de codigo local-first" para asistentes de IA: convierte tu repositorio en un grafo de conocimiento que el agente puede consultar, navegar y recordar. Cuatro capas: (1) grafo estructural a nivel de funcion, basado en AST con tree-sitter para mas de 30 lenguajes; (2) embeddings semanticos sobre simbolos (ONNX local, OpenAI o Voyage AI); (3) memoria persistente para decisiones, patrones y convenciones, que sobrevive entre sesiones; (4) enlaces entre repositorios registrados. Todo local, sin puertos abiertos por defecto y sin telemetria. El benchmark queBcita el README: hasta 5700 veces menos tokens que una busqueda cruda.

## Stack

Workspace Rust con nueve crates: graphmind-cli, graphmind-config, graphmind-core, graphmind-db, graphmind-desktop, graphmind-embeddings, graphmind-license, graphmind-mcp y graphmind-memory. Arbol-sitter para el parseo de mas de 30 lenguajes, SQLite para el grafo, embeddings locales con ONNX o APIs externas, y un servidor MCP con 25 herramientas. Se integra con Claude Code mediante hooks (commands/claude_hook.rs) y un SKILL.md. Frontend de escritorio con React/TypeScript (assets/) e instalacion via script (scripts/install.sh) con verificacion SHA256SUMS.

## Arquitectura

- crates/graphmind-db/src/builder.rs - la construccion del grafo: GraphBuilder, BuildResult, BuildOptions, SourceFile, ParsedImport, ParsedCallSite, con extension_to_language, dotted_extension, language_by_name, shebang_language, script_language_of_file, is_cancelled. El builder sabe deducir el lenguaje por extension, por shebang y por script, y se puede cancelar.
- crates/graphmind-db/src/queries.rs - las consultas: SymbolRow, SymbolWithEdge, FileDep, FileConnection, CyclePair, Stats, con find_symbol, find_symbol_filtered, search_symbols, is_indexed_file, files_in_languages. Se devuelven los ciclos de dependencias (CyclePair), que es informacion de mantenimiento muy concreta.
- crates/graphmind-memory/src/store.rs - la memoria declarativa: MemoryType, MemoryUpdate, MemoryError, MemorySource, MemoryEntry, con apply_to, priority, is_priority, pin. Hay entradas fijadas (pin) que no se olvidan.
- crates/graphmind-memory/src/consolidate.rs - la consolidacion de la memoria; cross_links.rs - los enlaces entre repos; cross_infer.rs - la inferencia de relaciones; identifiers.rs, terms.rs, search.rs, index.rs.
- crates/graphmind-cli/src/commands/claude_hook.rs - la integracion con Claude Code: all_hook_files, hooks_dir, settings_path, hooks_fingerprint, fingerprint_of, expected_registrations, installed_registrations, installed_hooks_outdated. **Comprueba que los hooks instalados son los que el producto espera**: si el usuario edito el settings, avisa.
- crates/graphmind-cli/src/commands/build.rs - el indexado: build, build_changed_between, record_build, build_single, open_embedding, embed_inputs, sync_embeddings, run_embedding_step. El indexado incremental entre dos commits es la clave para no reindexar todo.
- crates/graphmind-config/src/config.rs - la configuracion: Tier, Feature, LicenseConfig, McpConfig, DefaultsConfig, ProjectConfig, con repo_opted_out, effective_batch_size, auto_promote_threshold.
- crates/graphmind-config/src/mcp_clients.rs - el descubrimiento de clientes MCP: McpClient, ConfigRead, Outcome, con config_path, is_installed, servers_path, claude_cli_scope.
- crates/graphmind-config/src/claude_code.rs - la sincronizacion con Claude Code: ClaudeCodeSync, ClaudeCodeRemoval, registered_keys, is_complete, sync_claude_code_projects, keys_configured.
- crates/graphmind-license/src - la licencia (comercial o no).

## Las tres mejores ideas

1. **El grafo responde preguntas que la busqueda textual no puede.** El README lo formula asi: "codigo muerto, dependencias, radio de impacto" (blast radius). Con nodos y aristas a nivel de funcion, el radio de impacto de un cambio es una consulta, no una busqueda. Esta es la idea de mayor valor para un daemon que coordina agentes: el agente sabe a que le va a afectar lo que va a tocar.
2. **El fingerprint de los hooks detecta que la integracion se ha roto.** claude_hook.rs -> hooks_fingerprint, expected_registrations, installed_registrations, installed_hooks_outdated. El producto comprueba que su propia integracion con la herramienta de terceros sigue siendo la que instalo, y avisa si no. Es un patron de "integracion verificable" que MegaDaemon deberia aplicar a sus bridges (antigravity_bridge.rs, codex-as-api).
3. **La memoria tiene prioridades y entradas fijadas.** store.rs -> priority, is_priority y pin, con MemoryType y MemorySource. No todo el conocimiento vale lo mismo: hay hechos que se fijan y no se olvidan, y hay una jerarquia. Es el modelo que necesita el motor de auto-mejora de MegaDaemon para no perder lo importante al consolidar.

## Qué podría tomar MegaDaemon

- rust-core/src/re_ir.rs + rust-core/src/code_ast.rs: MegaDaemon ya tiene un motor de analisis. El salto de GraphMind es la capa de grafo consultable (dependencias, ciclos, radio de impacto) y el indice incremental entre commits.
- rust-core/src/mcp_server.rs + rust-core/src/mcp_ext.rs: el patron de exponer el grafo como herramientas MCP (25 en GraphMind) es la via de dar contexto estructurado a los agentes sin gastar tokens en busqueda.
- rust-core/src/agent_mejora.rs + rust-core/src/contexto.rs: la memoria declarativa con prioridad y pin, y la consolidacion con cross_links, son el modelo de memoria del motor.
- rust-core/src/hooks_bridge.rs: el fingerprint de hooks integracion verificable.

Ganancia: el daemon responde preguntas de arquitectura (radio de impacto, dependencias rotas, codigo muerto) en vez de dejar que el agente busque a ciegas, y comprueba que sus propias integraciones siguen vigentes.

**Puerto directo:**
- `crates/graphmind-db/src/builder.rs` (`extension_to_language, dotted_extension, language_by_name) -> `rust-core/src/re_ir.rs`
- `crates/graphmind-db/src/queries.rs` (`find_symbol, find_symbol_filtered, find_symbol_by_name) -> `rust-core/src/mcp_server.rs`
- `crates/graphmind-memory/src/store.rs` (`from_str, is_empty, apply_to) -> `rust-core/src/agent_mejora.rs`
- `crates/graphmind-memory/src/consolidate.rs` -> `rust-core/src/hooks_bridge.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Dependencia de tree-sitter y de modelos de embedding**: 30+ lenguajes implican 30+ grammars; el peso del binario y el tiempo de build son considerables.
- **Riesgo de exactitud**: un grafo de AST puede tener falsos positivos (llamadas dinamicas, macros, metaprogramacion). El producto lo asume, pero cualquier conclusion que MegaDaemon derive del grafo debe marcarse como pista y no como veredicto (el mismo criterio que atlas-php aplica con su nota epistemica).
