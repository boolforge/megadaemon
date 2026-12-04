# whshang/herdr-mcp

- URL: https://github.com/whshang/herdr-mcp
- License: MIT (declarada en el README) | Language: Rust | Stars: 11 | Last push: 2026-12-03
- Size: 668 files

Convierte cualquier IA web (ChatGPT, Claude, Grok) en un cliente de MCP que opera sobre **tu** ordenador: lee y escribe ficheros, usa git, corre comandos y tests, y ademas agenda agentes de codificacion locales y los coordina entre varios ordenadores mediante un relay en el borde de Cloudflare y una extension de navegador.

## Que es

herdr-mcp es el puente inverso al habitual: en lugar de que un agente local llame a un modelo, es un modelo web (que vive en el navegador del usuario) que llama a un servidor MCP en el PC del usuario. El resultado es que Claude Code, Codex o cualquier otro agente instalado puede invocarse desde la web de ChatGPT, y la respuesta vuelve a la conversacion.

## Stack

- Workspace Cargo con crates: crates/herdr-mcp/ (el nucleo MCP, 165 ficheros), crates/herdr-relay/, mas edge/ (el Worker de Cloudflare, 90), extension/ (extension MV3 del navegador, 57), contracts/, bin/, relay/, tests/ (87), docs/ (157, con i18n en 4 idiomas) y assets/.
- Dependencias del nucleo: axum, hyper, hyper-util, tokio, tokio-tungstenite, futures-util, reqwest con rustls, serde/serde_json, rusqlite, ed25519-dalek (firmas), sha1/sha2, sigstore-verify y sigstore-trust-root (verificacion de firma), x509-cert, security-framework, icu_normalizer, image, regex, url, getrandom, libc, rustix, interprocess, lnks, windows-sys, plist, semver, base64, time.
- La extension es JavaScript MV3 puro: extension/background.js, binding-core.js, browser-state.js, browser-state-store.js, artifact-capture-gate.js, account-display.js.
- El borde es un Cloudflare Worker (edge/cloudflare/), que en el plan gratuito basta; se puede usar workers.dev sin dominio propio.
- Instalacion por prompt: el usuario pega una instruccion al agente de codificacion local y este instala y configura todo, pausando solo ante los pasos que requieren intervencion humana.

## Arquitectura

El camino tipico es: extension (navegador) -> borde (Cloudflare Worker) -> relay -> herdr-mcp en el PC. El herdr-mcp expone el servidor MCP que la web consume como Connector MCP: la autorizacion OAuth se cierra con un **codigo de 6 digitos aprobado en la terminal local**, no en el navegador.

Del lado del navegador, la extension gestiona el "binding" entre la conversacion web y el agente local. extension/browser-state.js normaliza el estado (pane, workspace, agent, cwd, roots, tabs) y extension/browser-state-store.js lo persiste; extension/binding-core.js contiene una **funcion pura de decision de despertar** que, dado el estado previo y el tipo de evento (hello, working, settled), decide si hay que despertar al binding, y sirve como via de recuperacion cuando el content script MV3 se recarga mientras la pestana sigue abierta.

extension/artifact-capture-gate.js es la puerta de entrada del contenido capturado desde la pagina: extension/account-display.js solo permite mostrar y etiquetar cuentas con un formato plataforma-correo validado por expresiones regulares.

## Las tres mejores ideas

1. **Puerta de captura de artefactos con lista blanca de campos, de mimes y de tamano.** La idea: lo que se extrae de la pagina web no se acepta tal cual; un modulo de puerta define exactamente que campos pueden salir (identificador de conversacion, identificador de fichero, mime, bytes en base64 y hash sha256), limita los mimes de imagen a un conjunto concreto, acota el numero de caracteres base64 y exige que los identificadores casen con un patron estricto. Por que es buena: en un producto donde un modelo remoto pide ficheros de tu disco, la superficie de exfiltracion se define de forma declarativa y auditable en un solo sitio. Donde esta: extension/artifact-capture-gate.js (la constante de campos permitidos, el conjunto de mimes de imagen, el maximo de caracteres base64 y el patron de identificadores).

