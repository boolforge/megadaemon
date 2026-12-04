# yinshaohua/GPTEasy

- URL: https://github.com/yinshaohua/GPTEasy
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-11-28
- Size: 401 files

## Que es

Herramienta de escritorio para Windows de gestion de proveedores y sesiones de Codex. Gestiona proveedores compatibles con OpenAI (anadir, editar, ordenar, borrar, descubrir modelos y verificar la conexion antes de guardar), cambia el proveedor activo de Codex, aplica la configuracion a distribuciones WSL2 o exporta scripts para Linux, y permite buscar, filtrar, exportar a Markdown, archivar y borrar sesiones. Sin cuenta de producto, sin nube, sin telemetria: el estado vive en la maquina del usuario. El diferenciador es el tratamiento de WSL2 y Linux, que casi nadie cubre bien.

## Stack

Tauri 2 con frontend React + TypeScript + Vite (src/, con tests con Vitest y Playwright). El backend Rust en src-tauri/src/ esta organizado por capacidad: environment.rs, wsl.rs, commands.rs, session.rs, session_visibility.rs, update.rs, state.rs, provider/reasoning_capability.rs. Documentacion de ingenieria en .codex/skills/spike-findings-gpteasy/ con fuentes numeradas (001 a 004) que documentan los hallazgos de los spike tests: el contrato de configuracion nativo de Codex, el bucle de validacion de proveedor, la edicion estructural de TOML, el reinicio del proceso de bandeja y los entornos WSL/Linux. Es una forma poco comun de documentar la ingenieria: hallazgos con su fuente.

## Arquitectura

- src-tauri/src/environment.rs - el estado del entorno: EnvironmentState, AuthenticationMode, ConsumerStatuses, PendingRestartContext, ArtifactKind, ArtifactAction, con at_inspection_stage, fails_at, interrupts_at, fails_backup_creation, fails_rollback, inspect. Es un **modelo con puntos de fallo inyectables**: cada transicion puede fallar en un punto concreto y el rollback se prueba.
- src-tauri/src/wsl.rs - el soporte de WSL2: WslAvailability, WslConfigurationState, WslEnvironmentSummary, WslInventoryStats, WslReclaimScope, WslReclaimPreview, con summarize_wsl_inventory, probe, start, with_registry_diagnostic, with_lifecycle_outcome. Hay un inventario, un sondeo y una vista previa de lo que se va a recuperar.
- src-tauri/src/session.rs - las sesiones: SessionAvailabilityStatus, SessionAvailability, SessionMutationAvailability, SessionMutationResultStatus, SessionActualState, con recoverable, initial_state, method, success_state, reconciled_message. El nombre de reconciled_message dice mucho: el estado real se reconcilia con el esperado.
- src-tauri/src/session_visibility.rs - el diagnostico de visibilidad: VisibilityTargetMode, VisibilityTarget, VisibilityAppServerCapability, VisibilityExecutionReadiness, VisibilityScanContext, VisibilitySummary, con diagnostic_details, baseline_views, consumers, shutdown_owned_app_server. Comprueba si el Codex que se ve es el que uno cree.
- src-tauri/src/update.rs - el actualizador: UpdateState, UpdateFailureCategory, UpdateSnapshot, Manifest, ManifestPlatform, ManifestSource, con configured_trust_root, parse, parse_component, is_prerelease_version, try_begin. Hay una **raiz de confianza configurada** y la verificacion de firma se hace antes de aplicar.
- src-tauri/src/state.rs - las rutas y el estado: StatePaths, SessionProcessOwnership, StateFailurePoint, StateFaultInjector, NoStateFaults, StateStore, con from_root, root, database, installation_marker, backups, fails_at. Los puntos de fallo y el backup estan en el modelo.
- src-tauri/src/provider/reasoning_capability.rs - las capacidades de razonamiento: CapabilityState, CapabilitySource, ReasoningCapability, SnapshotStatus, CodexModelMetadata, CodexMetadataSnapshot, con capability_for, covers_models_in_environment, intersect_capabilities, probe_codex_metadata. La interseccion de capacidades es la parte fina: lo que el proveedor dice y lo que el entorno permite.
- src/contracts/ - los contratos TypeScript compartidos con el backend: browser-preview.ts, desktop.ts, diagnostics.ts, environment.ts, modelCatalogRefresh.ts, provider.ts, session.ts, startup.ts, update.ts. Cada contrato tiene su test.

