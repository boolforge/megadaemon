# rokartur/agent

- URL: https://github.com/rokartur/agent
- License: GPL-3.0 | Language: Rust | Stars: 6 | Last push: 2026-12-03
- Size: 191 files

Harness de agente de codificacion en un unico binario Rust. Se autentica con la suscripcion que ya pagas, rota al siguiente cuenta cuando una agota su limite, y puede deshacer cualquier cambio, ficheros incluidos.

## Que es

Un agente de terminal, TUI y ACP que usa Claude, ChatGPT, GitHub Copilot, Google Antigravity, Ollama o LM Studio. Sus seis afirmaciones centrales: todas tus cuentas con rotacion automatica al agotar el limite; cualquier modelo; rewind, es decir volver a un prompt anterior con los ficheros restaurados; ediciones que no pueden quedar obsoletas; auto-verificacion tras cada edicion; aprobaciones configurables (preguntar siempre, un modelo revisor o el modo yolo); subagentes y sesiones en worktrees propios; sesiones que sobreviven al terminal; y extensibilidad por plugins, MCP, skills y workflows.

## Stack

- Rust en source/src/ (141 ficheros), con crossterm (TUI), pulldown-cmark, syntect (resaltado), two-face, unicode-width, ring, ureq, serde_json.
- **JavaScript embebido**: rquickjs para ejecutar codigo de agente (Code mode) y source/src/agent/code-harness.js.
- source/src/api/: accounts.rs, catalog.rs, codex.rs, copilot.rs, google.rs, oauth.rs, openai_chat.rs, request.rs, stream.rs, thread.rs, images.rs, models.rs.
- source/src/agent/: agent_tools.rs, code.rs, compaction.rs, condense.rs, context.rs, edit_hooks.rs, lsp.rs, modes.rs, peers.rs, permissions.rs, prompt.rs, rewind.rs, session.rs, skill_usage.rs, snapshots.rs, subagent.rs, tool_run.rs, usage.rs, workflow.rs.
- Plugins en cualquier lenguaje (plugins/usagefleet/), MCP (source/src/mcp/), skills y workflows en el directorio de configuracion del usuario.
- Decisiones documentadas en docs/adr/ (5 ADRs); el ADR 0001 y el ADR 0004 aparecen citados dentro del codigo.

## Arquitectura

Tres capas. La de **API y proveedores** (source/src/api/) normaliza cuentas, catalogo, OAuth y streaming de todos los proveedores en una sola interfaz; accounts.rs es el punto donde vive la rotacion entre cuentas y usage.rs el consumo por sesion.

La de **agente** (source/src/agent/) implementa el bucle: context.rs y prompt.rs montan el contexto, tool_run.rs ejecuta herramientas, compaction.rs y condense.rs comprimen el historial, permissions.rs decide que se pide al usuario, edit_hooks.rs valida ediciones con el LSP, snapshots.rs y rewind.rs implementan el deshacer, subagent.rs, workflow.rs y peers.rs el paralelismo y la distribucion, y session.rs la persistencia.

La de **transporte** (source/src/acp/) es el detalle mas interesante: acp/router.rs no multiplexa sesiones en un proceso, sino que **arranca un proceso por sesion** (agent acp), con la variable de entorno AGENT_ACP_SESSION para que ese proceso sirva una sola sesion, y mantiene tablas de enrutado (Routes) que relacionan id de sesion con proceso, e id de peticion con sesion. source/src/acp.rs es el punto de entrada.

## Las tres mejores ideas

1. **Un proceso por sesion en el router ACP, con enrutado explicito por tablas.** La idea: en lugar de un unico proceso sirviendo todas las sesiones, cada sesion tiene su propio proceso, identificado por una variable de entorno, y el router guarda que proceso pidio que peticion para poder devolver la respuesta al proceso correcto. Por que es buena: garantiza que el directorio de trabajo y los ficheros por pid de una sesion no se mezclen con los de otra, un problema real cuando varias sesiones comparten proceso. Donde esta: source/src/acp/router.rs (SESSION_ENV, Routes y los comentarios sobre session/new, load y resume).

