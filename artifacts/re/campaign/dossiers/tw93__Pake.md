# tw93/Pake

- URL: https://github.com/tw93/Pake
- License: GPL-3.0 | Language: Rust | Stars: 64215 | Last push: 2026-12-03
- Size: 395 files

## Que es

CLI que convierte cualquier web en una app de escritorio ligera usando Tauri y el WebView del sistema, en macOS, Windows y Linux. El claim es medible: instaladores de menos de 10 MB (veinte veces mas pequenos que Electron) porque no embebe ningun navegador. El repo incluye la CLI open source (el producto de escritorio es un binario aparte). Es, con diferencia, el repositorio mas popular del lote y la referencia de como empaquetar una web en un binario nativo pequeno.

## Stack

Rust con Tauri 2 (src-tauri/), frontend TypeScript ligero (src/), scripts de empaquetado por plataforma, GitHub Actions para releases multiplataforma (docs/github-actions-usage.md), y un ecosystem de "filters" (directorio filters/) para eliminar banners y publicidad. Hay una galeria de paquetes pre-hechos (gallery/) y un marketplace de plugins (.claude-plugin/). AGENTS.md y .claude/ documentan las reglas para agentes que trabajen en el repo.

## Arquitectura

- src-tauri/src/lib.rs - arranque de la app Tauri: is_placeholder_startup_url, claim_startup_reveal, should_auto_hide_popover, window_has_modal_or_sheet, popover_holds_foreground, auto_hide_popover. Es la maquina de estados de la ventana y del popover.
- src-tauri/src/app/window.rs - construccion de ventanas: prepare_macos_new_window_configuration, build_proxy_browser_arg, strip_webview2_edg_token, apply_dynamic_webview2_user_agent, next_window_label, next_popup_label, MultiWindowState.
- src-tauri/src/app/invoke.rs - comandos IPC del frontend: normalize_badge_count, parse_title_unread_count, sync_title_unread_badge, apply_badge, badge_glyph_5x7, DownloadFileParams, SystemProxy. El badge de la barra de tareas se implementa con una fuente 5x7 dibujada a mano.
- src-tauri/src/app/content_blocking.rs - bloqueo de contenido: gunzip, gunzipped_lists, fingerprint, webkit_rules_from_texts, webkit_rules. Descarga listas de bloqueo, las descomprime y las compila a reglas WebKit.
- src-tauri/src/app/passkey/mod.rs y passkey/macos.rs - soporte de passkeys/WebAuthn nativo en macOS: SecAccessControlCreateWithFlags, SecKeyCreateWithData, Ceremony, Envelope, Cbor.
- src-tauri/src/app/extensions/macos.rs - la parte mas invasiva:WindowIvars, HostTab, DelegateIvars con la API de Objective-C expuesta por callback, para natively dar soporte multi-tab.
- src-tauri/src/util.rs - rutas y configuracion: get_pake_config, runtime_dir_for_exe, apply_runtime_override, runtime_extensions, runtime_site, is_valid_identifier, set_app_user_model_id.
- src-tauri/src/app/setup.rs - bandeja y popover: sync_tray_always_on_top_check, menu_bar_popover_position, clamp_to_work_area, tray_edge.

## Las tres mejores ideas

1. **WebView del sistema + configuracion por sitio en runtime, no compilada.** util.rs separa la configuracion empaquetada (runtime_extensions, runtime_site) de la que el usuario puede sobreescribir en runtime (apply_runtime_override). Eso permite que una app Pake se reconfigure sin recompilar: patron muy util para un daemon que carga modulos en caliente.
2. **El badge de la barra de tareas se dibuja a mano en una fuente 5x7.** invoke.rs -> badge_glyph_5x7, badge_overlay_text, apply_badge con normalize_badge_count. Es una decision de coste: en vez de embeber una fuente o usar un icono del sistema, Pake renderiza un glifo de 5x7 pixeles en el badge. Minimiza el tamano del binario, que es la premisa del producto.
3. **El bloqueo de contenido se compila a reglas WebKit, no a un proxy.** content_blocking.rs -> fingerprint de listas, gunzip, webkit_rules_from_texts, webkit_rules: se intercepta a nivel de WebKit, no de red. Preserva el rendimiento y la privacidad (no sale trafico a un bloqueador remoto). Es la misma razon por la que MegaDaemon ya tiene sqlite_mitm.rs: interceptar donde se puede, no donde no se debe.

## Qué podría tomar MegaDaemon

- rust-core/src/self_update.rs + rust-core/src/repo_updates.rs: el patron de configuracion en runtime (get_pake_config / apply_runtime_override) encaja con la idea de que MegaDaemon cargue modulos y proveedores sin recompilar. Su self_update ya tiene que resolver el mismo problema de "config por version".
- rust-core/src/android.rs / rust-core/src/movil.rs: la parte de extensions/macos.rs (integracion nativa con la API del sistema por callback) es la referencia de como meter hooks de sistema en un daemon Rust sin proceso extra. Relevant para el puente Antigravity del movil.
- rust-core/src/crypto_scan.rs / sqlite_mitm.rs: content_blocking demuestra que se puede filtrar contenido en la capa de WebView en vez de en la red. Para MegaDaemon, la idea equivalente es filtrar la salida del LLM antes de que llegue al cliente.

Ganancia: un daemon que configure sus proveedores, sus filtros y sus agentes desde un fichero de configuracion en caliente, sin rebuild, y con un consumo de memoria y tamano de binario comparables a Pake.

**Puerto directo:**
- `src-tauri/src/lib.rs` (`is_placeholder_startup_url, claim_startup_reveal, cancel_startup_reveal) -> `rust-core/src/self_update.rs`
- `src-tauri/src/app/window.rs` (`prepare_macos_new_window_configuration, build_proxy_browser_arg, uses_default_windows_user_agent) -> `rust-core/src/android.rs`
- `src-tauri/src/app/invoke.rs` (`normalize_badge_count, normalize_badge_label, parse_title_unread_count) -> `rust-core/src/crypto_scan.rs`
- `src-tauri/src/app/content_blocking.rs` (`selected_groups, list_bytes, gunzip) -> `rust-core/src/crypto_scan.rs`

## Riesgos

- **Reutilizacion:** GPL-3.0. **Puerto directo** del fichero (el conjunto enlazado queda GPL-3.0, hay que decirlo en la licencia del daemon; el upstream trae ademas `LICENSE-EXCEPTION`).
- **La UI nativa de macOS es Objective-C puenteado**: extensions/macos.rs es el fichero mas dificil de mantener y el mas atado a una version de SO. Si se replica algo parecido, aislarlo por plataforma.
- **Riesgo de seguridad de un wrapper de web**: empaquetar una web significa heredar sus cookies y su sesion. Pake lo trata con isolated storage, pero cualquier reimplementacion debe asumir que el contenido web es hostil (XSS, descargas, permisos).
- **Producto y repo no son lo mismo**: el README lo dice explicitamente, el binario de escritorio y la CLI son productos distintos. Analizar el codigo del repo da una imagen parcial de la app real.
