# BAKUMAN-0704/codex-swicth

- URL: https://github.com/BAKUMAN-0704/codex-swicth
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-25T06:00:32Z
- Size: 21 files

## Que es
codex-switch: TUI de un solo fichero que conmuta entre el login de ChatGPT y una API key / proveedor de terceros dentro de Codex, **manteniendo visible el historial de conversaciones** después del cambio. El README explica en detalle por qué el historial "desaparece" y por qué la solución ingenieril no es trivial.

## Stack
Rust puro en 21 ficheros: `src/main.rs`, `src/tui.rs`, `src/ui.rs`, `src/switch.rs`, `src/history.rs`, `src/auth.rs`, `src/backup.rs`, `src/config_edit.rs`, `src/profile.rs`, `src/paths.rs`, `src/console_font.rs`, `src/font.rs`. TUI propia con render de caja (el README muestra el layout). `scripts/build-release.sh` para releases.

## Arquitectura
- `src/history.rs`: la migración de historial (el corazón del proyecto).
- `src/switch.rs`: la conmutación de perfil; `src/config_edit.rs`: la edición de `config.toml`.
- `src/backup.rs`: backups manuales; `src/profile.rs`: el modelo de perfil; `src/tui.rs`/`ui.rs`: la interfaz.

## Las tres mejores ideas
1. **El historial de Codex está repartido en tres sitios, y hay que mover los tres.** El README da la tabla exacta: (a) `sessions/**/rollout-*.jsonl`, primera línea `session_meta.model_provider` — la marca del propio cuerpo de la conversación; (b) `state_*.sqlite` → `threads.model_provider` — "la verdadera fuente de datos de la lista de sesiones"; (c) `thread_history_*.sqlite` → `thread_turns.rollout_byte_offset` — el offset en bytes de cada turno dentro del fichero. Por qué es buena idea: la mayoría de scripts online sólo cambian (a), y en versiones nuevas no basta. DÓNDE: `src/history.rs`.
2. **Al cambiar la marca hay que reescalar los offsets por la diferencia real de bytes.** El README: cambiar la primera línea cambia la longitud del fichero ("`relay` → `openai` es 1 byte más"), así que "todos los offsets posteriores se desplazan y el historial se lee como basura china". La herramienta "reescribe la primera línea **desplazando los offsets exactamente según la diferencia real de bytes**, de modo que cambiar repetidamente no acumula error". Por qué es buena: es la parte no trivial del problema, y el requisito de idempotencia (cambiar N veces no degrada) es exactamente lo que hay que exigirle a cualquier migración de este tipo. DÓNDE: `src/history.rs`.
3. **Previsualizar cada escritura y tener un comando de verificación y otro de backup.** La TUI muestra, antes de aplicar, "la lista de cada elemento que se va a escribir"; teclas `v` = "validar si los offsets de sesión siguen alineados" y `b` = "backup manual". Por qué es buena: una migración destructiva sobre ficheros de terceros necesita (a) un plan visible, (b) un verificador independiente, (c) un backup explícito. DÓNDE: `src/tui.rs`, `src/switch.rs`, `src/backup.rs`.

## Qué podría tomar MegaDaemon
- **Migración de sesiones con verificación de integridad**: MegaDaemon guarda sus sesiones en `rust-core/src/acp_sesion_store.rs`. Si alguna vez hay que migrarlas a otro formato o a otro proveedor, el patrón "plan visible + backup + verificador + migración idempotente" (repetirla no debe degradar nada) es el que hay que aplicar, con un `verify` comparable al `v` de esta TUI.
- **Verificador de offsets/integridad como gate**: un gate que compruebe que el store de sesiones es coherente (índices y punteros) antes de cualquier operación destructiva, en lugar de asumirlo. Encaja con `rust-core/src/gates.rs`.
- **Previsualización obligatoria de toda escritura fuera del daemon**: la UI de MegaDaemon (Web UI y móvil) debería listar cada fichero que va a tocar y pedir confirmación explícita antes de escribir, tal como muestra esta TUI antes de aplicar el switch.

- **Puerto directo:** `src/history.rs` (`rewrite_first_line / rewrite_head`) -> `rust-core/src/acp_sesion_store.rs`.
- **Puerto directo:** `src/history.rs` (`verify / rollback / Manifest`) -> `rust-core/src/backup_plan.rs`.
- **Puerto directo:** `src/switch.rs` (`preview / plan_messages / guard_processes / migrate_history`) -> `rust-core/src/gates.rs`.
- **Puerto directo:** `src/backup.rs` (`BackupInfo::create / restore / prune`) -> `rust-core/src/backup_engine.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Depende del formato interno de Codex** (que no es público): cualquier cambio upstream rompe la migración. En MegaDaemon esto no aplica a su propio store, pero sí a cualquier lectura de sesiones de terceros (`antigravity_sessions.rs`).
- **TUI con fuente embebida** (`font.rs`, `console_font.rs`): mucho trabajo para poco en un daemon de servidor; no es transferible a la GUI de MegaDaemon.
- **21 ficheros, 0 estrellas**: la idea es buena y está bien argumentada en el README, pero la implementación no ha sido auditada aquí.
