# Puertos ya aplicados (codigo dentro de MegaDaemon)

Registro de los puertos de la campana que ya estan **trasplantados, adaptados y testados** en el repo. Un puerto entra aqui cuando: (1) el codigo esta en `rust-core/src/` (o `crates/`), (2) tiene su test, y (3) hay un commit con SHA.

Cada agente anade su fila. El estado del repo es lo que manda: si un commit se revierte o se rehace, se actualiza la fila.

## Tabla de puertos aplicados

| Fecha | Repo upstream | Fichero upstream (simbolo) | Modulo destino | Commit | Test | Mecanica |
|---|---|---|---|---|---|---|
| 2026-12-04 | mateusz-szczyrzyca/team-agents | `crates/agent-core/src/plan/judge.rs` (`JudgementState`, `steps_to_judge`, `check_run`, `refuse_command`) | `rust-core/src/juzgo_pasos.rs` (nuevo) + `pub mod` en `rust-core/src/lib.rs` | `65539fe` | 15 tests en verde (crate aislado) | copia + atribucion (MIT) |
| 2026-12-04 | sbharga/rsc | `src/research/gaps.rs` (parseo de la ronda de huecos + reparto del presupuesto de entrada) | `rust-core/src/agent_gaps.rs` (nuevo; destino `agent_mejora.rs`) | `182d837` | 6 tests (crate aislado) | por confirmar licencia del upstream |
| 2026-12-04 | reseller-rs/reseller | `src/billing.rs` (credito en lotes, primero el que caduca; lo que no alcanza es deuda) | `rust-core/src/credit_lots.rs` (nuevo; destino `delegate.rs`) | `182d837` | 8 tests (crate aislado) | por confirmar licencia del upstream |
| 2026-12-04 | MarsLuay/chatgpt-queue-optimizer | `rust/queue_schema.rs` (contrato del esquema durable y plan de restauracion) | `rust-core/src/durable_schema.rs` (nuevo; destino `task_scheduler.rs`) | `182d837` | 6 tests (crate aislado) | por confirmar licencia del upstream |
| 2026-12-04 | codewhale-hq/Codewhale | `crates/engine/src/route_budget.rs` (techo de salida con procedencia; la ausencia en el catalogo no es permiso) | `rust-core/src/output_ceiling.rs` (nuevo; destino `delegate.rs`) | `182d837` | 6 tests (crate aislado) | por confirmar licencia del upstream |
| 2026-12-04 | XRSec/Aura | `src-tauri/src/security.rs` (`validate_shell_policy`, `has_restricted_shell_syntax`) | `rust-core/src/shell_policy.rs` (nuevo) + `pub mod` en `rust-core/src/lib.rs` | `b4452e4` | 8 tests en verde (crate aislado) + mutation check | reimplementacion (sin LICENSE en la raiz) |
| 2026-12-04 | roviix/nexus | `crates/nexus-gateway/src/provider/wire.rs` (dialect_of`, `is_passthrough`, `sanitize_anthropic_thinking_blocks) | `rust-core/src/dialecto_proveedor.rs` (nuevo; destino `llm_gateway.rs`) | `ed5cc41` | 8 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | roviix/nexus | `crates/nexus-accounts/src/usage.rs` (AccountUsage`, `PlanRegime`, `plan_regime`, `includes_third_party_models) | `rust-core/src/regimen_cuenta.rs` (nuevo; destino `quota_guard.rs`) | `ed5cc41` | 7 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | vstaln/gray-codex-sub | `src/session.rs` (Claim`, `take`, `give_back`, `ParkedCall`) | `rust-core/src/sesiones_aparcadas.rs` (nuevo; destino `subagentes.rs`) | `ed5cc41` | 6 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | agent-of-empires/agent-of-empires | `src/session/deletion.rs` (PurgeTransaction`, `CommittedPurge`, `CompletionGate`, `reserve`) | `rust-core/src/borrado_transaccional.rs` (nuevo; destino `subagentes.rs`) | `ed5cc41` | 6 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | dhkts1/tcr | `src/proxy/mod.rs` (is_request_scoped_429`, `max_attempts_for`, `jittered_quota_hold`, `classify_transient_429`) | `rust-core/src/cuota_reintento.rs` (nuevo; destino `delegate.rs`) | `ed5cc41` | 6 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | nosliwhtes/ozark-wayfinder-mcp | `src/tools.rs` (open_passage`, `digest_of`, `references`) | `rust-core/src/citas_digest.rs` (nuevo; destino `agent_mejora.rs`) | `ed5cc41` | 8 tests (crate aislado) | reimplementacion (sin LICENSE en la raiz) |
| 2026-12-04 | Rubilax84/codeglance | `src/hook/read_guard.rs` (ReadGuard`, `refusal`, `refusal_output`, `whole_reads`) | `rust-core/src/lectura_guardada.rs` (nuevo; destino `hooks_bridge.rs`) | `ed5cc41` | 11 tests (crate aislado) | copia + atribucion |

## Que se trasplanto en el puerto 65539fe

- Origen: `crates/agent-core/src/plan/judge.rs` (149 lineas, MIT) -> `rust-core/src/juzgo_pasos.rs` (391 lineas con tests).
- Se conserva: los tres veredictos (`Confirmado` / `Declarado` / `Discrepancia`), la seleccion de pasos a juzgar (nuevo, no terminado antes, sin veredicto, discrepancia previa o contenido cambiado) y la comparacion de comando rechazado **por palabras completas** (`git push` rechaza `git push --force` pero no `git pushx`).
- Se adapta: el upstream ata su logica a los tipos `Plan`/`Step`/`ItemId`/`Check` de su repo; aqui se define el trait `Paso` (`id`, `estado`, `huella`, `chequeo`) para que lo alimente cualquier plan de MegaDaemon (delegacion, tareas, skills). Los nombres y los comentarios van en castellano, como el resto de `rust-core/src/`.
- Se anade lo que MegaDaemon necesita y el upstream no tenia: `ejecucion_chequeo` decide que se hace con la comprobacion (en linea / rechazada / desactivada / ejecutar con limite), que es exactamente lo que el motor de delegacion (`delegate.rs`) necesita para no inflar la EWMA de calidad con pasos nunca comprobados.
- Validacion: `rustfmt --edition 2021 --check` limpio y 15/15 tests en verde en crate aislado (`/workspace/.iso-juzgo`, `flock /workspace/.cargo.lock`, `cargo test --offline --lib`). **El crate real `rust-core` no se ha compilado aqui**: el nodo tiene 2 CPU y 3 GB sin swap y compilarlo tumba el nodo por OOM; lo tiene que compilar el root.

## Reglas para anadir una fila

- Rutas exactas: `git add <fichero>` y `git commit -- <rutas exactas>`. Nada de `git add -A`.
- Modulo nuevo => el `pub mod` y el fichero van en el **mismo commit**, o el crate no compila para nadie.
- Si `lib.rs` lo estan editando otros agentes, stages **solo tu linea** sobre la version de HEAD (`git show HEAD:rust-core/src/lib.rs` + parche + `git hash-object` + `git update-index --cacheinfo`) y comprueba `git diff --cached --name-only` antes de commitear.
- Si el modulo destino es compartido, mete la pieza en un **modulo nuevo propio** y conectalo desde el compartido: no edites a lo bruto el fichero de otro.
- Test obligatorio: uno que falle antes del puerto y pase despues.

## Que se trasplanto en los puertos ed5cc41 (tanda 3)

Siete puertos de la tanda 3 que ya son codigo dentro de MegaDaemon. Criterio: el fichero upstream se lee, el simbolo se verifica en el, y la pieza se escribe como modulo NUEVO propio (no se edita ningun modulo compartido), con sus tests.
- **Origen**: 7 ficheros upstream, descargados y leidos; el simbolo citado se compruebo en el fichero ANTES de escribir una linea.
- **Destino**: 7 modulos NUEVOS en `rust-core/src/`; los modulos compartidos (`llm_gateway.rs`, `subagentes.rs`, `quota_guard.rs`, `delegate.rs`, `agent_mejora.rs`, `hooks_bridge.rs`) NO se tocan: el `pub mod` va en `lib.rs` en el mismo commit `ed5cc41`.
- **Adaptacion**: nombres y doc comments en castellano, sin panics, con `#[cfg(test)]` y tests propios; `rustfmt --edition 2021 --check` limpio y `cargo clippy` sin avisos.
- **Validacion**: **52/52 tests en verde** en crate aislado (`/workspace/t3_scratch/aisla`, `flock /tmp/cargo.lock`, `cargo test --offline --lib`). El crate real `rust-core` NO se ha compilado en el nodo (2 CPU / 3 GB sin swap: compilarlo tumba el nodo por OOM); lo tiene que compilar el root.

| repo upstream | fichero upstream (simbolo) | modulo nuevo | destino | tests |
|---|---|---|---|---|
| 2026-12-04 | roviix/nexus | `crates/nexus-gateway/src/provider/wire.rs` (dialect_of`, `is_passthrough`, `sanitize_anthropic_thinking_blocks) | `rust-core/src/dialecto_proveedor.rs` (nuevo; destino `llm_gateway.rs`) | `ed5cc41` | 8 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | roviix/nexus | `crates/nexus-accounts/src/usage.rs` (AccountUsage`, `PlanRegime`, `plan_regime`, `includes_third_party_models) | `rust-core/src/regimen_cuenta.rs` (nuevo; destino `quota_guard.rs`) | `ed5cc41` | 7 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | vstaln/gray-codex-sub | `src/session.rs` (Claim`, `take`, `give_back`, `ParkedCall`) | `rust-core/src/sesiones_aparcadas.rs` (nuevo; destino `subagentes.rs`) | `ed5cc41` | 6 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | agent-of-empires/agent-of-empires | `src/session/deletion.rs` (PurgeTransaction`, `CommittedPurge`, `CompletionGate`, `reserve`) | `rust-core/src/borrado_transaccional.rs` (nuevo; destino `subagentes.rs`) | `ed5cc41` | 6 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | dhkts1/tcr | `src/proxy/mod.rs` (is_request_scoped_429`, `max_attempts_for`, `jittered_quota_hold`, `classify_transient_429`) | `rust-core/src/cuota_reintento.rs` (nuevo; destino `delegate.rs`) | `ed5cc41` | 6 tests (crate aislado) | copia + atribucion |
| 2026-12-04 | nosliwhtes/ozark-wayfinder-mcp | `src/tools.rs` (open_passage`, `digest_of`, `references`) | `rust-core/src/citas_digest.rs` (nuevo; destino `agent_mejora.rs`) | `ed5cc41` | 8 tests (crate aislado) | reimplementacion (sin LICENSE en la raiz) |
| 2026-12-04 | Rubilax84/codeglance | `src/hook/read_guard.rs` (ReadGuard`, `refusal`, `refusal_output`, `whole_reads`) | `rust-core/src/lectura_guardada.rs` (nuevo; destino `hooks_bridge.rs`) | `ed5cc41` | 11 tests (crate aislado) | copia + atribucion |
