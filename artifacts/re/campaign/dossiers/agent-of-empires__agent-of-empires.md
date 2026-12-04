# agent-of-empires/agent-of-empires

- URL: https://github.com/agent-of-empires/agent-of-empires
- License: MIT | Language: Rust (+ TypeScript/React) | Stars: 5287 | Last push: 2026-12-03
- Size: 2708 files (950 `.rs`, 751 `.ts`, 582 `.tsx`), 121 MB

## Que es
Orquestador de agentes de código: ejecuta y coordina varios agentes (Claude Code, OpenCode, Codex CLI, Gemini CLI, Mistral Vibe, Copilot CLI, Factory Droid, Pi) cada uno en su sesión persistente, opcionalmente en su propia rama de git y en su contenedor, y los conduce desde una TUI o desde el navegador (también desde el móvil). El mensaje comercial es "tu propia fábrica de software": corre en local, maneja los CLI que ya usas, no pide cuenta ni servicio alojado. Es el proyecto más grande y popular de esta tanda.

## Stack
Rust para el núcleo (`src/`), TUI con `ratatui` + `crossterm`, servidor web con front React/TS. Dependencias notables: `vt100` + `vte` (emulador de terminal en proceso), `pulldown-cmark` (markdown), `nucleo-matcher` (fuzzy), `jiff` (zonas horarias con base embebida), `shell-words` (parseo de argv), `indexmap`, `notify` (vigilancia de ficheros), `ts-rs`/`serde-saphyr` (config tipada). Crates propios: `aoe-settings-derive` (fuente única de la configuración), `aoe-plugin-api` (manifiestos y capacidades), `aoe-daemon-client`, `aoe-featured-pins`. Instalación por Homebrew, Nix, script o build; necesita tmux; Docker opcional.

## Arquitectura
- `src/tmux/` — la capa de sesiones: `session.rs` (`Session`, `OwnerClaim`, `next_owner_heartbeat`, `capture_pane_in_session`, `PaneCursor`, `merge_cursor_probes`), `vt.rs` (emulador VT en proceso), `osc8.rs` (hipervínculos OSC 8), `status_rules.rs`, `tool_retirement.rs`, y el aislamiento por socket (`build_isolation_socket`).
- `src/session/` — configuración, instancia y ciclo de vida: `config/mod.rs` (`Config`, `AgentRuntimeConfig`, `AcpConfig`, `LoggingConfig`), `config/container_config.rs` (credenciales plegadas), `storage.rs` (escritura atómica), `deletion.rs` (purga transaccional).
- `src/server/` — la API y el servicio de sesiones: `session_service.rs` (idempotencia, admisión de turnos), `api/sessions/lifecycle.rs` (archivar, papelera, reservas), `api/acp/view.rs` (cambio de vista estructurada ↔ terminal).
- `acp-worker/` — adaptadores ACP: `claude-agent-acp/`, `codex-acp/`, `pi-acp/`, más `aoe-agent/` y `test-shim/`.
- `src/acp/supervisor/launch.rs` — el supervisor: `reserve_spawn`, `warmup_guard`, `blames_adapter_binary`, `neutral_boot_fallback`, `await_resume_to_completion`.
- `src/tui/` — la interfaz: `home/render.rs`, `home/input.rs`, `app.rs`, con vista estructurada del transcript y vista terminal en vivo.

## Las tres mejores ideas
1. **Emulador de terminal en proceso en vez de rascar el panel.** En vez de pedir instantáneas con `capture-pane` y parsearlas, el binario **mantiene su propia rejilla**: `vt.rs` (`new_parser`, `feed`, `flush`, `SyncState`, `Osc52State`, `begin_hold`/`end_hold`) consume el flujo de bytes del pane y produce una vista con cursor, color y enlaces (con `vte` como parser paralelo para OSC 8). La consecuencia: el "live preview" del TUI es fluido y correcto, y no depende de parsear texto con expresiones regulares. Dónde vive: `src/tmux/vt.rs`, `src/tmux/osc8.rs`.
2. **Reservas con dueño para operaciones destructivas.** Borrar, archivar o reiniciar una sesión no se ejecuta directamente: se **reserva** (`reserve`, `PurgeTransaction`, `TrashReservationRetirement`, `ArchiveReservationRelease`) y sólo la libera quien la posee; si el proceso muere, la reconciliación de arranque (`recover_interrupted`, `startup_reconcile_keeps_worktree_after_failed_trash_teardown`) devuelve la operación a un estado coherente en vez de dejarla a medias. Dónde vive: `src/session/deletion.rs`, `src/server/api/sessions/lifecycle.rs`, `src/server/session_service.rs` (`ClaimOutcome`, `IdempotencyConflict`).
3. **Credenciales "plegadas" en el contenedor: una sola copia y los paths reescritos.** Al montar credenciales en un contenedor, el sistema decide si sobrescribe, pliega duplicados (`CredentialFold`, `shadowed_copy_is_folded`, `place_shadowed_credential_mountpoints`) y reescribe los paths que las credenciales llevan dentro de plugins y values (`rewrite_claude_plugin_paths`, `rewrite_plugin_value_paths`). La idea: la credencial existe en un único sitio y todo lo que la referencia se ajusta a ella, en vez de duplicarla y dejarla obsoleta. Dónde vive: `src/session/config/container_config.rs`.

