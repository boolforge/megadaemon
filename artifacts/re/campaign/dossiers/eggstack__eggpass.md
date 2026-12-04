# eggstack/eggpass

- URL: https://github.com/eggstack/eggpass
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-12-02
- Size: 149 files

## Que es
Un proxy local **compatible con la API de OpenAI** para Grok y ChatGPT: te autenticas con tu suscripción y luego apuntas cualquier cliente compatible con OpenAI a una API local. No hay relaying a ningún servicio de eggpass: las peticiones de inferencia van directamente de tu máquina a x.ai o a OpenAI, y no hace falta ninguna API key de proveedor.

## Stack
Rust (MSRV 1.89), workspace con un crate de autenticación reutilizable: `crates/eggpass-auth/` (`authorization.rs`, `client.rs`, `manager.rs`, `provider.rs`, `token.rs`, `pkce.rs`, `error.rs`). La app en `src/`: `auth/` (`bridge.rs`, `client.rs`, `flow.rs`, `refresh.rs`, `store.rs`, `mod.rs`) y `cli/commands/` (`address.rs`, `edit.rs`, `eggpool.rs`, `host.rs`, `key.rs`, `login.rs`). Bindings de Python via PyO3 (`python/eggpass-auth/`). El core está **vendorizado** también en Python (`python/eggpass-auth/vendor/eggpass-auth/`) — misma lógica de auth disponible desde Python.

## Arquitectura
- `crates/eggpass-auth/` — la librería de auth, agnóstica de proveedor: `provider.rs` (trait), `authorization.rs` (flujo), `pkce.rs`, `token.rs` (guardado/refresh), `manager.rs` (multicuenta), `client.rs`, `error.rs`.
- `src/auth/` — la capa de aplicación sobre ese crate: `bridge.rs` (puente al crate), `flow.rs`, `refresh.rs`, `store.rs`.
- `src/cli/commands/` — la superficie de comandos: `login` (device code por defecto en x.ai, redirect de navegador con `--oauth`; browser sign-in en ChatGPT), `key add` (clave de cliente local, mostrada una sola vez), `run` (arranca el servidor local en `127.0.0.1:8484`), `status`, `models`, `eggpool`, `host`.
- `docs/commands.md`, `docs/updating.md`; scripts de CI de contrato del instalador (`scripts/check-installer-contract.py`) y de versión de release.

## Las tres mejores ideas
1. **La lógica de autenticación en un crate independiente y reutilizable, replicado además a Python** (`crates/eggpass-auth/` y `python/eggpass-auth/vendor/eggpass-auth/`). La misma fuente de verdad sirve al binario Rust y al binding de Python. *Por qué es buena*: si MegaDaemon tiene que hablar con varios backends (Anthropic, OpenAI, gateways), aislar "provider de credenciales" en un crate propio con un trait permite añadir backends sin tocar el motor. Es el mismo patrón que `atp-core`/`atp-<platform>` en ATP. *Dónde*: `crates/eggpass-auth/src/provider.rs` (trait), `manager.rs`.
2. **El proxy local como contrato: una URL base y una clave de cliente local, emitida una sola vez** (`eggpass key add` → `EGGPASS_API_KEY`; base URL `http://127.0.0.1:8484/v1`). *Por qué es buena*: convierte "un montón de credenciales de proveedor" en "una credencial local de vida corta, revocable y con作用域". Es el mismo modelo de "una clave por equipo, revocable desde un sitio" de consus-launcher. *Dónde*: `src/cli/commands/key.rs` y el arranque del servidor.
3. **`eggpass models` como operación de primera clase** (`eggpass models`, `GET /v1/models`): el proxy publica qué modelos puede usar cada cuenta autenticada. *Por qué es buena*: el cliente no tiene que adivinar los IDs; y al ser un endpoint estándar, cualquier cliente compatible lo usa sin configuración. *Dónde*: el handler de modelos del servidor local.

## Qué podría tomar MegaDaemon
- **Crate de credenciales con trait de provider**: MegaDaemon apoya muchos backends (Claude Code, Codex, Antigravity, gateways, modelos API). Un `rust-core/src/auth` con un trait `CredentialProvider` y una implementación por backend, con refresh encapsulado, evita duplicar la lógica de expiración en cada sitio. Punto de integración: el módulo de credenciales/runtime de `rust-core/src/`.
- **Proxy OpenAI-compatible local**: MegaDaemon podría exponer su motor como un endpoint compatible con OpenAI; eso permite que cualquier cliente (Codex CLI, plugins, SDKs existentes) lo use sin integración específica. Punto de integración: el servidor HTTP de `rust-core/src/`.
- **Claves de cliente locales de un solo uso**: el patrón "se muestra una vez, se guarda hasheado, se puede revocar" es lo que falta en muchos daemon.
- **Replicar el core a otro lenguaje desde una única fuente**: útil sólo si MegaDaemon necesita un binding en Python (p.ej. para un plugin de Hermes).

### Puerto directo

**Puerto directo:** `crates/eggpass-auth/src/provider.rs` (`OAuthProviderConfig`, `ClientIdPolicy`, `XAI_SCOPES`) -> `rust-core/src/provider_catalog.rs`.
**Puerto directo:** `crates/eggpass-auth/src/manager.rs` (`TokenManager`, `with_refresh_skew`, `force_refresh`) -> `rust-core/src/credenciales.rs`.
**Puerto directo:** `src/auth/refresh.rs` (`REFRESH_SKEW_SECS`, `BACKGROUND_REFRESH_TIMEOUT`) -> `rust-core/src/provider_retry.rs`.
**Puerto directo:** `src/cli/commands/key.rs` (`key.add`, `key.revoke`) -> `rust-core/src/secretos.rs`.

## Riesgos
- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).