# dannyota/duolane

- URL: https://github.com/dannyota/duolane
- License: MIT | Language: Rust | Stars: 2 | Last push: 2026-12-03
- Size: 447 files

## Que es

Un proxy local que permite usar modelos de Claude **y** de ChatGPT (Codex) en una misma sesion de
Claude Code: elega el backend a partir del modelo pedido y ensena cada peticion en un monitor de
terminal. Claude Code y el Codex CLI siguen con sus propios logins; duolane no los gestiona.
Ademas tiene un puente con **Antigravity**: con `duolane agy serve` y el plugin de Claude
Code, cada sesion de Claude Code trabaja con las sesiones de Antigravity de su propio directorio
de proyecto, y cualquiera de los dos modelos puede delegar a la misma sesion.
El README es explicito: es un proyecto no oficial, sin afiliacion con Anthropic ni OpenAI.

## Stack

- Rust, `cargo install duolane --locked`, publicado en crates.io; binarios y checksums en
  GitHub Releases.
- Proxy HTTP propio sobre `src/intercept/` (certificados, tunel, relay) y adaptadores de
  proveedor en `src/providers/` (`anthropic/`, `codex/`, con
  `translate_shared.rs`), mas una capa de compatibilidad OpenAI (`src/openai_compat/`)
  y otra Anthropic (`src/anthropic/`, con `schema.rs`, `sse.rs`, `error.rs`).
- Puente ACP con Antigravity en `src/agy/` (`acp.rs`, `wire.rs`, `bridge.rs`,
  `session.rs`, `hub.rs`, `task.rs`, `turn.rs`, `permissions.rs`,
  `reservation.rs`, `registry.rs`, `tool_cache.rs`, `live_usage.rs`).
- Monitor de terminal (`src/monitor.rs`, `src/monitor/`: `store.rs`, `quota.rs`,
  `snapshot.rs`, `sessions.rs`, `remote.rs`, `mock.rs`) y TUI (`src/tui/`).
- Cuentas multiples de Claude en `src/claude_accounts/` (`roster.rs`, `picker.rs`,
  `switch.rs`, `store.rs`, `limits.rs`, `live_usage.rs`, `transcripts.rs`).
- Tests: `tests/` (35 ficheros) con un cerrojo de entorno y modulos hermetic, mas
  `src/**/*_tests.rs` (muchos modulos de test en el propio fichero) y configuracion de
  nextest (`.config/nextest.toml`).
- Calidad: `.gitleaks.toml`, `clippy.toml`, `deny.toml`, CodeQL y scripts de
  verificacion propios en `scripts/`.

## Arquitectura

- `src/config.rs` (`51 KB`) es el nucleo de configuracion: `LoadedConfig` con
  `port()`, `bind_address()`, `auth_token()`, `allowed_hosts()`,
  `anthropic_base_url()`, `codex_base_url()`, `codex_originator()`,
  `codex_effort()`, `codex_reasoning_summary()`, `auto_review_model()`, y submodulos
  `codex_auth/`, `codex_transport/`, `codex_pin_version/`,
  `codex_base_instructions/`, `codex_full_lane/`.
- `src/provider.rs` define el contrato del proveedor: `trait Provider`, `trait CliHandlers`,
  `RequestContext`, `Passthrough` (un proveedor puede limitarse a reenviar).
- `src/intercept/` intercepta el trafico del cliente: `certs.rs`, `listener.rs`,
  `dispatch.rs`, `relay.rs`, `tunnel.rs`, `renewal.rs` (renovacion de
  certificados), `manifest.rs`, `lock.rs`, `settings.rs`, `wrapper.rs`,
  `picker.rs`, `files.rs`.
- `src/session.rs` mantiene las sesiones vivas: `SessionState`, `existing_session()`,
  `existing_session_now()`, `record_session_request()`,
  `record_session_request_with_affinity_update()`, `affinity_provider_from_session()`,
  con `MAX_SESSIONS` y `SESSION_IDLE_TTL_MS`.
- `src/agy/` es el puente con Antigravity: `acp.rs` (protocolo), `wire.rs` (formatos
  de cable), `bridge.rs`, `hub.rs`/`hub_fs.rs` (descubrimiento de sesiones),
  `registry.rs`, `reservation.rs` (reserva de sesion), `permissions.rs`,
  `review_roots.rs` (raices de revision por proyecto), `session_config.rs`
  (`parse_config_options()`, `apply_model_response()`, `apply_effort_response()`,
  `apply_review_mode_response()`, `verify_turn()`), `turn.rs`, `task.rs`,
  `tool_cache.rs`, `live_usage.rs`, `children.rs` (subagentes), `mcp.rs`,
  `screen.rs` (estado en pantalla).
