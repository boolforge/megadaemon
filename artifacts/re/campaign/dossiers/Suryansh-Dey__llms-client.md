# Suryansh-Dey/llms-client

- URL: https://github.com/Suryansh-Dey/llms-client
- License: unknown (no hay fichero LICENSE en el repositorio; la API devuelve null) | Language: Rust | Stars: 25 | Last push: 2026-11-28
- Size: 90 files (árbol HEAD; 44 en gemini/, 42 en openai-client/)

## Que es
Dos bibliotecas de Rust para clientes de IA: **gemini-client-api** (la API de Gemini de Google con gestion automática de contexto, llamada automática a funciones y generación automática de JSON Schema) y **open-client**, un cliente de cualquier API compatible con OpenAI (OpenAI, DeepSeek, Ollama, vLLM, OpenRouter, Groq, Gemini) cambiando solo la URL base.
La gestion de contexto es automática y configurable: el historico de la sesión se mantiene bajo control mediante un OverflowHandler que se elige en tiempo de ejecución.
El README avisa en la primera línea que el proyecto gemini-client-api esta **en modo mantenimiento o archivado**, con menos actualizaciones esperadas.
Va dirigido a quién quiere un cliente de LLM con gestion de contexto y tools ya resueltas, sin montar el bucle a mano.

## Stack
- **Rust** con dos crates: gemini-client-api y open-client (con su crate de macros de procedimiento open-client-proc-macros).
- **reqwest** como feature opcional en open-client, y soporte de **WASM** con default-features = false (las peticiones HTTP no son Send en wasm32 y el código lo refleja).
- **serde** con deserialización deliberadamente permisiva de los campos extra del proveedor.
- Sin dependencias de framework: la API sigue el estilo de una petición en streaming (por ejemplo, Actix con Result<Bytes, Error>).

## Arquitectura
- **OverflowHandler como estrategia enchufable** (gemini/src/gemini/types/sessions.rs y openai-client/src/chat/session.rs): un trait con ~fn handle(&mut self, history: &mut HistoryTrimmer) -> bool~, donde devolver true significa "la poda por defecto también debe aplicarse"; el handler por defecto conserva solo los ultimos chats (history_limit), y hay alternativas como un **Compactor que hace que el modelo resuma** el historico o un **presupuesto de tokens usando el usage de las respuestas**. Se elige en tiempo de ejecución con ~Session<Box<dyn OverflowHandler>>~.
- **El handler se llama cada vez que se añade un chat a la sesión**, **incluido cuando se concatena al ultimo chat**, no solo cuando crece de forma significativa.
- **Macro de procedimiento que deriva el schema de la herramienta de una funcion de Rust** (openai-client/open-client-proc-macros/src/lib.rs): el atributo ~#[openai_function]~ genera el schema y un método ~execute~ que la invoca con argumentos JSON; los requisitos son explicitos (argumentos de tipo propio que implementen OpenAISchema, sin referencias; puede ser async; puede devolver Result).
- **La clave de API se enmascara en Debug**, de modo que no puede filtrarse por un log ni por el mensaje de un panic (openai-client/src/chat/client.rs).
- **Parseo permisivo de los campos propios del proveedor**: en el uso de tokens y en cada delta del stream hay un ~extra: Map<String, Value>~ con serde(flatten) que recoge lo que no es parte de la especificacion; al fusionar deltas, **las listas se concatenan y los demas valores conservan el primero**, y los fragmentos de un bloque de reasoning_details de OpenRouter se unen en una sola entrada.
- **Motivos de parada tipados** (openai-client/src/chat/completion.rs): Stop, Length, ToolCalls, ContentFilter, el FunctionCall obsoleto que se conserva, y ~#[serde(other)] Other~ para los motivos que envia un servidor y no estan en la especificacion de OpenAI.
- **reasoning_content** se parsea y se conserva en el mensaje del asistente, igual que el contenido.
- **Validación del emparejamiento de llamadas y resultados**: la sesión comprueba que el resultado de una herramienta corresponde a una llamada sin responder del ultimo mensaje del asistente ("No unanswered tool call with id ... in the last assistant message") y que el resultado es serializable.
- **Errores tipados del dominio**, por ejemplo FunctionResponseAfterUser, que explica que la respuesta de una funcion debe ir después de un prompt del modelo y no al principio de la sesión.
- **Opciones con el estilo de Command**: se definen por métodos con su nombre plano que toman y devuelven &mut Self, y los getters llevan prefijo get_.
- Coste de la petición expuesto cuando el servidor lo dice: el campo extra incluye el cost de OpenRouter en sus créditos.

