# doit9816/codex-account-switcher

- URL: https://github.com/doit9816/codex-account-switcher
- License: none (no LICENSE file in the tree) | Language: Rust | Stars: 3 | Last push: 2026-12-03T18:13:07Z
- Size: 70 files

## Que es
CodexSwitcher: utilidad de escritorio (Tauri v2) para gestionar varios perfiles de cuenta Codex/ChatGPT en una máquina. Importa el `~/.codex/auth.json` actual, lo guarda como perfil cifrado local, sondea la cuota, conmuta el fichero de autorización global de Codex y migra todos los perfiles a otro ordenador. Incluye enrutado por proveedor y una malla EasyTier para compartir ficheros.

## Stack
Tauri v2 (Rust en `src-tauri/`, React/TS en `src/`), `rusqlite` para el estado, `reqwest` para sondeo, Tailwind/CSS propio (`src/styles.css`) e i18n propio (`src/i18n.ts`, `src/i18n/mesh.ts`) con chino simplificado, inglés y chino tradicional. `rust-toolchain.toml` fija la toolchain. CI con GitHub Actions para los tres sistemas.

## Arquitectura
- `src-tauri/src/main.rs`: comandos Tauri y arranque; `src-tauri/src/oauth.rs`: flujo OAuth y refresco de token.
- `src-tauri/src/routing.rs`, `routing_anthropic.rs`, `routing_protocol.rs`, `routing_sse.rs`: el enrutado por proveedor y las capas de traducción de protocolo y de streaming SSE.
- `src-tauri/src/provider_compat.rs`: matriz de compatibilidad entre proveedores y modos (OAuth / API key / enrutado).
- `src-tauri/src/proxy.rs`: proxy local para las pruebas de cuota.
- `src-tauri/src/codex_sessions.rs`: reparación de visibilidad del historial de sesiones.
- `src-tauri/src/easytier_mesh.rs` (+ `file_sharing.rs`): malla peer-to-peer y compartición de ficheros.
- `src/profileUtils.ts`, `src/components/routing/*`: la UI de reglas, cuotas y logs de enrutado.
- `docs/provider-routing.md`, `AGENTS.md`: documentación de diseño y reglas del repo.

## Las tres mejores ideas
1. **Reparar la visibilidad del historial al cambiar de proveedor, en vez de perderlo.** En `src-tauri/src/codex_sessions.rs`, `repair_session_visibility_for_current_provider(codex_home)` recorre las bases de datos SQLite candidatas (`state_5.sqlite` en `sqlite/`), lee el proveedor destino, valida el `provider_id` y **reescribe la columna `model_provider`** de las filas afectadas, devolviendo un informe estructurado (`SessionVisibilityRepairReport` con `checked_databases`, `updated_rows`, `skipped_databases` y un `summary()` legible). Además detecta columnas ausentes (`ThreadsTableColumns` comprueba `model_provider`, `has_user_event`, `first_user_message`, `thread_source`) antes de tocar nada. Por qué es buena: cambiar de identidad de proveedor sin tocar el índice deja al usuario con un historial aparentemente vacío; y hacerlo con un informe y detección de esquema lo hace seguro frente a versiones distintas de la BD. DÓNDE: `src-tauri/src/codex_sessions.rs` (`repair_session_visibility`, `official_state_db_candidate_paths`).
2. **Bundles de migración cifrados con exclusión explícita de lo ligado a la máquina.** El README define dos modos (zip plano sin contraseña, o `zip.enc` con contraseña de mínimo 8 caracteres) y una lista de exclusión — `installation_id`, `cap_sid`, `.sandbox/`, `.sandbox-bin/`, `.sandbox-secrets/`, temporales y logs ligados al host — que nunca viajan en la migración. Por qué es buena idea: separar "configuración portable" de "credenciales ligadas al dispositivo" es exactamente la frontera que un gestor de perfiles necesita, y declararla por escrito evita arrastrar material sensible por accidente. DÓNDE: lógica de migración en `src-tauri/src/` (módulo de exportación/migración) y política documentada en `README.md`.
3. **Detección de procesos vivos antes de conmutar, con override explícito de fuerza.** El README lista "detect running Codex processes before switching, with a force-switch option" y "keep the current account token under Codex control to avoid refresh-token conflicts". Por qué es buena: cambiar el `auth.json` global mientras otro proceso lo tiene abierto produce estados corruptos sin explicación; y dejar el refresh-token a un solo dueño elimina la carrera entre dos clientes que renuevan el mismo token. DÓNDE: `src-tauri/src/main.rs` (comandos de switch) y `src-tauri/src/oauth.rs`.

## Qué podría tomar MegaDaemon
- **Reparación de estado tras cambiar de identidad de proveedor**: MegaDaemon tiene `rust-core/src/provider_catalog.rs`, `api_registry.rs` y `antigravity_sessions.rs`. Si el daemon cambia de upstream (o de cuenta), el mismo patrón —buscar las tablas, comprobar el esquema, reescribir la columna de proveedor y devolver un informe con contadores— evita que el historial aparezca vacío.
- **Frontera explícita "portable vs ligado a la máquina"** en el motor de backup: `rust-core/src/backup_profile.rs`, `backup_inventory.rs` y `backup_crypto.rs` ya separan perfiles; aplicar una lista de exclusión de material ligado al host (installation_id, sandboxes, secretos de sesión) con el bundle cifrado por defecto sería coherente con el diseño actual.
- **Informe de operación estructurado con contadores y resumen legible**: el patrón de `SessionVisibilityRepairReport` (no sólo booleanos) encaja en `rust-core/src/devlog.rs` y en los informes de `agent_digest.rs`: reportar *qué se tocó, qué se saltó y por qué* en vez de "OK/fail".

- **Puerto directo:** `src-tauri/src/codex_sessions.rs` (`repair_session_visibility`) -> `rust-core/src/antigravity_sessions.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `src-tauri/src/codex_sessions.rs` (`SessionVisibilityRepairReport`) -> `rust-core/src/telemetria.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `src-tauri/src/codex_sessions.rs` (`ThreadsTableColumns`) -> `rust-core/src/acp_sesion_store.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `src-tauri/src/routing.rs` (`capa de routing y SSE`) -> `rust-core/src/llm_gateway.rs` (reimplementar: no hay permiso de copiar).

## Riesgos

- **Sin fichero LICENSE en el árbol: no hay cesión de derechos y por tanto NO HAY PERMISO DE COPIAR.** Las líneas de puerto de arriba son el mapa (fichero upstream :: símbolo -> módulo destino), no una orden de copia: el puerto práctico es reimplementar la idea en destino (200-400 líneas por idea).
- **Manejo de credenciales por diseño**: el producto existe para conmutar credenciales entre cuentas. Aunque el README declara explícitamente que no automatiza login ni salta verificaciones, cualquier reutilización en MegaDaemon debe respetar la política de secretos de `rust-core/src/secretos.rs` y `credenciales.rs`: nunca escribir tokens en claro en disco, ni en logs, ni en bundles sin cifrar.
- **Reparación de BDs ajenas**: reescribir columnas en `state_5.sqlite` de Codex es frágil frente a cambios de esquema de OpenAI; el patrón (detectar columnas antes de tocar) es lo que hay que copiar, no el SQL concreto.
- **Superficie de ataque**: un proxy local + malla peer-to-peer + exportación de credenciales es una combinación de alto riesgo; para MegaDaemon sólo es recomendable el patrón de "reparación con informe", no la malla.
