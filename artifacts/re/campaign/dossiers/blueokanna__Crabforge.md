# blueokanna/Crabforge

- URL: https://github.com/blueokanna/Crabforge
- License: PolyForm-1.0.0 | Language: Rust | Stars: 2 | Last push: 2026-12-03
- Size: 1183 files

Gateway local de modelos de IA con consola de escritorio Flutter y CLI en Rust. Une cuentas de API y de suscripcion, publica un ID de modelo estable sobre grupos de rutas con failover, rotacion o ponderacion, y deja inspeccionar cada intento contra el upstream.

## Que es

Crabforge es un gateway de modelos autoalojado: los clientes (Claude Code, Codex, Cursor, cualquier cosa compatible con OpenAI) apuntan a http://127.0.0.1:3330/v1 con una clave local sk-forge-..., y por debajo el gateway decide a que proveedor real enviar cada peticion. La consola de escritorio y el CLI comparten el mismo nucleo Rust y la misma configuracion, y ademas el producto puede ejecutar un agente local con modelo GGUF, con API configurada o con un modelo de navegador verificado. Incluye tuneles peer-to-peer entre gateways.

## Stack

- Workspace Cargo con crates: crates/core/ (176 ficheros, el nucleo), crates/cli/ (26), crates/bridge/ (6, flutter_rust_bridge y jni para Android), crates/copilot-adapter/.
- Dependencias del nucleo: tokio, anyhow, nextjson (serializacion), zeroize, rustls-platform-verifier, tempfile.
- multiaddr para las direcciones peer-to-peer; courierust como dependencia externa para el transporte de tuneles.
- GUI en Flutter (gui/lib, gui/macos, gui/windows, gui/linux, gui/android, gui/integration_test), conectada al nucleo por flutter_rust_bridge.
- docs/ (631 ficheros, sobre todo docs/validation/ con capturas y verificaciones), assets/brands y plugins/.
- Empaquetado por plataforma con SHA-256 publicado junto al binario; CRABFORGE_HOME o el flag data-dir para la raiz de datos; en Android, almacenamiento privado de la app.

## Arquitectura

El **nucleo** (crates/core/src/) separa: gateway.rs (el servidor HTTP en loopback y la lista de origenes permitidos), catalog.rs (catalogo de modelos), config.rs, json.rs, model_name.rs (el ID de modelo calificado), redaction.rs (redaccion de secretos), native_settings.rs, environment.rs, client_setup.rs, process_group.rs, media.rs, memory.rs, offline.rs y offline_agent.rs, agents.rs, agent_files.rs, hooks.rs, skills.rs, project_mcp.rs, project_instructions.rs, plugin_bundles.rs, claude_plugins.rs, subscription_plugins.rs, presets.json, y los adaptadores de suscripcion (anthropic_auth.rs, antigravity_subscription.rs, codex_subscription.rs, bedrock.rs, opencode.rs, peer.rs).

El **CLI** (crates/cli/src/) anade la gestion de grupos (groups.rs), el materializado de perfiles de agentes de terceros (agent.rs, con agent/crush.rs, agent/kimi.rs, agent/nanobot.rs, agent/pi.rs y agent/vibe.rs), hooks.rs, rules.rs, skills.rs, memory.rs, offline_agent.rs, plugin_bundles.rs, subscription_plugins.rs, claude_plugins.rs, project_mcp.rs, agent_files.rs y environment.rs.

El **puente** (crates/bridge/src/) expone el nucleo a Flutter (api.rs, android.rs) a traves de frb_generated.rs.

## Las tres mejores ideas

1. **Grupos de rutas con politicas de seleccion explicitas y observabilidad por intento.** La idea: un route group publica un ID de modelo estable hacia el que pueden apuntar varios upstreams, y el grupo declara su politica: failover ordenado, rotacion, seleccion ponderada o manual; ademas define reglas de coincidencia de peticiones, un timeout de primer contenido y un presupuesto de reintentos. Por que es buena: convierte el si el proveedor A falla usa B de una tabla de ifs dispersa en un objeto declarativo, auditable y observable, y cada intento queda registrado con cliente, gateway, modelo upstream y resultado. Donde esta: crates/cli/src/groups.rs, crates/core/src/gateway.rs y crates/core/src/catalog.rs.

