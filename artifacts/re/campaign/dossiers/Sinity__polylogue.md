# Sinity/polylogue

- URL: https://github.com/Sinity/polylogue
- License: MIT | Language: Rust | Stars: 14 | Last push: 2026-12-03
- Size: 1880 files (1328 `.rs`, 57 `.sql`, 68 `.jsonl`, 46 `.md`), 198 MB

## Que es
Un archivo local de todo tu trabajo con IA: captura cada sesión que tengas con Claude Code, Codex, Gemini CLI (leyendo donde esas herramientas escriben sus datos) y con ChatGPT, claude.ai o AI Studio (con sus exportaciones y una extensión de navegador), **conserva los bytes originales**, los parsea a un modelo único de sesiones y su linaje, y deja que tú y tus agentes busquéis, leáis, midáis y anotéis ese historial desde la CLI, por MCP o en una UI web. La tesis: los agentes son usuarios de primera clase y arrancan cada sesión con un *brief* sacado del propio archivo.

## Stack
Rust, workspace de 13 crates (`crates/model`, `sources`, `store`, `engine`, `query`, `render`, `reading`, `sinex`, `testkit`, `polylogue`). Dependencias: `rusqlite` (SQLite embebido, con `backup`), `blake3`, `zstd`, `axum`, `tokio`, `rustls`/`rcgen` (TLS propio), `rmcp` (MCP), `proptest` (tests de propiedades), `notify`. Build con Nix (flake + módulo Home Manager + módulo NixOS) o con Cargo. Cliente Python en `clients/python/`. Instaladores de hooks y extensión de navegador vía `polylogue install HARNESS` / `polylogue install chrome`.

## Arquitectura
Pipeline en cuatro etapas, cada una un crate:
- `crates/sources/` — **lectores por herramienta**: `claude_code.rs` (`ClaudeCode`, `ParserState`, `record_session`), `codex.rs` (`CodexRecord`, `Rollout`, `quota`, `usage`) y `gemini.rs`. Normalizan cada formato al modelo común.
- `crates/model/` — el modelo de dominio: sesiones, mensajes, tool calls, linaje y **estados de completitud** (valores cero, vacío, ausente, no disponible y parcial son distintos: `value_states_keep_zero_empty_missing_unavailable_and_partial`).
- `crates/store/` — persistencia: `writer.rs` (`Writer`, `WriterQueue`, `WriterPublication`, `publish`, `recompute`) con **copia al escribir** (`write_prefix_copy`, `same_piece_bytes`) e indexación incremental; `read.rs` (`completeness`, `pending_chains`, `snapshot_cache`, `cursor_index_instance`).
- `crates/engine/` — el planificador: `pass.rs` (`TurnOutcome`, `PassProgress`, `slow_archive_write`) y `pool.rs` (`Pool`, `Queue`, `Priority`, `submit_chain`).
- `crates/query/` — un lenguaje de consulta propio con relaciones (`crates/store/src/query/compile/relations.rs`, `crates/store/src/query/fields.rs`: `Rule`, `Expr`, `PeriodIndex`).
- `crates/polylogue/` — la CLI de línea de comandos y el daemon; `crates/render/` — renderizadores (texto, JSON, HTML) con tokens compartidos y HTML sin scripts.
- `crates/sinex/` — el modo remoto previsto (store de bytes fuera del proceso).

## Las tres mejores ideas
1. **Los bytes originales son la verdad; el índice es derivado.** El store nunca reescribe lo que llegó: copia por prefijo (`write_prefix_copy`), comprueba que el trozo no cambió (`same_piece_bytes`) y **recalcula** (`recompute`) en vez de parchear. Consecuencia: el índice de búsqueda se puede tirar y reconstruir sin perder nada, y un bug de indexación nunca destruye evidencia. Dónde vive: `crates/store/src/writer.rs`, `crates/store/src/writer/parses.rs`.
2. **La instrumentación del harness del usuario nunca lo rompe: *fail-open* con spool en fichero.** Los hooks se escriben en un spool de una línea por evento; si el daemon no está, el hook **no falla** (`hooks fail open without a daemon`); una última línea truncada se **conserva** y el siguiente evento la recupera (`torn_last_line_is_preserved_and_next_event_recovers_in_archive`); la instalación rehúsa symlinks y tiene *rollback*. Dónde vive: `crates/polylogue/src/hook/tests.rs`, `crates/polylogue/src/daemon/hook.rs`.
3. **El *brief* de arranque con presupuesto explícito de tokens.** Un agente abre su sesión con un resumen sacado del archivo, con un límite duro de tokens (`default_budget_tokens`), un alcance por directorios y repos (`scope_dirs`, `repo_names`) y sólo anotaciones elegibles (`eligible_note`, `unjudged_other_annotations`). La idea: "ponerse al día" es una consulta acotada, no un volcado de historial. Dónde vive: `crates/polylogue/src/brief.rs` (`BriefRequest`, `PreparedBrief`, `default_budget_tokens`).

