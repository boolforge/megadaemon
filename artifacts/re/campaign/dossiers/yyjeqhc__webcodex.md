# yyjeqhc/webcodex

- URL: https://github.com/yyjeqhc/webcodex
- License: Apache-2.0 | Language: Rust | Stars: 2554 | Last push: 2026-12-03T10:15:28Z
- Size: 3164 files

## Que es
WebCodex: runtime de herramientas autoalojado que da a los agentes de nube (ChatGPT, Claude, otros clientes MCP) un entorno de desarrollo real en *tus* máquinas. Un Server autentica y enruta las peticiones a un Runner que vive en la máquina donde está el repo; el cliente MCP puede inspeccionar ficheros, modificar código, ejecutar tests, usar Git e investigar fallos sin mover el proyecto a un workspace alojado.

## Stack
Workspace Rust con una app de escritorio Tauri v2 (`apps/desktop/src-tauri/`) y el core en `crates/`; frontend React/TS en `apps/desktop/`. `reqwest` + `tokio` para red asíncrona, `sha2` para digest, `serde` con `deny_unknown_fields` en los contratos. Node 18+ para el frontend. Docker/compose y un instalador unificado en desarrollo (`docs/unified-installation.md`). Documentación bilingüe (EN/zh-CN) y ADRs de seguridad.

## Arquitectura
- `apps/desktop/src-tauri/src/runner_capability_grant.rs`: el gate de autorización de capacidades del Runner.
- `apps/desktop/src-tauri/src/managed_instructions/`: gestión de instrucciones gestionadas (con `io.rs` y tests propios).
- `apps/desktop/src-tauri/src/process/` (`startup.rs`, `supervisor.rs`): arranque y supervisión de procesos.
- `apps/desktop/src-tauri/src/project_inventory.rs`: inventario de proyectos del host.
- `apps/desktop/src-tauri/src/connections.rs`, `connection_id.rs`: conexiones al Server y su identidad.
- `apps/desktop/src-tauri/src/computer_control.rs` (+ `presentation.rs`): control del ordenador.
- `apps/desktop/src-tauri/src/coding_agents.rs`, `mcp_providers.rs`, `ssh_resources.rs`: integración con agentes de código, proveedores MCP y recursos SSH.
- `apps/desktop/src-tauri/src/diagnostics.rs`, `lifecycle_log.rs`, `deadline.rs`, `runtime_selection.rs`: diagnóstico, trazas de ciclo de vida, plazos y selección de runtime.
- `apps/desktop/src-tauri/src/platform/` (`macos.rs`, `windows.rs`, `permissions.rs`): particularidades por SO.

## Las tres mejores ideas
1. **Gate de capacidad con aprobación explícita y sin proyectar credenciales.** En `runner_capability_grant.rs`, la CABECERA del módulo declara el contrato: "Narrow, explicit first-party operator approval for an existing local Desktop connection. **No credential or hash is projected into the WebView or logs**". La estructura de datos usa `#[serde(deny_unknown_fields)]` en `GrantRequest` y `ScopeStatus`, la lectura de estado (`observe`) valida la URL de forma estricta (esquema http/https, host presente, sin usuario ni contraseña, path exactamente "/", sin query ni fragmento), desactiva el proxy sólo para localhost (`builder.no_proxy()`), usa `redirect::Policy::none()`, un timeout de 15 s, y hace `drop(token)` tras usarlo; además la respuesta se lee **acotada** (`bounded_response`). Por qué es buena: es la forma correcta de hacer que un gate sea auditable: superficie mínima, entradas estrictas, secretos efímeros y respuestas acotadas. DÓNDE: `apps/desktop/src-tauri/src/runner_capability_grant.rs`.
2. **Separar lo que el usuario puede autorizar de lo que el sistema ya sabe.** `observe` devuelve un `AuthorizationSnapshot` con campos separados (`can_authorize`, `coding_agents`, `ssh_resources`) y su comentario es explícito: "Read with the current user token, **never operator authority**. No Runner, SSH inventory, project, configured provider or local form history determines scopes." Por qué es buena: evita la confused deputy — que un componente con más permisos (el Runner o el inventario local) conceda capacidades en nombre del usuario. DÓNDE: `runner_capability_grant.rs` (funciones `observe` y `can_authorize`).
3. **Instrucciones gestionadas como artefacto de primera clase con E/S propio.** `apps/desktop/src-tauri/src/managed_instructions/` separa el módulo en `io.rs` (E/S) y un fichero de tests propio (`tests.rs`), en vez de dejar la lectura de instrucciones escondida en un comando Tauri gigante. Por qué es buena: en un daemon que inyecta instrucciones en agentes, la instrucción es *configuración de alto riesgo*; separarla con su propio contrato y sus tests permite gatearla (hash, versión, firma) como cualquier otro artefacto. DÓNDE: `apps/desktop/src-tauri/src/managed_instructions/`.

