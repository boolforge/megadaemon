# djbird2046/chatgpt-shell

- URL: https://github.com/djbird2046/chatgpt-shell
- License: MIT | Language: Rust | Stars: 2 | Last push: 2026-11-30
- Size: 26 files (7 `.rs`, 2 `.js`, 6 `.png`, 2 `.md`), 4 MB

## Que es
Una app de macOS no oficial que abre `chatgpt.com` en una ventana nativa usando el motor WebKit y la envoltura "Vitul" (`src-vitul/`), sin API key y **sin guardar información del usuario**. El README da el motivo: "ChatGPT Classic" ha anunciado su fin el 30 de enero de 2027 y el autor prefiere usar Chat y Codex como apps separadas, así que empaquetó un cliente. Es, en la práctica, un wrapper fino con un poco de cromo nativo.

## Stack
Rust (7 ficheros) + `src-vitul/` (la envoltura de terceros, 4 ficheros) + JS de front. Empaquetado para Apple Silicon (y siguientes pasos de firma). `docs/screenshots/` con 5 capturas. Multilingüe de la interfaz (inglés, chino simplificado y tradicional) siguiendo el idioma de la app de macOS.

## Arquitectura
- `src/` — el código Rust de la app (ventana, menús, título).
- `src-vitul/` — la dependencia de terceros que aporta el navegador embebido (agradecida explícitamente en el README).
- `docs/` — capturas.
La lógica propia es mínima: menús (Inicio `⌘⇧H`, Atrás `⌘[`, Adelante `⌘]`, Recargar `⌘R`), indicador de carga, y la apertura de enlaces externos en el navegador por defecto.

## Las tres mejores ideas
1. **"Es un wrapper puro y no guarda información del usuario", dicho en el README y respaldado por no tener backend.** La idea: **la ausencia de servidor es una garantía de privacidad que se puede enunciar**. Dónde vive: la ausencia de componentes de red en `src/` y la frase del README.
2. **El cromo nativo se adapta al idioma del sistema y la web manda en el aspecto.** La barra de título arrastrable sigue la apariencia del sitio y se atenúa detrás de los diálogos web. La idea: **envolver una web sin pelea con su diseño**. Dónde vive: `src/`.
3. **Los enlaces externos se abren en el navegador por defecto y sólo las redirecciones de login compatibles siguen dentro.** La idea: **distinguir navegación de aplicación y delega lo que no es de la app**. Dónde vive: `src/`.

## Qué podría tomar MegaDaemon
- **Poca.** Lo único aprovechable, y con reservas, es el criterio de "envolver sin guardar datos" (una app móvil de MegaDaemon que no persista la conversación del usuario más de lo necesario) y la separación entre navegación y aplicación. Concreto (parcial): `rust-core/src/movil/` y `rust-core/src/sync_chats.rs`.
- **La lección de alcance**: un repo de 26 ficheros puede ser una buena instrucción de "lo que no hace falta". Para la campaña, el valor de este dosier es negativo: **documentar también lo que no aporta**.


**Puerto directo:** `src-vitul/src/navigation.rs` (`is_external_link`, `is_sign_in_path`, `go_home`, `page_menu`) -> `rust-core/src/cockpit_server.rs` (separar navegación de aplicación y delegar lo externo).

**Puerto directo:** `src-vitul/src/external.rs` (`LinkRouter`, `open_externally`, `decide`) -> `rust-core/src/messaging.rs` (decidir por destino si el enlace se abre fuera o sigue dentro).

**Puerto directo:** `src-vitul/src/titlebar.rs` (`TitlebarDragView`, `hit_test`) -> `rust-core/src/webui.rs` (cromo nativo que no pelea con el diseño de la web incrustada).

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`).
- **Depende de un tercero noAuditado** (`src-vitul/`, de `agentos-org/vitul`): la app hereda sus riesgos y sus licencias; hay que comprobar la de Vitul antes de tomar nada.
- **Envolver un sitio que va a desaparecer** (el propio README fecha el fin de ChatGPT Classic en enero de 2027): producto con fecha de caducidad anunciada.
- **Sin tests, sin CI visible, 2 estrellas**: prototipo personal. El README lo declara ("personal learning project").
- **Riesgo de marca**: presenting-se como app oficial sin estarlo; el README lo aclara ("independently maintained, no affiliation with OpenAI"), y esa aclaración es el requisito mínimo a mantener.
