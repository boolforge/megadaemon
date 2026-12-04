# miuuyy/Octopus-SI-OS

- URL: https://github.com/miuuyy/Octopus-SI-OS
- License: MIT | Language: Rust | Stars: 962 | Last push: 2026-12-03
- Size: 3260 files

## Que es

Un "sistema operativo agéntico" auto-evolutivo para autonomía de horizonte largo. La tesis: los goals, permisos, runs, herramientas, contexto y eventos externos deben ser **registros explícitos y durables**, no estado escondido dentro de un bucle de modelo. Un kernel Rust pequeño concede permisos (grants), admite movimientos de artefactos y los escribe en un **ledger append-only**. Proveedores, canales, sensores y "tool rooms" se acoplan por interfaces declaradas. La auto-evolución se define como "dar forma a las condiciones del trabajo futuro": el agente puede crear y revisar goals, cambiar interfaces (triggers), añadir herramientas y organizar workers, y esos cambios **persisten** entre tareas.

## Stack

- **Rust** puro (894 ficheros .rs), workspace Cargo con crates temáticos.
- **Kernel**: crates/octopus-ledger/, crates/octopus-ledger-store/, crates/octopus-ledger-index/.
- **Política**: crates/octopus-policy/.
- **Verificadores**: crates/octopus-verifiers/ (sandbox de procesos en Linux).
- **Registro de herramientas**: crates/octopus-tool-registry/.
- **Interfaces**: crates/octopus-interfaces/, crates/octopus-descriptors/, crates/octopus-interface-projection/.
- **Entorno de worker**: crates/octopus-worker-env/ (registro, contratos y sandbox).
- **App/macOS**: crates/octopus-app/, crates/octopus-app-server/, cliente Tauri/CLI en app/.
- **Registro declarativo**: registry/interface/* y registry/worker_environment_kind/* — cada capability es un **paquete** (manifiesto + código) instalado en el registro: drivers (browser_session, desktop_session, filesystem_workspace, git_worktree, code_mode, process_session), worlds (world_cron, world_github_watch, world_memory_cron, world_email) y providers (world_provider_codex, world_provider_anthropic, world_provider_chatgpt, world_provider_antigravity, world_provider_ollama y ~30 más).
- **Proveedores**: ~40 paquetes de proveedor en registry/interface/world_provider_*.

## Arquitectura

El repo está organizado como un **sistema de ficheros con manifiesto**, no como un programa con módulos:

- registry/
-   interface/world_provider_codex/         (258 rs)  contrato de un proveedor
-   worker_environment_kind/process_session/ (166)     un tipo de entorno de ejecución
-   interface/world_operator_chat/           (72)
-   interface/system_interface_authoring/    (62)
-   worker_environment_kind/code_mode/       (32)
-   worker_environment_kind/filesystem_workspace/ (24)
-   worker_environment_kind/{browser,desktop}_session/
- crates/
-   octopus-ledger/              ledger append-only (tipos)
-   octopus-ledger-store/        durable_ledger.rs (1763 líneas)
-   octopus-ledger-index/        kernel.rs (1167) — índice, dedup y fanout
-   octopus-policy/              lib.rs (998) — formación de políticas
-   octopus-tool-registry/       schema_narrowing.rs (958)
-   octopus-verifiers/           lib.rs (1332) — procesos verificados
-   octopus-interfaces/          worker_interface_registry.rs
-   octopus-worker-env/          registry.rs, registry_contracts.rs, sandbox.rs
-   octopus-app/                 ledger_writer.rs, registry_install.rs
-   octopus-app-server/          worker_policy.rs, context_artifact_cache.rs

El flujo: una interface declara un contrato → la política **forma** el grant → el worker pide → el kernel **admite** el movimiento → el ledger lo persiste → el índice proyecta consecuencias → los verificadores comprueban.

## Las tres mejores ideas

### 1. El ledger append-only con movimientos admitidos y cola de alteraciones

**La idea.** Nada se sobrescribe. Cada acción del sistema es un *movimiento* (Movement) con número de secuencia, contenido hasheado y metadatos. El log se reproduce (replay), se puede recortar en cola (discard_torn_tail, que detecta escrituras parciales), y de él se derivan proyecciones. El contenido grande no vive en el log: vive en un almacén *content-addressed* y el log guarda el hash; al releer, el contenido se **valida contra el hash** (validate_grant, validate_metadata_content).

**Por qué es buena.** Da una verdad auditable: cualquier estado actual del agente se puede reconstruir y *verificar*. También hace que el "undo" sea un hecho y no una conjetura.

**Dónde está.**
- crates/octopus-ledger-store/src/durable_ledger.rs: DurableLog, DurableMovementDecoder, try_append, replay, discard_torn_tail, movements_from, validated_grant_count
- crates/octopus-ledger-index/src/kernel.rs: ArrivalDedupIndex, InterfaceArrivalProjection, catch_up, watermark, checkpoint_admitted, route_artifact_admitted, arrival_evidence_duplicate
- crates/octopus-app/src/ledger_writer.rs — el escritor del lado app

### 2. Narrowing de esquemas JSON: una copia de un tool SOLO puede RESTRINGIR, nunca ampliar

**La idea.** Cuando un agente crea una variante de una herramienta, esa variante debe ser una **reducción** de permisos de la original. El módulo schema_narrowing.rs implementa una comprobación de estrechez de JSON Schema **fail-closed**: devuelve true sólo cuando está demostrado que el esquema copia es un subconjunto del original.

**Por qué es buena.** Es la forma correcta de decir "un derivado no puede ser más peligroso que su padre", y al ser *fail-closed*, lo dudoso se rechaza por defecto. Es exactamente la clase de gate que evita que un agente se auto-amplíe permisos.

**Dónde está.**
- crates/octopus-tool-registry/src/schema_narrowing.rs — args_schema_narrows(copy, original)
- crates/octopus-policy/src/lib.rs — form_narrowed_interface_policy(), ArtifactVerb, ArtifactAccess::intersect(), masked_by_verbs()
- crates/octopus-interfaces/src/worker_interface_registry.rs — load_worker_interface_policies (fail-closed), scan_worker_interface_policies, dangling_worker_interface_refs (detecta ceilings que apuntan a interfaces inexistentes)

### 3. Los verificadores como proceso confinado y "pinned"

**La idea.** Un verificador no es una función sino un **proceso** de un paquete registrado. El paquete se *pinnea* (se materializa una vez y se restaura byte a byte antes de ejecutarse, aunque el fichero del registro se mueva), corre con límites declarados (sólo un límite declarado acota el proceso), hereda evidencia de salida del hijo (incluida la del pipe stdin), y la cancelación **reap-a el grupo de procesos completo** para no dejar nietos. Los scratch directories concurrentes son privadas e independientes.

**Por qué es buena.** Convierte "ejecutar código del agente" en algo acotado, verificable y con pruebas de seguridad explícitas.

**Dónde está.**
- crates/octopus-verifiers/src/lib.rs: pin_verifier_package, run_pinned_verifier_process, run_pinned_verifier_process_until, VerifierDescriptor, VerifierCancellation
- crates/octopus-verifiers/src/process_authority.rs y process_authority/linux.rs
- Tests con nombre explícito: verifier_termination_reaps_grandchild_process_group, only_a_declared_limit_bounds_a_verifier_process, concurrent_verifier_scratch_directories_are_private_and_independent, pinned_package_script_is_unchanged_after_the_registry_file_moves

## Qué podría tomar MegaDaemon

**Punto de integración: rust-core/src/tool_policy.rs + rust-core/src/delegate.rs + rust-core/src/agent_mejora.rs.**

1. **Ledger de movimientos para el motor de delegación.** Hoy delegate.rs persiste la cola y las cuentas en JSON (load_accounts / save_accounts). Si ese estado pasara a ser un **log append-only de movimientos** (submit → enrutado → resultado → revisión), entonces agent_mejora.rs deja de inferir el aprendizaje "leyendo el journal" y lo **deriva** de una fuente única, verificable e inmutable. Conecta directamente el motor de delegación con el motor de auto-mejora sin duplicar el rastro.
2. **Narrowing de esquemas para las herramientas de tool_policy.rs.** MegaDaemon ya clasifica capacidades con CapabilityClass y tiene un journal de auditoría SQLite. Adoptar el *fail-closed* de Octopus: cuando el ACP o el meta-agente (meta_agent.rs) propongan una tool derivada, tool_policy.rs debe exigir que el esquema derivado sea demostrablemente **más estrecho**; si no se puede demostrar, se rechaza. Es un gate que encaja en la biblioteca crates/gates/, que ya es una librería sin dependencias y se ejecuta antes del build grande.
3. **Verificadores confinados para la auto-mejora.** agent_mejora.rs hoy escribe una nota de aprendizaje en markdown 0600 más un índice NDJSON. El modelo de Octopus (paquete pinneado, sandbox y evidencia de salida) daría a MegaDaemon una forma **verificable** de re-evaluar sus propias propuestas de mejora: "esta mejora es reproducible en un entorno confinado".

**Nota de encaje.** El sistema de Octopus es mucho más grande que MegaDaemon; lo transferible son **tres patrones verificables**, no la arquitectura.

**Puerto directo:**

- `crates/octopus-tool-registry/src/schema_narrowing.rs` (`args_schema_narrows`) -> `rust-core/src/tool_policy.rs`.
- `crates/octopus-ledger-store/src/durable_ledger.rs` (`try_append`) -> `rust-core/src/delegate.rs`.
- `crates/octopus-policy/src/lib.rs` (`ArtifactAccess`, `masked_by_verbs`) -> `rust-core/src/acceso_artefacto.rs`.
- `crates/octopus-verifiers/src/lib.rs` (`pin_verifier_package`) -> `rust-core/src/script_sandbox.rs`.

**Puerto aplicado (2026-12-04).** La combinacion de permisos sobre artefactos ya esta dentro: `rust-core/src/acceso_artefacto.rs` (modulo nuevo, declarado en `rust-core/src/lib.rs`), commit `a9b4b84`, 10/10 tests en verde en crate aislado. Lo que se porta del upstream es la parte que de verdad faltaba en el daemon: la **interseccion** de dos accesos (combinar solo puede reducir: un permiso que falta en uno falta en el resultado) y el **enmascarado por techo** (un derecho que el techo no admite se elimina aunque el ambito lo autorizara; el mas estrecho gana y ampliar es imposible), mas el valor por defecto con criterio (enlazar un artefacto como contexto concede leer y nada mas) y el `ConjuntoVerbos` con interseccion, resta y comparacion de subconjuntos. El crate real `rust-core` lo compila el root: en este nodo (2 CPU, 3 GB sin swap) compilarlo tumba el proceso por OOM.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Es un research preview**: el propio README lo dice — en tareas de codificación normales no aporta nada que un bucle de agente plano no dé. La auto-evolución sólo se ha observado de verdad con Gemini 4; con ChatGPT y Claude, los modelos "esperan dirección humana". Es decir: **las conclusiones sobre auto-evolución son preliminares**, no un hecho establecido.
- **Coste de adopción altísimo**: 3260 ficheros, un kernel, un registro de paquetes, ~40 proveedores, un ledger con proyecciones. MegaDaemon no debe "adoptar Octopus"; debe robar tres ideas.
- **Riesgo de sobre-ingeniería**: el modelo de "todo es un movimiento en un ledger" puede ser desproporcionado para el historial de chat de MegaDaemon (que ya vive en agent_loop.rs y board.rs, y usa compaction_epoch.rs). Aplicarlo a los *logs de decisión del motor de delegación* sí tiene sentido; aplicarlo a todo sería un error.
- **Verificadores como procesos**: en el móvil (Android) el modelo de procesos y grupos de procesos es distinto; el process_authority/linux.rs de Octopus es específico de Linux y no es trasladable directamente.
