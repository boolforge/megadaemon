# planetaryescape/chatgpt-cli

- URL: https://github.com/planetaryescape/chatgpt-cli
- License: **sin fichero LICENSE en el repo** | Language: Rust | Stars: 4 | Last push: 2026-11-30
- Size: 285 files (181 `.rs`, 45 `.md`, 8 `.sql`, 14 `.snap`), 1,8 MB

## Que es
CLI y TUI no oficiales para buscar, exportar y gestionar el historial de ChatGPT desde la terminal. Reutiliza **tu sesión de navegador ya iniciada** en la máquina (no hay OAuth ni API key), mantiene un **índice SQLite local** y ofrece búsqueda por texto completo, por embeddings locales, o por ambas. Además, una clasificación opcional ("Jev" y "Luna") sugiere qué conversations conservar, archivar o borrar. El disclaimer del README es explícito y raro: usa APIs privadas de la app web descubiertas por ingeniería inversa, OpenAI puede cambiarlas sin aviso, y no está afiliado a OpenAI.

## Stack
Rust en workspace: `crates/chatgpt` (el cliente), `crates/core`, `crates/daemon` (19 módulos: sincronización, búsqueda, indexación, clasificación, política, render), `crates/store` con 8 migraciones SQL, `crates/embed` (embeddings locales), `crates/model-api`, `crates/protocol` (12), `crates/launcher`, `crates/tui`, y `crates/fake-chatgpt`. macOS y Linux (glibc ≥ 2,35); en Linux, `secret-tool` y `xdg-mime` y el llavero de Secret Service desbloqueado. El instalador **verifica el SHA-256 del release** antes de instalar.

## Arquitectura
- `crates/daemon/src/sync/` — la sincronización leyendo donde el navegador guarda sus datos.
- `crates/daemon/src/search/indexer.rs` — el índice: texto completo y vectores.
- `crates/daemon/src/classify/pipeline.rs` — la clasificación que sugiere conservar/archivar/borrar.
- `crates/daemon/src/policy/` — las políticas (qué se indexa, qué se conserva).
- `crates/chatgpt/src/cookies/linux/` — la capa de cookies por plataforma (Keychain "Safe Storage" en macOS, Secret Service en Linux).
- `crates/fake-chatgpt/` — **un doble del servicio** para poder probar todo sin la web real.
- `crates/store/migrations/` — esquema versionado; `crates/tui/` — la interfaz de terminal.

## Las tres mejores ideas
1. **Reutilizar la sesión del navegador en vez de inventar un login.** El CLI toma las cookies de los navegadores soportados y usa el almacén seguro del sistema ("Safe Storage" en macOS, Secret Service en Linux) para descifrarlas; no hay API key ni flujo OAuth propio. La idea: **el login ya resuelto del usuario es la credencial más barata que existe** (y la más frágil). Dónde vive: `crates/chatgpt/src/cookies/`.
2. **Un doble del servicio completo (`fake-chatgpt`) que permite probar el daemon entero.** `crates/fake-chatgpt/src/lib.rs`: todo el pipeline de sincronización, indexación y clasificación se puede ejercitar sin la web real. La idea: **el único tests de un scraper es un doble del servicio**. Dónde vive: `crates/fake-chatgpt/`.
3. **La clasificación sugiere qué borrar; no lo borra.** La idea de "Jev" y "Luna" es una sugerencia de acción sobre el archivo personal, separada de la ejecución. La idea: **el producto propone la limpieza y el usuario conserva la decisión**. Dónde vive: `crates/daemon/src/classify/pipeline.rs` y `crates/daemon/src/policy/`.

## Qué podría tomar MegaDaemon
- **El store con migraciones y el índice derivado.** `crates/store/migrations/` + `crates/daemon/src/search/indexer.rs`: el patrón de "store local versionado + índice que se puede reconstruir" es el mismo que `Sinity/polylogue` y que MegaDaemon debería aplicar a `rust-core/src/sync_chats.rs` y `logs.rs`. Concreto: `rust-core/src/store_manager.rs`.
- **Dobles de servicio para probar el daemon sin red.** MegaDaemon tiene `rust-core/src/mcp_server.rs`, `llm_gateway.rs` y `adb_client.rs`: un doble del proveedor o del móvil permitiría probar `agent_loop.rs` entero. Concreto: `rust-core/tests/`.
- **Reutilizar una sesión ya existente en vez de crear otro login.** MegaDaemon tiene `rust-core/src/ls_auth.rs` y `google_auth.rs`; el enfoque alternativo (reutilizar la sesión del navegador del host o del móvil) es más frágil pero evita el consentimiento. Concreto: `rust-core/src/ls_auth.rs`.
- **Sugerir la limpieza sin ejecutarla.** Concreto: `rust-core/src/catalogo_vivo.rs` + `rust-core/src/agent_digest.rs`.


**Puerto directo:** `crates/daemon/src/search/indexer.rs` (`Indexer`, `pass_succeeded`, `fetch_now`) -> `rust-core/src/store_manager.rs` (indexador por pasadas que se puede relanzar). (reimplementar la idea: 200-400 líneas; sin permiso de copiar).

**Puerto directo:** `crates/daemon/src/classify/pipeline.rs` (`Classifier`, `classify`, `cached_summaries`) -> `rust-core/src/agent_digest.rs` (clasificación que sugiere qué conservar y no borra por su cuenta). (reimplementar la idea: 200-400 líneas; sin permiso de copiar).

**Puerto directo:** `crates/daemon/src/sync/mod.rs` (`Syncer`, `Schedule`, `reconcile`, `delta`) -> `rust-core/src/sync_chats.rs` (sincronización con delta y reconciliación). (reimplementar la idea: 200-400 líneas; sin permiso de copiar).

**Puerto directo:** `crates/fake-chatgpt/src/lib.rs` (`Chat`, `fixtures`, `typesafe`) -> `rust-core/src/movil/mock.rs` (doble del servicio para probar el daemon entero sin red). (reimplementar la idea: 200-400 líneas; sin permiso de copiar).

**Puerto directo:** `crates/daemon/src/policy/mod.rs` (`Verdict`, `required`, `PolicyError`) -> `rust-core/src/tool_policy.rs` (política de qué se indexa y qué se conserva, con veredicto y motivo). (reimplementar la idea: 200-400 líneas; sin permiso de copiar).

## Riesgos
- **No hay fichero `LICENSE` en el repo**: no hay cesión de derechos, así que **no hay permiso de copiar**; el puerto práctico es **reimplementar** (200-400 líneas por idea). El único texto de licencia del árbol es `third_party/impit/LICENSE.md` (Apache-2.0), que cubre una dependencia vendorizada de terceros, no el código propio del repo.
- **Depende de APIs privadas descubiertas por ingeniería inversa**: puede dejar de funcionar de un día para otro, y obtener acceso a la sesión del navegador roza los términos de OpenAI. El propio README lo dice; en MegaDaemon, cualquier función de este tipo debe llevar el riesgo escrito en la interfaz (directriz de honestidad del gateway).
- **Manejo de cookies y del llavero del sistema**: leer credenciales del navegador es una operación de alto riesgo; en MegaDaemon, `rust-core/src/credenciales.rs` y `secretos.rs` tienen reglas mucho más estrictas que este repo.
- **Datos personales**: indexa el historial completo de ChatGPT del usuario; el borrado y la retención son un problema de privacidad de primer orden.
- **Repo pequeño sin licencia ni comunidad**: 4 estrellas, 285 ficheros, sin tests de integración con el servicio real. Tratar como prototipo con buenas ideas de estructura.