## Las tres mejores ideas
1. **La gestion de contexto como estrategia enchufable, con tres políticas ya pensadas.** El OverflowHandler por defecto podla por ventana deslizante, un Compactor que hace resumir el historico al modelo y un presupuesto de tokens basado en el usage real de las respuestas; y devolver true desde el handler significa "aplica también la poda por defecto", de modo que las políticas se pueden combinar en vez de elegir una. *Por que es buena:* la compactacion de contexto es donde un agente gasta más tokens de los que cree, y tenerla como política enchufable con criterio explícito (y con el coste real de la respuesta a la vista) es mucho mejor que un recorte oculto. Además el repositorio hace la eleccion en tiempo de ejecución, no en compilación. *Donde esta:* gemini/src/gemini/types/sessions.rs (el trait OverflowHandler y el HistoryTrimmer) y openai-client/src/chat/session.rs (el Compactor y el presupuesto por usage).
2. **El schema de la herramienta derivado de la firma real de la funcion de Rust, con una macro que genera también el ejecutor.** ~#[openai_function]~ extrae la descripción de los comentarios de documentación, genera el JSON Schema y produce un método ~execute~ que invoca la funcion con los argumentos del modelo. *Por que es buena:* elimina la duplicacion (el schema y el ejecutor se desincronizan constantemente cuando se escriben a mano) y hace que añadir una herramienta sea escribir una funcion. *Donde esta:* openai-client/open-client-proc-macros/src/lib.rs (extract_doc_comments, la construcción de properties y required).
3. **La depuración de los campos extra del proveedor, con reglas de fusion explícitas.** Cada delta del stream trae un mapa plano de lo que no es parte de la especificacion, y al fusionarlos las listas se concatenan, los demas valores conservan el primero y los fragmentos de reasoning_details se unen en una sola entrada. *Por que es buena:* es lo que permite que el mismo cliente hable con OpenRouter, Gemini, DeepSeek y vLLM sin casos especiales por proveedor, sin perder información y sin inventar una forma canonica única. *Donde esta:* openai-client/src/chat/stream.rs (la deserialización de los deltas y las reglas de fusion) y openai-client/src/chat/completion.rs (el usage con extra aplanado).

Extra: la **clave de API enmascarada en Debug** es un detalle de una línea que evita la fuga más común en un cliente de LLM.

## Qué podría tomar MegaDaemon
- **rust-core/src/compaction_epoch.rs + rust-core/src/contexto.rs**: la idea de la **política de contexto enchufable, combinable y con el uso real a la vista** es la que más directamente encaja con el módulo de compactacion de MegaDaemon. Concreto: en compaction_epoch.rs, un trait de política (ventana deslizante, resumen por modelo, presupuesto por tokens del usage) que el motor elige en runtime y que informa de lo que ha hecho. Ganancia: el presupuesto de contexto deja de ser un número magico y pasa a ser una decisión declarativa y medible.
- **rust-core/src/mcp_server.rs + rust-core/src/tool_policy.rs**: la idea de **derivar el schema de la herramienta de la funcion de Rust que la implementa** es aplicable a las tools de MegaDaemon: un atributo o un registro único donde la funcion y su schema no puedan desincronizarse.
- **rust-core/src/llm_gateway.rs + rust-core/src/provider_catalog.rs**: la idea del **parseo permisivo de campos extra con reglas de fusion explicitas** es aplicable al gateway multi-proveedor de MegaDaemon (que ya habla con Antigravity, Codex, Claude y relays): un mapa plano de extras por proveedor con reglas de fusion comunes.
- **rust-core/src/provider_retry.rs**: la idea de **tipos de fin de turno con variante "otro" para lo que envia un servidor y no esta en la especificacion** es aplicable: el reason de parada del proveedor debe poder ser "lo que sea", sin romper el parser.
- **rust-core/src/api_key.rs + rust-core/src/secretos.rs**: la idea de **enmascarar la clave en Debug** es directamente aplicable a las estructuras de credenciales de MegaDaemon.

**Puerto directo:**

- `gemini/src/gemini/types/sessions.rs` (`OverflowHandler`) -> `rust-core/src/compaction_epoch.rs`. (reimplementar: no hay permiso de copiar)
- `openai-client/open-client-proc-macros/src/lib.rs` (`openai_schema`) -> `rust-core/src/mcp_server.rs`. (reimplementar: no hay permiso de copiar)
- `openai-client/src/chat/stream.rs` (`Delta`) -> `rust-core/src/llm_gateway.rs`. (reimplementar: no hay permiso de copiar)

## Riesgos
- **Sin fichero LICENSE en la raiz**: no hay cesion de derechos, asi que **no hay permiso de copiar**; el puerto pratico es **reimplementar** la idea (200-400 lineas por idea) en rust-core/src/, citando la ruta upstream como referencia.
- **El crate de Gemini esta archivado o en mantenimiento** y el README lo dice en la primera línea: la parte con más funciones (contexto automático, function calling automático, JSON Schema automático, visión, ejecución de código) no va a recibir arreglos, y su API puede quedar obsoleta frente a la de Google.
- **Dos crates en un repositorio con bastante solape**: gemini-client-api y open-client comparten objetivos pero no código; quién lo use tendrá que elegir uno y asumir el mantenimiento.
- **El gestion de contexto por Compactor gasta tokens** para ahorrar tokens, y el presupuesto por usage depende de que el proveedor informe bien del uso.
- **25 estrellas y push reciente**: adopción moderada; el valor esta en los tres patrones (política enchufable, schema derivado, extras permisivos).
