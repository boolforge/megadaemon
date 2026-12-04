# Soflutionltd/McpHub

- URL: https://github.com/Soflutionltd/McpHub
- License: MIT | Language: Rust | Stars: 12 | Last push: 2026-12-03
- Size: 158 files

## Que es

Pasarela MCP segura: entre tus editores de IA y todos tus servidores MCP. Tus agentes ven **3 herramientas en vez de cientos**, cada llamada pasa por **las mismas guardas de seguridad**, y los servidores se ejecutan **una sola vez, en sandbox**, compartidos por Cursor, Claude, Windsurf y VS Code. Los secretos salen de los ficheros de configuracion y van al keychain del sistema. Incluye code mode, panel de control, registro de auditoria y acceso remoto. Es la respuesta mas completa del lote al problema de "tengo 40 servidores MCP y ninguno esta vigilado".

## Stack

Rust puro con tokio, tokio-tungstenite (WebSocket), reqwest, socket2 y windows-sys para integracion de sistema. Seguridad: chacha20poly1305 y scrypt (cifrado local), sha2 y md-5 (hash y firmas), minisign-verify (verificacion de firmas de releases). notify-rust para vigilar ficheros. Documentacion en docs/ (incluye CURSOR_ROADMAP.md), Makefile, scripts/, un cliente en client/ (JS), un relay en relay/, assets estaticos en static/, una extension de MCP en .mcp/ y un bench/ para medir.

## Arquitectura

- src/proxy.rs - el nucleo: call_agent, session_root, cache_args, enter, drop, controls_computer, recent_denials, ask_human_code, DialogOpen, ServerMetrics, GlobalMetrics, DiscoverRouteStrategy, DiscoverFilterSource, ExecuteRouteStrategy. Implementa el patron de "3 herramientas" con un Discover (listar) y un Execute (llamar) mas control.
- src/toolguard.rs - las guardas: GuardMode, GuardSettings, ServerFilter, Profile, GuardConfig, Pending, con parse, strict, new_tools_level, is_empty, origin_repo, unsigned_origin. Distingue origenes de confianza de origenes sin firmar.
- src/child.rs - la ejecucion del servidor: CallSession, CallError, Reply, SendState, AbandonOnDrop, Waiting, con call_session, leaves_this_machine, call_meta, call_root, file_uri, edit_distance, is_root_instance. El nombre de la funcion leaves_this_machine es la regla clave: decidir si una llamada se queda en la maquina.
- src/tenant.rs - el aislamiento: TenantDef, Tenants, CallOrigin, Context, Route, OpenServers, con is_valid_id, instance_name, split_instance, tenant_dir, tenant_home, projects_path, owns. Cada instancia tiene su directorio y sus servidores.
- src/agents/sync.rs - la sincronizacion con las apps: Paths, Entry, Manifest, Report, Ctx, WiringOutcome, con tool_name, env_dir, rules, skills, plugins, manifest, vscode_storage. Escribe la configuracion MCP en cada cliente.
- src/agents/profiles.rs - los perfiles de permisos: Refusal, Sign, Search, Family, ProjectRule, Profiles, con search_stopped_note, sign, wildcard, check_pattern, first_match, matching, walk, search_below. Hay una nota de "search detenido" cuando una regla corta el recorrido.
- src/registry.rs - el catalogo de servidores: SlimRepo, SlimGithub, SlimServerMeta, SlimServer, SlimOfficial, con cache_get, cache_put, fetch_json y un cache_file con short_hash.
- src/tenant.rs + src/proxy.rs - combinacion: el routing decide a que tenant va la llamada.

## Las tres mejores ideas

1. **Tres herramientas en vez de cientos, y la eleccion es explicita.** proxy.rs -> DiscoverRouteStrategy y ExecuteRouteStrategy: el agente primero descubre (que servidores hay, que herramientas ofrecen) y luego ejecuta. Frente a inyectar 300 herramientas en el prompt, esto reduce el contexto drasticamente y hace la eleccion auditable. Es la misma palanca que Onyx define desde el otro lado y la que mas directamente aplica a mcp_server.rs de MegaDaemon.
2. **La sesion de llamada declara si se queda en la maquina.** child.rs -> leaves_this_machine y call_root: cada llamada lleva la informacion de si su efecto es local o remoto, y eso decide el nivel de sandbox y de auditoria. Es el atributo que falta en la mayoria de los puentes MCP y que permite aplicar una politica distinta a "lee un fichero" y a "manda datos fuera".
3. **Las guardas se configuran por reglas con firma y origen.** toolguard.rs -> origin_repo, unsigned_origin, GuardMode y GuardSettings, y agents/profiles.rs -> ProjectRule, Family, Refusal. Una regla puede exigir origen firmado; si el servidor no esta firmado, la llamada se rechaza con una razon. Es un control de cadena de suministro aplicado al ecosistema MCP, que es justo donde hoy no hay ninguno.

## Qué podría tomar MegaDaemon

- rust-core/src/mcp_server.rs + rust-core/src/mcp_ext.rs: adoptar el patron de exposicion reducida (descubrir + ejecutar) en vez de exponer todas las herramientas. El beneficio es doble: menos tokens de prompt y menos superficie.
- rust-core/src/tool_policy.rs + rust-core/src/capability.rs: el par GuardMode / GuardSettings por origen firmado es el modelo de la politica de herramientas de MegaDaemon. El atributo leaves_this_machine encaja en el modelo de capacidades (local vs remoto).
- rust-core/src/secretos.rs + rust-core/src/api_key.rs: el patron de mover secretos de los ficheros de configuracion al keychain, centralizado en la pasarela.
- rust-core/src/agents/profiles.rs equivalent (skills.rs): reglas de permisos por proyecto, con la nota de "search detenido" que evita que una regla oculta se comporte de forma distinta.

Ganancia: menos contexto para el agente, menos superficie expuesta, control de origen firmado en el ecosistema MCP, y secretos centralizados en el keychain en vez de esparcidos en configs.

**Puerto directo:**
- `src/proxy.rs` (`call_agent, session_root, cache_args) -> `rust-core/src/mcp_server.rs`
- `src/toolguard.rs` (`parse, strict, as_str) -> `rust-core/src/tool_policy.rs`
- `src/child.rs` (`to_json, call_session, leaves_this_machine) -> `rust-core/src/secretos.rs`
- `src/tenant.rs` (`is_valid_id, is_instance_name, instance_name) -> `rust-core/src/secretos.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **El MCP sandbox real es caro**: ejecutar cada servidor en un sandbox (contenedores o namespaces) es lo que hace fiable la propuesta, pero es exactamente lo que mas complica el despliegue. En MegaDaemon, un sandbox lightweight (script_sandbox.rs) puede cubrir parte del caso.
- **Riesgo de rotura de compatibilidad**: al reducir a 3 herramientas se pierde la semantica original de cada herramienta. Los clientes MCP asumen nombres concretos; hay que mantener la compatibilidad (el repo tiene un CURSOR_ROADMAP.md que lo reconoce).
- **Confianza en la pasarela**: McpHub se convierte en el punto unico: si se compromete, se compromete todo. Exige un gate fuerte en el propio daemon.