## Las tres mejores ideas

1. **Los puntos de fallo inyectables en el modelo de estado.** environment.rs -> fails_at, interrupts_at, fails_backup_creation, fails_rollback; y state.rs -> StateFailurePoint con StateFaultInjector. Eso permite testear los caminos de error de una migracion de configuracion: backup fallido, interrupcion a mitad, fallo de rollback. Es una forma extraordinarily practica de hacer fiable una operacion que escribe en la configuracion de otro programa. Aplicable de lleno a la aplicacion de configuracion de MegaDaemon sobre el puente Antigravity y sobre Codex.
2. **La visibilidad se diagnostica antes de actuar.** session_visibility.rs -> baseline_views, consumers, VisibilityExecutionReadiness y shutdown_owned_app_server: antes de tocar una sesion, el programa comprueba quien la tiene abierta y si el proceso que ve es el suyo. La palabra reconciled_message en session.rs confirma que el estado real se reconcilia con el esperado.
3. **La edicion de configuracion es estructural y con raiz de confianza.** update.rs -> configured_trust_root y la verificacion antes de aplicar; y el spike 003 (a-toml-structural-edit y b-managed-block-edit) documenta dos estrategias de edicion de TOML: edicion estructural frente a edicion de bloque gestionado. Editar un config de otro producto no es "escribir un fichero": es editar una parte concreta y comprobar que el resto queda intacto.

## Qué podría tomar MegaDaemon

- rust-core/src/self_update.rs + rust-core/src/repair_entorno.rs + rust-core/src/api_registry.rs: el modelo de puntos de fallo inyectables para las escrituras de configuracion. Es la forma de que el motor de auto-mejora pueda deshacer un cambio a medias.
- rust-core/src/movil.rs + rust-core/src/android.rs: el soporte de WSL2/Linux con inventario, sondeo y vista previa, y la reconciliacion del estado real con el esperado, encajan con el trabajo del movil (adb_client.rs).
- rust-core/src/service_identity.rs: la raiz de confianza configurada y la verificacion de firma antes de aplicar una actualizacion.
- rust-core/src/webui.rs / rust-core/src/service_bus.rs: el patron de contratos compartidos entre frontend y backend (src/contracts/) con un test por contrato.

Ganancia: escrituras de configuracion con caminos de fallo probados, diagnosis de visibilidad antes de actuar, y actualizaciones firmadas con raiz de confianza.

**Puerto directo:**
- `src-tauri/src/environment.rs` (`at_inspection_stage, fails_at, interrupts_at) -> `rust-core/src/self_update.rs`
- `src-tauri/src/wsl.rs` (`summarize_wsl_inventory, check, check) -> `rust-core/src/movil.rs`
- `src-tauri/src/session.rs` (`to_markdown, recoverable, initial_state) -> `rust-core/src/service_identity.rs`
- `src-tauri/src/session_visibility.rs` (`diagnostic_details, at_stage, diagnostic_name) -> `rust-core/src/diagnostico.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Riesgo de tocar la configuracion de Codex**: la app escribe en ~/.codex/config.toml y en los perfiles de WSL. Un error ahi deja al usuario sin Codex. El diseno con backup y rollback es la respuesta correcta y hay que respetarlo al replicarlo.
- **Verificacion de actualizaciones**: la app se auto-actualiza y verifica firmas. Hay que revisar bien la implementacion de la raiz de confianza antes de instalar este patron (la raiz de confianza en el propio cliente es un punto de compromiso).
- **Madurez**: 401 ficheros, 1 estrella, y una parte del repo es documentación de spikes. Los patrones de fault injection y reconciliacion son lo que aporta.
