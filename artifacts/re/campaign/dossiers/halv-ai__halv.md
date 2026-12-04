```bash
# halv-ai/halv

- URL: https://github.com/halv-ai/halv
- License: Apache-2.0 | Language: Rust | Stars: 5 | Last push: 2026-12-03
- Size: 945 files

## Que es
App de escritorio para Claude Code, Codex y otros agentes de codigo. Corre un proxy Headroom local entre los agentes y sus proveedores, recorta los tokens de contexto de cada peticion y muestra los dolares ahorrados a precios de API. Aade terminales, pestanas por proyecto y estado en vivo de cada agente. macOS, Windows y Linux. Hay una parte cloud opcional (routing JEV, rotacion de cuentas y relay telefonico) que se puede contratar; todas las funciones locales son gratuitas.

## Stack
Tauri v2 (src-tauri/) con un shell React (src/, src-tauri/src/auth/, src-tauri/src/exec/, src-tauri/src/sidecar/, src-tauri/src/agent_sessions/) y un frontend en TypeScript con pnpm. El runtime de compresion Headroom se distribuye congelado (scripts/headroom-runtime.lock.json) y se construye desde un fork privado; en desarrollo se usa un binario headroom del PATH o el que apunte HALV_HEADROOM_BINARY. Tests: pnpm test (unitarios + contrato de empaquetado), cargo test con --skip live_, y una suite visual de Playwright (playwright.config.ts, shots). Documentacion: ARCHITECTURE.md, SECURITY.md, RELEASING.md, REPRODUCING.md, THIRD_PARTY_NOTICES.md.

## Arquitectura
- src-tauri/src/agent_sessions/mod.rs - la gestion de sesiones de agente (394 simbolos): claude_transcript_exists, claude_transcript_adoptable, adopt_claude_transcript, codex_rollout_exists, queue_message, begin_flush, ResumeMissing, CodexInitPhase, CodexInitTimeout, StderrTail. Distingue "no hay transcripcion" de "hay que adoptar la existente" y "la sesion se perdio".
- src-tauri/src/exec/mod.rs - el modelo de ejecucion y permisos: SandboxPermissions, ApprovalPolicy, SandboxMode, WorkspaceRoots, ResolvedWritePath, PatchSafety, con workspace_write_enabled, for_cwd, new_with_access, roots, with_danger_full_access. El nombre PatchSafety indica que hay un analisis de los parches de ficheros antes de aplicarlos.
- src-tauri/src/sidecar/mod.rs - el sidecar (el proxy Headroom): SidecarPortFile, BundledHeadroomLock, SidecarStatus, SidecarInstallStage, SidecarInstallErrorCode, con read_saved_sidecar_port, write_saved_sidecar_port, random_default_port, is_halv_headroom_agent, single. Hay un **lock del runtime**: se verifica que el sidecar en ejecucion es el esperado.
- src-tauri/src/auth/mod.rs - la frontera de autenticacion: AuthResult, AuthError, CredentialAuthStatus, AnthropicCredentialStatus, AuthBearer, AppTokens, con permanent_refresh, transient_refresh, auth_request_code. Distingue credenciales permanentes de refrescos transitorios.
- src-tauri/src/terminal.rs - los terminales y la actividad: TerminalResult, TerminalEventSink, SupervisorAttachSinks, ConversationActivityEvent, con emit_conversation_activity, tap_terminal_event, ring_since, input_marks_activity. El "ring buffer" de actividad reciente alimenta la UI.
- src-tauri/src/extensions.rs - el subsistema Crux: CruxActivation, CruxProjectCensus, CruxLanguageCensus, CruxIndexStatusState, con crux_census, crux_approved, crux_task_running. Un census del proyecto con aprobacion.
- src-tauri/src/agent_sessions/claude.rs - las credenciales y la cuota de Claude: ClaudeUsageWindow, ClaudeLocalState, ClaudeCachedUsage, read_keychain_credentials, load_credential_with.
- src-tauri/src/savings_mcp.rs - el ahorro exponido como herramienta MCP: DecisionError, CachedCloudAccess, SavingsMcpLaunchConfig, SessionSavings, SavingsTotals, dollars_text, routing_totals_or_none. El ahorro es consultable por el propio agente.

## Las tres mejores ideas

1. **El sidecar se verifica antes de confiar en el.** sidecar/mod.rs -> is_halv_headroom_agent, bundled_headroom_lock y el fichero de puerto guardado: antes de usar el proxy se comprueba que el proceso que escucha en ese puerto es el binario congelado esperado. Es un control de integridad de un proceso local, algo que casi nadie hace y que en un daemon que lanza proxies es crítico.
2. **Los permisos de ejecucion son un modelo, no un flag.** exec/mod.rs -> SandboxPermissions, ApprovalPolicy, SandboxMode, WorkspaceRoots, ResolvedWritePath, PatchSafety: hay raices de escritura resueltas y un analisis de seguridad del parche. El enum PatchSafety es la idea: el parche se clasifica antes de aplicarse.
3. **El ahorro se le explica al propio agente.** savings_mcp.rs expone el ahorro en dolares como herramienta MCP, con launch_config y launch_config_with_executable: el agente sabe cuanto ha costado la sesion y puede tomar decisiones de economica. Convertir la telemetria de coste en una herramienta del agente es una idea que MegaDaemon puede aplicar directamente (price_table.rs).

## Que podria tomar MegaDaemon

- rust-core/src/gates.rs + rust-core/src/tool_policy.rs: el modelo SandboxPermissions / ApprovalPolicy / WorkspaceRoots es mas expresivo que un booleano de permiso. Con el ResolvedWritePath y el PatchSafety, el gate decide sobre rutas ya resueltas, no sobre cadenas.
- rust-core/src/llm_gateway.rs: el sidecar verificado (is_halv_headroom_agent + lock + puerto guardado) es el patron para arrancar y validar el proxy de gateway de MegaDaemon, que hoy es un componente critico sin garantia de integridad.
- rust-core/src/telemetria.rs + rust-core/src/price_table.rs: exponer el coste real de la sesion como herramienta consultable por el agente.
- rust-core/src/sidecar equivalent (supervisor.rs / persistent_shell.rs): el patron de fichero de puerto guardado + lock para procesos auxiliares.

Ganancia: un gate de permisos con modelo real (raices resueltas y parches clasificados), un proxy de gateway cuya integridad se verifica antes de usarlo, y coste de sesion visible para el propio agente.

## Riesgos

- **Apache-2.0**: permisiva para el shell, pero el runtime Headroom viene de un fork PRIVADO (scripts/headroom-runtime.lock.json) y la release requiere ese runtime congelado. El motor de compresion, que es lo interesante, NO esta en este repo. Conclusión: solo se puede tomar la arquitectura de la app, no el motor.
- **Doble dependencia (fork privado + upstream)**: una app que depende de un binario congelado que no se puede reconstruir desde el repo es un problema de mantenimiento y de verificabilidad.
- **Riesgo de la parte cloud**: routing, rotacion de cuentas y relay remoto cambian la frontera de confianza. Si MegaDaemon replica algo, que sea la parte local.
- **Madurez**: 5 estrellas, 945 ficheros, y la app tiene un producto comercial detras. Tratarlo como referencia de arquitectura de sesion y sidecar.
```

