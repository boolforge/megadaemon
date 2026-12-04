# Juaigles/Xplainer

- URL: https://github.com/Juaigles/Xplainer
- License: MIT | Language: Rust (+ TypeScript, Tauri 2) | Stars: 2 | Last push: 2026-11-30
- Size: 62 files (7 `.rs`, 5 `.ts`, 17 `.png`, 8 fixtures de test), 1 MB

## Que es
App de bandeja (Windows 10/11 y Linux en beta) que explica lo que selecciones: eliges un texto, pulsas `Alt`+`X` y aparece una explicación corta junto al cursor, con la que puedes seguir preguntando. Usa tu suscripción de Claude/ChatGPT o un modelo local de Ollama. Todo en **español**, incluida la interfaz. La idea que lo distingue: **la explicación usa el contexto de pantalla** —la app, la dirección de la página y las líneas alrededor de tu selección— para escoger el significado correcto (una palabra como "Negotiations" en una plataforma de datos no es regatear coches).

## Stack
Tauri 2 con `src-tauri/src/` (`lib.rs`, `main.rs`, `screen_context.rs`, `screen_context/linux.rs`, `linux.rs`) y front `src/` (TypeScript con tests, `src/App.test.ts`). `tests/fixtures/` con 8 casos. `docs/`, `scripts/`, `public/`, iconos. Windows y Linux (beta).

## Arquitectura
- `src-tauri/src/screen_context.rs` + `screen_context/linux.rs` — **la captura del contexto**: app activa, URL y líneas vecinas de la selección. Es la pieza que hace posible la desambiguación.
- `src-tauri/src/linux.rs` — la integración con el escritorio en Linux.
- `src/` — el popup (con botones de seguimiento y preguntas sugeridas) y sus tests.
- `tests/fixtures/` — escenarios de contexto.

## Las tres mejores ideas
1. **Desambiguar con el contexto de pantalla, no con el diccionario.** `screen_context.rs` recoge la app, la URL y el texto circundante para decidir el sentido de la palabra y el nivel de la explicación. La idea: **el significado de un término lo fija el contexto, y el contexto es barato de conseguir**. Dónde vive: `src-tauri/src/screen_context.rs`.
2. **La estructura de la respuesta depende del tipo de lo seleccionado.** "A term gets a definition, an everyday analogy and a common confusion; code is walked through step by step; an error gets its likely cause and how to check it." La idea: **una respuesta adaptativa por tipo de entrada**, con plantilla explícita. Dónde vive: `src/` (los tres modos de respuesta).
3. **La respuesta explica y además dice cómo comprobar.** Para un error: causa probable **y** cómo verificarlo. La idea: **el diagnóstico incluye el procedimiento de verificación**, no sólo el diagnóstico. Dónde vive: `src/` (modo "error").

## Qué podría tomar MegaDaemon
- **Diagnóstico con el contexto de la pantalla y con el "cómo comprobarlo".** MegaDaemon tiene `rust-core/src/diagnostico.rs`, `doctor.rs` y `movil/`: un diagnóstico del móvil que incluya la app en pantalla, el contexto y el procedimiento de comprobación es exactamente el estilo de este repo. Concreto: `rust-core/src/diagnostico.rs`.
- **Respuesta adaptativa por tipo de entrada.** Concreto: `rust-core/src/diagnostico.rs` + `rust-core/src/format_oracle.rs`.
- **Contexto de pantalla para el móvil vía ADB.** MegaDaemon ya controla el móvil (`rust-core/src/adb_client.rs`, `adb_tool.rs`, `movil/`): capturar app + actividad + texto en pantalla es la vía de este repo aplicada al dispositivo. Concreto: `rust-core/src/adb_tool.rs`.
- **Explicación en el idioma del usuario, con el idioma de la UI.** `rust-core/src/i18n.rs`.


**Puerto directo:** `src-tauri/src/screen_context.rs` (`ScreenContext`, `text_around_selection`, `document_of`, `is_chromium`) -> `rust-core/src/adb_tool.rs` (contexto de pantalla para desambiguar el significado).

**Puerto directo:** `src-tauri/src/screen_context/linux.rs` (`Window`, `address_of`, `selection`, `focused_in`) -> `rust-core/src/movil/canal.rs` (app activa, dirección y selección en el dispositivo).

**Puerto directo:** `src-tauri/src/lib.rs` (`Selection`, `Requests`, `is_current`, `kill_tree`, `attach`) -> `rust-core/src/agent_loop.rs` (cancelar lo que ya no vale cuando la selección cambia).

**Puerto directo:** `src-tauri/src/linux.rs` (`primary_selection`, `current_selection`, `is_wayland`) -> `rust-core/src/persistent_shell.rs` (lectura de la selección del portapapeles en cada backend).

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`).
- **Producto pequeño y muy reciente**: 2 estrellas, 62 ficheros, 7 de Rust. Las ideas son transferibles; la implementación, no.
- **Captura de pantalla y de la ventana activa**: leer lo que el usuario ve y la URL activa es datos muy sensibles (puede incluir contraseñas en la barra de direcciones, correo abierto, banking). En MegaDaemon, cualquier función así debe tener un interruptor explícito, auditoría y exclusiones. Concreto: `rust-core/src/root_occlusion.rs` y `secretos.rs`.
- **Plataforma**: Windows-first con Linux en beta; la parte de contexto de pantalla es la que más.platformdependiente es.
- **Sin tests de integración**: sólo fixtures; la calidad real del parser de contexto no es verificable desde el repo.
