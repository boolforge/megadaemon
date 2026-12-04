# laurentvv/RepoCrate

- URL: https://github.com/laurentvv/RepoCrate
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-02
- Size: 63 files

## Que es

App de escritorio nativa (Rust + egui) que convierte un repositorio en contexto limpio listo para un LLM: eliges ficheros, ves el conteo de tokens en tiempo real contra la ventana de contexto del modelo que elijas, y copias un bloque bien estructurado a Claude, ChatGPT, Gemini o cualquier agente. Es un port nativo de PasteMax (Electron, sin mantenimiento), y el README insiste en que las comparativas estan medidas, no estimadas. El problema que resuelve es practico: pegar codigo a mano es lento y falla de formas predecibles (se te olvida un fichero, metes node_modules, revientas la ventana de contexto).

## Stack

Rust con egui/eframe para la GUI (egui_extras), sin Electron ni Node. Dependencias notables: tiktoken-rs para el conteo de tokens, ignore (el parser de .gitignore), rayon para el escaneo en paralelo, notify + notify-debouncer-full para el refresco al guardar, crossbeam-channel para comunicacion entre hilos, rfd para los dialogos nativos, ureq como cliente HTTP (para el catalogo de modelos de OpenRouter), content_inspector y arboard (portapapeles), y winresource en Windows. Perfil de release con lto y codegen-units. build.rs propio, bench/ con benchmarks, installer/ y examples/. AGENTS.md y SECURITY.md.

## Arquitectura

- src/core/scan.rs - el escaneo del repo: FileEntry, ScanRequest, ScanEvent, ScanHandle, con start, cancel, scan_blocking, load_file, io_reason. El escaneo es cancelable y emite eventos, de modo que la UI nunca se congela con un repo grande.
- src/core/format.rs - el formato de salida: SortOrder, OutputStyle, CopyOptions, TreeDir, label, sort, default_extension, content_of, content_tokens. Hay varios estilos de salida (incluido un modo compatible con el formato exacto de PasteMax).
- src/core/git.rs - la integracion con git: ChangeScope, git, run, is_repo, has_git, default_base, changed_files. Permite limitar la seleccion a lo que ha cambiado en una rama.
- src/app.rs - el estado de la aplicacion: Dialog, PendingAction, Toast, ScanState, TotalTokens, GitInfo, con pick_folder, open_folder, refresh, start_scan, cancel_scan, on_scan_done, probe_git.
- src/settings.rs - preferencias: Workspace, HistoryEntry, ThemeChoice, Settings, con push_history, remember_folder.
- src/ui/dialogs.rs - dialogos: preview_dialog, load_gitignores, ignore_dialog, workspaces_dialog, pick_folder_for_workspace.
- src/bin/repocrate-cli.rs - una CLI aparte (parse_args, display_root, read_instructions, cfg) que produce el mismo payload, para uso en scripts.
- tests/cli.rs - tests end-to-end del binario: prints_payload_with_instructions, sensitive_files_are_excluded_unless_asked, out_writes_a_file.

## Las tres mejores ideas

1. **El gauge de tokens contra la ventana de contexto real, por modelo.** format.rs -> content_tokens y el catalogo de mas de 400 modelos del OpenRouter (README). La idea: antes de pegar, saber si cabe, y con cuanto margen. Es la misma pregunta que se hace el motor de contexto de MegaDaemon (contexto.rs, compaction_epoch.rs), pero con una respuesta utilizable por una persona.
2. **Estructura preservada y contexto explicito, no un volcado plano.** El payload envuelve los ficheros en documentos XML con sus rutas, incluye un mapa de ficheros y coloca las instrucciones donde las guias actuales de prompting lo recomiendan. Es una idea de formato de contexto muy transferible: MegaDaemon genera prompts en varios sitios y podria usar un formato canonico.
3. **Ficheros sensibles excluidos por defecto.** tests/cli.rs -> sensitive_files_are_excluded_unless_asked: credenciales, claves, ficheros de entorno quedan fuera del payload salvo peticion explicita. El "unless asked" es la parte importante: el valor por defecto es seguro pero el usuario puede forzarlo.

## Qué podría tomar MegaDaemon

- rust-core/src/contexto.rs: adoptar un formato canonico de "documento de contexto" con rutas + mapa + instrucciones. Aplica a todos los puntos donde MegaDaemon inyecta codigo o ficheros en un prompt.
- rust-core/src/compaction_epoch.rs + rust-core/src/quota_guard.rs: el gauge por modelo, con la ventana de contexto real, es el mecanismo que decide cuando compactar. La idea del "cuanto margen queda" es lo que falta en una compactacion basada solo en temporizador.
- rust-core/src/crypto_scan.rs: la regla de excluir ficheros sensibles por defecto del contexto que se envia al modelo.
- rust-core/src/bus_ejecutor.rs / task_scheduler.rs: el escaneo cancelable con eventos (ScanHandle, ScanEvent) es el patron para cualquier tarea larga de la UI de MegaDaemon (inventario de dispositivos, reindexado).

Ganancia: prompts con formato canonico y medible, con exclusion de secretos por defecto, y un criterio objetivo de cuando compactar.

**Puerto directo:**
- `src/core/scan.rs` (`extension, cancel, start) -> `rust-core/src/contexto.rs`
- `src/core/format.rs` (`label, sort, label) -> `rust-core/src/compaction_epoch.rs`
- `src/core/git.rs` (`git, split_z, is_repo) -> `rust-core/src/crypto_scan.rs`
- `src/app.rs` (`pick_folder, open_folder, refresh) -> `rust-core/src/bus_ejecutor.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Riesgo de incluyo por defecto**: aunque los ficheros sensibles se excluyen, el gate depende de la lista. En MegaDaemon, el filtro tiene que ser de allowed-list, no de denegacion (el patron de secrets.rs).
- **Dependencia de un catalogo remoto de modelos**: ureq + OpenRouter. Si se replica, hay que permitir catalogo local de respaldo (MegaDaemon tiene model_catalog.rs y provider_catalog.rs, que ya lo hacen).
- **Madurez**: 63 ficheros, 0 estrellas. La logica es sencilla y auditada, pero no hay garantia de mantenimiento.