2. **Estabilidad del endpoint frente a la volatilidad del proveedor.** La idea: el cliente nunca ve la URL ni la clave del proveedor; ve un ID de modelo calificado y una clave de gateway local. Los cambios de proveedor, de credencial o de catalogo aplican a las peticiones nuevas sin tocar la configuracion del cliente. Por que es buena: es la abstraccion minima que hace posible un gateway personal usable, y evita reconfigurar cada cliente cada vez que caduca una clave. Donde esta: crates/core/src/model_name.rs, crates/core/src/gateway.rs y crates/cli/src/agent.rs (pi_profile, object_section, edit_toml, edit_json_object).

3. **Recordar el origen de cada protocolo generado, para distinguir override personal de eleccion del gateway.** La idea: cuando el CLI escribe la configuracion de un agente de terceros (Crush, Kimi, Nanobot, Pi, Vibe, Goose), guarda por modelo que protocolo genero; asi un refresco del catalogo puede separar el usuario fijo su API personal de esto lo puso el gateway antes. Por que es buena: es el detalle que evita el bug clasico de que el usuario sobrescriba su configuracion y el gateway se la pise. Donde esta: crates/cli/src/agent/pi.rs (pi_profile y el test personal_api_keeps_its_url_and_compat_until_removed) y crates/cli/src/agent/vibe.rs (materializacion de blobs bajo el store, con bloqueo para dos procesos de Windows).

## Qué podría tomar MegaDaemon

- El **route group con politicas de seleccion** es casi un calco funcional de lo que MegaDaemon tiene en rust-core/src/providers.rs, provider_retry.rs y llm_gateway.rs, pero con dos cosas que MegaDaemon no tiene: el **ID de modelo estable publicado** (model_catalog.rs y model_options.rs) y la **observabilidad por intento**, con cliente, gateway, modelo upstream y estado HTTP antes de la respuesta, un registro que en MegaDaemon podria ir a rust-core/src/recordings.rs y telemetria.rs.
- El **materializado de perfiles de agentes de terceros con bloqueo y deteccion de override** encaja en rust-core/src/agent_adapters.rs y agyshim.rs: MegaDaemon ya se acopla a Antigravity y a otros agentes, y la idea de guardar que protocolos genero el gateway es lo que evita que el gateway pise la configuracion personal del usuario.
- La **configuracion unica compartida entre CLI y GUI** (CRABFORGE_HOME, data-dir) sugiere el mismo contrato en rust-core/src/state_dir.rs y store_manager.rs, que MegaDaemon ya tiene resuelto.

- **Puerto directo:** `crates/core/src/gateway.rs` (`router`) -> `rust-core/src/route_groups.rs`.
- **Puerto aplicado (2026-12-04):** la pieza vive en `rust-core/src/route_groups.rs`, con 8 tests propios, en el commit c6bc2cc9 (renombrado del castellano por el criterio de idioma). Va en un modulo propio y no en `llm_gateway.rs` porque ese modulo lo comparten varias piezas y no se edita a lo bruto.
- **Puerto directo:** `crates/core/src/model_name.rs` (`same_model`) -> `rust-core/src/model_catalog.rs`.
- **Puerto directo:** `crates/cli/src/agent/pi.rs` (`keep_model_apis`) -> `rust-core/src/agent_adapters.rs`.

## Riesgos


- **Licencia PolyForm Perimeter 1.0.0 (no OSI)**: uso con condiciones; no es puerto directo sin leer el fichero de licencia, y esas condiciones van al aviso de licencias del daemon.
- **Riesgo de la suscripcion como credencial**: el producto gestiona cuentas de suscripcion (Antigravity, Codex, Anthropic) y sus tokens. Copiar ese patron en MegaDaemon, que ya tiene antigravity_gateway.rs y api_registry.rs, multiplica la exposicion de credenciales y el riesgo de baneo de cuentas.
- **Seguridad de la puerta del gateway**: escucha en loopback y exige clave de cliente, pero expone un origin allowlist para clientes de navegador y soporta tuneles P2P (peer.rs, multiaddr). Eso ultimo multiplica la superficie: un tunel mal configurado convierte un gateway local en un proxy abierto. Es el riesgo que MegaDaemon ya conoce por rust-core/src/sqlite_mitm.rs y antigravity_intercept.rs.
- **Masa del proyecto**: 1183 ficheros, de los cuales 631 son documentacion de validacion. La ratio documentacion/codigo revela un proceso de QA intenso, pero tambien un coste de mantenimiento alto.
- **Flutter mas FFI**: la duplicacion de GUI en Flutter y nucleo en Rust obliga a un puente FFI (flutter_rust_bridge, jni), con coste de compilacion y superficie de ABI. MegaDaemon, que es Rust puro, no debe adoptar esa parte: solo la idea de un nucleo y muchas superficies.
