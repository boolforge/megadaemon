# ad-si/cai

- URL: https://github.com/ad-si/cai
- License: ISC | Language: Rust | Stars: 206 | Last push: 2026-12-01
- Size: 43 files

CLI de alto nivel para tareas de IA. En vez de aprender prompts, escribir llamadas a API y montar pegamento entre herramientas, se escribe una frase y el comando hace lo que toca: generar imagenes, video, musica, extraer texto de un PDF, reescribir un texto pegado por la entrada estandar, o clasificar.

## Que es

cai traduce peticiones de alto nivel en llamadas a proveedor. Ejemplos del README: generar una imagen con OpenAI o con Gemini, generar video con Gemini, con xAI o con Black Forest Labs, generar musica con Lyria, hacer OCR de un PDF con Mistral, reescribir el texto que llega por la entrada estandar, y preguntar a un modelo de vision si algo es urgente o donde esta un objeto. Todo con la misma sintaxis, cambiando de proveedor con la opcion de modelo. La version mas interesante es que se pueden **preguntar a varios modelos a la vez**.

## Stack

- Rust con dependencias practicas: clap para la CLI, reqwest y tokio para la red, serde para los cuerpos, config y xdg para la configuracion y las rutas del sistema, color-print y textwrap para la salida, bat para paginar, pdf-extract para el OCR, rusqlite para el estado, image para las imagenes, globset e ignore mas grep-searcher para la busqueda, html2md, sha2, whoami, chrono y streamdown-parser con streamdown-render para el render de la respuesta en markdown.
- Estructura minima: src/agent/ (12 ficheros), src/cli_backend.rs, src/highlight.rs, src/lib.rs, src/main.rs, src/types.rs, src/typesafe.rs, src_templates/ y un solo binario.
- tests/ con assert_cmd y predicates para probar la CLI como usuario, no como funcion.
- ISC.

## Arquitectura

**src/cli_backend.rs** es la pieza clave: el enum Backend declara como se entrega una peticion a cada proveedor, con una variante para la API HTTP del proveedor (facturada por clave), otra para ejecutar el CLI oficial de Codex (facturado por la suscripcion de ChatGPT) y otra para el CLI de Claude Code. El documente explica en detalle la neutralizacion: Codex y Claude Code son agentes de programacion, asi que **para que se comporten como una simple llamada a modelo se sustituyen sus prompts de sistema, se desactivan todas las herramientas, y no se carga ni la configuracion del usuario ni las instrucciones del proyecto**. Es una idea limpia y reutilizable.

**src/main.rs** resuelve el comando de alto nivel a un backend, y trae un detalle de concurrencia que merece la pena: un limite de ficheros renombrados a la vez para no agotar descriptores de fichero ni golpear los limites de la API, y un **cerrojo estatico que serializa el paso de comprobar nombre libre mas renombrar**, de modo que dos tareas concurrentes no puedan elegir el mismo nombre destino. Es la condicion de carrera clasica de crear un fichero con nombre derivado del contenido, resuelta con la primitiva correcta.

**src/lib.rs** contiene la rutina que convierte un prompt en un nombre de fichero: minusculas, guiones bajos, palabras de relleno eliminadas y un maximo de caracteres. Tambien la deteccion de la extension de una imagen a partir de sus bytes magicos (con png por defecto, que es lo que devuelven OpenAI y Google) y el guardado de los bytes de medios en un fichero con nombre unico derivado de la marca de tiempo y del prompt.

**build.rs** genera tablas de equivalencia entre nombres de modelo y las IDs reales de cada proveedor: Google, Anthropic, Groq, Cerebras, Deepseek, Ollama, OpenAI, xAI, Mistral, Black Forest Labs, Perplexity y mas. Cada tabla distingue los modelos por defecto de las versiones concretas, y el codigo generado da atajos de CLI (por ejemplo, un atajo que equivale a un modelo concreto de un proveedor).

**src/types.rs** define el estado del comando de vision: las imagenes se anaden al estado con un nombre, se referencian en las preguntas con ese nombre entrecomillado, y se giran y escalan a un rango de pixeles por lado antes de mandarlas.

## Las tres mejores ideas

1. **Neutralizar un agente de programacion para que se comporte como una llamada a modelo.** La idea: para reutilizar una suscripcion (de ChatGPT o de Claude) como backend de inferencia de una tarea simple, se sustituye el prompt de sistema del CLI por uno propio, se desactivan todas sus herramientas y se evita cargar la configuracion del usuario y las instrucciones del proyecto. Por que es buena: convierte una CLI de agente en un endpoint de modelo sin tocar su codigo ni su configuracion, y garantiza que la herramienta no hara nada por su cuenta (no habra ediciones de ficheros ni ejecuciones de comandos de ningun tipo). Es un patron de contencion, no un truco. Donde esta: src/cli_backend.rs (el enum Backend y la descripcion de la neutralizacion).

