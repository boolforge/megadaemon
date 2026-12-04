# gnoviawan/troupe

- URL: https://github.com/gnoviawan/troupe
- License: MIT | Language: Rust | Stars: 392 | Last push: 2026-12-03
- Size: 5948 files

## Que es

Troupe es una aplicación de escritorio (Tauri 2.0) que mete a Claude Code, Codex, Gemini CLI, Cursor, OpenCode y Hermes Agent —y cualquier agente ACP custom— en una única UI multi-panel. Cada proyecto tiene sus propios terminales, sus chats de agente y sus herramientas de Git/worktree. Es, en la práctica, un "workspace manager" de agentes: terminal embebido, chat ACP en el mismo panel, git worktrees aislados por chat y un navegador automatizado para que el agente vea la web real. El foco NO está en el modelo: está en la ergonomía de operar muchos agentes a la vez sobre el mismo repositorio.

## Stack

- **Backend**: Rust, Tauri 2.0, PTY nativo (src-tauri/src/pty/), cliente ACP (src-tauri/src/acp/).
- **Frontend**: React 18 + TypeScript 5 (1941 ficheros ts/tsx en el árbol).
- **Nuevo núcleo "rune"**: apps/rune/crates/ (764 ficheros Rust) — reescritura con crates app, client, model, gallery.
- **Protocolo propio**: crates/troupe-protocol/src/ (15 ficheros) — el contrato compartido entre core y UI.
- **Empaquetado**: Windows/macOS/Linux, con Dockerfile y .cargo/config.toml para builds reproducibles.
- **Calidad**: .gitleaks.toml, AGENTS.md, CLAUDE.md, CONTEXT.md, DESIGN.md, CHANGELOG.md — repo con disciplina de agente.

## Arquitectura

El backend src-tauri está partido por verticales técnicas:

| Vertical | Ruta | Qué hace |
|---|---|---|
| ACP (cliente de agentes) | src-tauri/src/acp/ (348 rs) | Habla el Agent Client Protocol con los agentes; auth, MCP, sesiones |
| Terminales / PTY | src-tauri/src/pty/ (51) | Spawn de shells, PTY multiplataforma |
| Web | src-tauri/src/web/ (273) | Extracción y lectura de páginas para el agente |
| Automatización de navegador | src-tauri/src/browser_automation/ (129) | Chrome controlado como herramienta del agente |
| Automatizaciones | src-tauri/src/automation/ (57) | Acciones recurrentes disparadas por el agente |
| MCP | src-tauri/src/mcp_catalog/ (27) | Catálogo e instalación de servidores MCP |
| Git | src-tauri/src/github/ (26) | Issues, PRs, reviews |
| Worktrees | src-tauri/src/worktree/ (17) | Un worktree por chat de agente |
| Perímetro de host | src-tauri/src/host_perimeter/ (7) | Aislamiento entre webviews y el terminal |
| Comunicación | src-tauri/src/comu/ (13) | Bus de eventos entre core y UI |
| Canvas | src-tauri/src/canvas/ (28) | Superficie de dibujo/anotación para el agente |
| Agentation | src-tauri/src/agentation/ (9) | Anotación de la UI para agentes |

El crate "rune" (apps/rune/crates/) es la segunda generación: app (UI y lógica de ventana), client (transporte, con su propio ledger.rs), model (dominio: ACP, browser, editor), gallery (registro de plantillas: gallery/src/registry.rs).

## Las tres mejores ideas

### 1. El ledger de peticiones en vuelo que sobrevive a la muerte del socket

**La idea.** Un cliente que habla con un host por socket no puede permitirse perder una respuesta. Troupe mantiene un *ledger* —un registro explícito de cada petición emitida y aún no respondida— con su estado (CallState), su payload y el momento de envío. El socket no es la fuente de verdad: el ledger lo es. Si el socket cae, las peticiones marcadas como "ledgered" **esperan al siguiente socket** en lugar de perderse.

**Por qué es buena.** Convierte un problema de red (eventual, invisible) en un problema de estado (explícito, testeable). Además permite **preguntar al host por su propio estado**: mark_in_progress devuelve *cuándo* volver a preguntar, en vez de un timeout fijo.

**Dónde está.**
- apps/rune/crates/client/src/ledger.rs — Ledger<K>, Call<K>, CallState, Carrier
- Métodos: add, add_as, due(now), mark_sent, mark_in_progress, take, down()
- apps/rune/crates/client/src/ledger_tests.rs — el fichero de tests está separado del de implementación (patrón que MegaDaemon ya usa)

### 2. El perímetro de host: la página web NO puede tocar el terminal

**La idea.** Troupe incrusta páginas web (navegador del agente, tabs). Eso crea una superficie de ataque obvia: una web cargada por el agente podría invocar los comandos del daemon. Troupe define un **perímetro**: los comandos del núcleo sólo se aceptan desde la webview principal; una tab de navegación pasa por un veredicto por salto (check_tab_target), y además se hace un *scrub* de las variables de entorno de depuración y automatización del navegador al arrancar, con informe de lo que se eliminó.

**Por qué es buena.** Es un gate de *frontera*, no un gate de *función*: no comprueba qué pide la llamada, sino **de dónde viene**. Mucho más difícil de eludir que un filtro de argumentos.

