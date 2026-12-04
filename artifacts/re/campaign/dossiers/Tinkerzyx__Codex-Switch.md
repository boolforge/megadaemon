# Tinkerzyx/Codex-Switch

- URL: https://github.com/Tinkerzyx/Codex-Switch
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-12-01T21:12:12Z
- Size: 109 files

## Que es
Codex Switch: app de escritorio ligera para cambiar entre snapshots locales de login de Codex/ChatGPT. Windows es la plataforma soportada; macOS 14+ está en porting. Guarda copias separadas de `.codex/auth.json` y `.codex/config.toml`, y permite restaurar cualquiera de ellas.

## Stack
Tauri v2 en `codex-switch-app/src-tauri/` con `core/` (`auth_files.rs`, `usage.rs`), `platform/` (`windows.rs`, `macos.rs`, `floating.rs`, `web_session.rs`, `web_session_cleanup.rs`, `macos_web_session_cleanup.rs`), `services/` (`http.rs`, `tibo.rs`), `storage/` y `cloudbase.rs`; frontend en JS plano (`src/index.html`, `app.js`, `auto-five-hour.js`, `floating.html`/`floating.js`). Un backend en Node sobre Tencent CloudBase (`cloudbase/functions/`: `csw_admin_api`, `csw_client_api`, `csw_maintenance`, `csw_payment_webhook`) con scripts de bootstrap (`csw_generate_secrets.js`, `csw_set_admin_password.js`) y smoke tests. Docs: `docs/BASELINE.md`, `docs/MACOS-1.7.8-VERIFICATION.md`, `docs/WEB-SESSION-MAINTENANCE.md`, `docs/TIBO-TIMELINE.md`, `codex-switch-app/README.md`.

## Arquitectura
- `codex-switch-app/src-tauri/src/core/auth_files.rs`: lectura/escritura de los ficheros de auth; `core/usage.rs`: consulta de cuota.
- `codex-switch-app/src-tauri/src/platform/`: por SO, con `windows/capture.rs` y captura de ventana.
- `codex-switch-app/src-tauri/src/login-transition.js`: la transición de login (limpiar → abrir app → esperar a que los ficheros se estabilicen → guardar).
- `codex-switch-app/src-tauri/src/project_sync.rs`: sincronización de proyectos.
- `cloudbase/`: servicios cloud (admin, client, mantenimiento, webhook de pago) con `indexes.json`.
- `docs/`: línea base y verificación de aceptación por versión.

## Las tres mejores ideas
1. **Borrado suave: los perfiles se mueven a la papelera local, no se borran.** El README: "Delete profiles by moving them to local trash instead of permanently deleting them." Por qué es buena: en un producto que gestiona credenciales, la recuperación ante un error del usuario (o un borrado accidental) vale más que el espacio ahorrado, y no exige un sistema de "papelera" complejo. DÓNDE: la capa de `storage/` (`codex-switch-app/src-tauri/src/storage/mod.rs`) y la operación de borrado de `commands.rs`.
2. **Esperar a que los ficheros de login se estabilicen antes de capturar el perfil.** El flujo documentado: "clears the current local login files, opens ChatGPT/Codex, **waits for login files to become stable**, then saves the new profile automatically". Por qué es buena: captura un estado coherente en lugar de un snapshot a medio escribir; el mismo problema aparece en MegaDaemon al leer el estado de una sesión o un backup en curso (`backup_engine.rs`). DÓNDE: `codex-switch-app/src-tauri/src/login-transition.js`.
3. **Documento de línea base + verificación de aceptación por versión, como entregable.** `docs/BASELINE.md` y `docs/MACOS-1.7.8-VERIFICATION.md` (más `codex-switch-app/README.md` con "shared architecture, synchronized versions, CI, and macOS acceptance checks") fijan qué se considera "soportado" en cada versión. Por qué es buena idea: es la forma barata de que una app multiplataforma no se desincronice entre SO y versión. DÓNDE: `docs/`.

## Qué podría tomar MegaDaemon
- **Borrado suave en el almacén de perfiles y backups**: `rust-core/src/backup_inventory.rs`, `backup_catalog.rs` y el almacén de sesiones (`acp_sesion_store.rs`) deberían ofrecer "mover a papelera" con expiración configurable, en vez de borrar.
- **Espera de estabilidad antes de capturar estado**: el motor de backup (`backup_engine.rs`) y el store de sesiones deberían leer hasta que el estado deje de cambiar (con timeout y hash) antes de dar por bueno un snapshot.
- **Línea base y verificación de aceptación versionadas** para la GUI de Antigravity y el móvil: un `docs/acceptance/` por versión con lo que se considera soportado, que es la forma de evitar que la Web UI y el daemon se desincronicen.
- **Sincronización de proyectos** (`project_sync.rs`): transferable a `rust-core/src/project_inventory.rs` si MegaDaemon lo tiene.

- **Puerto directo:** `codex-switch-app/src-tauri/src/core/auth_files.rs` (`validate / signature / check_store`) -> `rust-core/src/credenciales.rs`.
- **Puerto directo:** `codex-switch-app/src-tauri/src/platform/web_session.rs` (`IsolatedWebSession / isolated_session`) -> `rust-core/src/antigravity_clone.rs`.
- **Puerto directo:** `codex-switch-app/src-tauri/src/login-transition.js` (`esperar a que los ficheros se estabilicen`) -> `rust-core/src/agent_loop.rs`.
- **Puerto directo:** `docs/MACOS-1.7.8-VERIFICATION.md` (`verificación de aceptacion por versión`) -> `rust-core/src/gates.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **El backend CloudBase (admin, pagos, mantenimiento) es un producto comercial**: nada de eso es transferible; el valor está en las tres ideas de cliente local.
- **Plataforma Windows-first con macOS "en porting"**: la parte de `platform/windows.rs` y de captura de ventana no es portable; el móvil de MegaDaemon es Android.
- **1 estrella**: sin historial público que dé confianza; verificar antes de adoptar.