## Qué podría tomar MegaDaemon
- **Reservas con dueño para subagentes y sesiones ACP.** `rust-core/src/subagentes.rs` (`Subagente`, `EstadoSubagente`, `Turno`, `EventoSubagente`) y `rust-core/src/acp_sesion_store.rs` guardan estado, pero no tienen un concepto de "reserva" con token de generación. Adoptarlo permitiría que, tras un crash, otro proceso (o el supervisor) retome la sesión del subagente sin duplicar trabajo. Concreto: `rust-core/src/subagentes.rs` + `rust-core/src/coordination.rs`.
- **Credenciales plegadas, no duplicadas.** `rust-core/src/credenciales.rs`, `api_key.rs`, `cert_vault.rs` y el puente de Antigravity (`rust-core/src/antigravity_env.rs`, `antigravity_sessions.rs`) mueven secretos entre host, móvil y sandbox: la regla "una sola copia, el resto son referencias que se reescriben" es exactamente lo que evita que una credencial quede obsoleta en un sitio. Concreto: `rust-core/src/credenciales.rs` + `rust-core/src/sandbox_linux.rs`.
- **Escrituras atómicas que no siguen symlinks.** `src/session/storage.rs` (`replace_file_no_follow`, `resolve_symlink_chain`, `split_no_follow_rel`, `read_recovery_bytes`, `quarantine_recovery_bytes`, `restrict_to_owner`) es un patrón de persistencia local muy superior al "escribir y ya". MegaDaemon tiene `rust-core/src/state_dir.rs`, `snapshot.rs` y `store_manager.rs`: adoptar "no seguir symlinks + recuperar bytes corruptos en cuarentena" cierra una clase de fallos. Concreto: `rust-core/src/state_dir.rs`.
- **Un emulador de terminal para el móvil.** El cockpit de MegaDaemon ya muestra salida de sesiones (`rust-core/src/webui.rs`, `web/`): tener una rejilla VT en el propio daemon (en vez de markdown) permitiría previsualizar sin parsear a mitad. Concreto: `rust-core/src/webui.rs`.


**Puerto directo:** `src/tmux/vt.rs` (`new_parser`, `feed`, `flush`, `SyncState`) -> `rust-core/src/webui.rs` (emulador de terminal en proceso para la vista en vivo, sin rascar instantáneas).

**Puerto directo:** `src/session/deletion.rs` (`PurgeTransaction`, `CommittedPurge`, `CompletionGate`, `reserve`) -> `rust-core/src/subagentes.rs` (operaciones destructivas con reserva y dueño).

**Puerto directo:** `src/session/config/container_config.rs` (`CredentialFold`, `place_shadowed_credential_mountpoints`, `rewrite_claude_plugin_paths`) -> `rust-core/src/credenciales.rs` (credenciales plegadas: una sola copia y paths reescritos).

**Puerto directo:** `src/session/storage.rs` (`replace_file_no_follow`, `resolve_symlink_chain`, `read_recovery_bytes`) -> `rust-core/src/state_dir.rs` (escritura atómica que no sigue symlinks y recupera bytes corruptos).

**Ya está en código:** `rust-core/src/borrado_transaccional.rs` (commit `ed5cc41`), 6 tests propios en verde (crate aislado); destino `rust-core/src/subagentes.rs`. Borrado transaccional: la fila se reserva con una generacion y al confirmar vuelve a comprobarse; si se restauro o cambio, no se borra y se suelta la reserva.

**Ya está en código:** `rust-core/src/borrado_transaccional.rs` (commit `ed5cc41`), 6 tests propios en verde (crate aislado); destino `rust-core/src/subagentes.rs`. borrado transaccional con puerta de finalizacion y reserva por generacion

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`). La dependencia de tmux es sustituible por `rust-core/src/persistent_shell.rs`.
- **Escala y complejidad**: 2.708 ficheros, 436 issues abiertas, TUI + web + daemon + adaptadores ACP + contenedores. Adoptar "todo" es imposible; hay que elegir tres o cuatro ideas y construir su equivalente al tamaño de MegaDaemon.
- **Riesgo de seguridad de las credenciales plegadas**: reescribir paths de credenciales dentro de plugins es un punto donde un error expone un secreto en otro sitio. En MegaDaemon eso exige el mismo cuidado que `crates/gates/src/higiene.rs` (`buscar_secretos`).
- **Dependencia de tmux**: el modelo de "sesión persistente" se apoya en tmux; MegaDaemon usa `persistent_shell.rs` con otro enfoque (shell persistente propio). La idea es transferible, la implementación no.
- **Madurez y ritmo**: repo con muchísima actividad (push hace horas) y 436 issues: hay que evitar tomar decisiones de diseño de un sistema que cambia cada semana. Priorizar las ideas estructurales (reservas, credenciales, escritura atómica) y descartar las de interfaz.