## Qué podría tomar MegaDaemon
- **Journal unificado con bytes originales.** El repo acaba de unificar el journal (cola + tablero + tablón) y `rust-core/src/logs.rs`, `rust-core/src/sync_chats.rs` guardan lo que pasó. Adoptar "el fichero original es la verdad y el índice se recalcula" evitaría el modo de fallo clásico: un índice corrupto que hace perder conversaciones. Concreto: `rust-core/src/logs.rs`, `rust-core/src/sync_chats.rs`, `rust-core/src/state_dir.rs`.
- **Hooks *fail-open* con spool.** `rust-core/src/hooks_bridge.rs` y `crates/hooks-payload/` conectan MegaDaemon con los hooks de otros agentes: si el daemon está caído, el hook del usuario **no debe** romperle la herramienta. La regla "spool de una línea por evento + recuperación de línea truncada + instalación que rehúsa symlinks" es directamente adoptable. Concreto: `rust-core/src/hooks_bridge.rs`.
- **El motor de auto-mejora puede leer el archivo.** `rust-core/src/agent_mejora.rs` (`analizar()`, `aprender()`) aprende de logs; si existiera un archivo unificado de sesiones con linaje y coste, el motor podría comparar "cómo resolví esto antes" sin re-ejecutar. Concreto: `rust-core/src/agent_mejora.rs` + `rust-core/src/delegate.rs` (`AccountStats` ya mide por cuenta).
- **Coste por sesión y por llamada de herramienta.** `crates/polylogue/src/daemon/query/tests.rs` muestra `input_nusd` y `priced` como columnas consultables: el gasto es *dato de primera clase*, no un log. Concreto: `rust-core/src/gasto_datos.rs` y `rust-core/src/price_table.rs`.


**Puerto directo:** `crates/store/src/writer.rs` (`write_prefix_copy`, `same_piece_bytes`, `recompute`) -> `rust-core/src/logs.rs` (los bytes originales son la verdad; el índice se recalcula).

**Puerto directo:** `crates/polylogue/src/brief.rs` (`PreparedBrief`, `default_budget_tokens`, `scope_dirs`) -> `rust-core/src/agent_mejora.rs` (brief de arranque con presupuesto de tokens y alcance por directorios).

**Puerto directo:** `crates/polylogue/src/hook/tests.rs` (`spool_files`, `hook_spool_files_get_one_line_per_event`, `torn_last_line_is_preserved_and_next_event_recovers_in_archive`) -> `rust-core/src/hooks_bridge.rs` (hook fail-open con spool de una línea por evento y recuperación de línea truncada).

**Puerto directo:** `crates/store/src/read.rs` (`completeness`, `pending_chains`) -> `rust-core/src/state_dir.rs` (lectura con estado de completitud y cadenas pendientes).

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`). Los crates de `crates/` son propios, no hay horneado de terceros.
- **Dependencias externas por rama `master` sin fijar (`polylogue-sinex-common`)** el build no es reproducible y un cambio upstream rompe el repo sin aviso. Si MegaDaemon adopta algo de aquí, tiene que hacerlo con su propio `Cargo.lock` y sin arrastrar ese árbol.
- **El modo "primary" (store remoto Sinex) no está disponible**: la mitad del diseño apunta a un servicio que no existe en este repo. Cuidado con leer el README como si el producto completo estuviera aquí.
- **Los hooks tocan la configuración del usuario** (settings de Claude Code / Codex): un error de escritura rompe la herramienta de terceros. De ahí las pruebas (`install_writes_a_file_and_refuses_symlinks`, `rollback`, `hook_install_merges_and_is_idempotent`). MegaDaemon tiene el mismo riesgo en `rust-core/src/hooks_bridge.rs` y `rust-core/src/mcp_control.rs`.
- **Tamaño y madurez**: 1.880 ficheros, 14 estrellas, creado en 2026-04. Es un sistema joven y enorme; las ideas son extrapolables, el código no es una referencia estable.
