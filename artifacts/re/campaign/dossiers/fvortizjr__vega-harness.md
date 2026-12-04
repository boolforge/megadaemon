# fvortizjr/vega-harness

- URL: https://github.com/fvortizjr/vega-harness
- License: Apache-2.0 | Language: Rust | Stars: 0 | Last push: 2026-11-29
- Size: 109 files (árbol HEAD; 41 en crates/, 20 en .specify/, 13 en gui/, 11 en specs/)

## Que es
Harness de agente de programacion que conduce **tu suscripcion de Claude o ChatGPT mediante login OAuth**, no claves de API facturadas por token.
Se autentica por el flujo OAuth del consumidor (PKCE S256 con callback en localhost), guarda los tokens en el almacen local y los refresca en silencio; nunca se pega una clave de API.
El nucleo es **agnostico del proveedor**: un límite de traits (Provider, AuthProvider, Tool) y Claude y ChatGPT son dos crates intercambiables detrás de el, de modo que añadir un proveedor es añadir un crate, no editar el nucleo.
El README es honesto con su estado: funciona de extremo a extremo contra mocks, con 84 tests offline, pero **todavia no se ha ejecutado contra una cuenta viva** y es un proyecto personal de aprendizaje, no un producto.
Va dirigido a quién quiere entender por dentro como funciona un harness: autenticación, streaming, bucle de turno y herramientas.

## Stack
- **Rust** con un workspace de crates: vega-cli (el binario vega con login, logout, status, run, chat), harness-core (traits, bucle de sesión y turno, herramientas internas), vega-auth (motor OAuth+PKCE, gestor de tokens, claims JWT), provider-chatgpt y provider-claude.
- **codex-appserver**: un cliente JSON-RPC asincrono que arranca ~codex app-server~ y habla con el por stdio, con correlacion de peticiones y respuestas y las notificaciones y peticiones servidor-a-cliente (por ejemplo, aprobaciones) expuestas como un flujo de eventos.
- **Streaming en los dos proveedores**: ChatGPT por la Responses API de suscripcion (chatgpt.com/backend-api/codex/responses) sobre **WebSocket**, con caida automática a HTTP Server-Sent-Events si el socket no se puede establecer; Claude por el stream SSE de Anthropic Messages, reensamblando los argumentos de herramienta input_json_delta a medida que llegan.
- **Herramientas de edición reales**: write_file, edit_file (reemplazo exacto, rechaza coincidencias ambiguas), search (grep recursivo con regex) y apply_patch.
- **Diseño spec-first** con GitHub Spec Kit (.specify/ y specs/), mapeado con graphify (grafo de conocimiento de la crate de login de Codex que se porto) y desarrollado test-first.
- GUI en gui/ y documentación de referencia en docs/reference/.

## Arquitectura
- **harness-core no depende de ningún proveedor** (crates/harness-core/src/lib.rs): "Traits (Provider, AuthProvider, Tool) and the session/turn loop live here. Provider crates depend on this crate; this crate depends on no provider." El nucleo define los tipos de conversacion (Message con Role, tool_call_id y tool_calls), el bucle de sesión y las herramientas.
- **Provider con streaming opcional y compatible hacia atrás** (crates/harness-core/src/provider.rs): el método por defecto de turn_streaming llama a turn() y emite el texto final como un único delta, de modo que los proveedores sin streaming funcionan sin cambios; el AuthProvider suministra el token (refrescandolo por debajo) y opcionalmente el id de cuenta que algunos proveedores exigen en las cabeceras.
- **Usar el App Server por la vía soportada** (crates/codex-appserver/src/lib.rs): "so vega can use the user's ChatGPT subscription the supported way: Codex owns auth and makes the model calls; vega is a frontend." Es la misma philosophy que ya tiene MegaDaemon con el puente de Antigravity.
- **Encuadre JSON-RPC como módulo puro y testeado** (crates/codex-appserver/src/protocol.rs): el framing (respuesta, petición del servidor, notificacion) vive aparte del transporte, que esta en client.rs; los mensajes se serializan en una sola línea JSON.
- **Handle clonable para actuar durante un turno en curso** (codex-appserver/src/client.rs): un AppServerHandle barato que puede interrumpir, redirigir o compactar mientras el cliente propietario esta ocupado en su bucle de eventos, compartiendo el stdin y el contador de identificadores para que esas peticiones se intercalen con seguridad; el turn_id se actualiza desde turn/started.
- **Las peticiones del servidor (aprobaciones) son eventos de primera clase**, no bloqueos: llegan por el mismo flujo que las notificaciones.
- **Sobre de parche tipo Codex** (crates/harness-core/src/patch.rs): un único sobre permite add, update, delete y move de varios ficheros, con hunks anclados por contexto; el módulo es **parser y aplicador puros**, y la herramienta que toca el sistema de ficheros vive aparte en tools.rs.
- **Contrato de herramientas sin panicos** (crates/harness-core/src/tools.rs): los errores se devuelven como ToolResult con is_error=true, nunca como panic.
- **Cota de seguridad** en el bucle de turno para los ciclos de llamada y respuesta de herramientas.
- **El transcript se puede consultar** (Session::transcript), lo que permite auditar y resumir la sesión.

