# WiggidyW/diverge-grok-bot-unofficial

- URL: https://github.com/WiggidyW/diverge-grok-bot-unofficial
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03T22:29:34Z
- Size: 67 files

## Que es
Agente no oficial para Diverge que se conecta a un Grok Bot propio: los mensajes enviados al agente llegan al Bot y el Bot usa las herramientas del agente. Se compone de dos imágenes Docker: el agente (que declara la herramienta como dependencia y delega cada run) y la tool (que habla con Grok Bot y expone a cada Bot un servidor MCP propio). El README declara que la tool descifra el tráfico de red de la app Grok Bot dentro del contenedor, sin escribir nada a disco.

## Stack
Dos crates Rust independientes (`grok-bot-unofficial-agent/`, `grok-bot-unofficial-tool/`) con su manifiesto Diverge (`.diverge/DIVERGE.md`). Frontend del tool en `page.html` + `frontend.rs`, y un script Python (`desktop/traffic.py`) para el tráfico. Dockerfiles y shell. Un directorio `reports/` con una quincena de informes de investigación (MCP, proxies, plugins, legal, etc.).

## Arquitectura
- Agente: `src/main.rs`, `run.rs`, `request.rs` (petición a Diverge), `tool.rs` (la dependencia de la tool), `approvals.rs` (aprobaciones), `convert.rs` (chunks), `setup.rs`, `register.rs`.
- Tool: `src/api.rs` (la API pública), `mcp.rs` (servidor MCP por Bot), `proxy.rs`, `traffic.rs`, `vendor.rs`, `webhook.rs`, `bots.rs`, `register.rs`, `install.rs`, `frontend.rs`, `desktop.rs`, `watch.rs`, `feed.rs`, `cache.rs`, `store.rs`, `state.rs`, `caller.rs`.
- `reports/`: documentación de investigación por tema (DIVERGE_AGENT.md, MCP.md, X_API_CHAT.md, PROXY_LOGGING.md, LEGAL_SPIRIT.md…).

## Las tres mejores ideas
1. **Aprobaciones como ida y vuelta por el protocolo del host, no como bloqueo local.** El README: el tool hace streaming de lo que el Bot hace, incluidos "any approval it is waiting for", y "The agent emits each as Diverge's own chunks, and **asks for a pending approval with a Diverge request**". Es decir, la aprobación es un *chunk del stream* que además genera una petición de vuelta al host. Por qué es buena: el mismo mecanismo sirve para el progreso y para decisión; el host puede mostrar, registrar y resolver. DÓNDE: `grok-bot-unofficial-agent/src/approvals.rs`, `grok-bot-unofficial-agent/src/convert.rs`.
2. **Estado diferido: si el Bot no está configurado, el agente retiene los mensajes y pide que se configure, y sigue solo cuando lo esté.** El README: "**Until then, messages wait.** An agent whose Bot is not set up holds its messages, asks for the Bot to be set up with a Diverge request, and goes on by itself once it is." Por qué es buena: convertir un bloqueo de infraestructura en una solicitud accionable al operador, sin perder el trabajo pendiente. DÓNDE: `grok-bot-unofficial-agent/src/setup.rs`, `src/run.rs`.
3. **Servidor MCP por identidad, servido en una URL pública y accedido con la key de cada Bot.** "The tool's API is exposed at a public URL, and serves each Bot an MCP server of its own there, reached with that Bot's key." Por qué es buena: aislamiento por clave sin necesidad de una sesión por Bot; y la configuración del Bot es un flujo guiado ("it lists each Bot that is not set up yet, with one instruction to paste to that Bot"). DÓNDE: `grok-bot-unofficial-tool/src/mcp.rs`, `src/install.rs`, `src/register.rs`.

## Qué podría tomar MegaDaemon
- **Aprobación como evento de stream + petición de vuelta**: en `rust-core/src/gates.rs` y `agent_motor.rs`, un gate que requiere decisión humana debería poder *emitir* el evento de "esperando aprobación" en el stream de telemetría (`telemetria.rs`) **y** dejar una petición accionable en la cola, de modo que la UI y el operador vean lo mismo.
- **Retener trabajo pendiente cuando falta una dependencia y continuar solo**: patrón general para MegaDaemon cuando falta el móvil (`adb_client.rs`), el bridge de Antigravity (`antigravity_bridge.rs`) o una credencial: no fallar el run, dejar la tarea encolada con un motivo y reintentar cuando la dependencia aparezca.
- **Servidor MCP por consumidor con su propia key** en `rust-core/src/mcp_server.rs`: emitir un access key por consumidor con su alcance, revocable por separado, en lugar de un token global de la GUI.
- **Carpeta de informes de investigación** (`reports/`): un modo barato de documentar "lo que descubrimos del protocolo ajeno" antes de implementar, que encaja con el gate de propiedad intelectual de MegaDaemon (documentar la idea, con su fuente).

- **Puerto directo:** `grok-bot-unofficial-agent/src/approvals.rs` (`Approvals / Approval`) -> `rust-core/src/gates.rs`.
- **Puerto directo:** `grok-bot-unofficial-agent/src/convert.rs` (`emision de chunks con peticion de vuelta`) -> `rust-core/src/agent_loop.rs`.
- **Puerto directo:** `grok-bot-unofficial-tool/src/mcp.rs` (`Server / ServerHandler / call_tool`) -> `rust-core/src/mcp_server.rs`.
- **Puerto directo:** `grok-bot-unofficial-agent/src/setup.rs` (`estado diferido hasta que el Bot este listo`) -> `rust-core/src/agent_motor.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Zona grisethical y de ToS**: el README es explícito ("not made, endorsed or supported by the makers of Grok Bot", el tráfico se descifra dentro del contenedor). Descifrar el tráfico de una app de terceros, aunque sea en local, no es una técnica que MegaDaemon deba replicar. Documentado aquí por su estructura, no por su técnica.
- **El valor transferible es bajo**: 67 ficheros, 0 estrellas, sin tests visibles; las tres ideas son de diseño de protocolo, no de ingeniería.
- **Acoplamiento total a Diverge**: los dos crates dependen de la plataforma Diverge (manifiestos, chunks, requests), el puerto se limita a los patrones de protocolo (aprobación, estado diferido, MCP por identidad) y los crates quedan atados a Diverge.

## Puertos ya en codigo (tanda 6)

**Puerto aplicado**: SI. Estas ideas ya estan DENTRO de rust-core, adaptadas
y con su test (el bloque de Puerto directo de arriba es el mapa; aqui esta
el codigo):

| modulo trasplantado | simbolos | test | upstream | commit |
|---|---|---|---|---|
| `crates/gates/src/aprobaciones.rs` | `Aprobaciones / Accion / texto` | `se_pide_una_vez_y_no_se_repite / al_soltar_el_conjunto_se_retiran_todas` | WiggidyW/diverge-grok-bot-unofficial: grok-bot-unofficial-agent/src/approvals.rs | `ad16f78` |

Validacion: crate AISLADO (`#[path]` al fichero real) con `cargo test --offline --lib`.
Nunca `cargo` contra `rust-core` (tumba el nodo por OOM).