- `src/monitor/` guarda y presenta el uso: `MonitorStore`, `SessionUsage`,
  `update_token_count()`, `CodexQuotaSnapshot`, `CodexQuotaWindow`,
  `QuotaState`, `CodexQuotaObserver`.
- `src/claude_accounts/store.rs` es la boveda de credenciales: `check_acl()`,
  `checked_dir()`, `checked_strict_dir()`, `checked_config_dir()`,
  `checked_canonical_dir()`, `canonical_missing()`, `checked_child()`,
  `private_create()`, `check_private()`, `key_read()`, `key_remove()`,
  `settings_read()`, `private_read()`, `private_replace()`, `key_replace()`,
  `try_lock()`, `lock()`, `lock_profile()`.
- Verificacion de repositorio en `scripts/`: `check-ci-skip.py`, `check-comments.py`,
  `check-crate-age.py`, `check-crate-release.py`, `check-lengths.sh`,
  `check-plugin.py`, `check-tested-tree.py`, `check-workflow-pins.py`,
  `count-rust-lines.py`, `tools-outdated.sh`, con sus tests en `scripts/test/`.

## Las tres mejores ideas

1. **Puente ACP: hablar con las sesiones de Antigravity que ya existen, indexadas por proyecto.**
   `src/agy/acp.rs` y `src/agy/wire.rs` implementan el lado del cliente del protocolo
   ACP; `src/agy/hub.rs` y `hub_fs.rs` descubren las sesiones disponibles en disco,
   `src/agy/registry.rs` las indexa, `src/agy/review_roots.rs` las anade al directorio de
   proyecto que corresponde, y `src/agy/reservation.rs` **reserva** una sesion para que dos
   clientes no la usen a la vez. `src/agy/session_config.rs` cierra el ciclo con
   `apply_model_response()`, `apply_effort_response()`, `apply_review_mode_response()`
   y `verify_turn()` (el turno se **verifica**, no se da por bueno).
   Por que es buena: convierte "tengo un editor con un agente" en "tengo un **bus de sesiones** al
   que se enchufan varios clientes", con la reserva como mecanismo de exclusion. Es la forma
   correcta de compartir un recurso entre agentes sin un broker central: la reserva en el
   propio recurso.
   Donde esta: `src/agy/acp.rs`, `src/agy/wire.rs`, `src/agy/bridge.rs`,
   `src/agy/hub.rs`, `src/agy/registry.rs`, `src/agy/reservation.rs`,
   `src/agy/session_config.rs`.

2. **Gates de higiene del repositorio como scripts independientes, con test para cada script.**
   En `scripts/` hay verificadores separados: `check-tested-tree.py` (todo fichero de
   produccion tiene test), `check-crate-age.py` (edad maxima de las dependencias),
   `check-crate-release.py`, `check-workflow-pins.py` (acciones de CI fijadas),
   `check-ci-skip.py` (nadie se salta la CI), `check-lengths.sh` (limite de longitud de
   fichero), `check-comments.py` (estilo y contenido de los comentarios),
   `check-plugin.py`, `count-rust-lines.py`, `tools-outdated.sh`. Y cada uno
   tiene su test en `scripts/test/`.
   Por que es buena: cada gate es un programa **pequeno, sin dependencias y con su test**, no un
   script gigante de shell. Se ejecutan en CI y en local, y un gate que falla dice exactamente
   una cosa. Es la forma mas barata de hacer que las reglas del proyecto se apliquen de verdad.
   Donde esta: `scripts/check-*.py`, `scripts/check-lengths.sh`, `scripts/test/`.

