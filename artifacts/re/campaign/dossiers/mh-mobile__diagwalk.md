# mh-mobile/diagwalk

- URL: https://github.com/mh-mobile/diagwalk
- License: Apache-2.0 | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 30 files

Lee un diagrama de arquitectura (archify) en la terminal: se avanza paso a paso, se siguen relaciones, se abre el codigo detras de cada caja y se le pregunta al agente justo por el punto que estas mirando. Es una skill para Claude Code y Codex.

## Que es

diagwalk es un lector de diagramas en TUI (ratatui) que convierte un diagrama en un objeto navegable. El flujo es: el agente investiga el tema, escribe un diagrama archify y lo abre junto a la conversacion; el usuario recorre el diagrama con el teclado, ve la evidencia (las lineas de codigo de las que salio cada caja, en la revision del repo en que se hizo el diagrama), y pregunta en el punto exacto; la pregunta se envia al agente que hizo el diagrama.

## Stack

- Rust puro con solo tres dependencias: html5gum (parser HTML), ratatui (TUI) y serde_json, mas unicode-width. 30 ficheros en total: src/ con ask.rs, canvas.rs, chat.rs, code.rs, finish.rs, graph.rs, link.rs, main.rs, mcp.rs, page.rs, svg.rs, talk.rs y text.rs.
- Node.js 18+ y archify como dependencia externa.
NaN
- Apache-2.0.

## Arquitectura

El nucleo son cuatro piezas con responsabilidades muy separadas:

- src/canvas.rs: el renderizador. Compone el diagrama sobre una rejilla de celdas de caracter; el enum Ink distingue la parte izquierda y la derecha de un caracter de doble ancho (Tail), y hay una funcion de relacion de aspecto donde una fila cuenta como dos columnas de alto. **El presupuesto de celdas es explicito**: un limite de dos millones de celdas, con degradacion a un per mas grueso cuando el diagrama no cabe, porque un diagrama de 201 por 100000 celdas tardaba mas de 30 s y 1,5 GB.
- src/graph.rs: la navegacion. reach devuelve las cajas y lineas alcanzables en una direccion (aguas arriba, aguas abajo), near las contiguas, among las lineas entre un conjunto de nodos, route el camino mas corto entre dos nodos, y toward la caja mas cercana en una direccion.
- src/code.rs: la evidencia. Lee el fichero **en la revision** en que se hizo el diagrama, no el arbol de trabajo actual, y acota la longitud de cada linea (500 caracteres) porque un fichero minificado puede ser una linea de megabytes; la ruta nunca sale de la carpeta indicada y un repositorio sin arbol de trabajo se trata aparte.
- src/ask.rs: el envio de preguntas al agente, con la regla clave de que **para una pregunta profunda se bifurca la conversacion** que hizo el diagrama (se copia con la opcion de reanudar y bifurcar sesion; no se escribe en la original y la copia no se conserva). Para Claude las herramientas se reducen a lectura, busqueda y glob, y solo dentro de la carpeta de trabajo; para Codex, cuyas herramientas no se pueden quitar, se ejecuta en un sandbox de solo lectura.

src/chat.rs implementa el canal de vuelta: el servidor MCP de la conversacion abre un relay en un socket Unix con el pid en la ruta, y el texto recibido se mete en el buzon de mensajes de la conversacion mediante una variable de entorno que el propio producto define; el hijo lo envia, de modo que llega sin ser bloqueado incluso en modo permisivo. src/finish.rs redacta las notas finales a partir de las preguntas y respuestas, y distingue un borrador que ya no encaja con las preguntas actuales.

## Las tres mejores ideas

1. **Bifurcar la conversacion para preguntar en profundidad, sin tocar la original.** La idea: cuando el usuario hace una pregunta profunda sobre un punto del diagrama, no seContinua la conversacion original: se copia con la opcion de reanudar y bifurcar sesion, se sigue en la copia y la copia no se conserva; el original queda intacto. Por que es buena: permite explorar a fondo sin ensuciar la sesion que produjo el artefacto, y el agente puede leer el codigo real (con herramientas limitadas a lectura, dentro de la carpeta) para responder con fundamento. Es la semantica exacta que un daemon con motor de auto-mejora necesita para explorar sin prometer. Donde esta: src/ask.rs (la bifurcacion y la restriccion de herramientas) y src/chat.rs (el relay por socket).

