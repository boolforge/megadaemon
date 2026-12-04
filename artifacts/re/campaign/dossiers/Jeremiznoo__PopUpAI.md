# Jeremiznoo/PopUpAI

- URL: https://github.com/Jeremiznoo/PopUpAI
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-30
- Size: 148 files

## Que es
PopUpAI: pregunta a una IA una duda rápida sin salir de lo que estabas haciendo. Pulsas un atajo global y aparece una tarjeta en la esquina de la pantalla con el campo ya enfocado; escribes, lees la respuesta en streaming, haces clic en otro sitio y desaparece. Cada apertura es una sesión nueva, sin guardar. Para Linux, KDE Plasma sobre Wayland primero.

## Stack
Rust con núcleo Rust + interfaz **Qt/QML**. Distribución: RPM (Fedora), .deb (Debian), AUR (próximamente), `tools/install-local.sh`. Sin telemetría; sólo se guarda metadata. Las claves viven en el **wallet del sistema**. Atajo global con `popupai --setup-shortcut` (KDE, GNOME, XFCE; línea para sway/i3/Hybrland).

## Arquitectura
- Dos modos: `popupai` (la app) y `popupai --toggle` — **la app no permanece resident**: el atajo del escritorio arranca el proceso, muestra el popup y termina cuando se cierra y no queda nada que responder. Con `stay_running = true` o `launch_at_startup = true` hay modo residente.
- UI en tres vistas (chat → modelos → settings) recorritas con `Ctrl+P`; `/` lista comandos; `Ctrl+F` marca favoritos; `Ctrl+.` detiene, `Ctrl+R` recupera una respuesta que terminó en segundo plano.
- Proveedores: ChatGPT (sign-in experimental), Anthropic, OpenAI, Google Gemini, modelos locales y servidores compatibles con OpenAI. El selector de modelos busca, con recientes y favoritos primero.
- Configuración en fichero (secciones `[general]` con `stay_running`, `launch_at_startup`); `docs/PLATFORM_COMPATIBILITY.md` documenta qué escritorio está realmente probado (sólo KDE Plasma sobre Wayland).
- Empaquetado por distribución y modo de instalación por usuario.

## Las tres mejores ideas
1. **Proceso efímero: el atajo arranca la app y el proceso muere al cerrarse** (`popupai --toggle`). *Por qué es buena*: consumo cero en reposo y arranque instantáneo, sin demonio que mantener. Es la respuesta directa al "las herramientas de IA siempre consumen". La versión residente es la excepción explícita, no el defecto. *Dónde*: el punto de entrada de la CLI en Rust.
2. **Un único modo de entrada (Ctrl+P) recorre chat → modelos → settings, y la barra lista comandos** (README, sección de atajos). *Por qué es buena*: en una app que se usa en micro-ráfagas, la navegación por modos lineales es más rápida que menús y menús anidados; y todo se puede hacer sin ratón ("Keyboard only: nothing reacts to the mouse"). *Dónde*: la lógica de navegación de vistas en el frontend QML y el atajo global.
3. **Recuperar una respuesta que terminó en segundo plano (Ctrl+R)**. *Por qué es buena*: el caso real del "pregunté y me fui": la respuesta no se pierde, se recupera. Es un patrón de estado pendiente explícito, aplicable al buzón de atención de flowba y a las aprobaciones pendientes de MegaDaemon. *Dónde*: la gestión de la respuesta en background en el núcleo Rust.

## Qué podría tomar MegaDaemon
- **Aprobaciones pendientes como "recuperables"**: si un subagente de MegaDaemon deja una pregunta o un gate bloqueado, la Web UI debe poder volver a él ("traer la respuesta") aunque el usuario haya cambiado de contexto. Punto de integración: el endpoint de pendientes y el estado de la Web UI en `rust-core/src/`.
- **Navegación por modos**: la Web UI de MegaDaemon, que tiene mucha superficie, podría ofrecer un ciclo de modos (sesiones / gates / coste / config) en lugar de un árbol de navegación. Punto de integración: la capa de UI (no el core).
- **Sin telemetría y sólo metadata**: principio a adoptar explícitamente.
- **Proceso que no permanece resident**: el daemon de MegaDaemon, por definición, es resident; pero sus *helpers* (el hook de ingestión, el actualizador) no deberían serlo. Es el mismo patrón de "el sidecar nace, hace su trabajo y muere" de mind-place.

### Puerto directo

**Puerto directo:** `crates/popupai-app/src/controller.rs` (`PopupController.open`, `submit`, `stop`, `edit_last`) -> `rust-core/src/webui.rs`.
**Puerto directo:** `crates/popupai-ai/src/provider.rs` (`Provider.stream_chat`, `Provider.list_models`, `ProviderConfig`) -> `rust-core/src/provider_catalog.rs`.
**Puerto directo:** `crates/popupai-ai/src/driver.rs` (`Pump`, `ChunkParser`, `secret_header`) -> `rust-core/src/llm_gateway.rs`.
**Puerto directo:** `crates/popupai-core/src/credentials.rs` (`save_key`, `key_account`, `origin_account`) -> `rust-core/src/secretos.rs`.

## Riesgos
- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).