# hwtnb/translation-lsp

- URL: https://github.com/hwtnb/translation-lsp
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-01
- Size: 337 files

## Que es

Un servidor de lenguaje (LSP) que traduce los **comentarios del codigo** y el Markdown en Zed y en VS Code, y muestra la traduccion al pasar el raton por encima. El fuente **no se modifica nunca**: la traduccion vive en el Hover, en un CodeLens y en la busqueda de palabras. Lee comentarios en mas de 40 lenguajes y formatos (Rust, TypeScript, Python, Go, shell...). Se puede traducir con ChatGPT usando tu plan, con la API de Anthropic o de OpenAI, con un servicio compatible con OpenAI (Ollama), con DeepL, con Google Cloud Translation, o con un modelo PLaMo propio. **Hasta que no se elige un proveedor, la extension no envia nada a un servicio externo.**

## Stack

- **Rust** (195 .rs) en crates/translation-lsp/ con submodulos: config/ (disk_cache, features, hover, language, limits, split, validation), lsp/ (server/ con administration, commands, lifecycle, menu, parts, scheduler, selection, stored_lenses, symbol_hover, translation, worker; document/ con history e indexed_text; preview/ con cache, files, markdown), providers/ (admission, anthropic, api_key, chat_completions, chatgpt, deepl, dictionary, error, credential_directory, ...).
- **Servidor LSP** que sirve a Zed y a VS Code con el mismo binario; extensions para ambas plataformas.
- **Precompilados** por sistema con SHA; se avisa de que **no estan firmados con Authenticode ni notarizados por Apple**.
- **Configuracion** validada (config/validation.rs) y con limites (config/limits.rs).

## Arquitectura

- crates/translation-lsp/src/
-   lsp.rs + lsp/                el servidor: document (con history e indexed_text),
-                               preview (cache, files, markdown), server (con
-                               administration, commands, lifecycle, menu, parts,
-                               scheduler, selection, stored_lenses, symbol_hover,
-                               translation, worker), activity, ui
-   providers/                   admission.rs (la admision), anthropic/, api_key/
-                               (con command.rs y terminal.rs), chat_completions/,
-                               chatgpt/ (con auth/ y auth_store), deepl, dictionary,
-                               credential_directory, error/
-   config/                      config.rs + submodulos, incluido disk_cache.rs
-   language.rs, lsp/language.rs  la deteccion de comentarios en 40+ lenguajes

## Las tres mejores ideas

### 1. La traduccion NO muta el fuente: se muestra en Hover y en CodeLens

**La idea.** La extension traduce los comentarios y el Markdown, y **el codigo fuente se queda exactamente como estaba** ("the source stays unchanged"). La traduccion aparece al pasar el raton (Hover, renderizada como Markdown), como primera linea sobre el comentario (CodeLens) y como busqueda de palabra. Para el Markdown seleccionado, la traduccion se calcula en segundo plano.

**Por que es buena.** Es una idea de **no destructividad** aplicada a una capacidad de IA: el resultado se ofrece sin reescribir el original. Para MegaDaemon, que trabaja sobre ficheros del dispositivo y sobre codigo de terceros, la disciplina de "la traduccion/interpretacion no reescribe el original" es exactamente la que evita ensuciar un APK de analysis o un codigo fuente.

**Donde esta.**
- crates/translation-lsp/src/lsp/document.rs y lsp/preview/markdown.rs (el render del Hover y del CodeLens)
- crates/translation-lsp/src/lsp/server/stored_lenses.rs (los CodeLens guardados)
- crates/translation-lsp/src/lsp/document/indexed_text.rs (el texto indexado que se traduce)

### 2. La admision del proveedor: la clave se introduce por comando o terminal, y no se envia nada hasta que se elige

**La idea.** providers/admission.rs mas providers/api_key/command.rs y terminal.rs: la credencial se captura interactivamente (por un comando o por el terminal), **nunca por un argumento en linea de comandos** (que acaba en el historial y en /proc). Y la regla del README: "Until you select a provider, the extension sends no text to an external service."

**Por que es buena.** Son dos reglas de seguridad pequenas y correctas: la clave no viaja por la linea de comandos, y el default es no enviar nada. Para MegaDaemon, que tiene api_key.rs, credenciales.rs y secretos.rs, el patron de "captura interactiva de credenciales" y de "fail-closed por defecto en la salida de datos" es directamente aplicable.

**Donde esta.**
- crates/translation-lsp/src/providers/admission.rs (y admission/tests.rs)
- crates/translation-lsp/src/providers/api_key/command.rs y api_key/terminal.rs
- crates/translation-lsp/src/providers/credential_directory.rs (donde se guardan)
- crates/translation-lsp/src/providers/chatgpt/auth/callback.rs y auth_store.rs (el login con callback)

