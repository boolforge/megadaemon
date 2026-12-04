# MR-TABATA/SyncLane

- URL: https://github.com/MR-TABATA/SyncLane
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-26
- Size: 103 files

## Que es

App gratuita y open source para macOS que guarda en tu Mac todas las conversaciones con IA (Claude Code, Codex, GitHub Copilot CLI, Gemini, ChatGPT, Antigravity CLI) en un unico sitio, buscables por palabra clave o fecha, y que ademas expone un servidor MCP de solo lectura para que la propia IA te responda a la pregunta de como resolvimos esto la semana pasada. Los datos se quedan en un SQLite local; por defecto no se envia nada a ningun servidor. La pieza interesante es el contraste: la IA que trabaja contigo puede tambien recordar lo que trabajaste con ella.

## Stack

Tauri 2 (src-tauri/) con frontend web (src/, web/), una extension de Chrome (extension/) para capturar las conversaciones web de Gemini y ChatGPT, y una CLI en Rust (src/importer.rs) para la importacion manual. Persistencia con rusqlite (SQLite) e indice de texto completo con soporte de substring en japones, SHA-256 (sha2) para el enmascarado de secretos, flate2 y zip para la importacion de exportaciones de claude.ai, keyring para credenciales, y clap para la CLI. Arte en art/, documentacion en docs/, tests en tests/ y skills/ para el uso con agentes.

## Arquitectura

- src/importer.rs - la recoleccion: ImportReport, Pb, CodexParsed, CopilotParsed, con collect_claude_incremental, collect_claude_file, import_claude, import_gemini, gemini_group_suffix, gemini_logs, import_gemini_file. Cada 30 segundos recoge lo nuevo de cada fuente; cada herramienta escribe en un formato distinto y cada uno tiene su parser.
- src/db.rs - el almacen: Counts, RoleCounts, TimelineEvent, SearchOrder, SearchHits, Scored, con default_db_path, open, open_readonly, session_events, open_memory, configure, ensure_sync_session_meta, has_tool_calls. Se guardan las entradas del usuario y las respuestas en texto, pero ni los resultados de herramientas ni el razonamiento: una decision de privacidad deliberada, documentada en el README.
- src/mcp.rs - el servidor MCP de solo lectura: Scope, Origin, Row, FakeTransport, Counting, con serve, serve_with, handle_message, initialize, tools, call_tool. La API JSON-RPC esta implementada a mano.
- src/sync/mask.rs - el enmascarado de secretos: Allow, Block, Lists, Masked, Scope, Rule, con from_text, contains, load_beside, load_texts, save_texts, count, rule. Hay listas de allow y block de patrones, y el texto se enmascara antes de guardarse.
- src/sync/tests.rs - los tests de sincronizacion con un servidor falso: Call, Scripted, FakeServer, Env, Routes, con ingest_calls, accept, request, no_sleep.
- src/projects.rs - la vista por proyecto: LatestSession, ProjectRow, ToolSession, ToolGroup, DaySummary, RawRow, con overview, timeline_days, sessions_by_tool, find, recent_sessions, first_question.
- src/export.rs - la exportacion a Markdown: Secrets, Lang, Prompt, Options, Item, Group, con parse, text, section_group, section_markdown, tool_label. Se puede filtrar por secreto al exportar.
- src/claude_ai.rs - la importacion de exportaciones de claude.ai: Limits, Skipped, FailedFile, ClaudeAiReport, Source, LimitReader, con has_problems e import_with_limits (importacion idempotente: reimportar la misma exportacion no duplica).

## Las tres mejores ideas

1. **La IA puede leer su propio historico, en solo lectura, por MCP.** mcp.rs expone la base de conversaciones como herramientas MCP. Es la idea de memoria compartida entre sesiones resuelta de la forma mas simple posible: un indice local consultado por el agente, sin embeddings ni vectores, con busqueda por texto.
2. **Decidir que no se guarda es parte del diseno.** El README lo dice de forma explicita: se guardan tus entradas y las respuestas en texto del modelo; no se guardan los resultados de las herramientas ni el razonamiento. Es una decision de minimizacion de datos tomada en el momento de ingestar, no despues. Por eso existe sync/mask.rs con reglas de allow y block.
3. **La importacion es idempotente y con limites explicitos.** claude_ai.rs -> import_with_limits, has_problems y la nota de que reimportar la misma exportacion no duplica. Un recolector de historico que se ejecuta cada 30 segundos tiene que ser idempotente por construccion.

## Qué podría tomar MegaDaemon

- rust-core/src/mcp_server.rs + rust-core/src/mcp_ext.rs: exponer el historico de sesiones del daemon como herramientas MCP de solo lectura para que un agente pueda consultar como se resolvio un problema en el pasado.
- rust-core/src/sync_chats.rs + rust-core/src/acp_sesion_store.rs: el patron de recoleccion incremental por fuente con parsers por herramienta y deduplicacion, mas la regla de no guardar razonamiento ni salidas de herramientas.
- rust-core/src/redact_forma.rs + rust-core/src/crypto_scan.rs: el enmascarado por reglas (allow y block) aplicado en el punto de escritura, antes de que el dato llegue a disco.
- rust-core/src/sync.rs: la idempotencia de la importacion y los limites explicitos de lectura.

Ganancia: memoria compartida entre sesiones expuesta por MCP, con minimizacion de datos decidida en la ingestion e importacion idempotente.

**Puerto directo:**
- `src/importer.rs` (`collect_claude_incremental, collect_claude_file, import_claude) -> `rust-core/src/mcp_server.rs`
- `src/db.rs` (`default_db_path, open, open_readonly) -> `rust-core/src/sync_chats.rs`
- `src/mcp.rs` (`serve, serve_with, handle_message) -> `rust-core/src/redact_forma.rs`
- `src/sync/mask.rs` (`from_text, contains, from_text) -> `rust-core/src/sync.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Solo macOS y solo lectura**: la extension de Chrome y la CLI tienen limites (la CLI no va en el dmg) y la cobertura de fuentes es parcial.
- **Privacidad en el historico**: un historial de conversaciones contiene secretos, prompts y rutas. El enmascarado por reglas cubre lo obvio, pero un patron no previsto se guarda. En MegaDaemon el filtro tiene que ser de allowed-list (secretos.rs).
- **Madurez**: 103 ficheros, 0 estrellas, publicado en japones. Tomar el patron de la ingestion idempotente y la regla de minimizacion.
