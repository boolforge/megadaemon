# postbiancheng/halo-codex

- URL: https://github.com/postbiancheng/halo-codex
- License: AGPL-3.0 | Language: Rust | Stars: 0 | Last push: 2026-11-27T05:34:13Z
- Size: 25 files

## Que es
Plugin WASM para la plataforma Agent2API: expone una suscripción de ChatGPT/Codex como si fuera un proveedor más (id `halo-codex`), con login por OAuth de dispositivo o importando `auth.json`, refresco automático, listado de modelos, conversación por WebSocket (o SSE), consulta de uso de la suscripción y generación de imágenes.

## Stack
Rust compilado a WASM (`src/: `auth.rs`, `chat.rs`, `config.rs`, `errors.rs`, `images.rs`, `lib.rs`, `models.rs`, `usage.rs`) con `rust-toolchain.toml` que fija versión de Rust, herramientas y target WASM. `pack.json` y `wasm.json` describen el empaquetado del plugin. Scripts: `pack.sh`, `checksum.sh`, `install-local.sh` y `smoke-local.sh`. CI de build y release con subida de ZIP + `.sha256`.

## Arquitectura
- `src/auth.rs`: OAuth de dispositivo, import de token, refresco (unos 5 minutos antes de caducar).
- `src/models.rs`: `GET /codex/models` tras el login, con lista por defecto como fallback.
- `src/chat.rs`: WebSocket por defecto, conmutable a HTTP SSE.
- `src/usage.rs`: ventanas de suscripción (`/wham/usage` + `/subscriptions`).
- `src/errors.rs`: clasificación de errores con `retry.decision` (auth caducada, cuota/límite, política de contenido).
- `src/images.rs`: `gpt-image-2` / `gpt-image-1.5` contra `/codex/images/generations|edits`.
- `scripts/smoke-local.sh`: la prueba de humo obligatoria.

## Las tres mejores ideas
1. **El humo real es obligatorio antes de publicar, y cuenta como humo lo que no cuenta.** El README: "**`scripts/smoke-local.sh` debe pasar antes de cualquier commit, push, tag o release** (la regla del README: sólo los tests unitarios, o que el plugin esté `ready`, no cuentan como suficiente)**" y el test incluye "refresco de modelos + consulta de uso + conversación corta + una larga de gpt-6-luna de ≥40 s" (con `HALO_CODEX_LUNA_LONG_SECONDS` para ajustar). Por qué es buena idea: el gate real de un producto que habla con una API de terceros no es el unit test, es una conversación larga contra el servicio de verdad; y el README explica por qué la duración mínima existe (40 s) para cazar timeouts. DÓNDE: `scripts/smoke-local.sh`, `README.md` (sección construir / instalar / probar).
2. **Clasificación de errores con una decisión de reintento adjunta.** `src/errors.rs` distingue auth caducada, cuota/límite y política de contenido, y expone `retry.decision`. Por qué es buena: el gateway necesita saber, para cada clase, si reintenta, si cambia de upstream o si se rinde; una taxonomía explícita con decisión es lo que permite automatizarlo sin adivinar. DÓNDE: `src/errors.rs`.
3. **Toolchain y target fijados en un único fichero, compartido por local, CI y empaquetado.** `rust-toolchain.toml` fija versión, herramientas y target WASM, y el README da el procedimiento para instalarlo (`rustup toolchain install --no-self-update`) e incluso el orden de `PATH` (`~/.cargo/bin` antes que el Rust de Homebrew). Por qué es buena: elimina de raíz la clase de fallos "funciona en mi máquina" en un plugin que compila a un target poco habitual. DÓNDE: `rust-toolchain.toml`, `.cargo/config.toml`.

## Qué podría tomar MegaDaemon
- **Humo real como puerta de release** para `rust-core/src/antigravity_gateway.rs` y `llm_gateway.rs`: un script `smoke.sh` que habla con el proveedor real (login/modelos/una conversación larga/conteo de cuota) y debe pasar antes de un tag. Es el mismo patrón que el banco del instalador (119 escenarios) ya registrado en MegaDaemon, pero como puerta de *release* y no sólo de instalación.
- **Taxonomía de errores con decisión de reintento** para `rust-core/src/quota_guard.rs` y `antigravity_endpoint.rs`: cada error clasificado (auth, cuota, política, upstream caído) con su decisión (reintentar, reenrutar, rendirse), que es la base de la política de failover por cuota que define all-code.
- **Toolchain fijado en un solo fichero** para `rust-core/`: `rust-toolchain.toml` compartido por CI, builds del móvil y empaquetado, con el target del móvil explícito.
- **Checksum del artefacto distribuible** (`checksum.sh`) en cada release de MegaDaemon para el móvil.

- **Puerto directo:** `src/errors.rs` (`classify / retry / policy / advice`) -> `rust-core/src/provider_retry.rs`.
- **Puerto directo:** `src/auth.rs` (`due / can_use_current / expiring`) -> `rust-core/src/api_key.rs`.
- **Puerto directo:** `src/models.rs` (`catálogo de modelos del upstream`) -> `rust-core/src/model_catalog.rs`.
- **Puerto directo:** `scripts/smoke-local.sh` (`humo real obligatorio antes de publicar`) -> `rust-core/src/gates.rs`.

## Riesgos

- **AGPL-3.0:** el fichero se copia pero el conjunto enlazado queda copyleft: hay que decirlo en la licencia del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Producto de un solo proveedor**: el plugin es un adaptador de ChatGPT/Codex; el valor real son los tres patrones (humo, taxonomía de errores, toolchain), no el adaptador.
- **Zona gris de ToS**: reenviar una suscripción de ChatGPT como API de proveedor es exactamente lo que los términos de OpenAI restringen. En MegaDaemon esto no se traslada; la lección es sobre *proceso* (humo obligatorio, clasificación de errores), no sobre el producto.
- **25 ficheros**: pequeño y muy legible; hay que leerlo entero para no perder detalle.