### 3. El cache con historia del documento y la traduccion en segundo plano con limites

**La idea.** Hay un cache en disco (config/disk_cache.rs), un cache de previsualizacion (lsp/preview/cache.rs) y un **historial del documento** (lsp/document/history.rs): el documento tiene historia, no solo estado. Y la traduccion se calcula en segundo plano por un scheduler con **descripciones** (server/scheduler.rs + scheduler/descriptions.rs) y **limites** (config/limits.rs).

**Por que es buena.** El historial del documento es lo que permite que la traduccion sea coherente con el contexto (un termino se traduce igual que en el resto del fichero), y el scheduler con limites evita que una translated de un fichero gigante bloquee el LSP. Para MegaDaemon, cuyo historial esta en agent_loop.rs y board.rs, la idea del **documento con historia** (y no solo el ultimo estado) es pertinente.

**Donde esta.**
- crates/translation-lsp/src/lsp/document/history.rs (y su tests.rs)
- crates/translation-lsp/src/lsp/preview/cache.rs
- crates/translation-lsp/src/lsp/server/scheduler.rs con scheduler/descriptions.rs
- crates/translation-lsp/src/config/{disk_cache.rs,limits.rs}

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/secretos.rs + rust-core/src/api_key.rs + rust-core/src/redact_forma.rs + rust-core/src/eventos.rs.**

1. **La captura interactiva de credenciales, nunca por flag.** El comando de OpenGateway que se leyo en esa tanda hace justo esto: "opengateway account add openai --method key (prompted, never a flag)". La idea de translation-lsp lo implementa en el cliente: **la clave se pide por un comando o por el terminal**, con un modulo de admision que decide si se admite. Para MegaDaemon, que tiene api_registry.rs y credenciales.rs y ya tiene problemas de push protection por secretos en el repo, esta regla es directamente aplicable y barata.
2. **El default fail-closed de salida de datos.** "Hasta que no se elige un proveedor, no se envia nada." En MegaDaemon hay varios caminos por los que un dato del dispositivo podria salir (analytics, telemetria.rs, un relay). La regla que se propone: **ningun modulo envia datos a un servicio externo sin una decision de configuracion explicita y registrada**, y el estado por defecto es no-enviar. Eso encaja con el estilo "un motor caido es un estado, no una respuesta" y con el trabajo de megadaemon-directiva-unsafe-calidad.
3. **La no destructividad como norma del RE.** El motor de RE de MegaDaemon produce decompilaciones, Cadenas, exportaciones y reports. La idea: **el analisis se anota al lado del original, nunca lo sustituye**. Concretamente: cuando el motor de una decompilacion renombra un simbolo o recompila un fragmento, el original queda en el artefacto, y la version interpretada va marcada como derivada. Es un control de integridad que se puede verificar con un hash del original.

**Extra reutilizable:** el patron de un unico binario servidor que sirve a varios clientes (Zed y VS Code) es el mismo que el de MegaDaemon con el cockpit web y el MCP: **un nucleo, varias fronteras**. Y el hecho de que el LSP separe el "documento con historia" del "estado actual" es el mismo criterio con el que acp_sesion_store.rs separa la sesion de sus turnos.

**Puerto directo:**

- `crates/translation-lsp/src/providers/admission.rs` (`admission`) -> `rust-core/src/secretos.rs`.
- `crates/translation-lsp/src/providers/api_key/command.rs` (`command`) -> `rust-core/src/credenciales.rs`.
- `crates/translation-lsp/src/lsp/document/history.rs` (`history`) -> `rust-core/src/agent_loop.rs`.
- `crates/translation-lsp/src/lsp/server/scheduler.rs` (`scheduler`) -> `rust-core/src/quota_guard.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **0 stars, sin topics, reciente**: sin validacion externa. Ademas los binarios no estan firmados, lo que el propio README reconoce.
- **Producto de editor (Zed y VS Code)**: el contexto es el de un desarrollador en un PC. Lo transferible a MegaDaemon son las tres reglas (no destructividad, admision de credenciales, fail-closed de salida), no la aplicacion.
- **El cache de traduccion y el LSP dependen de APIs externas con coste**: un servidor LSP que llama a un LLM en cada hover es caro si no se cachea bien. El repo lo resuelve con cache e historial, pero el riesgo de coste existe y es el mismo que tiene el motor de MegaDaemon con el gateway.
- **Aviso explicito de los binarios sin firmar**: para un proyecto que se distribuye a usuarios, es un punto negativo que conviene retener (el gate de releasing de MegaDaemon, tools/acceptance_release.sh, ya comprueba la firma del ELF: hay ahi una leccion que este repo no aplica).