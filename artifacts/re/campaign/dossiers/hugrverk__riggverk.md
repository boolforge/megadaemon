# hugrverk/riggverk

- URL: https://github.com/hugrverk/riggverk
- License: MIT | Language: Rust (Tauri) + TypeScript/React | Stars: 0 | Last push: 2026-12-03
- Size: 999 files (120 `.rs`, 380 `.md`, 177 `.ts`, 133 `.tsx`, 56 `.py`), 22 MB

## Que es
Panel de control local que instala y mantiene **un único conjunto compartido de reglas, skills, subagentes y entradas MCP** en todos los agentes de código de la máquina: Claude Code, Codex, Google Antigravity y OpenCode (nivel "primario"), más Cursor, GitHub Copilot CLI, Pi, Kilo Code y Grok Build (nivel "best effort"). Cada escritura se **previsualiza antes de ocurrir**, y el estado instalado es del usuario, no de la app. El público es quien usa varios agentes y hasuffixdr de que cada uno tenga sus propias reglas.

## Stack
Tauri 2: `src-tauri/` con las operaciones de sistema de ficheros, validación, backups y comandos; front React+Vite en `src/` (25 componentes: `harness/`, `decisions/`, `overview/`, `run/`). `resources/default-workspace/` es el **workspace canónico empaquetado** (`.agent-workspace/` con `agent-specs/`, `agents/`, `docs/`, `metadata/`, `scripts/`, `skills/`, `templates/`) y es la única fuente para las instalaciones. `scripts/` con 63 piezas (checks, generadores, *contract guards*, verificación de release). `release-notes/` con 35 ficheros, uno por versión. `src/hooks/` con 46 hooks.

## Arquitectura
- `src-tauri/src/setup_transaction.rs` — la transacción de instalación: `PreviousState`, `RollbackAction`, `ApplyStatus`, `TransactionStatus`, `ValidationStatus`, `RollbackStatus`, `ArtifactTransactionManifest`, `PlannedArtifact`, `Overwrite`, `needs_reconciliation`.
- `src-tauri/src/managed_state.rs` — el estado gestionado: `ManagedArtifactRecord`, `ReplacedValue`, `artifact_identity`, `workspace_file_identity`, `write_managed_state_atomic`, `flush_parent_directory`, `drop_case_variants`.
- `src-tauri/src/commands/setup.rs` — la aplicación y la reconciliación: `reconcile_interrupted_setup_transactions`, `newer_completed_writes`, `newer_transaction_blocking_undo`, `restore_previous_managed_state`, `follow_opencode_undo_with_the_record`.
- `src-tauri/src/commands/setup_tests.rs` — las pruebas del preflight: `symlink_preflight_rejects_symlink`, `regular_file_apply_rejects_symlinked_parent`, `regular_file_apply_rejects_dangling_destination_symlink`, `an_overwrite_refuses_a_link_and_anything_that_is_not_a_skill_or_agent_file`, `skill_update_preserves_unknown_sibling_files`.
- `src-tauri/src/light_harness_contract.rs`, `opencode_model_override_contract.rs`, `skill_packs_contract.rs` — un contrato por arnés, verificable.
- `src-tauri/src/commands/skill_import.rs` — importación de skills con vista previa (`SkillImportPreview`, `ImportProvenance`, `UndoImport`, `StagedCandidate`).
- `src/dev/mockBackend.ts` — un backend simulado con escenarios para la UI.

## Las tres mejores ideas
1. **Instalar es una transacción con reversión, no una copia de ficheros.** `setup_transaction.rs` modela `PreviousState`, `RollbackAction`, `ApplyStatus` y `ValidationStatus`, y `commands/setup.rs` reconcilia las transacciones interrumpidas al arrancar (`reconcile_interrupted_setup_transactions`) y hasta se niega a deshacer si hay una escritura más reciente (`newer_transaction_blocking_undo`). La idea: **modificar el entorno de otras herramientas es una operación con estado previo, manifiesto y vuelta atrás**. Dónde vive: `src-tauri/src/setup_transaction.rs` y `src-tauri/src/commands/setup.rs`.
2. **El preflight rechaza symlinks antes de escribir nada.** `commands/setup_tests.rs` (`symlink_preflight_rejects_symlink`, `regular_file_apply_rejects_symlinked_parent`, `regular_file_apply_rejects_dangling_destination_symlink`) y la regla de que una sobrescritura sólo acepta ficheros de skill o de agente. La idea: **la escritura en el home del usuario es la operación más peligrosa del producto, y por eso se pre-para con un preflight estricto**. Dónde vive: `src-tauri/src/commands/setup.rs` + sus tests.
3. **Estado gestionado con identidad de artefacto y escritura atómica con flush del directorio padre.** `managed_state.rs` (`artifact_identity`, `workspace_file_identity`, `write_managed_state_atomic`, `flush_parent_directory`, `ReplacedValue`) registra qué gestiona la app y qué valor había antes, para poder revertir exactamente. La idea: **"lo mío" y "lo del usuario" se distinguen por identidad, no por heurística**, y por eso una actualización nunca pisa lo que el usuario escribió. Dónde vive: `src-tauri/src/managed_state.rs`.

