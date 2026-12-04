# nicosuave/claudex

- URL: https://github.com/nicosuave/claudex
- License: MIT | Language: Rust | Stars: 2 | Last push: 2026-11-30
- Size: 120 files

## Que es

Un router que se sienta entre la app de escritorio de Codex y Claude Code, de modo que ambos modelos conviven en la misma ventana: los chats de GPT van a Codex genuino, los chats de Claude van al Claude Code instalado y autenticado. No modifica el bundle de la app ni sustituye la autenticacion de ninguno de los dos. **Aviso importante: el repo esta deprecado y su funcionalidad se ha fusionado en comradex**, asi que lo que se documenta aqui es un diseno ya retirado. Los ficheros clave: src/router.rs, src/backend.rs, src/delegation.rs, src/router_delegation.rs, src/subagents.rs, src/approvals.rs, src/file_guard.rs, src/sandbox.rs y src/auto_review.rs.

## Stack

- **Rust** (80 .rs) en src/: router.rs, backend.rs, delegation.rs, router_delegation.rs, router_local_provider.rs, local_acp.rs, local_provider.rs, acp.rs, protocol.rs, translate.rs, transport.rs, server.rs, approvals.rs, auto_review.rs, file_guard.rs, filesystem.rs, sandbox.rs, subagents.rs, workspaces.rs, timeline.rs, usage.rs, history_recovery.rs, warm.rs, plugins.rs, plugin_runtime.rs, plugin_ui.rs, codex_plugins.rs, dynamic_tools.rs, attachments.rs, occurrences.rs, install.rs, native_profile.rs, shell_env.rs, ssh_proxy.rs, store.rs, desktop.rs, commands.rs.
- **Protocolos capturados como ficheros**: protocol/acp-v1.unstable.json, protocol/codex-0.170.0.json y protocol/codex-guardian/{policy.md,policy_template.md}.
- **Scripts**: acp_e2e.py (un test end-to-end del protocolo), extract-desktop-turn-fixture.mjs, install-desktop-service.sh, package-release.sh, release_macos_local.sh, setup-desktop-ssh.sh.
- **Licencia MIT**: puerto directo a rust-core/src/ permitido con la atribucion y el aviso de licencia en el fichero portado.

## Arquitectura

- src/router.rs + src/router_delegation.rs   el reparto de chats y la delegacion cruzada
- src/backend.rs                             la abstraccion de backend (Codex / Claude)
- src/acp.rs, src/local_acp.rs, src/protocol.rs, src/translate.rs   los protocolos
- src/approvals.rs, src/auto_review.rs      las aprobaciones y la revision automatica
- src/file_guard.rs, src/sandbox.rs         el guard de ficheros y el aislamiento
- src/history_recovery.rs                    la recuperacion tras un reinicio
- src/warm.rs, src/timeline.rs, src/usage.rs el estado vivo, la linea de tiempo y el gasto
- protocol/                                 LOS PROTOCOLOS, capturados como JSON

## Las tres mejores ideas

### 1. Un chat NO cambia de backend: el router RECHAZA el cambio de modelo entre backends

**La idea.** "Once a chat has messages, it stays with its backend. To move from GPT to Claude or vice versa, start a new chat. **The router rejects a cross-backend model change in an existing conversation.**" Hay una excepcion muy concreta: un chat de Codex vacio y precalentado (warm) se puede mover a Claude si se elige un modelo Claude antes de su primer mensaje.

**Por que es buena.** Es una invariante de integridad de la conversacion: **un hilo pertenece a un backend**, porque el historial, el estado de las herramientas y la sesion del agente son de ese backend. Cambiar a mitad de camino produce historicos incoherentes. La excepcion del chat vacio y precalentado demuestra que la regla se puede relajar **con una condicion precisa**, no con una regla vaga.

**Donde esta.**
- src/router.rs (la regla de pertenencia del hilo) y src/warm.rs (el chat precalentado)
- src/backend.rs (la abstraccion que hace que la regla sea comprobable)
- La seccion "Continue on the same backend" del README

### 2. Los mensajes enviados NUNCA se reenvian automaticamente

**La idea.** "Claude requests receive a temporary reconnect error; **submitted messages are never automatically replayed** or sent to Codex." Y mas adelante: "Restarting the Claude service interrupts its active turns. Requests for threads whose backend is not yet known **wait for ownership to be resolved**."

**Por que es buena.** Es la regla de seguridad de reintentos mas importante para un agente: **un reenvio automatico puede duplicar una accion** (un correo enviado, una compra, un commit). Un error temporal de reconexion se resuelve con un error, no con un reenvio. Y los hilos cuyo backend aun no se sabe **esperan**, en vez de adivinar.

**Donde esta.**
- src/router.rs (la regla de no-reenvio) y src/history_recovery.rs (la recuperacion)
- src/backend.rs (la distincion entre error recuperable y no recuperable)
- La seccion "Recover after a service restart" del README