## Las tres mejores ideas
1. **Usar el App Server oficial como frontend, dejando que el propietario de la autenticación haga las llamadas al modelo.** Codex se ocupa de la autenticación y de las llamadas; vega (y por analogia MegaDaemon) es un frontend. *Por que es buena:* es la vía soportada, la que no depende de reimplementar un protocolo privado, y es la que sobrevive a los cambios de la API. Es exactamente la postura que ya adopta MegaDaemon con Antigravity y que le conviene consolidar como política. *Donde esta:* crates/codex-appserver/src/lib.rs (el encabezado del crate) y crates/codex-appserver/src/client.rs.
2. **El framing del protocolo como módulo puro, con el transporte aparte.** La serialización y el parseo de JSON-RPC (respuesta, petición servidor-a-cliente, notificacion) estan en protocol.rs, sin dependencias de red, y el transporte en client.rs los usa. *Por que es buena:* permite probar el protocolo entero sin proceso ni socket (y el propio repo lo hace, con un servidor local en vivo para el caso del WebSocket), y deja el cambio de transporte como un detalle. *Donde esta:* crates/codex-appserver/src/protocol.rs y client.rs.
3. **Un sobre de parche que permite añadir, actualizar, borrar y mover varios ficheros, con el parser puro separado de la herramienta que escribe.** *Por que es buena:* el bucle de herramientas de un agente se rompe cuando una edición tiene que llegar en varias llamadas; un sobre único y atomico reduce los estados intermedios y, al estar el parser separado del escritor, se puede probar con casos sinteticos sin tocar el disco. *Donde esta:* crates/harness-core/src/patch.rs (Add, Delete, Update con move_to y chunks) y crates/harness-core/src/tools.rs (la herramienta ApplyPatch).

Extra: el **streaming con degradacion automática de transporte** (WebSocket primero, SSE como reserva, con una variable de entorno para forzarlo) es un patrón que evita que un cambio de red deje el agente mudo.

## Qué podría tomar MegaDaemon
- **rust-core/src/antigravity_bridge.rs + rust-core/src/protocol_acp.rs + rust-core/src/agent_adapters.rs**: la idea de **un cliente de app-server con framing puro, handle clonable para interrumpir/compactar durante un turno, y peticiones de aprobación como eventos** es directamente aplicable al puente de MegaDaemon con Antigravity y Codex. Concreto: en antigravity_bridge.rs, separar el framing JSON-RPC del transporte y exponer un handle de interrupción para que el usuario pueda parar un turno en curso.
- **rust-core/src/agent_core.rs + rust-core/src/agent_loop.rs**: la idea del **bucle de turno con cota de seguridad y errores de herramienta como resultados, nunca como panics** es el contrato que MegaDaemon debería fijar para sus herramientas.
- **rust-core/src/protocol.rs + rust-core/src/llm_gateway.rs**: la idea del **streaming con degradacion de transporte** (WebSocket a SSE) es aplicable al gateway de MegaDaemon, que hoy habla con los proveedores de forma más statica.
- **rust-core/src/re_engine.rs + rust-core/src/agent_coding.rs**: la idea del **sobre de parche multi-fichero (add/update/delete/move) con hunks anclados por contexto y parser puro separado** es la alternativa de calidad al protocolo @@ de otro repo del lote, y encaja con el uso de parches por el agente de código de MegaDaemon.
- **rust-core/src/agent_mejora.rs**: la idea del **desarrollo spec-first con grafo de conocimiento de la referencia portada** es aplicable: documentar el comportamiento de un upstream (como el login de Codex) en un grafo, para que la reimplementacion sea verificable.

**Puerto directo:**

- `crates/codex-appserver/src/client.rs` (`AppServerClient`) -> `rust-core/src/antigravity_bridge.rs`.
- `crates/codex-appserver/src/protocol.rs` (`parse_incoming`) -> `rust-core/src/agent_core.rs`.
- `crates/harness-core/src/patch.rs` (`PatchOp`) -> `rust-core/src/protocol.rs`.

## Riesgos
- **Licencia Apache-2.0**: permiso de copia claro; **puerto directo** a rust-core/src/, con la cabecera NOTICE, el aviso de licencia y la declaracion de modificacion (patron docs/ACP_VENDOR_LICENSE.md).
- **El propio README avisa de que no se ha probado contra una cuenta viva**: todo lo verificado es contra mocks, así que la integración real con la suscripcion puede fallar en el primer login. Es una advertencia de fiabilidad que hay que repetir hacia dentro.
- **Dependencia dura de endpoints internos**: la Responses API de suscripcion de ChatGPT y el App Server de Codex son superficies no documentadas que cambian.
- **Reimplementar un flujo OAuth del consumidor** es un trabajo delicado (PKCE, refresh, revocacion) y es donde suelen estar los fallos de seguridad; lo que aporta este repo es el esqueleto, no la garantia.
- **0 estrellas y 109 ficheros**: es un ejercicio de aprendizaje; el valor esta en la disciplina (spec-first, TDD, nucleo sin dependencias de proveedor) más que en el código.