## Qué podría tomar MegaDaemon
- **Instalación transaccional de skills y plugins con reversión.** `rust-core/src/skills.rs` (`descubrir`, `cargar_directorio`, `Skill`) y `rust-core/src/plugin_data.rs` instalan material de agente; hacerlo con manifiesto, estado previo, validación y rollback es un salto de calidad. Concreto: `rust-core/src/skills.rs` + `rust-core/src/plugin_data.rs`.
- **Estado gestionado con identidad de artefacto.** MegaDaemon escribe en el estado del usuario (`state_dir.rs`, `sync.rs`, `dict_sync.rs`): saber qué es suyo y qué es del usuario es lo que permite actualizar sin pisar. Concreto: `rust-core/src/state_dir.rs`.
- **Preflight que rehúsa symlinks.** MegaDaemon ya trabaja con rooting y ocultación (`root_hide.rs`, `root_occlusion.rs`, `magisk_module.rs`) y con el PATH del móvil (`movil/`); escribir siguiendo un symlink hacia un destino inesperado es un fallo grave. Concreto: `crates/gates/src/higiene.rs` + `rust-core/src/util_fs.rs`.
- **Un contrato verificable por arnés.** `light_harness_contract.rs` (`rules_of`, `artifact_of`, `surface_of`) es un contrato ejecutable de "qué artefacto va a qué superficie en cada arnés". MegaDaemon integra muchos arneses (`agent_adapters.rs`, `protocol_acp/`, `hooks_bridge.rs`); un contrato así detectaría derivaciones cuando un arnés cambia. Concreto: `rust-core/src/agent_adapters.rs`.
- **Mock backend para la UI.** Concreto: `rust-core/src/webui.rs`.


**Puerto directo:** `src-tauri/src/setup_transaction.rs` (`PreviousState`, `RollbackAction`, `ArtifactTransactionManifest`, `PlannedArtifact`, `needs_reconciliation`) -> `rust-core/src/skills.rs` (instalar skills y agentes como transacción con reversión).

**Puerto directo:** `src-tauri/src/managed_state.rs` (`ManagedArtifactRecord`, `ReplacedValue`, `artifact_identity`, `write_managed_state_atomic`, `flush_parent_directory`) -> `rust-core/src/state_dir.rs` (estado gestionado con identidad de artefacto).

**Puerto directo:** `src-tauri/src/commands/setup.rs` (`reconcile_interrupted_setup_transactions`, `restore_previous_managed_state`, `newer_transaction_blocking_undo`) -> `rust-core/src/hooks_bridge.rs` (reconciliación y deshacer que se niega a pisar una escritura más nueva).

**Puerto directo:** `src-tauri/src/commands/skill_import.rs` (`SkillImportPreview`, `StagedCandidate`, `UndoImport`) -> `rust-core/src/plugin_data.rs` (importación de skills con vista previa y deshacer).

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`). El repo trae además un `NOTICE.md` que hay que conservar en la atribución.
- **Producto de 0 estrellas y un día de vida**: no hay_users que validen las ideas; el repo es muy recente (push de hoy) y su documentación es enorme (380 `.md`) frente al código (120 `.rs`).
- **Riesgo de pisar el entorno del usuario**: la app escribe en `~/.claude`, `~/.codex`, `~/.config/opencode`… y en el workspace del usuario. En MegaDaemon, donde ya se tocan hooks de otros agentes (`hooks_bridge.rs`), la exigencia de transaccionalidad y preflight es **obligatoria**, no opcional.
- **Varios niveles de soporte entre arneses**: la app lo declara ("primary" vs "best effort"), lo cual es honesto, pero en la práctica significa que "funciona" depende de la versión del arnés.
- **Multi-plataforma con mucho front**: la parte interesante (transacciones, estado gestionado) es Rust; el resto es una app con muchas pantallas. No trasplantar la UI.