### 3. El protocolo del otro agente CAPTURADO como fichero, con su version, mas una politica de guardian

**La idea.** El repo guarda en protocol/ los JSON del protocolo que implementa: acp-v1.unstable.json (ACP v1 inestable), codex-0.170.0.json (el protocolo de Codex, con su version en el nombre), y un directorio codex-guardian/ con policy.md y policy_template.md: **una politica de guardian** que gobierna lo que el agente puede hacer, con su plantilla.

**Por que es buena.** Guardar el protocolo como **artefacto versionado en el repo**, en vez de depender de una libreria que cambia, da control y auditabilidad: se puede diffear cuando el upstream cambia, y un gate puede verificar que el protocolo capturado sigue coincidiendo con el que se espera. Y la politica como fichero con su plantilla separa **la politica** del **el codigo que la aplica**. Para MegaDaemon, que ya vendoriza un subconjunto del esquema ACP en acp_schema.rs, esta es la misma disciplina pero mas avanzada: el protocolo capturado **con su version** y una politica asociada.

**Donde esta.**
- protocol/acp-v1.unstable.json, protocol/codex-0.170.0.json
- protocol/codex-guardian/policy.md y policy_template.md (la politica y su plantilla)
- scripts/acp_e2e.py (la prueba end-to-end contra el protocolo capturado)
- licenses/Codex-Apache-2.0.txt y NOTICE (la atribucion del protocolo capturado)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/antigravity_endpoint.rs + rust-core/src/acp_schema.rs + rust-core/src/tool_policy.rs + rust-core/src/delegate.rs.**

1. **La regla de no-reenvio automatico de mensajes ya enviados.** MegaDaemon enruta peticiones a proveedores (llm_gateway.rs) y delega trabajo (delegate.rs). Si una peticion se envio y la conexion se cae, **el error debe ser un error, no un reenvio**: un reenvio automatico duplica el gasto y, en el caso de una tool que ya actuo, duplica la accion. La forma concreta: en llm_gateway.rs, distinguir "nunca se envio" (reintentable) de "se envio, esperando respuesta" (no reintentable sin confirmacion de idempotencia). Es la misma distincion que hace el ledger de Troupe (CallState), y encaja con el "no background traffic" de OpenGateway.
2. **La invariante de pertenencia del hilo, con su excepcion precisa.** El motor de delegacion de MegaDaemon reparte tareas entre cuentas. La regla: **una tarea delegada pertenece a la cuenta que la acepto**, y el cambio de cuenta solo se permite mientras la tarea no ha empezado. Con el estado por tarea (accepted / running / done) de delegate.rs, la regla es comprobable y evita el historial incoherente (una mitad del trabajo en una cuenta, la otra mitad en otra).
3. **El protocolo capturado con su version, mas una politica como fichero.** MegaDaemon ya vendoriza el esquema ACP (acp_schema.rs) con su documentacion de licencias. Adoptar la forma de claudex: **el protocolo capturado lleva su version en el nombre**, y hay una **politica** (que puede hacer el agente con ese protocolo) en un fichero con su plantilla. Ademas, el acp_schema.rs de MegaDaemon podria ganar un test de conformance como el acp_e2e.py de claudex: una prueba end-to-end contra el protocolo capturado, que detecte si el upstream cambio.

**Extra reutilizable:** la idea del guardian (una politica que gobierna lo que un agente puede hacer, versionada y separada del codigo) es una generalizacion de tool_policy.rs que vale para el ACP: **el permiso no es una propiedad del tool sino de la politica que se aplica a ese protocolo**.

**Puerto directo:**

- `src/router.rs` (`router`) -> `rust-core/src/delegate.rs`.
- `src/backend.rs` (`backend`) -> `rust-core/src/llm_gateway.rs`.
- `protocol/acp-v1.unstable.json` (`Agent Client Protocol`) -> `rust-core/src/acp_schema.rs`.
- `protocol/codex-guardian/policy.md` (`Tenant Risk Taxonomy`) -> `rust-core/src/tool_policy.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **REPO DEPRECADO**: el propio README lo dice en la primera linea: la funcionalidad se ha fusionado en comradex. Es la fuente mas debil de la tanda en cuanto a vigencia. Las ideas se documentan, pero **el estado del arte esta en comradex**, que no estaba en la lista de esta tanda.
- **2 stars, sin topics, y macOS-centric** (la app de escritorio de Codex es macOS; en Linux solo el app-server suelto).
- **El caso de uso (dos agentes en una ventana de escritorio) no es el de MegaDaemon**: la equivalencia que se propone (afinidad de cuenta) es una analogia, no una copia de caso de uso. Hay que validar la analogia antes de implementarla.
- **Riesgo de tomar de un repo retirado**: la disciplina buena de claudex (protocolos versionados, politica como fichero, no-reenvio) sobrevive en comradex; si se implementa algo, conviene mirar alli primero y no quedarse con la version retirada.