**Dónde está.**
- src-tauri/src/host_perimeter/mod.rs — main_webview_only(), allow_tab_navigation(), check_tab_target(), scrub_engine_debug_env(), ScrubReport
- El directorio completo tiene 7 ficheros, con tests al lado (mod.rs más submódulos)

### 3. Un worktree de Git por chat de agente, con conmutador

**La idea.** Cada conversación de agente puede vivir en su propio *git worktree*, de forma que dos agentes trabajando en el mismo repo no se pisen. El "agent launcher" puede además **crear el worktree al arrancar el chat**, y hay un conmutador dedicado para saltar entre ellos.

**Por qué es buena.** Resuelve el problema clásico del trabajo paralelo con agentes (conflictos de working tree) sin obligar al usuario a abrir N clones.

**Dónde está.**
- src-tauri/src/worktree/ (17 ficheros)
- apps/rune/crates/app/src/worktrees.rs, worktree_launch.rs, worktree_switcher.rs (y sus ficheros _tests.rs)

## Qué podría tomar MegaDaemon

**Punto de integración principal: rust-core/src/llm_gateway.rs + rust-core/src/acp_sesion_store.rs.**

Troupe demuestra el patrón exacto que MegaDaemon necesita para su gateway honesto (ver rust-core/src/agent_motor.rs, que hoy distingue "motor caído" de "respuesta real"): **el registro de peticiones en vuelo debe vivir en el lado persistente, no en el socket**.

1. **Adoptar el patrón Ledger en llm_gateway.rs**: cada llamada a proveedor (Claude, Codex, Antigravity) se registra con id, payload y estado; la respuesta se correlaciona por CallId. Si la conexión con el proveedor cae, la petición queda *ledgered* y se reintenta al reconectar, en vez de perder la respuesta o duplicar el gasto de tokens.
2. **Añadir un estado "in progress" con deadline calculado** (no un timeout fijo) al store de sesiones ACP (acp_sesion_store.rs): el cliente puede preguntar "¿cuándo vuelvo a preguntar?" en lugar de adivinar.
3. **Copiar la FORMA del perímetro de host**, no su código: MegaDaemon sirve la Web UI (cockpit_server.rs) y expone un gateway; conviene un módulo nuevo tipo rust-core/src/host_perimeter.rs que delimite qué origen (cockpit, agente, CLI) puede pedir qué, con el mismo criterio que ya usa tool_policy.rs (CapabilityClass) pero por *origen* y no por *capacidad*.

**Segundo punto: rust-core/src/tool_policy.rs.** El CapabilityClass de MegaDaemon (ReadOnly, WorkspaceWrite, ProcessExec, Network, Secrets, ReverseEng, Eid) clasifica la capacidad; Troupe sugiere complementarlo con una dimensión **de procedencia**, para que un agente que actúa dentro de una página web no herede los privilegios del proceso anfitrión.

**Reutilización concreta (sin copiar código):** el patrón Ledger<K> es genérico sobre el tipo de petición, así que sirve tanto para el gateway LLM como para el bus ACP como para service_bus.rs. La idea general —**"el transporte es descartable; el registro es la verdad"**— es directamente reutilizable y es del tipo de cosa que MegaDaemon ya necesita para su honestidad de estado.

**Puerto directo:**

- `apps/rune/crates/client/src/ledger.rs` (`Ledger<K>`) -> `rust-core/src/llm_gateway.rs`.
- `src-tauri/src/host_perimeter/mod.rs` (`main_webview_only`) -> `rust-core/src/tool_policy.rs`.
- `src-tauri/src/worktree/merge.rs` (`merge`) -> `rust-core/src/git_ops.rs`.

**Puerto aplicado (2026-12-04).** El ledger de peticiones en vuelo ya esta trasplantado y testeado dentro de MegaDaemon: `rust-core/src/ledger_peticiones.rs` (modulo nuevo, declarado en `rust-core/src/lib.rs`), commit `c30f7a1`, 15/15 tests en verde en crate aislado. Se conserva del upstream la garantia central: la peticion **con ledger** recibe un `command_id` minado una vez y estable, asi que al caerse el socket se reenvia con el mismo id y el host la ejecuta como mucho una vez; la peticion **sin ledger** que estaba en el cable se devuelve como fallida, porque reenviarla podria ejecutarla dos veces. Adaptacion: los tipos `CallId`/`Config` del upstream se sustituyen por identificadores genericos y por un `&str` de receipt, para que lo use el motor de delegacion con sus propias colas. El crate real `rust-core` lo compila el root: en este nodo (2 CPU, 3 GB sin swap) compilarlo tumba el proceso por OOM.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Riesgo de acoplamiento a ACP**: Troupe depende fuerte del protocolo ACP. MegaDaemon ya tiene rust-core/src/acp_schema.rs (subconjunto vendorizado del upstream) y protocol_acp/; encaja bien, pero no conviene arrastrar el esquema completo del upstream (54.732 líneas y 8 dependencias, según la nota del propio Cargo.toml de MegaDaemon).
- **Deuda técnica**: el repo tiene **dos** núcleos (el src-tauri clásico y apps/rune), lo que indica una reescritura en curso. Las ideas aún no están estables; conviene tomar el *concepto*, no la estructura de carpetas.
- **Riesgo de seguridad al copiar la forma**: si MegaDaemon adopta el perímetro de host, hay que auditar que *todos* los handlers de cockpit_server.rs pasan por él, no sólo los nuevos. Un perímetro aplicado a medias da falsa sensación de seguridad.
