# leeguooooo/chatgpt-use

- URL: https://github.com/leeguooooo/chatgpt-use
- License: MIT | Language: Rust | Stars: 70 | Last push: 2026-12-03
- Size: 59 files

Convierte tu suscripcion web de ChatGPT en un backend de agente de codificacion: sin clave de API y sin facturacion de Codex. Conduce la conversacion web ya autenticada a traves de chrome-use y la conecta a tu maquina.

## Que es

chatgpt-use es un motor unico (un canal a la conversacion web de ChatGPT: enviar mensaje, esperar respuesta, parsearla) expuesto de tres maneras segun quien pone el cerebro. Modo 1 sidekick: tu agente (Claude Code, Codex) sigue siendo el cerebro y delega una subtarea. Modo 2 brain: ChatGPT conduce las herramientas locales en un bucle de agente. Modo 3 drop-in: un shim compatible con la API de Anthropic para que Claude Code hable con ChatGPT.

## Stack

- Rust en src/ (29 ficheros) con dependencias minimas: clap, anyhow, serde, serde_json, tiny_http (servidor MCP local), walkdir, regex, sha2, base64, getrandom, jsonschema, signal-hook.
- El motor de navegador es externo (chrome-use, del mismo autor), no una dependencia Rust.
- Documentacion de contrato: docs/ con HTML, incluidos un documento de semantica de fallos (failure-semantics-corpus.md) y una guia de MCP.
- MIT.

## Arquitectura

src/main.rs posee **solo** la superficie de la CLI y el cableado de modulos; la implementacion vive en modulos hoja con un propietario cada uno, para que nunca colisionen. Los modulos: channel.rs (el motor compartido, el canal conduzido por chrome-use: localizar el binario, elegir el navegador, abrir chatgpt.com, esperar al compositor, enviar y esperar a que desaparezca el control de streaming), cli.rs (las definiciones de argumentos, propiedad del orquestador; los modulos de comando las consumen pero no las modifican), delegation.rs, ledger.rs, oauth.rs y cmd/.

src/delegation.rs es la pieza masued paradigmatico: en vez de hacer que el ChatGPT web finja ser una herramienta, el contexto se recoge localmente, se entrega a ChatGPT como un **paquete de delegacion tipado** (remitente: una maquina, no una persona) y se parsea una respuesta estructurada estricta con un veredicto legible por maquina. El ejecutor (Codex o Claude Code) solo consume paquetes; el ChatGPT web nunca edita ficheros directamente. Los tipos publicos estan congelados en la fase 0.

src/ledger.rs es un registro de eventos solo-append en JSONL bajo el directorio de configuracion del usuario: una linea JSON por evento (version, marca de tiempo, tipo y datos). La escritura nunca bloquea ni hace fallar la tarea; un error del registro solo avisa.

src/oauth.rs implementa un proveedor OAuth 2.1 de codigo de autorizacion con PKCE S256 para el servidor MCP, disenado para un unico operador: la contrasena de propietario de recurso es el propio secreto compartido del MCP (impreso al arrancar), que el formulario del navegador recoge durante el paso de autorizacion. El estado vive en memoria del proceso y no sobrevive a un reinicio.

## Las tres mejores ideas

1. **Paquete de delegacion tipado, con el modelo web jamas tocando ficheros.** La idea: el contexto se recoge en local, se entrega al modelo web como un paquete estructurado cuyo remitente es una maquina, y la respuesta se parsea con un veredicto legible por maquina; el ejecutor real es el unico que aplica cambios. Por que es buena: separa la capacidad de razonar del acceso al sistema, de modo que un modelo que opera sobre una pagina web no puede ejecutar nada por accidente. Es el patron correcto para delegar a un proveedor sin capacidades. Donde esta: src/delegation.rs (la construccion del paquete de delegacion y el parseo de la respuesta estructurada, con los tipos congelados).

