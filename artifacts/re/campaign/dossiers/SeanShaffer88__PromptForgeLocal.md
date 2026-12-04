# SeanShaffer88/PromptForgeLocal

- URL: https://github.com/SeanShaffer88/PromptForgeLocal
- License: MIT | Language: Rust (Win32/Direct2D) | Stars: 0 | Last push: 2026-12-02
- Size: 33 files (árbol HEAD; 14 en crates/, 10 en raiz, 4 en docs/)

## Que es
Gestor de snippets de código para escritorio Windows 11, 100% offline y sin telemetria: indexa bloques de código de tus propias carpetas, los guarda en un SQLite local con busqueda de texto completo y los formatea en un paquete de contexto para pegar en Claude, Claude Code, ChatGPT, Codex, Cline o un flujo local con Ollama o DeepSeek.
No hay red, ni cuenta, ni telemetria: ni siquiera hay crates de red en el árbol de dependencias.
La interfaz esta dibujada a mano con Direct2D sobre una capa Win32 escrita a mano, sin framework de UI.
Va dirigido a quién reutiliza código con frecuencia y quiere llevar ese contexto a un modelo sin depender del historial de ningún chat.

## Stack
- **Rust** con tres piezas: promptforge-core (motores headless y un único registro de comandos para GUI y CLI), promptforge-platform (todo el código de SO y FFI, en cuarentena) y el shell de la aplicación.
- **Win32 + Direct2D/DirectWrite** dibujados a mano; el build incrusta icono y recursos con windres.
- **SQLite** en modo WAL con tabla virtual **FTS5** y triggers de sincronización, contadores de uso y gestion de fijados y de caducidad.
- **blake3** para deduplicar; estimador de tokens propio (ceil de caracteres Unicode entre 3.8).
- Configuración en config.toml junto al ejecutable, con schema_version para migrar hacia arriba.

