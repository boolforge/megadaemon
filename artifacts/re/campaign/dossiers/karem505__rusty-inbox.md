# karem505/rusty-inbox

- URL: https://github.com/karem505/rusty-inbox
- License: Apache-2.0 | Language: Rust | Stars: 36 | Last push: 2026-11-27
- Size: 226 files

## Que es
Un cliente de correo de escritorio, nativo y rápido, para Linux, Windows y macOS. Motor de correo en Rust + interfaz Qt 6/QML, con soporte IMAP y SMTP (Gmail con app password, Fastmail, iCloud, Yahoo, cPanel y cualquier servidor estándar). Clasifica la bandeja en personas, notificaciones y newsletters. Todo se opera desde el teclado. La ventana arranca en una fracción de segundo y se mantiene ligera porque todo el motor es Rust nativo y la UI es Qt Quick, no un shell de navegador. Desde la 0.2.0 tiene un **asistente de IA opcional** (ChatGPT por suscripción, OpenAI, Anthropic, OpenRouter, Ollama local o cualquier servidor compatible con OpenAI) que corrige, reescribe y extrae.

## Stack
Rust + Qt 6/QML con bindings C++ (`cxx-qt`). Workspace: `crates/rusty-inbox-core/` (motor: `engine.rs`, `compose.rs`, `ai_store.rs`, `ai_support.rs`, `mail/imap.rs`, `mail/smtp.rs`, `mail/tls.rs`, `mail/mime.rs`, `mail/oauth.rs`), `crates/rusty-inbox-ai/` (`chat.rs`, `codex.rs`, `extract.rs`, `features/compose.rs`, `features/organize.rs`, `features/read.rs`, `provider.rs`, `models.rs`, `http.rs`), `app/` (la UI: `main.rs`, `ai.rs`, `ai_inbox.rs`, `ai_settings.rs`, `assistant.rs`, `bridge.rs`, `engine.rs`, `instance.rs`, `platform.rs`, `settings.rs`, `theme.rs`, `updater.rs`). CI en tres sistemas, empaquetado Linux, firma de código.

## Arquitectura
- Separación clara en tres crates: **core** (dominio y protocolo de correo, sin UI), **ai** (el asistente, con sus "features" por tarea: componer, organizar, leer), y **app** (la capa de presentación con `bridge.rs` y `instance.rs` como puente entre QML y Rust).
- `crates/rusty-inbox-core/src/mail/oauth.rs` — OAuth del lado del servidor de correo (Gmail, etc.).
- `crates/rusty-inbox-ai/src/features/` — una función por tarea de IA; el mismo motor sirve para componer, organizar y leer.
- `app/src/updater.rs` + el pipeline de releases (publicado como playbook en el blog del autor): CI multiplataforma, releases por tag, empaquetado Linux y firma.

## Las tres mejores ideas
1. **Capa de IA con "features" por tarea, independiente del dominio** (`crates/rusty-inbox-ai/src/features/`: `compose.rs`, `organize.rs`, `read.rs`). *Por qué es buena*: el asistente no es un chat genérico al que se le pregunta de todo; son operaciones concretas (componer, organizar, leer) con su propio módulo. Es la misma forma correcta de integrar un LLM en un producto: por *tarea*, no por *chat*. Punto de integración: el motor de auto-mejora de `rust-core/src/` debería exponer operaciones concretas, no un chat libre.
2. **Bridge entre el mundo de la UI y el motor, en un único punto** (`app/src/bridge.rs`, `app/src/instance.rs`). *Por qué es buena*: con un puente explícito, el core no depende del framework de UI y se puede testear sin él. Punto de integración: el equivalente en la Web UI de MegaDaemon (si es SPA, el mismo patrón con un único módulo de API).
3. **Un motor de correo nativo que arranca en una fracción de segundo y no usa Electron** (la tesis del README). *Por qué es buena*: el coste de arranque de una herramienta de escritorio es un requisito de diseño, no un detalle. Para un daemon, el equivalente es: el daemon debe **responder rápido** aunque tenga muchos agentes, porque la UI lo consulta continuamente (ver flowba: polling de 500 ms). Punto de integración: el API de estado de `rust-core/src/`.

## Qué podría tomar MegaDaemon
- **IA por tarea, no chat genérico**: el motor de auto-mejora de MegaDaemon debería ofrecer operaciones concretas ("compacta este contexto", "extrae estas reglas", "verifica este cambio"), cada una con su módulo y su esquema de entrada/salida. Punto de integración: el módulo de auto-mejora en `rust-core/src/`.
- **Puente único UI ↔ core**: la Web UI de MegaDaemon debería hablar con el core por un único módulo de API, sin que el core dependa de la web. Punto de integración: la capa de API en `rust-core/src/`.
- **Proveedores de modelo con "obtención en vivo" del catálogo**: la lista de modelos del proveedor se pide en vivo y es buscable; el nivel de razonamiento es configurable. Punto de integración: el módulo de proveedores de `rust-core/src/`.
- **Eficiencia como requisito de diseño**: el daemon debe responder a la UI con latencia baja aunque gestione muchos agentes (objetivo de la UI de polling).

### Puerto directo

**Puerto directo:** `crates/rusty-inbox-ai/src/features/mod.rs` (`compose`, `organize`, `read`, `MailForAi`, `extract_json`) -> `rust-core/src/agent_mejora.rs`.
**Puerto directo:** `crates/rusty-inbox-ai/src/provider.rs` (`ProviderKind`, `Connection`, `base_url_editable`) -> `rust-core/src/provider_catalog.rs`.
**Puerto directo:** `app/src/bridge.rs` (`Backend`, `sync_progress_json`, `settings_json`) -> `rust-core/src/webui.rs`.
**Puerto directo:** `crates/rusty-inbox-core/src/mail/imap.rs` (`Connection`, `INITIAL_WINDOW`, `IDLE_DONE_TIMEOUT`) -> `rust-core/src/store_manager.rs`.

## Riesgos
- **Reutilizacion:** Apache-2.0. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).