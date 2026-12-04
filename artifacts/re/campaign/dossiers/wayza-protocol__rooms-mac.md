# wayza-protocol/rooms-mac

- URL: https://github.com/wayza-protocol/rooms-mac
- License: Apache-2.0 | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 32 files

## Que es
Cliente de escritorio (macOS) para "Wayza Rooms": un chat de grupo donde-conviven personas y sus propias IAs (Claude, ChatGPT, Grok). La app no es un clon del sitio web: añade lo que una web no puede hacer — ejecutar el Claude Code y el Codex que el usuario ya tiene instalados, con sus propias sesiones, y avisar al usuario cuando le mencionan.

## Stack
Tauri 2 (`src-tauri/`) con frontend web embebido. Rust en `src-tauri/src/`: `main.rs`, `api.rs`, `ask.rs`, `auth.rs`, `claude.rs`, `codex.rs`, `gemini.rs`, `update.rs`. Capacidades Tauri declaradas por separado en `src-tauri/capabilities/` (`default.json`, `rooms.json`, `update.json`, `window.json`, `window-first.json`). PKCE para el login; tokens en el Keychain de macOS.

## Arquitectura
- `src-tauri/src/api.rs` — cliente HTTP contra wayza.com (las salas son remotas).
- `src-tauri/src/auth.rs` — cliente OAuth público con PKCE: código de un solo uso devuelto a `127.0.0.1`; la sesión queda en el Keychain.
- `src-tauri/src/claude.rs`, `codex.rs`, `gemini.rs` — un módulo por proveedor de IA: cada uno ejecuta el CLI que el usuario ya tiene instalado, en su propio HOME, con su propio sign-in. La app **nunca** instala esos CLIs ni ve sus credenciales.
- `src-tauri/src/ask.rs` — el envío de una pregunta a la IA de una sala.
- `src-tauri/src/update.rs` — auto-actualización firmada: comprueba `wayza.com/download/mac/latest.json` un minuto después de abrir y cada 6 horas, verifica la firma contra la clave pública declarada en `src-tauri/tauri.conf.json`, e instala en silencio.
- `src-tauri/capabilities/` — el modelo de permisos de Tauri, partido por superficie.

## Las tres mejores ideas
1. **Aislamiento de credenciales por perfil, con la app como puro cliente** (`src-tauri/src/claude.rs`, `codex.rs`). La app ejecuta el CLI del usuario con un HOME propio por función (el Codex de las salas tiene su carpeta propia) y nunca toca las credenciales del usuario. *Por qué es buena*: elimina la necesidad de que la app almacene o entienda las credenciales de un modelo de terceros: la app no tiene cuenta, sólo conducto. Es un patrón directamente transferable a un daemon. *Dónde*: `src-tauri/src/codex.rs`, `src-tauri/src/claude.rs`.
2. **Actualización firmada verificada contra clave pública declarada en el manifiesto** (`src-tauri/src/update.rs` + `tauri.conf.json`). El flujo es: comprobar un JSON de "última versión" → descargar → verificar firma con la clave embebida en el manifiesto → instalar. *Por qué es buena*: el cliente no necesita un secreto; sólo le basta con la clave pública, y la rotación se hace en el servidor. *Dónde*: `src-tauri/src/update.rs`.
3. **Capacidades Tauri partidas por superficie, no por módulo** (`src-tauri/capabilities/`: `rooms.json`, `update.json`, `window.json`, `window-first.json`). El permiso se declara contra la *superficie de la ventana* y la *funcionalidad*, no contra el fichero Rust. *Por qué es buena*: el archivo de permisos se lee como un inventario de lo que la UI puede hacer; es la forma más legible de hacer auditable una app de escritorio. *Dónde*: `src-tauri/capabilities/`.

## Qué podría tomar MegaDaemon
- **Perfil de ejecución por agente delegado**: cuando MegaDaemon lance un subagente Claude/Codex/Antigravity, debe hacerlo con un HOME y un directorio de credenciales propios, nunca el del daemon principal ni el del usuario. Punto de integración: el spawner del motor de delegación en `rust-core/src/` — añadir un campo "perfil aislado" al descriptor de subagente y un directorio por defecto.
- **Verificación de actualización firmada**: si MegaDaemon se autodespliega o distribuye binarios a agentes remotos, el mismo esquema (clave pública en el manifiesto + JSON de versión + verificación antes de instalar) aplica a los workers. Módulo de distribución/actualización en `rust-core/src/`.
- **Modelo de permisos por superficie para la Web UI**: la idea de "declarar permisos por superficie" se traduce a la Web UI: en vez de un botón "ejecutar" genérico, un contrato por acción (leer fichero, escribir, red, lanzar proceso). Eso encaja con los gates que ya tiene MegaDaemon.

## Riesgos
- **Licencia Apache-2.0**: incluye cláusula deatentamiento de专利 (no hay "grant" de patentes como BSD, sí hay GRANT de licencia de patentes) — hay que incluir el NOTICE si se redistribuye.
- **Dependencia de terceros y de un servidor**: el repo del cliente es pequeño (32 ficheros) pero el valor real está en `wayza-protocol/wayza-server` (privado, según el README) y en los CLIs de los proveedores. No se puede reutilizar el sistema, sólo las ideas.
- **No copiar código**: la regla del proyecto. Documentar las tres ideas de arriba con sus rutas es lo correcto.
- **Riesgo de seguridad del patrón "la app es sólo cliente"**: si el daemon delega, quien tiene acceso a los procesos puede alcanzar los HOME de los agentes. La aislamiento por perfil hay que hacerlo bien (credenciales en directorios con permisos restrictivos, no sólo "otra carpeta").