2. **Decision de despertar como funcion pura, con la sesion anterior como entrada.** La idea: en vez de que el background service worker decida reactivarse con estado implicito, hay una funcion pura que recibe el estado previo (estado y ultimo settling con su numero de secuencia y su marca de tiempo) mas el evento actual, y devuelve una decision (despertar o no) junto con el estado siguiente. Por que es buena: una funcion pura se puede testear exhaustivamente y, al llevar un numero de secuencia, detecta eventos perdidos o duplicados. Es ademas la via de recuperacion cuando la extension se recarga con la pestana viva. Donde esta: extension/binding-core.js (la funcion de decision de despertar).

3. **Aprobacion local del Connector, no en el navegador.** La idea: el Connector MCP de ChatGPT se autoriza con OAuth, pero la parte que concede acceso al disco se aprueba con un codigo de 6 digitos que se teclea en la terminal local, y el proxy queda configurado con un origen propio. Por que es buena: separa la identidad del navegador de la confianza del host, de modo que un token robado en la web no basta para tocar el ordenador. Donde esta: el flujo documentado en docs/i18n (instalacion y configuracion del Connector) y el comando de bootstrap del worker.

## Qué podría tomar MegaDaemon

- La **puerta de captura** es el patron que falta en el `adb_tool.rs` y en el tool de ficheros de `rust-core/src/`: antes de que un dato del movil o del disco salga hacia un proveedor remoto, un gate con lista blanca de campos, mimes y tamanos,maximo, y hash. `rust-core/src/gates.rs` y `rust-core/src/tool_policy.rs` son el sitio natural; `rust-core/src/secretos.rs` y `crypto_scan.rs` son los aliados naturales (redaccion y deteccion de fugas).
- La **decision de despertar como funcion pura con numero de secuencia** encaja con el nucleo de eventos de MegaDaemon: `rust-core/src/channel.rs`, `service_bus.rs` y `cola_mensajes.rs` podrian llevar ese patron, de forma que la Web UI (`webui.rs`) y el movil (`movil/canal.rs`) reanuden conexiones sin duplicar eventos tras una reconexion.
- La **aprobacion local con codigo** es relevante para `rust-core/src/protocol_acp/permisos.rs`: el handshake de permisos de ACP podria exigir una confirmacion en el dispositivo (movil) y no solo en la sesion de escritorio.

- **Puerto directo:** `extension/artifact-capture-gate.js` (`ALLOWED_FIELDS`) -> `rust-core/src/tool_policy.rs`.
- **Puerto directo:** `extension/binding-core.js` (`wake`) -> `rust-core/src/agent_loop.rs`.
- **Puerto directo:** `extension/binding-core.js` (`SETTLED_STATUSES`) -> `rust-core/src/gates.rs`.

## Riesgos


- **Licencia MIT declarada en el README**: permiso de copia claro, aunque el arbol no tiene fichero LICENSE propio (el unico LICENSE es el de una skill vendorizada), asi que el aviso de licencias del daemon cita la declaracion del README.
- **Riesgo de seguridad estructural**: el producto da a un modelo remoto acceso a ficheros, git y comandos del host. Mitigaciones visibles (lista blanca de artefactos, codigo de 6 digitos, ed25519, sigstore) pero un fallo en la puerta de captura es un fallo total. Cualquier adaptacion en MegaDaemon (`sandbox_linux.rs`, `script_sandbox.rs`, `tool_policy.rs`) debe heredar esas mitigaciones, no solo la idea.
- **Dependencia de un borde de terceros**: Cloudflare Workers con plan gratuito es el punto unico de fallo y de confianza. En un daemon movil, depender de un relay externo para alcanzar el host es una decision de arquitectura que MegaDaemon deberia evitar (`mesh.rs` existe justo para eso).
- **Complejidad de la extension MV3**: los service workers de MV3 mueren y el estado se pierde; el propio codigo lo reconoce con sus timeouts (creacion de contenido, despacho, handshake de scope) y con su via de recuperacion. Es una fuente de bugs silenciosos.
- **Codigo en chino y en ingles mezclado**: el proyecto es bilingue (docs/i18n); no hay problema tecnico, si de mantenimiento.
