# KaisAbiyyi/mind-place

- URL: https://github.com/KaisAbiyyi/mind-place
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-12-03
- Size: 741 files

## Que es
Archivo local-first de conversaciones de IA: guarda las conversaciones de ChatGPT en un archivo **inmutable** en tu máquina, y luego te deja leerlas, buscarlas, inspeccionar sus revisiones, copiarlas y exportarlas desde una app de escritorio pequeña. Incluye una extensión de navegador de permisos mínimos que captura la conversación bajo demanda.

## Stack
Workspace Rust multi-crate (`crates/`): `archive-core`, `capture-host`, `document-core`, `index-core`. Tauri 2 para el lector de escritorio, extensión Manifest V3 en TypeScript, Node 24 para el build. Python sólo para el seeding de benchmarks (`scripts/`). Platforma calificada: Windows x64.

## Arquitectura
- `crates/archive-core/` — el corazón: `store.rs` (almacenamiento), `identity.rs`, `legacy.rs` (import de formato antiguo), `importers/` (`chatgpt_export.py`… en realidad `chatgpt_export.rs`, `claude_export.rs`, `gemini_takeout.rs`), `historical/` (`job.rs`, `manifest.rs`, `zip.rs`) para archivos de exportación.
- `crates/capture-host/` — el host nativo al que la extensión habla por *native messaging*: `ipc.rs`, `ipc_acl.rs` (control de acceso), `lib.rs`.
- `crates/document-core/` — extracción de texto y metadatos de PDF y OOXML: `pdf.rs`, `ooxml.rs`.
- `crates/index-core/` — indexación y búsqueda: `context.rs` + binarios como `mp-vault-migrate.rs`, `qualify_corpus.rs`.
- `benchmarks/continuity/v1/` — corpus, gold y **redteam-injection.json**: evaluación de continuidad con un corpus de inyección adversarial.
- Permisos de la extensión: sólo `activeTab`, `scripting`, `nativeMessaging`, `storage`; el acceso a `https://chatgpt.com/*` es opcional y está apagado por defecto.

## Las tres mejores ideas
1. **La captura cruda es la autoridad; todo lo demás es vista derivada reconstruible** (`crates/archive-core/src/store.rs` + la sección de arquitectura del README). El Markdown exportado y el texto indexado son proyecciones; el archivo crudo es la evidencia. *Por qué es buena*: separa el dato (que no se puede reconstruir si se pierde) de las vistas (que sí). Es el patrón correcto para cualquier sistema que archive. *Dónde*: `crates/archive-core/src/store.rs`, y la distinción se refleja en los tests `tests/raw_evidence_publication.rs` y `tests/validation_boundaries.rs`.
2. **Inmutabilidad y correcciones: cada captura es una revisión distinta, nunca una sobrescritura** (`crates/archive-core/src/store.rs`, `tests/import_second_correction.rs`). El repo tiene tests específicos para "importar una segunda corrección" y para "corrección no recíproca", lo que sugiere un modelo de reconciliación entre fuentes. *Por qué es buena*: el historial de una conversación con IA es evidencia; sobrescribirla destruye el único registro de qué dijo el modelo en qué momento. *Dónde*: `crates/archive-core/src/store.rs`, `crates/archive-core/tests/import_second_correction.rs`.
3. **Capturas automáticas marcadas como parciales porque el DOM no puede probarlas** (`crates/capture-host/` + la política documentada en el README). El sistema sabe que "sólo los mensajes ya cargados en el DOM" no equivale a "la conversación completa", y lo marca como parcial en vez de presentarlo como completo. *Por qué es buena*: es honestidad epistemológica metida en el modelo de datos, no en un warning de la UI. *Dónde*: `crates/capture-host/src/lib.rs` y `crates/capture-host/tests/adapter_regression.rs`.

## Qué podría tomar MegaDaemon
- **Memoria del daemon**: MegaDaemon guarda historia de sesiones. Adoptar "crudo = autoridad, derivados = vistas reconstruibles" separaría el almacenamiento de eventos del índice de búsqueda, permitiendo reindexar sin perder nada. Punto de integración: el módulo de memoria/estado de `rust-core/src/` y su capa de índice para la Web UI.
- **Marcado de completitud/parcialidad**: cuando el motor de auto-mejora collects evidencia (un prompt, un diff, un resultado), debería registrar si la captura fue completa o parcial, igual que un transcript truncado. Esto evita que la UI presente como completo un contexto truncado.
- **IPC con control de acceso** (`crates/capture-host/src/ipc_acl.rs`): el patrón "un host nativo con ACL, invocado por la extensión, que muere tras responder" es ideal para MegaDaemon: un *sidecar* efímero que acepta una orden, la ejecuta y se apaga, en vez de un daemon Eternal escuchando. Punto de integración: el módulo de hook/sidecar de `rust-core/src/`.
- **Benchmark de continuidad con redteam**: `benchmarks/continuity/v1/redteam-injection.json` es exactamente lo que MegaDaemon necesita para medir si su motor de auto-mejora resiste a un prompt inyectado en el contexto recuperado. Punto de integración: el banco de pruebas del gate de `rust-core/src/`.

## Riesgos
- **MIT**: permisivo; la regla del proyecto sigue aplicando (no transcribir).
- **Windows-only-qualified**: la app de escritorio sólo está calificada en Windows x64; el resto es best-effort. El núcleo Rust es multiplataforma, pero el *helper* nativo del navegador es específico de Windows (registro de native messaging).
- **Dependencia del DOM de ChatGPT**: la captura depende de la estructura del frontend de ChatGPT, que cambia sin aviso. Un motor que dependa de eso es frágil.
- **Scope**: 741 ficheros para archivar chats. Hay que extraer la idea (autoridad vs vista, inmutabilidad) y descartar el producto.
- **Privacidad**: guarda conversaciones localmente; en MegaDaemon eso significa decidir si el archivo crudo del daemon es borrable por el usuario (derecho de olvido) — algo que este repo resuelve guardando todo en el %APPDATA%.
