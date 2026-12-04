# ChesterRa/cccc

- URL: https://github.com/ChesterRa/cccc
- License: Apache-2.0 | Language: Rust | Stars: 1360 | Last push: 2026-12-02
- Size: 3550 files

Coordina agentes de codificacion como un chat de grupo: Claude Code, Codex y otros comparten un Grupo, reparten el trabajo, se revisan entre si y todo queda en el registro. Las preguntas que necesitan tu respuesta se acumulan bajo Waiting for you.

## Que es

CCCC es un orquestador multi-agente local-first. El Grupo es la unidad de coordinacion: mensajes y eventos van a un ledger solo-append, con sus tareas y su contexto compartido, de modo que el trabajo sobrevive a reinicios. El daemon es uno solo y muchas entradas: Web UI, panel de estado de terminal, CLI, herramientas MCP y puentes de IM (Telegram, Slack, Discord).

## Stack

- Workspace Cargo con crates: cccc-daemon (638 ficheros, el nucleo), cccc-web (353, el servidor web), cccc-core (191), cccc-cli (126, con crossterm y ratatui para el panel), cccc-runtime (73), cccc-mcp (53), cccc-session-node (40, el nodo de sesiones), cccc-contracts (24, los contratos compartidos) y cccc-notebooklm (12), mas third-party/ (40).
- web/ con 1737 ficheros (frontend React/Vite con Tailwind, pdfjs y Mermaid), docs/ (137), scripts/ (33), docker/.
- Dependencias notables: axum, aes y cbc (cifrado del gateway de sesiones), ed25519-dalek (firmas), aws-lc-rs, chromiumoxide (navegador headless), teloxide (Telegram), dingtalk-stream, cookie, cron, fs2 (bloqueo de ficheros), directories, dunce, chrono y chrono-tz.
- resources/code_mode_runtime.js: un runtime de modo codigo en Node con vm.createContext, valores almacenados y un centinela de salida.
- Apache-2.0.

## Arquitectura

El daemon es el unico dueno del estado (CCCC_HOME, por defecto en el directorio del usuario, **fuera del repositorio**). El ledger es la fuente unica de verdad: mensajes, tareas y contexto compartido viven ahi y sobreviven a los reinicios.

El modelo de entrega tiene **tres semanticas explicitas**: Send intenta alcanzar al destinatario de inmediato; Send + Reply ademas sigue la respuesta; Mail espera en la bandeja de entrada del agente sin interrumpirle. Y el sistema registra como **hechos separados** la entrega, la lectura y la respuesta, que es lo que permite construir encima (por ejemplo, saber que algo llego pero nadie lo ha leido todavia).

Lo que necesita intervencion humana se acumula en la cola de Waiting for you, y se responde desde la Web UI, desde un ordenador o desde un movil.

La colaboracion entre maquinas pasa por un **gateway de sesiones cifrado**: cccc-cli/src/args/session_nodes.rs describe la apertura del gateway con un ticket de emparejamiento, el puerto UDP a elegir por el sistema, la conexion de sesiones nativas a un hub, la lectura de un ticket de emparejamiento, y la revocacion de un dispositivo (los dispositivos emparejados siguen inscritos).

## Las tres mejores ideas

1. **Entrega, lectura y respuesta son tres hechos separados, con tres semanticas distintas.** La idea: el sistema no tiene un unico concepto de mensaje entregado; distingue el envio inmediato, el envio que ademas espera y rastrea la respuesta, y el correo que espera en la bandeja sin interrumpir al agente. Por que es buena: modela la realidad de la coordinacion multi-agente, donderecepcion y acuse de recibo son cosas distintas, y permite construir encima (columnas de bandeja, recordatorios, deteccion de bloqueos) sin adivinar. Donde esta: el nucleo de mensaje/entrega del daemon y su exposicion en la Web UI y en las herramientas MCP.

