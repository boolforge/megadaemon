# asale-ai/asale

- URL: https://github.com/asale-ai/asale
- License: Apache-2.0 | Language: Rust | Stars: 23 | Last push: 2026-12-03
- Size: 291 files (92 `.rs`, 36 `.tsx`, 20 `.ts`, 19 `.md`)

## Que es
Cliente de escritorio de una red de compartición de cuota de IA: vendes la cuota ociosa de tus suscripciones (Claude Pro/Max, ChatGPT/Codex, Gemini, Kimi, Grok) y compras cuota de otros en el momento en que te bloqueas. La plataforma sólo hace **matching, reenvío y facturación** (liquidación cada minuto en USDT, TRC20). Este repo es el cliente: app Tauri (escritorio + móvil), daemon local, CLI y crate de protocolo público. Es un producto de mercado, no una herramienta de desarrollo.

## Stack
Rust en workspace de 5 miembros (`protocol`, `core`, `daemon`, `cli`, `src-tauri`) con front-end TypeScript/React (`src/` con `components/`, `pages/`, `lib/`, i18n en 4 idiomas). `axum`, `tokio`, `reqwest` con rustls, `sha2`, `tracing`, `uuid`. Dependencias externas: `token-meter` (parseo de uso de proveedor, desde crates.io) y `agent-firewall` (por **tag git** `v0.4.0`, sin publicar). Packaging propio en `src-tauri/capabilities`, `icons/` (android, ios) e `installers/`.

## Arquitectura
- `protocol/` — el **contrato de wire** (`wsrelay`), la mitad pública del protocolo, versionado dentro del repo.
- `core/` — tipos compartidos y el pegamento con `token-meter`.
- `daemon/` — el daemon local: `src/` con `commands/` (17 subcomandos) y `examples/` (12 escenarios).
- `cli/` — cliente de línea de comandos.
- `src-tauri/` + `src/` — la app de escritorio y móvil (Tauri + React, con `i18n/locales`).
Las decisiones de empaquetado están escritas en los comentarios del propio `Cargo.toml`, que es donde el repo explica sus porqués.

## Las tres mejores ideas
1. **La mitad pública del protocolo vive dentro del repo del cliente, y el comentario explica por qué.** En `Cargo.toml`: el crate `asale-protocol` está en `path` (no en crates.io) *a propósito*, "so anyone writing their own publisher has it, and this repo stays buildable on its own"; el servidor (otro repo) depende de esa ruta. La idea: quien publica puede implementar su propio extremo sin depender de un servicio central, y el cliente se construye solo. Dónde vive: `protocol/` y el comentario del `[workspace.dependencies]` en `Cargo.toml`.
2. **Un "firewall de agente" que escanea cada request saliente del lado de la compra.** `agent-firewall` (pin por tag git `v0.4.0`) son los escáneres que alimentan la página de Seguridad y la comprobación que el proxy local ejecuta en **cada** request de compra. La idea: la superficie de riesgo no es sólo el login, es el tráfico saliente del agente; se audita en cada petición, no una vez al instalar. Dónde vive: `[workspace.dependencies]` (`agent-firewall`), `core/` y `daemon/`.
3. **La lógica de build autosuficiente está escrita como política, no como costumbre.** Otro comentario del `Cargo.toml`: "this repository is built on its own by CI, with nothing beside it, so anything outside these directories is simply not there" → por eso `token-meter` viene de crates.io y `agent-firewall` de un tag git: el build tiene todo lo que necesita y nada más. Dónde vive: `Cargo.toml` (`[workspace.dependencies]`) y `.github/workflows/` (release automatizado con badges de estado).