2. **Ledger de eventos solo-append que nunca bloquea la tarea.** La idea: todo lo que se pregunta, se delega o se entrega se anota como una linea JSON (version, marca de tiempo, tipo, datos) en un fichero JSONL; si la escritura falla, se avisa y se sigue. Por que es buena: da una traza auditable de las decisiones del agente sin convertir la auditoria en un punto de fallo, que es el error clasico de poner el log en el camino critico. Donde esta: src/ledger.rs (record y record_to, con la nota explicita de que un error del ledger solo avisa).

3. **Modulo hoja con un unico propietario y una CLI que solo cablea.** La idea: main.rs no tiene logica, solo composicion; cada modulo (channel, cli, delegation, ledger, oauth, y los modulos de comando) es una hoja con un propietario, y la documentacion del modulo lo dice de forma explicita. Por que es buena: en un repo con agentes escribiendo en paralelo, la propiedad exclusiva por fichero evita los conflictos de integracion, que es el problema real de este tipo de proyectos. Donde esta: src/main.rs (la nota de que posee la superficie de la CLI y el cableado unicamente) y src/cli.rs (los modulos de comando consumen las estructuras pero no modifican el fichero).

## Qué podría tomar MegaDaemon

- El **paquete de delegacion tipado** es exactamente lo que necesita `rust-core/src/delegate.rs` y `subagentes.rs`: cuando MegaDaemon delega en un agente sin permisos (o en un proveedor remoto), debe entregar un paquete con la identidad del remitente (maquina, agente, sesion) y un esquema de veredicto que se pueda parsear y validar antes de aplicar nada. El principio de que el ejecutor es el unico que aplica cambios es un gate natural en `rust-core/src/gates.rs`.
- El **ledger solo-append** encaja con `rust-core/src/recordings.rs` y con `state_dir.rs`: un JSONL de eventos (tipo, marca de tiempo, datos) que nunca bloquea. Es el formato que ya usan varios proyectos de la campaign, asi que hay convergencia natural.
- La **propiedad exclusiva por modulo** es un proceso, no codigo: en MegaDaemon, con 265 modulos y un enjambre de agentes, conviene declarar explicitamente quien escribe cada fichero de `rust-core/src/`.

- **Puerto directo:** `src/delegation.rs` (`DelegationPacket`) -> `rust-core/src/delegate.rs`.
- **Puerto directo:** `src/ledger.rs` (`record`) -> `rust-core/src/recordings.rs`.
- **Puerto directo:** `src/receipt.rs` (`Receipt`) -> `rust-core/src/call_recorder.rs`.
- **Puerto directo:** `src/structured.rs` (`Schema`) -> `rust-core/src/board_schema.rs`.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Riesgo de terminos de servicio, alto**: la tecnica central es conducir una sesion web autenticada de ChatGPT para usarla como backend de agente sin pagar tokens de API. Eso es, por definicion, usar el servicio fuera de su cliente previsto. MegaDaemon tiene una relacion delicate con Antigravity (`antigravity_gateway.rs`, `antigravity_endpoint.rs`) y con los limites que ya ha identificado (cuentas baneadas por usar el login fuera de Antigravity). **No se debe replicar este modo en MegaDaemon**; si acaso, la leccion utilizable es la positiva: separar el motor de razonamiento del acceso al sistema.
- **Dependencia fuerte de chrome-use**: no es una dependencia Rust sino un binario externo cuyo contrato (esperar al compositor, detectar el fin del streaming) puede cambiar sin aviso. La logica de parseo del DOM es fragile por naturaleza.
- **Credenciales en el navegador**: la sesion web autenticada es el activo mas valioso del usuario; cualquier fuga en la extension es una fuga de la cuenta completa. El ledger y la ausencia de tuneles son buenas practicas.
- **Estado OAuth en memoria**: los tokens no sobreviven al reinicio, lo que es simple y seguro, pero obliga a reautorizar en cada arranque del servidor MCP.