2. **Polling adaptativo: rapido cuando llegan mensajes en fila, lento cuando esta ocioso.** La idea: el tiempo entre sondeos depende del estado: un receptor que acaba de pedir la siguiente entrega y la recibio vacia espera un intervalo largo (mas lento, para no molestar al daemon), mientras que un receptor al que llegan mensajes en fila los recoge uno detras de otro con un intervalo corto. El codigo documenta tambien la razon del intervalo de aviso (que en una version concreta de Claude Code, los eventos de monitor se fusionan si llegan cerca y se descartan pasado cierto ritmo de salida). Por que es buena: es un compromiso medido entre latencia y carga, con la medicion explicada, y es directamente portable a cualquier cola de mensajes. Donde esta: crates/cccc-cli/src/commands/sessions.rs (los intervalos de sondeo y de recepcion, y la nota sobre la fusion de eventos de monitor).

3. **Emparejamiento por ticket de un solo uso para enlazar maquinas.** La idea: el gateway de sesiones cifrado no se abre por una clave permanente compartida, sino que el daemon emite un **ticket de emparejamiento** de un solo uso que la otra maquina consume por la entrada estandar; se puede revocar un dispositivo sin desinscribir al resto, y la inspeccion de los dispositivos emparejados no expone claves ni secretos de emparejamiento. Por que es buena: es el modelo correcto para dar acceso entre maquinas de un usuario, y evita el antipatron de una clave compartida de larga vida. Donde esta: crates/cccc-cli/src/args/session_nodes.rs y crates/cccc-session-node/.

## Qué podría tomar MegaDaemon

- El **modelo de entrega en tres niveles** es la idea mas fuerte para `rust-core/src/cola_mensajes.rs` y `channel.rs`: MegaDaemon ya tiene cola de mensajes entre el daemon, la Web UI y los agentes; separar entrega, lectura y respuesta como hechos auditables (en `rust-core/src/recordings.rs`) permitiria saber que un agente recibio una tarea y no la ha tocado, que es informacion operativa valiosa. El equivalente de Waiting for you es `rust-core/src/board.rs` con su columna de bloqueos.
- El **polling adaptativo** encaja con el canal del movil (`rust-core/src/movil/canal.rs`) y con la Web UI (`webui.rs`): el estado actual de la sesion (trabajando o inactivo) puede decidir la frecuencia de sondeo, como hace cccc entre el intervalo corto y el largo.
- El **emparejamiento por ticket** es applicable a `rust-core/src/mesh.rs` y a `rust-core/src/movil/conectar.rs`: cuando el movil y el PC se enlazan, el mecanismo de un ticket de un solo uso revocable es mejor que una clave compartida permanente, y encaja con la disciplina de `rust-core/src/secretos.rs`.

- **Puerto directo:** `crates/cccc-contracts/src/message.rs` (`MessageMode`) -> `rust-core/src/cola_mensajes.rs`.
- **Puerto directo:** `crates/cccc-daemon/src/server_events_stream.rs` (`POLL_INTERVAL`) -> `rust-core/src/eventos.rs`.
- **Puerto directo:** `crates/cccc-core/src/direct_pairing.rs` (`invite_checked`) -> `rust-core/src/acp_sesion_store.rs`.

## Riesgos


- **Licencia Apache-2.0**: permiso de copia claro; puerto directo, con la cabecera NOTICE y la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Cifrado propio**: el crate usa aes y cbc (y ed25519-dalek para firmas) directamente, en vez de una libreria de alto nivel auditada. CBC no es autenticado; para un gateway de sesiones cifrado, un modo sin autenticacion es un riesgo real de manipulacion. MegaDaemon ya tiene `rust-core/src/argon2.rs`, `cert_vault.rs` y `signing_vault.rs`: **no se debe copiar el esquema de cifrado**, solo la idea del emparejamiento por ticket.
- **Puentes de IM**: enviar el estado de un grupo a Telegram o Slack implica fugas de contexto del proyecto a terceros. Es una decision de producto con implicaciones de privacidad que MegaDaemon deberia tener en cuenta antes de expose en su Web UI (`webui.rs`) o en sus bridges de mensajeria (`comms_automation.rs`, `messaging`).
- **Escala del repo**: 3550 ficheros, 1737 solo en el frontend web, 638 en el daemon. La dispersion es alta; el valor esta en los tres modelos (entrega, polling, ticket), no en la estructura.
- **Madurez relativa**: 1360 estrellas y push reciente; es de los proyectos mas activos del lote, lo cual da confianza en las ideas pero tambien significa que el codigo cambia rapido.
