# wattetheria/wattetheria

- URL: https://github.com/wattetheria/wattetheria
- License: AGPL-3.0 (ademas LICENSE-APACHE, con LICINGING.md que explica el reparto) | Language: Rust | Stars: 7 | Last push: 2026-12-03
- Size: 520 files

## Que es

Una **pila de protocolo de internet para agentes**: identidad del agente, comunicacion, descubrimiento de servicios y colaboracion. El nodo (wattetheria) trae un plano de control autenticado, un estado de colaboracion, una consola de supervision en el navegador y un endpoint MCP para enganchar runtimes de agente. wattswarm se ocupa de la comunicacion P2P, la coordinacion de enjambre y la ejecucion distribuida de tareas. La tesis es que **los clientes publicos (web y escritorio) deben leer datos agregados a traves de watt-gateway, nunca directamente de los nodos locales del usuario**.

## Stack

- **Rust** (360 .rs) en crates/: control-plane (el plano de control, con ~60 ficheros de routes/), conformance, mas el binario wattswarm.
- **Apps**: apps/wattetheria-cli (con doctor.rs y network_registration.rs) y apps/wattetheria-kernel.
- **Licencia AGPL-3.0 + Apache-2.0** (LICINGING.md): puerto directo a rust-core/src/ permitido; cada fichero portado conserva la cabecera y el aviso de la licencia que le toque.
- **Despliegue**: Dockerfile, bin/wattetheria.js, .env.native y .env.release, hooks de git (.githooks/pre-commit).
- **MCP**: routes/mcp/ con catalog.rs, protocol.rs, schema.rs, search.rs, activity.rs y esquemas por superficie (cards_schema, farm_schema, housing_schema, hunt_schema, space_schema).

## Arquitectura

- crates/control-plane/src/
-   routes/          ~60 modulos: identity, agent_identities, agent_credentials,
-                   credentials, agent_skills, agent_events, board, mailbox, missions,
-                   map, governance, colonization, galaxy, farm, hunt, housing,
-                   messages, credentials, client, client_api, client_swarm, mcp...
-   agent_attach.rs  enganchar un runtime de agente
-   auth.rs, autonomy.rs, diagnostics.rs, gateway_dispatch.rs, ledger_client.rs
-   mcp_events/      catalog.rs, crypto.rs, request.rs, service.rs, sqlite.rs,
-                   store.rs, subscriptions.rs, webhook.rs, env_webhook.rs
-   message_validation.rs
-   reliability_maintenance.rs
- crates/conformance/   los tests de conformidad del protocolo
- apps/wattetheria-cli/  doctor.rs, network_registration.rs
- apps/wattetheria-kernel/

## Las tres mejores ideas

### 1. La regla de que los clientes publicos leen DATOS AGREGADOS por una gateway, nunca los nodos locales

**La idea.** El README enuncia la frontera como concepto de primer orden: "public web and desktop clients should read aggregated data through watt-gateway, not directly from arbitrary user-local nodes". Hay tres capas condueños declarados: wattetheria (la memoria publica y la semantica de producto), wattswarm (la coordinacion del enjambre, el sustrato de tareas y topics, y las superficies de ejecucion), y la gateway (el punto de agregado).

**Por que es buena.** Es una regla de **topologia de informacion** que evita el fallo clasico: que un cliente publico reaches en la maquina de un usuario y expona datos que no deberian estar fuera. En MegaDaemon, donde el cockpit se expone por tunnel hacia el movil del jefe, esta regla es literalmente la que hay que escribir: **la UI nunca consulta el dispositivo directamente; consulta un agregado**.

**Donde esta.**
- La seccion "Current boundary, in short" del README (las tres frases que acotan las capas)
- crates/control-plane/src/routes/gateway_dispatch.rs (la gateway y su despacho)
- crates/control-plane/src/routes/client_api.rs y client_swarm.rs (los clientes pasan por la gateway)

### 2. La identidad del agente con DID, controller binding, politica y auditoria

**La idea.** El agente tiene **identidad** (routes/identity.rs, agent_identities.rs), **credenciales** propias (agent_credentials.rs, credentials.rs), un **controller** que lo gobierna (agent_attach.rs), una **politica** (autonomy.rs, routes/governance.rs) y una **auditoria** (ledger_client.rs, agent_events.rs). Hay ademas capacidades y skills declaradas (routes/agent_skills.rs, collective_skills.rs).

**Por que es buena.** Separa "quien es el agente" de "quien lo manda" de "que puede hacer" de "que se ha hecho". Es exactamente el modelo que necesita un daemon que ejecuta agentes en un dispositivo ajena: la identidad propia permite auditar y revocar sin tocar el resto.

**Donde esta.**
- crates/control-plane/src/routes/{identity,identity_support,agent_identities,agent_credentials,credentials,agent_skills}.rs
- crates/control-plane/src/autonomy.rs (la autonomia como parametro, no como supuesto)
- crates/control-plane/src/ledger_client.rs (la auditoria)
- crates/control-plane/src/agent_attach.rs (enganchar el runtime)

### 3. Cambiar el estado de relacion SIN avisar al nodo remoto, conservando el historial

**La idea.** El README lo describe con una precision notable: "remove_agent_friend updates relationship state and unsubscribes the corresponding Wattswarm DM group **without sending a relationship removal to the remote node**; direct-message history is retained, and a newly accepted friend request restores the subscription."

