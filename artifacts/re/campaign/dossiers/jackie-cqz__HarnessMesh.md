# jackie-cqz/HarnessMesh

- URL: https://github.com/jackie-cqz/HarnessMesh
- License: Apache-2.0 | Language: Rust | Stars: 4 | Last push: 2026-12-03
- Size: 418 files (168 `.rs`, 32 `.sql`, 41 `.md`), 13,5 MB

## Que es
Malla de agentes: conecta agentes de código que corren en **computadoras propias** (Mac, Linux, Windows) y les permite finden unos a otros por MCP, delegarse trabajo, retomar sesiones existentes y recuperar el resultado original. La máquina que recibe ejecuta el agente por ACP (Agent Client Protocol). El panel local gestiona conexiones, aprobaciones y progreso. El propio README se declara "temprano y experimental (0.0.x)". El público es el desarrollador con varios equipos y varios agentes que quiere coordinar sin un servicio cloud.

## Stack
Rust en 9 crates: `hmesh-core` (modelo), `hmesh-store` (SQLite con 31 migraciones), `hmesh-security`, `hmesh-transport`, `hmesh-adapters`, `hmesh-runtime`, `hmesh-daemon`, `hmesh-cli`, `hmesh-mcp`. `axum`/`hyper`, `rusqlite`, `rustls`+`rcgen` (TLS propio), `mdns-sd` (descubrimiento en LAN), `spake2`+`subtle`+`ring` (pareo con código verificable, criptografía con comprobación de tiempo constante), `x509-parser`, `rcgen` para certificados. `[workspace.lints.clippy] unwrap_used = "warn"`. Todas las dependencias fijadas con `=` (build reproducible).

## Arquitectura
- `crates/hmesh-core/` — el modelo: `TaskStatus` con `is_terminal`/`can_transition_to`, `MeshError`/`ErrorCode`, `AgentAccess`, `InputPatch`, `Progress`.
- `crates/hmesh-store/` — persistencia: `sessions`, `projects`, `task_approvals`, `write_grants`, `workspace_leases`, `execution_ledger`, `outbound_input_reviews`, `native_delegation`, `agent_inventory`, `reliability`, `restore_review`. 31 migraciones versionadas.
- `crates/hmesh-transport/` — el cable: `relay.rs` (`Doorway`, `Place`, `Limits`, `Rate`, `admit`) y `client.rs` (`RouteMemory`, `last_good`, `last_failure`, `Finder`).
- `crates/hmesh-daemon/` — el demonio: `pairing`, `passcode`, `nearby`, `discovery`, `native_delegation`, `sessions`, `progress`, `services`, `relay`, `artifact_delivery`, `capabilities`.
- `crates/hmesh-mcp/` — la superficie MCP: `ListAgents`, `SendMessage`, `WaitSession`, `GetSession`, `CancelSession`, `ReadArtifacts`, `ReportProgress`, `VerifyRequest`, `TestRecipes`, `Backend`/`OwnerBackend`/`BoundContext`.
- `crates/hmesh-runtime/` — los servicios de agente (Claude Code, Pi, DeepSeek Harness) y la instalación de binarios (`agent_install.rs`).
- `docs/` — `adr/` (4 decisiones de arquitectura), `proposals/` (9 propuestas), `evidence/` (32 evidences). `scripts/acceptance/` con fixtures.

## Las tres mejores ideas
1. **La autoridad de delegación es un *binding* con generación, y se revoca sin borrar la historia.** `native_delegation.rs` modela `generation`, `parse_binding`, `binding`, `change_scope`, `change_receiver`, `revoke_receiver_in`, `receiver_allowed_in`, `require_receiver_in`, `detached_receiver`, `ManagedTurn` y `can_inherit_in`. La idea: un receptor "desligado" **pierde autoridad hacia adelante**, pero el dueño conserva los recibos antiguos para auditar; y una generación evita que una revocación y un permiso se pisen. Dónde vive: `crates/hmesh-store/src/native_delegation.rs` y `crates/hmesh-daemon/src/native_delegation.rs`.
2. **El pareo exige una comprobación humana en dos pasos, con códigos cortos.** Un código de seis caracteres, un *check code* que hay que teclear en el otro equipo y un passcode de 6 dígitos para LAN cercana (descubrimiento con mDNS). La idea: la identidad de un par se verifica con algo que una persona puede comparar, no con un secreto largo. Dónde vive: `crates/hmesh-daemon/src/pairing.rs`, `passcode.rs`, `nearby.rs`.
3. **El backup se valida a sí mismo y se niega a hacer trampas.** `crates/hmesh-cli/src/maintenance.rs` tiene `backup_refuses_live_lock_existing_destination_and_tampered_files`, `backup_captures_external_policy_but_never_copies_external_harness_files` y `upgrade_check_rejects_changed_binary_wrong_cpu_and_traversal`. La idea: un proceso de copia/actualización declara explícitamente qué rechaza (ficheros manipulados, binario cambiado, rutas con traversada) y lo demuestra con tests. Dónde vive: `crates/hmesh-cli/src/maintenance.rs`.

