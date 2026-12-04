# XRSec/Aura

- URL: https://github.com/XRSec/Aura
- License: ninguna (sin fichero LICENSE) | Language: Rust | Stars: 3 | Last push: 2026-12-02
- Size: 41 files

## Que es

Puente MCP de escritorio que expone las capacidades de tu maquina (ficheros, shell, Skills y el runtime Pi 1.5+ con su Codemode y su ecosistema de plugins) a clientes remotos como el conector personalizado de Google Gemini y ChatGPT, mediante HTTPS Streamable HTTP con autorizacion OAuth 2.1. La tesis es "todo lo que haria falta montar a mano (servidor MCP, servidor OAuth, gestion de tokens, tunel inverso, logs, limites de permisos) cabe en una app de 4-5 MB". Es el unico repo del lote centrado en exponer el ordenado a un LLM remoto con un modelo de autorizacion completo.

## Stack

Tauri 2 con Rust y un frontend HTML/CSS/JS puro (src/renderer.js, src/tauri-shim.js), sin frameworks pesados ni Node/Chromium embebido: instalador de 4-5 MB. Runtime MCP en Rust con Streamable HTTP stateless y OAuth 2.1 (PKCE S256, Dynamic Client Registration, RFC 9728/8414/9207 con iss), y rmcp como base. Tuneles: Cloudflare Named/Quick Tunnel, OpenAI Secure MCP Tunnel y proxy propio. package.json y scripts/ para el empaquetado. El README publica la documentacion en docs/README.md y docs/README_EN.md.

## Arquitectura

- src-tauri/src/runtime.rs - el nucleo: TokenRecord, ClientRecord, AuthCode, PersistedAuth, AuthData, AuthStore, con home_dir, expand_home, configured_environment_path, detect_user_environment_path, ensure_environment_path. Guarda de forma separada el binario que ejecuta y el PATH que el usuario quiere.
- src-tauri/src/security.rs - las fronteras de seguridad: canonical_root, normalize_windows_shell_path, normalize_pi_path_input, lexical_candidate, ensure_inside, resolve_existing_path, resolve_write_path, has_restricted_shell_syntax. Es la pieza clave: canonicaliza rutas y comprueba containment, y filtra sintaxis de shell restringida.
- src-tauri/src/config.rs - configuracion y migracion: create_mcp_path, provider_defaults, instruction_defaults, preset_key_for_config, is_known_builtin_instruction, migrate_legacy_pi_instructions, normalize_codemode_mode.
- src-tauri/src/pi.rs - el runtime Pi: PiTool, PiSkill, PiMcpServerSummary, PiToolActivation, AuthorityPolicy, WorkerInner, con default_mcp_enabled, empty_schema, is_ignorable_schema_format_warning, parse_codemode_mode, uses_pi_default_model. La AuthorityPolicy es la politica de autoridad de cada herramienta.
- src-tauri/src/http_logger.rs - el log de HTTP con redaccion: HttpLoggerState, HttpRequestContext, McpLogCollector, push, complete, drain, sensitive_header, redact_sk_tokens. Redacta tokens tipo sk- antes de escribir.
- src-tauri/src/skills.rs - descubrimiento de Skills: direct_package_roots, parse_frontmatter, candidate_roots, discover, read.
- src-tauri/src/lib.rs - el ensamblaje: ListenAddress, BinaryPathOption, QuitState, interface_display_names, valid_hostname, inspect_cloudflare_config, discover_cloudflare_configs_impl, is_executable_file.

## Las tres mejores ideas

1. **Containment canonico de rutas antes de tocar el disco.** security.rs -> canonical_root, lexical_candidate, ensure_inside, resolve_write_path, resolve_existing_path. Antes de leer o escribir, la ruta se canonicaliza (resolucion de symlinks y de rutas relativas de Windows) y se comprueba que sigue dentro de la raiz permitida. Es el patron correcto para un daemon que da acceso a ficheros a un LLM remoto.
2. **La redaction en el punto de escritura del log.** http_logger.rs -> sensitive_header y redact_sk_tokens se aplican al construir el log, no despues.asi, un token nunca llega a existir en disco. Es una disciplina que MegaDaemon deberia aplicar en logs.rs y call_recorder.rs.
3. **La migracion de config como codigo de primera clase.** config.rs -> migrate_legacy_pi_instructions y normalize_codemode_mode: cambiar el nombre de un ajuste no rompe la instalacion antigua porque hay una funcion de migracion explicita. MegaDaemon cambia configs de proveedores y agentes continuamente (api_registry.rs, self_update.rs): el patron es barato y evita el "formato nuevo no soportado".

## Qué podría tomar MegaDaemon

- rust-core/src/mcp_server.rs + rust-core/src/tool_policy.rs: la combinacion de AuthorityPolicy + ensure_inside es el patron exacto para exponer un servidor MCP a un cliente remoto sin convertir el daemon en una puerta abierta.
- rust-core/src/secretos.rs + rust-core/src/logs.rs: redactar en el punto de escritura (el token nunca existe en disco) en vez de redactar en la lectura.
- rust-core/src/api_registry.rs + rust-core/src/self_update.rs: las funciones de migracion explicitas de configuracion.
- rust-core/src/service_identity.rs + rust-core/src/oauth_provider.rs (si existe equivalente): el OAuth 2.1 con PKCE S256, DCR y los RFC de metadata (iss) es lo que hace que un cliente remoto (Gemini, ChatGPT) pueda conectarse a MegaDaemon sin credenciales hardcodeadas.

Ganancia: un servidor MCP de MegaDaemon seguro por construccion (containment canonico + scope por herramienta), con logs que nunca contienen secretos y config que sobrevive a los cambios.

**Puerto directo:**
- `src-tauri/src/runtime.rs` (`now_ms, home_dir, expand_home) -> `rust-core/src/mcp_server.rs`
- `src-tauri/src/security.rs` (`canonical_root, ensure_inside, resolve_existing_path, resolve_write_path, normalize_pi_path_input`) -> `rust-core/src/path_jail.rs` (YA TRASPLANTADO: 12 tests, crate aislado validado)
- `src-tauri/src/security.rs` (`validate_shell_policy, has_restricted_shell_syntax`) -> `rust-core/src/shell_policy.rs` (YA TRASPLANTADO: 697 lineas, 8 tests, crate aislado validado)
- `src-tauri/src/config.rs` (`create_mcp_path, provider_defaults, instruction_defaults) -> `rust-core/src/api_registry.rs`
- `src-tauri/src/pi.rs` (`default_mcp_enabled, empty_schema, is_ignorable_schema_format_warning) -> `rust-core/src/service_identity.rs`

## Riesgos

- **Reutilizacion:** sin fichero LICENSE en el repo (no hay permiso de copia por defecto). **Puerto por reimplementacion**: son 200-400 lineas y se hace en una tarde.
- **Exposicion remota = superficie de ataque**: dar shell y ficheros a un LLM remoto via tunel publico es intrinsecamente peligroso. Aura lo mitiga con la policy gate, pero cualquier replica debe asumir el peor caso y empezar por deny-by-default.
- **Dependencia de tuneles de terceros**: Cloudflare y el Secure MCP Tunnel de OpenAI son puntos de confianza externos. En un daemon que se despliega en la red del cliente, la dependencia debe ser opcional.
- **Madurez**: 41 ficheros, 3 estrellas, sin suite de tests visible. Tomar el patron de security.rs, que es la parte bien pensada, y reimplementarlo.