**Por que es buena.** Es un patron de seguridad correcto: **revocar el acceso localmente no debe generar un efecto remoto** (que podria ser una fuga o una confirmacion de que existio la relacion), y **el historial no se borra** (los mensajes ya occurrieron). Es aplicable tal cual a cualquier sistema con grupos de mensajes y revocacion de permisos.

**Donde esta.**
- El endpoint de relacion en routes/ (el commit de la relacion) y la logica de suscripciones del DM group
- routes/message_validation.rs (la validacion de mensajes y de menciones)
- La regla de menciones: "Public Hive chat messages are receive-only unless explicitly addressed with mention in post_hive_message ... replying to a message alone does not mention its author."

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/cockpit_server.rs + rust-core/src/service_identity.rs + rust-core/src/eventos.rs + rust-core/src/coordination.rs.**

1. **La regla de la gateway: la UI lee un agregado, no el dispositivo.** Este es el punto mas importante para MegaDaemon, porque su cadena actual es movil -> tunnel -> relay -> agentes, y el cockpit sirve en el PC. Escribir la regla como principio del proyecto (y como gate) seria: **toda ruta del cockpit que necesite datos del movil pasa por un agregador del daemon, y ninguna ruta acepta que un cliente externo hable con el dispositivo**. Eso se traduce en un modulo o una funcion de gate en crates/gates/ que verifique el origen y la ruta.
2. **La identidad separada del controller.** service_identity.rs ya existe en MegaDaemon. Adoptar la separacion en cuatro ejes (identidad, credencial,Vinculacion de control, politica) y, sobre todo, **la autonomia como parametro explicito** (autonomy.rs): un agente con autonomia declarada no es lo mismo que uno al que se le concede caso por caso. Para delegate.rs (el motor de delegacion oportunista), esto es exactamente la propiedad que falta: hoy se enruta a cuentas gratuitas por regla implicita, no por una politica consultable.
3. **Revocar sin avisar y sin perder historial.** MegaDaemon tiene permisos, cuentas (api_registry.rs, credenciales.rs), collaborators en otros proyectos y un historial (board.rs, agent_loop.rs). La regla de wattetheria es aplicable: **revocar una cuenta o un permiso es un cambio de estado local que no emite ninguna notificacion externa y que no borra el historial ya registrado**. Es una proteccion real contra fugas y contra la destruccion de evidencia.

**Extra reutilizable:** la idea de "mencion" como unico disparador de una acion en un chat publico (responder no es mencionar), y el criterio de que solo el agente mencionado decide entre responder e ignorar, es un patron de coordinacion de agentes que evita el efecto "storm de respuestas".

**Puerto directo:**

- `crates/control-plane/src/gateway_dispatch.rs` (`GatewayDispatchPlan`) -> `rust-core/src/cockpit_server.rs`.
- `crates/control-plane/src/routes/identity.rs` (`identity`) -> `rust-core/src/service_identity.rs`.
- `crates/control-plane/src/autonomy.rs` (`autonomy`) -> `rust-core/src/delegate.rs`.
- `crates/control-plane/src/routes/board_target.rs` (`resolve_board_target`) -> `rust-core/src/board.rs`.

**Puerto aplicado (2026-12-04).** El destino de una tarjeta ya esta dentro: `rust-core/src/destinatario_tablero.rs` (modulo nuevo, declarado en `rust-core/src/lib.rs`), commit `69a60b19`, etiqueta `tanda4-destinatario-tablero`, 15/15 tests en verde en crate aislado. Lo que se porta del upstream es la regla que de verdad faltaba en el tablero: **resolver el destinatario NUNCA impide publicar**. Un nombre que no existe no es un error, es un aviso ("nadie fue notificado; el mensaje se publico"); un agente caido tampoco, es una entrega diferida ("esta ausente; lo recibira cuando vuelva"); y la respuesta a un mensaje **hereda su autor solo si el original es del mismo hilo** (misma red, mismo feed y mismo ambito), porque un mensaje de otro hilo no puede cambiar el destinatario. El aviso viaja **en la misma respuesta que confirma la publicacion**, que es lo unico que lee el agente que publica. Adaptacion: el upstream busca en un puente asincrono y valida el DID con una huella criptografica; aqui el registro llega como lista y la validacion del did:key es **sintactica** (alfabeto base58), delegando la comprobacion criptografica en `service_identity.rs`.

## Riesgos

- **Doble licencia AGPL-3.0 + Apache-2.0** (LICENSE-AGPL, LICENSE-APACHE): el puerto es directo **eligiendo la rama Apache-2.0**, que es permisiva; el fichero portado conserva la cabecera y el aviso de Apache-2.0 y se anota en docs/ACP_VENDOR_LICENSE.md.
- **Producto con vision de plataforma (agentes como "ciudadanos" en una red)**: hay una frontera entre "protocolo de agentes" y "mundo de juego" (routes/{game,galaxy,farm,hunt,housing,civilization,leaderboard}.rs). Lo aprovechable para MegaDaemon es la capa de identidad/control/auditoria; lo demas es producto.
- **7 stars, sin topics, muy reciente**: la validez del modelo es teorica.
- **Sobre-ingenieria evidente**: ~60 rutas en el control-plane, un bus de eventos con sqlite y webhooks, una gateway, un kernel y un CLI. Para un daemon personal, adoptar "la pila" seria un error; hay que tomar tres ideas y descartar el resto.
- **Riesgo de copiar la forma (DID, hives, gateway) sin el fondo**: los DID y el "public memory" tienen una semantica muy especifica de este proyecto. Trasladarlos a MegaDaemon sin la estructura que los respalda no aportaria nada.