3. **Las credenciales no son "un fichero con permisos": cada acceso verifica permisos, y el
   directorio padre se comprueba antes de tocar nada.**
   `src/claude_accounts/store.rs` no expone un `read_key()` normal: expone
   `checked_dir()`, `checked_strict_dir()`, `checked_config_dir()`,
   `checked_canonical_dir()`, `canonical_missing()`, `checked_child()`,
   `private_create()`, `check_private()`, `check_acl()`, y sobre esa base
   `key_read()`, `key_replace()`, `key_remove()`, `settings_read()`,
   `private_read()`, `private_replace()`, con `try_lock()`/`lock()`/
   `lock_profile()` para la exclusion.
   Por que es buena: el error clasico del almacen de secretos es comprobar los permisos **una vez**
   al escribir y confiar despues. Aqui la comprobacion es parte de la ruta de lectura, y se
   comprueba tambien el directorio padre (un directorio escribible por otros invalida el permiso
   del fichero). Ademas el bloqueo por perfil evita que dos procesos toquen la misma cuenta a la
   vez. Es defensa en profundidad aplicada en la API, no en la documentacion.
   Donde esta: `src/claude_accounts/store.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/acp_schema.rs` y `rust-core/src/acp_sesion_store.rs`.**
  MegaDaemon ya tiene su propio schema ACP y su almacen de sesiones ACP. La idea de duolane es
  que la sesion es un **recurso de disco indexado por proyecto, con reserva**: un
  `hub.rs` (descubrimiento), un `registry.rs` (indice) y un `reservation.rs`
  (exclusion). Concreto: anadir a `acp_sesion_store.rs` un estado de reserva con
  propietario y caducidad, de modo que dos agentes no puedan pilotar la misma sesion Antigravity
  a la vez. Ganancia: elimina una clase de corrupcion silenciosa (dos turnos intercalados en la
  misma sesion).
- **Punto de integracion secundario: `rust-core/src/api_key.rs` y `rust-core/src/cert_vault.rs`.**
  La idea "cada lectura de un secreto verifica permisos, y se comprueba tambien el directorio
  padre" es directamente asimilable: el almacen de secretos de MegaDaemon deberia exponer
  `checked_child()` (ruta dentro del vault) y `check_acl()`, no una lectura desnuda.
  Ganancia: un vault movido de sitio o copiado con permisos laxpidos deja de funcionar
  en silencio, y en su lugar falla ruidosamente.
- **Tercero: `rust-core/src/delegate.rs`.** La afinidad de sesion
  (`record_session_request_with_affinity_update()`, `affinity_provider_from_session()`,
  `MAX_SESSIONS`, `SESSION_IDLE_TTL_MS`) evita que el motor de delegacion cambie de
  proveedor a mitad de una conversacion, lo que rompe la coherencia del contexto (y, en
  proveedores con cache de prompt, el cache de prompt). Concreto: `ProviderAccount` gana
  afinidad y `DelegateEngine` la respeta.
- **Tambien: `rust-core/src/capability.rs` y los gates.** Los scripts de `scripts/` son
  gates de repo que faltan en MegaDaemon: "todo fichero nuevo tiene test", "las dependencias no
  envejecen", "las acciones de CI van fijadas". Como la biblioteca de gates ya vive en
  `crates/gates`, estos seria una segunda familia de gates: los de **higiene del repositorio**,
  ejecutables en CI y en el movil.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `src/session.rs` (`record_session_request_with_affinity_update, affinity_provider_from_session`) -> `rust-core/src/delegate.rs`
- `src/claude_accounts/store.rs` (`check_acl, checked_child, private_read, lock_profile`) -> `rust-core/src/api_key.rs`
- `src/monitor/store.rs` (`MonitorStore, update_token_count`) -> `rust-core/src/agent_digest.rs`
- `scripts/check-tested-tree.py` (`valid_sha, valid_id, matching_run`) -> `crates/gates`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Portabilidad del codigo:** puerto directo a `rust-core/src/delegate.rs`, `rust-core/src/api_key.rs`, `rust-core/src/agent_digest.rs`, `crates/gates`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Riesgo de seguridad propio:** el proxy expone credenciales de usuario en memoria y en disco.
  El repo lo mitiga (`check_acl()`, `private_create()`, `.gitleaks.toml`,
  `auth_token()`, `allowed_hosts()`), pero cualquier adaptacion en MegaDaemon debe
  seguir la regla del proyecto: nada de secretos en el repo ni en logs, y el cockpit fail-closed.
- **Madurez:** 2 estrellas, 6 issues abiertas, `push` del mismo dia. El propio README avisa:
  "espera cambios rompientes antes de la 1.0.0". Tomar ideas, no depender del proyecto.
- **Riesgo de mantenimiento:** el volumen de codigo es grande para lo que hace (447 ficheros,
  con TUI y soporte multi-plataforma, no solo el nucleo). Antes de copiar la idea conviene aislar
  cual es el nucleo.
- **Limites del analisis:** se leyeron el README, el arbol completo y la superficie publica de 22
  ficheros Rust. No se leyeron las implementaciones de `src/agy/acp.rs`, `src/intercept/`,
  ni los scripts de `scripts/` (solo sus nombres), ni los tests. El comportamiento exacto de
  la reserva de sesiones y de los gates de repo es NO VERIFICADO en detalle.