## Arquitectura
- **crates/core/src/command.rs** es el nucleo de la arquitectura: "Every user interaction - toolbar button, keyboard shortcut, tray menu, context menu, CLI verb - is a Command dispatched through Ops::dispatch. UI layers never touch the database or config directly; they send commands and render the immutable Snapshot they get back."
- **Asimetria deliberada entre copiar y exportar**: el comando CopyPayload lleva un flag redacted (la UI lo etiqueta "Copy As-Is (Unredacted)"), mientras que el comando de escritura a fichero esta **siempre redactado** y el código lo dice sin rodeos: "there is deliberately no unredacted file-export command".
- **crates/core/src/guard.rs** es el escaner previo de secretos y rutas sensibles, 100% local: una tabla pequena de reglas con nombre, una heurística de entropia para cadenas largas sin prefijo, y reglas Regex adicionales del usuario en config.toml (los patrones invalidos se ignoran, nunca son fatales). Cada regla declara como se reescribe el hallazgo (por ejemplo, Bearer seguido de REDACTED en lugar de sustituirlo todo).
- **crates/core/src/indexer.rs** indexa carpetas vigiladas, extrae fragmentos marcados en el código (marcadores de estilo // @snippet:, # @snippet: o -- @snippet: hasta @endsnippet, y bloques delimitados bajo títulos ### en Markdown) y deduplica con blake3.
- **Seguridad de fuente caducada**: si el fichero indexado se borra o se mueve, el snippet se marca [Stale Source] en vez de eliminarse en silencio, y el usuario elige **Keep as Manual** o **Remove**.
- **Anillo de presupuesto de tokens** con objetivo configurable (4.000 por defecto, entre 1.000 y 32.000) sobre los snippets en cola.
- **crates/core/src/formatter.rs** tiene tres formatos de salida deterministas (Claude/ChatGPT Markdown, Agent XML para Claude Code/Codex/Cline, Minimal Raw) con las reglas de escape XML y el estimador de tokens.
- **crates/core/src/error.rs** define errores tipados por módulo (Db, Config, Index, Export, NotFound) con mensajes en lenguaje claro: "no panics, no swallowed errors".
- **CLI completa**: toda capacidad de la ventana existe también como verbo de línea de comandos, con salida --json para consumo por maquina.

## Las tres mejores ideas
1. **Un único registro de comandos por el que pasa toda mutacion, y la UI solo renderiza snapshots inmutables.** Cada interaccion (boton, atajo, menu, verbo CLI) es un Command despachado por Ops::dispatch, y ninguna capa de UI toca la base de datos ni la configuración. *Por que es buena:* hace que la aplicación de escritorio y la CLI sean la misma aplicación, que la UI sea trivialmente testeable (mismo camino de código) y que no haya estado escondido en los manejadores de eventos. *Donde esta:* crates/core/src/command.rs (el enum de comandos y Ops::dispatch) y el contrato Snapshot.
2. **La asimetria copiar/exportar: el portapapeles puede llevar texto sin redactar si el usuario lo pide explícitamente; un fichero nunca.** El comando de portapapeles tiene el flag y la UI lo rotula de forma explícita, y el comando de escritura a disco esta siempre redactado, sin variante. *Por que es buena:* estos dos usos tienen perfiles de riesgo distintos (pegar es transitorio y deliberado; escribir un fichero es persistente y acaba en repositorios), y la política se aplica en la capa de comandos, no en la interfaz. *Donde esta:* crates/core/src/command.rs (CopyPayload con redacted, y el comentario del comando de exportacion a fichero).
3. **Nunca borrar en silencio un elemento indexado: marcarlo como caducado y devolver la decisión al usuario.** Si el fichero de origen se borra o se mueve, el snippet pasa a [Stale Source] y el usuario elige conservarlo como manual o eliminarlo. *Por que es buena:* el fallo típico de un indexador es la destruccion silenciosa de material que el usuario todavia quiere; la marca de caducidad más la decisión explícita evita la perdida irreversible. *Donde esta:* crates/core/src/indexer.rs y crates/core/src/db.rs (el campo is_stale) y el comando KeepAsManual.

Extra: las **reglas del escaner de secretos son una tabla con nombre y política de reescritura**, más patrones del usuario que si son invalidos se ignoran en vez de romper el arranque: añadir una regla nueva es añadir una fila.

## Qué podría tomar MegaDaemon
- **rust-core/src/tool_policy.rs + rust-core/src/mcp_server.rs**: la idea del **registro único de comandos/acciones** es directamente aplicable al servidor MCP y a la Web UI de MegaDaemon: cada efecto (leer, escribir, ejecutar, delegar) sería un comando despachado por un único punto, con la UI y la CLI como dos clientes del mismo contrato. Ganancia: elimina la divergencia entre lo que se puede hacer desde el chat y lo que se puede hacer desde la UI, que es donde aparecen los agujeros.
- **rust-core/src/crypto_scan.rs + rust-core/src/secretos.rs**: la idea del **escaner local de secretos con reglas nombradas, heurística de entropia y patrones del usuario** encaja con crypto_scan.rs (MegaDaemon ya tiene un módulo con ese nombre). Concreto: aplicar el mismo escaner a cualquier texto que vaya a salir del daemon hacia un LLM, no solo a ficheros.
- **rust-core/src/skills.rs + rust-core/src/contexto.rs**: la idea del **paquete de contexto con presupuesto de tokens y formatos de salida deterministas** es aplicable al modo en que MegaDaemon inyecta skills y contexto en el prompt: un formateador con salida estable (Markdown, XML de agente, minimo) y un anillo de presupuesto con techo.
- **rust-core/src/snapshot.rs + rust-core/src/store_manager.rs**: la idea de **marcar como caducado en vez de borrar** es aplicable al store de MegaDaemon cuando una fuente (fichero, repo, sesión) desaparece: el estado "caducado" con decisión del usuario, en vez de un borrado automático.
- **rust-core/src/config_efectiva.rs**: la idea del **schema_version para migrar la configuración hacia arriba** y de tolerar claves desconocidas es la práctica estándar de una config durable.

**Puerto directo:**

- `crates/core/src/command.rs` (`Ops`) -> `rust-core/src/tool_policy.rs`.
- `crates/core/src/command.rs` (`CopyPayload`) -> `rust-core/src/crypto_scan.rs`.
- `crates/core/src/indexer.rs` (`scan_dedupes_and_marks_stale`) -> `rust-core/src/skills.rs`.

## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Específico de Windows**: Win32, Direct2D y windres; la idea del registro de comandos es portable, la pila de UI no. MegaDaemon es multiplataforma y Android, así que el nucleo habria que escribirlo aparte (que es justamente lo que hace PromptForgeLocal: el nucleo headless es portable, la plataforma no).
- **El escaner de secretos tiene falsos negativos por diseño**: la heurística de entropia no detecta un secreto con formato raro, y la reescritura por regla puede romper un token valido. Es una red secundaria, no una garantia; combinado con el patrón de "copiar sin redactar" puede dar una falsa sensacion de seguridad.
- **Heredar el formato de otra herramienta**: los marcadores @snippet y el estilo de cabecera de Markdown atan el formato a los hábitos de la comunidad.
- **0 estrellas y push reciente**: sin adopción; el valor esta en la disciplina de arquitectura (comandos, snapshots, asimetria copiar/exportar).
