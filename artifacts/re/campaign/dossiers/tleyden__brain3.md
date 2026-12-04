# tleyden/brain3

- URL: https://github.com/tleyden/brain3
- License: Apache-2.0 | Language: Rust | Stars: 13 | Last push: 2026-11-28
- Size: 298 files

## Que es

Accede a tu bovedilla de Markdown (tipo Obsidian) desde ChatGPT o Claude en el movil. La bovedilla sigue siendo local y privada; la IA entra como una interfaz nueva sobre ella: puede tirar contenido de tus notas hacia la conversacion, o resumir y limpiar tus notas brutas, o dictar por voz usando el modelo de voz del propio asistente. Compatible con Obsidian y con Obsidian Sync. El producto se presenta con un TUI de administracion, un gateway y un servidor MCP de vault.

## Stack

Workspace Rust con apps/gateway (binario y TUI) y crates/core (casos de uso), crates/platform (infraestructura) y un crate aparte, brain3-mcp-vault-tools, que es un servidor MCP en Python. Contenedores native de macOS (crates/platform/src/container/macos_container.rs) para aislar el MCP. OAuth 2.0 con endpoints de autorizacion propios (crates/platform/src/http/oauth_handlers.rs: AuthorizeEndpoint, GrantSolicitor, AuthorizerMut, IssuerMut). Whisper para transcripcion local (native_mcp_tools/whisper_transcribe.rs). Configuracion en YAML con un deserializador propio y validado (config/brain3_yaml.rs). CI, auditoria de seguridad (SECURITY_AUDIT.md) y un historial de escaneos de seguridad en docs/security/ con informes y un "repository coverage ledger" (la cobertura de la revision, medida).

## Arquitectura

- crates/core/src/application/mcp_router.rs - el router MCP: McpRouterUseCase, CapturingProxy, FakeNativeTool, FakeNativeResource, con hostname_validation, handle, handle_unvalidated, route_request, maybe_call_native_tool, maybe_call_plugin_tool. Valida el hostname antes de enrutar y distingue herramientas nativas de las de plugin.
- crates/core/src/application/first_run_setup.rs - el primer arranque: FirstRunSetupUseCase, MockSetupSystemPort, con prepare, prepare_from_existing_config, validate_vault_path, finalize, build_connection_card. Es un caso de uso con puerto (port) inyectable, lo que lo hace testeable.
- crates/platform/src/container/startup.rs - el arranque de contenedores: ensure_mcp_container, ensure_plugin_mcp_container, stop_mcp_container, container_port_for_runtime, installation_scope_id, normalize_scope_path, fnv1a64. El **scope de instalacion** como identificador evita colisiones entre instalaciones.
- crates/platform/src/http/oauth_handlers.rs - la autorizacion: AuthorizeEndpoint, GrantSolicitor, AuthorizerMut, IssuerMut, con check_consent, registrar, authorizer_mut, issuer_mut. El consentimiento se comprueba explicitamente.
- crates/platform/src/config/brain3_yaml.rs - la configuracion: RawBrain3YamlConfig, RawPluginMcpContainerConfig, RawEnvValue, RawEnvValueVisitor, con deserialize y expecting. Visitor propio con errores precisos.
- apps/gateway/src/main.rs - el arranque del gateway: Args, RuntimeOverrides, LogLevel, choose_launch_mode, resolve_config_env_file, setup_requires_named_tunnel, runtime_launch_plan, configured_startup_options.
- apps/gateway/src/tui/state.rs y screens.rs - el TUI: RuntimeView, AuthField, PortsField, DependencyDoctorFocus, con next_auth_focus, dependency_actions.
- brain3-mcp-vault-tools/ - el servidor MCP de la bovedilla en Python, con su propia bovedilla de prueba (test_vault/ con ficheros .md de ejemplo).

## Las tres mejores ideas

1. **Casos de uso con puertos inyectables y dobles de prueba en el propio codigo.** first_run_setup.rs -> MockSetupSystemPort, y mcp_router.rs -> FakeNativeTool, CapturingProxy. La arquitectura (casos de uso con puerto + mock en el propio modulo) es lo que hace testeable un producto que arranca contenedores, pide consentimiento OAuth y habla MCP. Es directamente applicable al motor de auto-mejora de MegaDaemon (agent_mejora.rs), que hoy es la parte mas dificil de testear.
2. **La validacion del hostname ocurre antes de enrutar.** mcp_router.rs -> hostname_validation, handle y handle_unvalidated: hay dos caminos, uno validado y otro que salta la validacion de forma explicita y separada. Eso hace visible en el codigo donde se puede eludir un control, en vez de esconderlo en un if.
3. **El ledger de cobertura de la revision de seguridad.** docs/security/codex-security-scan-2026-06-24/ incluye finding_discovery_report.md, report.md, repository_coverage_revision.md (repository_coverage_ledger.md) y reviewed_surfaces.md. Documentar que partes del repo se han revisado (y cuales no) es una disciplina de auditoria que un daemon que ejecuta codigo necesita.

## Qué podría tomar MegaDaemon

- rust-core/src/agent_mejora.rs: el patron de caso de uso con puerto inyectable y mock en el propio crate es la forma de hacer testeable el motor de auto-mejora.
- rust-core/src/mcp_server.rs + rust-core/src/mcp_ext.rs: la separacion entre handle validado y handle sin validar, y el enrutado con comprobacion de hostname.
- rust-core/src/service_identity.rs + rust-core/src/oauth (equivalente): los endpoints de autorizacion con consentimiento explicito y un emisor de tokens propio.
- rust-core/src/self_update.rs: el ledger de cobertura de revision (que partes se han revisado) como documento que acompaña a una release.

Ganancia: el motor de auto-mejora testeable con dobles propios, controles de MCP cuyo bypass es visible en el codigo, y un registro auditable de que se ha revisado.

**Puerto directo:**
- `crates/core/src/application/mcp_router.rs` (`new_with_plugin_containers, hostname_validation, handle) -> `rust-core/src/agent_mejora.rs`
- `crates/core/src/application/first_run_setup.rs` (`prepare, prepare_from_existing_config, validate_vault_path) -> `rust-core/src/mcp_server.rs`
- `crates/platform/src/container/startup.rs` (`installation_scope_id, normalize_scope_path, fnv1a64) -> `rust-core/src/service_identity.rs`
- `crates/platform/src/http/oauth_handlers.rs` (`query, urlbody, authheader) -> `rust-core/src/self_update.rs`

## Riesgos

- **Reutilizacion:** Apache-2.0. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Dependencia de contenedores nativos de macOS**: el aislamiento del MCP depende de una tecnologia especifica de la plataforma. En un daemon que corre en Linux, Android o en un NAS, esa parte no aplica y hay que pensarlo de otra forma.
- **Dictado por voz y OAuth**: procesa audio y emite tokens de autorizacion. Son dos superficies sensibles (biometria y credenciales) con requisitos de privacidad que un daemon debe tratar con mas conservatism.
- **Madurez**: 298 ficheros, 13 estrellas, en desarrollo temprano. El TUI de administracion y el vault MCP son las partes mas diferenciales.