2. **Ediciones ancladas a linea que se rechazan si el fichero cambio.** La idea: cuando el modelo propone una edicion, la edicion se ancla a la lectura anterior; si el fichero cambio desde entonces, la edicion se rechaza en vez de aplicarse sobre un estado distinto del que el modelo vio. Por que es buena: elimina toda una clase de corrupcion silenciosa de ficheros, que es el fallo mas caro de los agentes de codigo. Donde esta: source/src/agent/edit_hooks.rs y source/src/agent/tool_run.rs; el README lo formula como edits that cannot go stale.

3. **Code mode: un script JavaScript en sandbox con presupuesto explicito de tiempo y concurrencia.** La idea: en lugar de N llamadas de herramientas, el modelo emite un script JS que se ejecuta en un interprete embebido (QuickJS) y devuelve un valor; el script tiene limite de tiempo (10 min), limite para tareas en segundo plano (2 h), tope de llamadas Bash simultaneas (8) y, si falla, un informe recortado (30 llamadas, 100 caracteres por sujeto). Por que es buena: reduce el numero de turnos de LLM (cada turno es caro y lento) y aisla el codigo del modelo. Donde esta: source/src/agent/code.rs (HARNESS, TIME_LIMIT, BACKGROUND_LIMIT, BASH_AT_ONCE, LISTED_CALLS, SUBJECT_CHARS) y el arnes en source/src/agent/code-harness.js.

## Qué podría tomar MegaDaemon

- La idea 2 es la de mayor impacto inmediato y encaja en rust-core/src/agent_loop.rs mas rust-core/src/tool_policy.rs: cada edicion propuesta por el agente deberia llevar un ancla de version del fichero (hash, o mtime mas tamano mas rango) leida al inicio de la operacion, y el gate de rust-core/src/gates.rs deberia rechazarla si el ancla no cuadra. Es la forma barata de que el motor de auto-mejora (agent_mejora.rs) no corrompa ficheros mientras el usuario edita.
- La idea 1 es la que mas se parece al protocol_acp/ de MegaDaemon: rust-core/src/protocol_acp/sesion.rs y transport.rs podrian adoptar el patron de una sesion por proceso con tabla de enrutado explicita, en vez de multiplexar todo por daemon_socket.rs. El patron de la variable de entorno por sesion es trivialmente portable.
- La idea 3 es de mayor alcance: rust-core/src/script_sandbox.rs y sandbox_linux.rs ya existen en MegaDaemon; el matiz que aporta es el presupuesto (tiempo, concurrencia, recorte del informe de error) como politica de primera clase.

- **Puerto directo:** `source/src/acp/router.rs` (`Routes`) -> `rust-core/src/protocol_acp/transport.rs`.
- **Puerto directo:** `source/src/agent/rewind.rs` (`RewindPoint`) -> `rust-core/src/git_ops.rs`.
- **Puerto directo:** `source/src/agent/code.rs` (`TIME_LIMIT`) -> `rust-core/src/script_sandbox.rs`.

## Riesgos


- **Licencia GPL-3.0**: el fichero se copia, pero el conjunto enlazado queda copyleft: hay que decirlo en la licencia del daemon.
- **Riesgo de cuentas multiples**: la rotacion de cuentas y el uso de la suscripcion fuera de su cliente oficial (el propio README dice que Google ha baneado cuentas que usan el login de Antigravity fuera de Antigravity) es zona gris de los terminos de servicio. MegaDaemon ya tiene rust-core/src/antigravity_gateway.rs y api_registry.rs; copiar la rotacion de cuentas multiplicaria el riesgo de bloqueo de cuentas del usuario.
- **QuickJS embebido**: introduce un interprete completo dentro del binario y una nueva superficie de ataque (un script del modelo ejecutando Bash). El presupuesto de tiempo y el limite de concurrencia son la mitigacion; sin ellos, un bucle infinito en el sandbox es un DoS.
- **Tamano del harness**: 141 ficheros en source/src/ para una sola aplicacion; el modelo de todo en un crate escala mal. MegaDaemon ya esta modularizado y debe tomar la idea, no la estructura.
