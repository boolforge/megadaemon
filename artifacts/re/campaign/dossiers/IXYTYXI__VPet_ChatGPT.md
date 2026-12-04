# IXYTYXI/VPet_ChatGPT

- URL: https://github.com/IXYTYXI/VPet_ChatGPT
- License: ninguna (sin fichero LICENSE) | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 101 files

## Que es

Puente entre el desktop pet open source VPet (353 animaciones, maquina de estados) y los asistentes de IA de escritorio. Da tres formas de ejecutar la misma mascota: (1) Tauri 2 + Canvas como app de escritorio multiplataforma de unos 6 MB, que ademas usa la sesion ya iniciada de ChatGPT/Codex sin API key; (2) vpet-tui, un binario Rust de 686 KB sin dependencias que dibuja la mascota en la terminal (pixeles, VGA-16, CRT verde, CRT ambar) y puede ejecutar comandos del shell y analizar el error; (3) un exportador que convierte cualquier Mod de VPet al formato de sprite 1536x1872 que espera la app de escritorio de ChatGPT. Es el repositorio mas pequeno del lote y el mas centrado en su proposito: llevar una interfaz animada y conversacional al terminal.

## Stack

Dos binarios Rust: src-tauri/ (Tauri v2 + Canvas, con codigo en src-tauri/src/) y vpet-tui/ (Rust puro sin dependencias externas, con codigo en vpet-tui/src/). Frontend TypeScript/React + Vite (src/), scripts de release, y assets de personajes. En la parte de Tauri se usa codigo nativo de Windows (winapi) para el modo click-through y el blit de sprites; en la parte de TUI se manipula la consola directamente (GetConsoleMode, SetConsoleMode, GetConsoleOutputCP) en lugar de depender de crossterm. Ejecucion del AI: se invoca el binario codex (codex_bridge.rs -> find_codex_binary, check_status, run_codex_chat) reusando la sesion ya autenticada.

## Arquitectura

- src-tauri/src/lib.rs - el estado de la app: scan_vpet_mods, download_default_pet, set_click_through, move_pet_window, get_screen_bounds, capture_screen, load_app_settings, save_app_settings.
- src-tauri/src/mod_scanner.rs - descubrimiento de Mods: default_mods_dir, scan_all_mods, collect_mod_candidates, scan_single_mod, extract_lps_pet_path, resolve_case_insensitive_subdir, y AssetGuard (guarda de rutas: solo dentro de los directorios permitidos).
- src-tauri/src/codex_companion.rs - el exportador: export_vpet_to_codex_dir, decode_png_rgba, write_png_rgba, alpha_bbox, render_cell_premultiplied, blit_cell, find_png_sequence, CodexPetManifest. Compone la hoja de sprites final desde los frames sueltos.
- src-tauri/src/codex_bridge.rs - el puente con el CLI: codex_home_dir, find_codex_binary, check_status, run_codex_chat, extract_codex_json_message.
- vpet-tui/src/term_io.rs - E/S de terminal sin dependencias: enter, poll_keys, drop, terminal_size, GetStdHandle, GetConsoleMode, SetConsoleMode, GetConsoleOutputCP, RawTerminal.
- vpet-tui/src/renderer.rs - los cuatro modos de dibujo: RenderMode, render_sprite_lines, compose_full_screen, badge, border_ansi, text_ansi, dim_ansi.
- vpet-tui/src/sprites.rs - banco de sprites: load_embedded, load_from_vpet_dir, get_frame, decode_png_reader, crop_rect, sample_scaled, PetAnimState.
- vpet-tui/src/ai_bridge.rs - la IA en modo terminal: detect_backend_label, ask_pet_ai, run_shell_and_diagnose, parse_state_tag, call_codex_exec, codex_auth_exists. Es la pieza interesante: ejecuta un comando, y si falla, la mascota analiza el error.
- vpet-tui/src/ai_bridge.rs + /state.rs - maquina de estados de la animacion reutilizada del VPet original.

## Las tres mejores ideas

1. **El mismo personaje, tres renderizadores, una sola logica de animacion.** La maquina de estados de VPet (353 estados) vive en el modelo, y tanto el canvas de Tauri como la terminal la consumen; el TUI solo necesita traducir un frame a ANSI (render_sprite_lines, compose_full_screen). La idea: separar el modelo de animacion del backend de dibujo permite tener un cliente de terminal sin reescribir nada.
2. **Un AssetGuard para el escaneo de Mods.** mod_scanner.rs -> AssetGuard e is_allowed: todo lo que se carga de disco (sprites, configuraciones, modulos de terceros) pasa por una guarda de rutas que impide salirse de los directorios permitidos. Es el gate minimo para cargar contenido de terceros en un daemon.
3. **La IA reutiliza la sesion del CLI ya autenticado, sin API key.** codex_bridge.rs -> check_status (codex_auth_exists), run_codex_chat y extract_codex_json_message. El TUI pregunta al binario codex que ya esta logueado en la maquina. El resultado: cero configuracion para el usuario.

## Qué podría tomar MegaDaemon

- rust-core/src/agent_adapters.rs + rust-core/src/agent_voice.rs: el patron de "adaptador de proveedor que reutiliza la sesion local del CLI" es el mismo que usa el puente Antigravity de MegaDaemon (antigravity_bridge.rs, antigravity_endpoint.rs). aqui se ve la forma mas limpia: detectar el binario, comprobar su estado de auth y ejecutar en su formato de salida.
- rust-core/src/capability.rs / capacidades.rs: el AssetGuard es el patron de gate de rutas que MegaDaemon necesita cada vez que carga algo del disco de terceros (modelos, plugins, parches).
- rust-core/src/movil.rs / android.rs: el mismo Mod se puede empaquetar como artefacto portable para el movil (codex_companion.rs); es el patron de "distribuir un recurso empaquetado a un cliente remoto".

Ganancia: un cliente de terminal o de movil del daemon que hereda el mismo modelo de animacion y de datos, y un gate de rutas ya resuelto para cargar recursos de terceros.

**Puerto directo:**
- `src-tauri/src/lib.rs` (`scan_vpet_mods, download_default_pet, set_click_through) -> `rust-core/src/agent_adapters.rs`
- `src-tauri/src/mod_scanner.rs` (`set_roots, is_allowed, default_mods_dir) -> `rust-core/src/capability.rs`
- `src-tauri/src/codex_companion.rs` (`codex_pets_root, export_vpet_to_codex_dir, decode_png_rgba) -> `rust-core/src/movil.rs`
- `src-tauri/src/codex_bridge.rs` (`codex_home_dir, find_codex_binary, check_status) -> `rust-core/src/movil.rs`

## Riesgos

- **Reutilizacion:** sin fichero LICENSE en el repo (no hay permiso de copia por defecto). **Puerto por reimplementacion**: son 200-400 lineas y se hace en una tarde.
- **Dependencia fuerte de un tercero (VPet)**: el formato .lps y los 353 estados son de VPet. Si VPet cambia, esto se rompe. Para MegaDaemon la idea (reutilizar un formato existente) es buena; la dependencia no.
- **Riesgo de ejecutar comandos con salida de IA**: ai_bridge.rs -> run_shell_and_diagnose ejecuta comandos y manda el error a la IA. Es una superficie de ejecucion arbitraria; MegaDaemon tiene tool_policy.rs y gates.rs para exactamente esto.
- **Sin metricas ni tests visibles**: el repo tiene 101 ficheros y ninguna suite de tests. Tratar el codigo como prototipo.
