# lencx/ChatGPT

- URL: https://github.com/lencx/ChatGPT
- License: none (no LICENSE file in the tree) | Language: Rust | Stars: 54699 | Last push: 2024-08-29T17:58:11Z
- Size: 74 files

## Que es
Cliente de escritorio (Mac/Windows/Linux) que envuelve chatgpt.com en una WebView nativa. La idea central es delegar toda la lógica de la web de OpenAI en su WebView y añadir encima un modo "Ask" propio: un panel flotante desde el que se escribe una pregunta y se inyecta automáticamente en la web. El repo está archivado en la práctica (el propio README señala a Noi como sucesor) y su valor actual es el patrón, no el producto.

## Stack
Tauri v2 (backend Rust en `src-tauri/`) + React/TypeScript/Vite/Tailwind en `src/`. Macros Tauri `WebviewBuilder`/`WindowBuilder` para crear la ventana y la WebView embebida. Configuración de Tauri en `src-tauri/tauri.conf.json`, permisos en `src-tauri/capabilities/desktop.json`. El build es cargo + yarn. No hay dependencias de servidor: todo es cliente.

## Arquitectura
- `src-tauri/src/main.rs` → arranca el ciclo Tauri y llama al setup.
- `src-tauri/src/core/setup.rs` (`init(app)`): crea la ventana "core" (800x600, `TitleBarStyle::Overlay` en macOS) y la WebView "main" apuntando a `https://chatgpt.com`, con `auto_resize()` y un manejador de descargas que reencamina el destino al directorio de descargas del usuario.
- `src-tauri/src/core/conf.rs` (`AppConf`): persistencia de ajustes (tema, modo Ask) y rutas de scripts.
- `src-tauri/src/core/template.rs` (`Template::new`): carga los scripts de usuario desde disco para inyectarlos en la WebView.
- `src-tauri/src/core/cmd.rs` / `core/window.rs` / `core/constant.rs`: comandos Tauri, utilidades de ventana y constantes (INIT_SCRIPT, alturas).
- `src-tauri/scripts/ask.js`: el puente JS que se inyecta en la página; expone `window.ChatAsk`.
- `src/view/Ask.tsx`, `src/hooks/useTheme.tsx`: la UI React que se superpone a la web.

## Las tres mejores ideas
1. **Conducir una web que no controlas con un puente JS mínimo, no reimplementar el cliente.** En `src-tauri/scripts/ask.js`, la clase `ChatAsk` expone `sync(message)` y `submit()`: localiza el `textarea`, invoca el setter nativo de `HTMLTextAreaElement.prototype.value` (`Object.getOwnPropertyDescriptor(...).set`) y luego despacha un `InputEvent` sintético con `bubbles: true`; para enviar, localiza el último `main form button`, le quita `disabled` y hace `click()`. Por qué es buena idea: el truco del setter nativo + evento sintético es la única forma fiable de que un framework con VDOM (React) acepte un valor programmaticamente; y reusar el botón real del formulario delega la lógica de envío (adjuntos, streaming, atajos) en la web en lugar de duplicarla. DÓNDE: `src-tauri/scripts/ask.js` (clase `ChatAsk`), invocado desde `src-tauri/src/core/template.rs`.
2. **Separar la "ventana" de la "WebView" para poder superponer UI propia.** `setup.rs` construye `core_window` con `WindowBuilder` y la WebView con un `WebviewBuilder` independiente (`WebviewUrl::App("https://chatgpt.com")`) en lugar de usar una sola `WindowBuilder::new(url)`. Por qué es buena: permite que el React de la app (`src/`) viva como una capa aparte con `auto_resize()` gestionado por Tauri, sin pelearse con el layout de la web embebida. DÓNDE: `src-tauri/src/core/setup.rs` (`init`, creación de `core_window` y del `WebviewBuilder` "main").
3. **Inyección de scripts como recurso de configuración, no como código compilado.** `Template::new(AppConf::get_scripts_path(handle)?)` lee las plantillas desde disco, y `constant.rs` define `INIT_SCRIPT` como punto de entrada único. Por qué es buena: el comportamiento de la inyección se puede editar sin recompilar Rust, y el path se resuelve desde la config del usuario, no de una constante hardcodeada. DÓNDE: `src-tauri/src/core/template.rs` y `src-tauri/src/core/constant.rs`.

## Qué podría tomar MegaDaemon
- **Puente JS inyectable para las integraciones WebView** (Antigravity GUI, la copia del GUI en /workspace/md-root/client-*): MegaDaemon ya tiene `rust-core/src/antigravity_intercept.rs` y `antigravity_bridge.rs`; el patrón de `ask.js` (setter nativo + `InputEvent` sintético) es exactamente lo que hace falta para pilotar un editor embebido (WebView de VS Code, Antigravity, o el textarea de una UI web) desde el daemon, sin reimplementar su protocolo.
- **Construcción en dos fases (ventana + WebView)**: aplicable a `rust-core/src/antigravity_bridge.rs` para montar la ventana del host y la WebView del guest como objetos separados y gestionarlos por separado (por ejemplo, para el "gate de la GUI" descrito en `antigravity_gateway.rs`).
- **Rutas de script configurables**: en `rust-core/src/skills.rs` o en el cargador de `hooks_bridge.rs`, aceptar plantillas desde disco en vez de incrustar cadenas, para que los hooks de JavaScript se puedan editar sin recompilar.

- **Puerto directo:** `src-tauri/scripts/ask.js` (`ChatAsk.sync`) -> `rust-core/src/antigravity_bridge.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `src-tauri/scripts/ask.js` (`ChatAsk.submit`) -> `rust-core/src/antigravity_bridge.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `src-tauri/src/core/setup.rs` (`init`) -> `rust-core/src/antigravity_bridge.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `src-tauri/src/core/template.rs` (`Template::new`) -> `rust-core/src/hooks_bridge.rs` (reimplementar: no hay permiso de copiar).

## Riesgos

- **Sin fichero LICENSE en el árbol: no hay cesión de derechos y por tanto NO HAY PERMISO DE COPIAR.** Las líneas de puerto de arriba son el mapa (fichero upstream :: símbolo -> módulo destino), no una orden de copia: el puerto práctico es reimplementar la idea en destino (200-400 líneas por idea).
- **Muy viejo para el stack actual**: último push en 2024-08; las APIs de Tauri v1/v2 y los selectores del DOM de chatgpt.com están obsoletos. Copiar los selectores sería inútil: el valor está en la *técnica* del setter nativo, no en los selectores.
- **Fragilidad intrínseca**: pilotar el DOM de una web de terceros rompe en cuanto cambia el markup. Si MegaDaemon lo adopta, debe ir detrás de un modo degradado (fallback por API/ACP) y nunca ser el único camino.