## Qué podría tomar MegaDaemon
- **Bindings con generación para el motor de delegación.** `rust-core/src/subagentes.rs` (`Subagente`, `EstadoSubagente`, `Turno`, `EventoSubagente`) y `rust-core/src/delegate.rs` (`DelegationTask`, `AccountStats`) conceden autoridad a un subagente. Adoptar la noción de "binding con generación" permitiría revocar a un subagente sin perder su historial ni invalidar en cascada los turnos ya aceptados. Concreto: `rust-core/src/subagentes.rs` + `rust-core/src/coordination.rs`.
- **Memoria de rutas para el enjambre.** `crates/hmesh-transport/src/client.rs` (`RouteMemory` con `last_good`/`last_failure` persistidos) es un patrón pequeño y útil: cuando un nodo del enjambre falla, se recuerda la última ruta que funcionó. MegaDaemon tiene `rust-core/src/mesh.rs` y `peers.rs`. Concreto: `rust-core/src/mesh.rs`.
- **Relay con límites explícitos de tamaño y tasa.** `crates/hmesh-transport/src/relay.rs` (`Limits`, `Rate`, `admit`, `Line`, `parse`) acota lo que un par puede empujar. Concreto: `rust-core/src/service_bus.rs` y `rust-core/src/cola_mensajes.rs`.
- **La evidencia como artefacto de primera clase.** `docs/evidence/` con 32 piezas, `docs/adr/` y `docs/proposals/` No es documentación decorativa: es el rastro de por qué el sistema es como es. MegaDaemon ya escribe comentarios con evidencia medida en `crates/gates/src/`; el equivalente estructural es un directorio de evidencias por cambio. Concreto: `docs/` del repo + `rust-core/src/devlog.rs`.
- **El panel de aprobaciones como API de primera clase.** `crates/hmesh-mcp/src/lib.rs` (`TaskApproval`, `OwnerBackend`, `BoundContext`) separa "quién pide" de "quién autoriza". Concreto: `rust-core/src/mcp_server.rs` y `rust-core/src/webui.rs`.


**Puerto directo:** `crates/hmesh-store/src/native_delegation.rs` (`generation`, `bind_in`, `revoke_receiver_in`, `require_receiver_in`) -> `rust-core/src/subagentes.rs` (autoridad de delegación como binding con generación).

**Puerto directo:** `crates/hmesh-transport/src/client.rs` (`RouteMemory`, `last_good`, `last_failure`, `remember`) -> `rust-core/src/mesh.rs` (memoria de rutas del enjambre).

**Puerto directo:** `crates/hmesh-transport/src/relay.rs` (`Limits`, `Line`, `read_line`, `parse`) -> `rust-core/src/service_bus.rs` (relay con límites explícitos de tamaño y tasa).

**Puerto directo:** `crates/hmesh-mcp/src/lib.rs` (`ListAgents`, `SendMessage`, `WaitSession`, `CancelSession`) -> `rust-core/src/mcp_server.rs` (el MCP de MegaDaemon expone elenjambre de agentes).

## Riesgos
- **Licencia Apache-2.0** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`) y su cláusula de patentes. El crate `hmesh-security` y el pareo se sustituyen por `rust-core/src/service_identity.rs`.
- **Estado 0.0.x, 4 estrellas, sin issues**: el README lo dice ("early and experimental"), probado en Mac reales y sólo parcialmente en Linux/Windows. Tomar decisiones de diseño de aquí es arriesgado; lo aprovechable son los patrones (binding con generación, pareo con verificación humana, backup que se autoverifica).
- **Superficie de red y de seguridad**: emparejar máquinas, emitir tokens, relays y approvals. En MegaDaemon, exponer esto en red exigiría `rust-core/src/service_identity.rs` y `secretos.rs`; el modelo de "sólo computers you own" es una condición de seguridad, no un detalle de configuración.
- **Cero README de arquitectura en la raíz**: la documentación está en `docs/` y hay que leerla aparte (22 ficheros); el trabajo de comprehension es mayor del que sugiere el tamaño del repo.
- **Duplicación conceptual**: MegaDaemon ya tiene `mesh.rs`, `coordination.rs`, `subagentes.rs`, `service_bus.rs` y `mcp_server.rs`. Adoptar ideas aquí es **fusionar**, no añadir un segundo sistema de malla.