## Qué podría tomar MegaDaemon
- **Réplica del patrón de gate de capacidad en `rust-core/src/gates.rs`**: cada gate que conceda una capacidad (herramienta, MCP, acceso a fichero) debería (a) tener un struct de petición con `deny_unknown_fields`, (b) leer el estado con el token del *usuario* y nunca con autoridad de operador, (c) no proyectar ningún secreto al log ni a la WebView, (d) acotar el tamaño de la respuesta y (e) usar un cliente con `redirect::Policy::none()`. MegaDaemon ya tiene `mcp_control.rs`, `tool_policy.rs` y `hooks_bridge.rs` donde esto aplica directamente.
- **Inventario de proyectos del host como fuente de contexto explícita**: `project_inventory.rs` es la idea de "saber qué hay en esta máquina" de forma estructurada; MegaDaemon tiene `rust-core/src/app_intel.rs` y `catalogo_vivo.rs`, que podríanÿ adopter el mismo desglose (proyecto, ruta, tipo, fuente).
- **Diagnóstico y traza de ciclo de vida como módulos con API propia**: `diagnostics.rs`, `lifecycle_log.rs` y `deadline.rs` son separables de la lógica principal; en MegaDaemon el equivalente es `devlog.rs` + `telemetria.rs`, que podrían quedar así de limpios.
- **Supervisión de procesos con plazos**: `process/supervisor.rs` + `deadline.rs` encajan con el motor de delegación de `rust-core/src/agent_motor.rs`, donde cada subagente debería tener un deadline explícito y un supervisor que lo recoja si se cuelga.

- **Puerto directo:** `apps/desktop/src-tauri/src/runner_capability_grant.rs` (`observe / AuthorizationSnapshot`) -> `rust-core/src/gates.rs`.
- **Puerto directo:** `apps/desktop/src-tauri/src/runner_capability_grant.rs` (`read_user_token`) -> `rust-core/src/secretos.rs`.
- **Puerto directo:** `apps/desktop/src-tauri/src/runner_capability_grant.rs` (`GrantRequest [deny_unknown_fields]`) -> `rust-core/src/mcp_server.rs`.
- **Puerto directo:** `apps/desktop/src-tauri/src/process/supervisor.rs` (`supervisor de procesos`) -> `rust-core/src/supervisor.rs`.

## Riesgos

- **Apache-2.0:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Very active, 3164 ficheros, ~37 MB de Rust**: su propiaComplexity es alta; el valor está en los patrones de gate, no en el repo entero.
- **Superficie de ataque**: control del ordenador + acceso a repos + provisión de capacidades son privileges escapes por definición. Para MegaDaemon, adoptar sólo el patrón de gate; no la funcionalidad.
- **Madurez**: el instalador unificado está "under development" según el propio README (`docs/unified-deployment-validation.md`): no dar por hecho que el flujo de despliegue está resuelto.

## Puertos ya en codigo (tanda 6)

**Puerto aplicado**: SI. Estas ideas ya estan DENTRO de rust-core, adaptadas
y con su test (el bloque de Puerto directo de arriba es el mapa; aqui esta
el codigo):

| modulo trasplantado | simbolos | test | upstream | commit |
|---|---|---|---|---|
| `rust-core/src/concesion_mcp.rs` | `PeticionConcesion / valida_url / lee_token / valida_cuerpo` | `la_peticion_no_admite_campos_de_mas / solo_servidores_locales_con_puerto` | yyjeqhc/webcodex: apps/desktop/src-tauri/src/runner_capability_grant.rs | `8784311` |

Validacion: crate AISLADO (`#[path]` al fichero real) con `cargo test --offline --lib`.
Nunca `cargo` contra `rust-core` (tumba el nodo por OOM).

