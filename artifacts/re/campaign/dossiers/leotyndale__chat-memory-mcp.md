# leotyndale/chat-memory-mcp

- URL: https://github.com/leotyndale/chat-memory-mcp
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-28
- Size: 21 files

## Que es

Una CLI y un servidor MCP local-first que unifican el historial de Cursor, **Antigravity**, Codex
y ChatGPT en una sola capa de memoria sobre SQLite FTS5, con busqueda en chino e ingles.
Es un producto pequeno (21 ficheros) y muy concreto: importar conversaciones de cuatro fuentes,
indexarlas con un tokenizador que entiende chino, y servirlas por MCP.

## Stack

- Rust 2021; CLI y servidor MCP sobre stdio.
- SQLite con FTS5 para la busqueda de texto completo (`src/db.rs`: `SCHEMA`,
  `MemoryStore`).
- Tokenizacion con **jieba** para chino (`src/tokenize.rs`).
- Importadores por fuente en `src/importers/`.
- Registrado en Glama como servidor MCP.

## Arquitectura

- **MCP** (`src/mcp.rs`): `handle_json_line()`, `serve_stdio()`. Transporte
  stdio, una linea JSON por mensaje.
- **Almacen** (`src/db.rs`, `10 KB`): `SCHEMA` (el esquema de la base) y
  `MemoryStore`.
- **Tokenizador** (`src/tokenize.rs`): `jieba()`, `tokens()`,
  `index_text()`, `match_query()`, `snippet()`, con sus tests. La separacion
  entre `index_text()` (como se indexa) y `match_query()` (como se busca) es
  importante: la consulta se normaliza **al reves** que la indexacion.
- **Modelo** (`src/model.rs`): `ParsedMessage`, `ParsedConversation`,
  `SearchHit`, `ConversationDetail`, `SourceStats`.
- **Importadores** (`src/importers/`): `antigravity.rs` (`read_antigravity_dir()`),
  `chatgpt.rs` (`read_export()`), `codex.rs` (`read_codex_dir()`),
  `cursor.rs` (`read_cursor_db()`), y el orquestador `mod.rs` con
  `hash_id()`, `clip()`, `SyncReport`, `discover_default_cursor_db()`,
  `discover_default_antigravity_dir()`, `discover_default_codex_dir()` y
  `sync_all_local()`.
- Tests de integracion en `tests/integration_test.rs`.

## Las tres mejores ideas

1. **Indexar y buscar se normalizan al reves, y por eso son dos funciones distintas.**
   `src/tokenize.rs` separa `index_text()` de `match_query()`, con
   `jieba()` como tokenizador y `tokens()` como base comun.
   Por que es buena: es un error clasico.indexar con un criterio y buscar con otro hace que
   la busqueda falle en silencio para algunos textos. Separar las dos funciones, y por tanto
   poder testear cada una por separado (`match_query()` y `snippet()` tienen sus
   tests), convierte un problema difuso de "no encuentra nada" en dos funciones verificables.
   Donde esta: `src/tokenize.rs`.

2. **La identidad de un registro importado es un HASH, no un identificador del origen.**
   `src/importers/mod.rs` define `hash_id()` (y `clip()` para recortar). Cada
   conversacion importada de cualquier fuente recibe una identidad derivada de su contenido.
   Por que es buena: permite reimportar las mismas conversaciones cuantas veces quieras sin
   duplicar, y comparar entre fuentes: si el mismo contenido aparece en Cursor y en Codex, el
   hash lo detecta. Es la forma de hacer idempotente una importacion desde fuentes que no
   ofrecen identificadores estables.
   Donde esta: `src/importers/mod.rs` (`hash_id()`, `clip()`).

3. **Una capa de memoria unica sobre fuentes heterogeneas, con un informe de sincronizacion.**
   `src/importers/mod.rs` tiene `sync_all_local()` (descubre e importa de todas las
   fuentes locales), `discover_default_cursor_db()`, `discover_default_antigravity_dir()`,
   `discover_default_codex_dir()BT~ y `SyncReport`, mas `SourceStats` en el modelo.
   Por que es buena: el agente no necesita saber de donde viene una conversacion; pregunta a la
   capa de memoria y recibe el contenido con su procedencia. Y el informe de sincronizacion dice
   que se importo de cada fuente, que es el dato que hace falta para saber si la memoria esta
   completa.
   Donde esta: `src/importers/mod.rs`, `src/model.rs` (`SourceStats`).

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/antigravity_sessions.rs` y
  `rust-core/src/sync_chats.rs` (el almacen de conversaciones del daemon, que ya es
  donde vive el historico unificado y buscable).**
  La idea de la capa de memoria unica sobre fuentes heterogeneas. Concreto: que el daemon
  indexe las sesiones de Antigravity (y de lo que ya exista de otros origenes) en una tabla
  con FTS5 y exponga una busqueda unica, en vez de tener cada fuente con su propia consulta.
  Con el tokenizador propio, con el patron `index_text()`/`match_query()` separados
  y con identidad por hash, la reimportacion es idempotente.
  Ganancia: el agente puede recordar "lo que hablamos sobre el modulo X" sin saber de donde
  salio.
- **Punto de integracion secundario: `rust-core/src/mcp_server.rs`.**
  La idea de la identidad por hash. Concreto: que las sesiones y los artefactos del daemon
  tengan una identidad derivada del contenido, de modo que reindexar o reimportar no duplique
  nada y se pueda detectar el mismo objeto bajo dos nombres.
- **Tercero: `rust-core/src/agent_digest.rs`.**
  La idea del informe de sincronizacion (`SyncReport`, `SourceStats`). Concreto: que
  la nota de aprendizaje del daemon incluya un recuento por origen de lo que se ha indexado, y
  que ese recuento sea la prueba de que la memoria esta completa (o de que algo no se ha
  importado).
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `src/tokenize.rs` (`index_text, match_query, snippet`) -> `rust-core/src/agent_digest.rs`
- `src/importers/mod.rs` (`hash_id, clip, sync_all_local, SyncReport`) -> `rust-core/src/sync.rs`
- `src/importers/antigravity.rs` (`read_antigravity_dir`) -> `rust-core/src/antigravity_sessions.rs`
- `src/db.rs` (`SCHEMA, MemoryStore`) -> `rust-core/src/sync_chats.rs`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Madurez:** 0 estrellas, 0 issues, creado el 2026-11-28. Proyecto de dias, muy pequeno
  (21 ficheros) y sin uso verificable.
- **Dependencia de formatos de terceros:** los importadores leen bases de datos y directorios de
  Cursor, Codex, ChatGPT y Antigravity, cuyos formatos cambian. El patron de aislar un modulo
  por fuente (y el hash de identidad) es lo que permite repararlos sin rehacer el resto.
- **Riesgo de privacidad:** una capa de memoria unificada sobre el historial de todos los
  agentes es un punto de concentracion de datos privados. En MegaDaemon eso obliga a que la
  memoria este en el estado cifrado del daemon, con la misma politica que el resto
  (`cert_vault.rs`, acceso solo del propio daemon).
- **Limites del analisis:** se leyeron el README (4.9 KB) y la superficie publica de 13 ficheros
  Rust de 21 (casi todos). No se leyeron las implementaciones de `src/db.rs` ni de los
  importadores. El comportamiento exacto es NO VERIFICADO.