2. **Cerrar la carrera entre comprobar el nombre y renombrar con un cerrojo explicito.** La idea: cuando varias tareas concurrentes derivan un nombre de fichero del prompt (con marca de tiempo y sanitizado), hay una ventana en la que dos pueden elegir el mismo destino; el codigo serializa ese par con un cerrojo estatico y ademas limita el numero de renombrados simultaneos. Por que es buena: es el patron correcto para cualquier creacion de fichero con nombre derivado, y es un fallo que solo aparece en produccion bajo carga. Donde esta: src/main.rs (el limite de renombrados concurrentes y el cerrojo que serializa la comprobacion y el renombrado).

3. **Equivalencias de modelo como tabla generada, con alias de una palabra.** La idea: en vez de escribir el identificador largo del modelo en cada llamada, el binario tiene tablas generadas en tiempo de compilacion con los nombres por defecto y las versiones concretas de cada proveedor, y ademas atajos de un solo token por combinacion de proveedor y modelo. Por que es buena: el identificador de modelo es la parte que mas se desactualiza de toda una API; generarla en compilacion desde una fuente unica y centralizada convierte el mantenimiento en una edicion de tabla y hace que la CLI sea estable para el usuario. Donde esta: build.rs (las tablas de equivalencia por proveedor) y src/types.rs (los atajos de CLI).

## Qué podría tomar MegaDaemon

- La **neutralizacion de un agente para usarlo como backend de inferencia** encaja con `rust-core/src/antigravity_endpoint.rs` y con `agent_adapters.rs`: cuando MegaDaemon quiere usar un agente externo como proveedor de texto (no como agente), debe poder anular sus herramientas y su prompt de sistema, de forma explicita y auditable, en lugar de confiar en que no hace nada.
- El **cerrojo entre comprobar y renombrar** es un patron que MegaDaemon necesita en varios sitios: `rust-core/src/apk_inventory.rs` y `backup_stream.rs` crean ficheros con nombres derivados del contenido. La leccion: la comprobacion y la creacion deben ser atomicas respecto a la concurrencia, y el limite de concurrencia evita agotar descriptores.
- Las **tablas de equivalencia generadas** encajan con `rust-core/src/model_catalog.rs` y `model_options.rs`: los identificadores de modelo y sus alias pueden estar en una fuente declarativa (JSON o TOML) que un build script o un comando de generacion convierta en codigo Rust, de forma que la UI y el daemon no puedan discrepar.

- **Puerto directo:** `src/cli_backend.rs` (`complete_via_codex`) -> `rust-core/src/agent_adapters.rs`.
- **Puerto directo:** `src/main.rs` (`RENAME_LOCK`) -> `rust-core/src/state_dir.rs`.
- **Puerto directo:** `build.rs` (`GOOGLE_MODEL_MAPPING_SRC`) -> `rust-core/src/model_catalog.rs`.

## Riesgos


- **Licencia ISC**: permiso de copia claro; puerto directo, con la cabecera de copyright y la atribucion en el aviso de licencias del daemon.
- **Zona de suscripciones, de nuevo**: una de las variantes de backend ejecuta el CLI de Codex y el de Claude Code para que la llamada la cubra la suscripcion y no una clave de API. Es la misma area que el resto de la tanda, con la misma advertencia para MegaDaemon (que tiene un historico documentado con Antigravity). La idea de **neutralizar** el CLI es sana y portable; la de **mezclar planes de pago** no debe adoptarse.
- **Dependencia de una tabla de modelos que se desactualiza**: la generacion en compilacion mejora el mantenimiento, pero la tabla en si queda vieja. El riesgo real es que un usuario invoque un modelo retirado y no entienda el error.
- **Rutas de configuracion por sistema (xdg)**: pensado para escritorio. En Android, el equivalente es el directorio de estado del daemon, que MegaDaemon ya resuelve con `rust-core/src/state_dir.rs`.
- **Madurez y alcance**: 206 estrellas y 43 ficheros; es un producto real y popular, con una superficie muy amplia de proveedores (mas de diez) y tipos de medio (imagen, video, musica, OCR). Para MegaDaemon, su valor real esta en los tres patrones, no en el catalogo de funciones.