2. **La evidencia se lee en la revision, no en el arbol de trabajo.** La idea: cuando el diagrama cita codigo, el codigo se lee en la revision del repositorio en la que el diagrama se hizo, con el limite de longitud de linea y la restriccion de que la ruta no sale de la carpeta del repo. Por que es buena: hace que la evidencia sea estable y verificable aunque el arbol de trabajo haya cambiado; es exactamente el problema que tienen los informes de analisis dinamico en MegaDaemon cuando el APK cambia entre la ejecucion y la redaccion del informe. Donde esta: src/code.rs (la lectura por revision, el limite de caracteres y la restriccion de ruta).

3. **Presupuesto explicito de celdas con degradacion, no fallo.** La idea: el renderizador tiene un tope de celdas y, cuando el diagrama no cabe, degrada la granularidad en la misma proporcion en vez de fallar o de agotar memoria; el comentario del codigo documenta el caso medido (mas de 30 s y 1,5 GB). Por que es buena: es un patron general para cualquier renderer de contenido grande en un dispositivo con recursos limitados, y el numero esta justificado con una medicion, no con una intuicion. Donde esta: src/canvas.rs (el limite de celdas y el calculo de degradacion).

## Qué podría tomar MegaDaemon

- La **bifurcacion de sesion** es la idea de mayor valor para `rust-core/src/acp_sesion_store.rs` y `rust-core/src/agent_loop.rs`: cuando el motor de auto-mejora (`agent_mejora.rs`) quiera explorar una hipotesis, debe poder crear una sesionHija a partir de la actual, dejarla hacer su trabajo (con permisos reducidos) y descartarla, sin que la sesion padre se contamine. Eso da un patron seguro para el `meta_agent.rs`.
- La **evidencia anclada a una revision** encaja con `rust-core/src/re_engine.rs`, `re_decompilers.rs` y `rust-core/src/recordings.rs`: cada afirmacion de un informe de analisis dinamico deberia apuntar al artefacto exacto (hash y version) que la respalda, no al estado actual del dispositivo. Es la diferencia entre un informe auditable y una anotacion.
- El **presupuesto de celdas con degradacion** es el patron que falta en los renderizadores de `rust-core/src/webui.rs` y en los visores de grafo de `rust-core/src/mesh.rs`: con un tope de elementos y degradacion proporcional, en vez de intentar dibujar un grafo de diez mil nodos en un movil.

- **Puerto directo:** `src/ask.rs` (`ask`) -> `rust-core/src/delegate.rs`.
- **Puerto directo:** `src/graph.rs` (`reach`) -> `rust-core/src/agent_digest.rs`.
- **Puerto directo:** `src/canvas.rs` (`CELLS`) -> `rust-core/src/board.rs`.

## Riesgos


- **Licencia Apache-2.0**: permiso de copia claro; puerto directo, con la cabecera NOTICE y la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Muy atado a archify**: el formato de diagrama, el visor HTML y el concepto de evidencia dependen de una herramienta externa. La idea de la navegacion y de la evidencia es general; el resto no.
- **Dependencias de Claude Code y Codex**: el fork de sesion, el buzon por socket y la herramienta MCP usan interfaces internas de esos productos. Si esos productos cambian, diagwalk se rompe. Para MegaDaemon, que ya habla ACP con estos agentes (`rust-core/src/protocol_acp/`), el patron de "preguntar al agente que produjo el artefacto" es portable; el mecanismo concreto, no.
- **TUI de terminal**: la interfaz (ratatui, celdas de caracter) no aplica a la Web UI de MegaDaemon ni a su app movil. Solo las ideas de presupuesto, evidencia y bifurcacion sobreviven.
- **Madurez**: 0 estrellas, 30 ficheros, push reciente. Codigo pequeno y legible, lo cual es una ventaja para leerlo y una falta de validacion en produccion.