## Qué podría tomar MegaDaemon
- **El protocolo como crate público y autónomo.** MegaDaemon tiene `rust-core/src/protocol.rs` y `protocol_acp/` dentro del mismo crate que el daemon: separarlos en un crate público versionado (por ejemplo `crates/protocol`) permitiría que un tercero (el GUI de Antigravity, el móvil, un tercero) implemente su propio extremo del protocolo sin forkear el daemon. Es la misma idea que `protocol/` + el comentario del `Cargo.toml`. Concreto: `rust-core/src/protocol.rs` → nuevo `crates/protocol`.
- **Firewall de agente sobre el tráfico saliente.** MegaDaemon ya intercepta tráfico (`rust-core/src/sqlite_mitm.rs`, `antigravity_intercept.rs`, `antigravity_gateway.rs`) y tiene `rust-core/src/antispam.rs`. La idea de asale: una comprobación por request (no por instalación) que decide si esa llamada se permite. Concreto: `rust-core/src/antispam.rs` + `rust-core/src/antigravity_intercept.rs`.
- **Matriz de login por proveedor.** asale distingue dos familias de autorización: *callback de navegador* (Claude Code, Codex, Gemini CLI) frente a *device code* (Kimi Code, Grok CLI), que además funciona desde navegador remoto porque no necesita puerto de callback. MegaDaemon integra muchos proveedores: `rust-core/src/google_auth.rs`, `rust-core/src/ls_auth.rs`, `rust-core/src/providers.rs` deberían poder declarar, por proveedor, qué modo de login soporta (callback / device code / clave), y no asumir uno. Concreto: `rust-core/src/providers.rs` y `rust-core/src/api_registry.rs`.
- **Capacidad ociosa entre nodos del enjambre.** Sin copiar el mercado: la idea de "si un nodo del enjambre tiene cuota libre y otro está bloqueado, el primero le sirve" encaja con `rust-core/src/delegate.rs` (`ProviderAccount`, `AccountStats`) y `rust-core/src/mesh.rs`. Concreto: `rust-core/src/delegate.rs`.


**Puerto directo:** `core/src/pool.rs` (`apply_price_band`, `auto_resume_at`, `servable`) -> `rust-core/src/delegate.rs` (decidir qué cuenta sirve cada tarea por banda de precio y ventana de cuota).

**Puerto directo:** `core/src/discovery.rs` (`needs_refresh`, `refresh_lead`, `plan_window_cap`) -> `rust-core/src/quota_guard.rs` (refresco de credenciales con adelanto y tope de ventana).

**Puerto directo:** `daemon/src/proxy.rs` (`refuse_foreign_caller`, `decide_direct`) -> `rust-core/src/llm_gateway.rs` (rechazo de llamadas de origen no autorizado y ruta directa explícita).

**Puerto directo:** `src-tauri/src/updater.rs` (`verify_asset`, `file_sha256`) -> `rust-core/src/self_update.rs` (verificación por digest de los artefactos descargados).

## Riesgos
- **Licencia Apache-2.0** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`) y su cláusula de patentes. **Pero** el producto comercializa credenciales de suscripción ajenas: vender o comprar acceso a la cuota de Claude/ChatGPT **viola los términos de servicio** de Anthropic y OpenAI en la mayoría de los casos, y expone claves de terceros por la red. **MegaDaemon no debe implementar nada parecido**: la lección reutilizable es la del firewall de agente y la del protocolo público, no la del mercado.
- **Riesgo de credenciales**: la app guarda tokens de cuentas conectadas (`core/`, `daemon/`). MegaDaemon tiene `rust-core/src/credenciales.rs`, `api_key.rs` y `secretos.rs`: nunca deben salir tokens hacia un tercero ni compartirse entre usuarios.
- **Dependencia externa por tag git (`agent-firewall`)**: no está publicada; si el tag desaparece, el build se rompe. Si MegaDaemon adopta la idea, debe implementarla dentro del repo (que es justo lo que hace `crates/gates/`).
- **Producto joven y multi-idioma**: 23 estrellas, versión 1.5.3-alpha, con mucho trabajo de interfaz (`i18n/`, 48 PNG, 16 JPG) y relativamente poco núcleo conceptual; el valor está en las tres ideas de arriba, no en el código.
