# oneness/OneLoop

- URL: https://github.com/oneness/OneLoop
- License: MIT | Language: Rust | Stars: 5 | Last push: 2026-12-02
- Size: 74 files (árbol HEAD; 44 en src/, 20 en raiz, 4 en project-map/)

## Que es
Asistente de programacion personal, escrito en Rust, que el autor recomienda reconstruir uno mismo ("I recommend you build your own coding agent") porque lo optimiza para su forma de resolver problemas.
Funciona como REPL con agents, herramientas, catálogo de modelos y proveedores (OpenRouter, OpenCode Go, Codex con suscripcion de ChatGPT, modelos locales vía llama.cpp), y admite ejecución de una sola vez (one-shot) o interactiva.
Incluye un generador de **mapa del proyecto** que valida las citas del modelo mental: cada afirmacion del documento apunta a un módulo, una arista o un hecho real del código.
Va dirigido a quién quiere un agente propio, con el catálogo de modelos en configuración y no compilado en el binario.

## Stack
- **Rust** con REPL basado en rustyline, tracing para logs, CLI con clap (subcomando login y modo one-shot leyendo de stdin o de argumentos).
- **Proveedores**: OpenRouter y OpenCode Go con clave de API, y Codex con login de suscripcion de ChatGPT en el navegador.
- **Modelos locales**: ./ols arranca el servidor local fijado.
- **Configuración** en ~/.oneloop/config.json (JSON, no structs de Rust).
- **project-map/** es un binario aparte que genera y valida el mapa del proyecto.

## Arquitectura
- **src/catalog.rs** define el catálogo: proveedores y los modelos que aloja cada uno; las URL y la clave se declaran una vez y los modelos se listan debajo; los alias son únicos entre proveedores, de modo que nombrar un modelo no obliga a nombrar su proveedor. El comentario es explícito: "No secrets here - a provider names the environment variable its key lives in, which is what keeps the file committable to dotfiles."
- **src/auth.rs** modela las credenciales por **tipo**, no por nombre de fichero: ApiKey (pegada una vez) y Oauth (concesión que se renueva al expirar), y el propio código explica que el tipo lo lleva el fichero, no el nombre con el que se archiva, porque un proveedor puede cambiar su forma de dejar entrar a los llamantes.
- **src/models.rs** mantiene el registro de modelos: los modelos de un mismo proveedor comparten un Arc, y por tanto comparten su pool de conexiones y sus credenciales; el activo se cambia con un AtomicUsize porque /model lo conmuta a través de una referencia compartida. El modo de reintento (Verbose o Silent) depende de si el turno puede imprimir en la terminal: un handoff en segundo plano no puede (la REPL posee stdin), así que su petición de fallback viaja a la REPL, que corre el selector en un límite de prompt.
- **src/messages.rs** define el modelo de mensajes con ToolCall, ToolResult y **reasoning_content** opcional, que se guarda y se reemite en turnos posteriores porque los modelos de razonamiento lo esperan.
- **src/agent.rs** construye el prompt de sistema una sola vez a partir del AgentSpec (directorio de work, herramientas, instrucciones y conversacion que conserva) y lo trata como "the fixed cost the context gauge has to carry"; guarda last_input_tokens que el servidor informo y, si no, estima.
- **src/app.rs** distingue el modo Interactive del OneShot (que por definicion es sin estado), resuelve el directorio de trabajo una vez al arrancar y usa ONELOOP_ORIGINAL_DIR para que un envoltorio diga donde estaba el usuario antes de cambiar de directorio.
- **project-map/main.rs** es la pieza más interesante: construye el grafo de módulos, la capa y el formato de salida, y **valida las citas** del documento (marcadores module/edge/fact) sin escribir nada en modo --check. El parser es específico del lenguaje pero vive junto al driver, y el documento se escribe a mano: "The page itself is authored; this tool never invents a sentence."

## Las tres mejores ideas
1. **Un generador que valida las citas de un documento contra el código real, y que nunca inventa una frase.** project-map/generate construye el mapa (módulos, aristas, exportaciones, imports, entradas) y comprueba que cada afirmacion del documento cita algo que existe; el propio texto dice que la pagina se redacta y la herramienta no redacta. *Por que es buena:* es la forma de que la documentación de un proyecto no se degrade en mentiras: el mapa es generado y verificable, y la prosa es humana pero auditada. *Donde esta:* project-map/main.rs (los campos module/edge/fact, la funcion de validación de citas y el modo --check).
2. **El tipo de credencial lo lleva el dato, no el nombre del fichero.** src/auth.rs lo dice sin rodeos: "Which kind it is is the type the file itself carries, not the name it is filed under - a provider is free to change how it lets callers in, and several already have." *Por que es buena:* credenciales que caducan y proveedores que cambian de método de acceso son la norma; un esquema que ata el significado al nombre del fichero se rompe solo. *Donde esta:* src/auth.rs (Credential::ApiKey, Credential::Oauth, OauthEntry) y el enum de la discriminacion.
3. **La llamada de herramienta malformada se entrega igualmente al ejecutor, para poder contestar al modelo.** src/messages.rs lleva parse_error con el motivo: "The call still has to reach the executor: the API owes a result for every call it sent, and the model has to be told what was wrong before it can send a better one." *Por que es buena:* en el bucle de herramientas, una llamada con argumentos indecodificables que se descarta rompe el turno; devolver el error como resultado de la herramienta es lo que exige el protocolo y lo que permite al modelo corregirse. *Donde esta:* src/messages.rs (el campo parse_error de ToolCall) y el ejecutor de herramientas.

Extra: la idea de **elegir el proveedor por el protocolo que habla** ("naming the protocol has already named the credentials") es una forma elegante de reducir el número de campos del catálogo y de evitar combinaciones invalidas.

## Qué podría tomar MegaDaemon
- **rust-core/src/re_engine.rs + rust-core/src/re_ir.rs + rust-core/src/code_ast.rs**: la idea del **mapa del proyecto generado y validado, con citas verificadas** es de las más útiles del lote para MegaDaemon, que tiene un motor de RE y un IR proprios. Concreto: en re_ir.rs, generar el mapa de módulos y aristas y validar que cada afirmacion de la documentación (docs/ y el README del repo) cita un artefacto real; en CI, fallar si hay una cita rota. Ganancia: la documentación técnica de MegaDaemon deja de ser una promesa y pasa a ser un artefacto verificado.
- **rust-core/src/provider_catalog.rs + rust-core/src/api_registry.rs**: la idea de la **configuración como JSON sin secretos**, donde el proveedor nombra la variable de entorno donde vive su clave, hace que el catálogo sea versionable en dotfiles y auditable. Concreto: en provider_catalog.rs, sustituir cualquier clave embebida por el nombre de la variable de entorno; los secretos se resuelven en runtime desde secretos.rs.
- **rust-core/src/credenciales.rs + rust-core/src/service_identity.rs**: la idea de **discriminar el tipo de credencial por el dato** (clave pegada frente a concesión renovable) y no por el proveedor, evita que un proveedor que cambia su forma de acceso rompa el almacen. Concreto: un enum en credenciales.rs con la discriminacion en el propio registro.
- **rust-core/src/protocol.rs + rust-core/src/mcp_server.rs**: la idea de **entregar al ejecutor incluso las llamadas malformadas, con el parse_error como resultado**, es directamente aplicable al bucle de herramientas de MegaDaemon: una tool call con argumentos invalidos debe producir un resultado de error para el modelo, no desaparecer. Concreto: en protocol.rs, el camino de error debe pasar por el mismo canal que el resultado de éxito.
- **rust-core/src/model_options.rs + rust-core/src/llm_gateway.rs**: la idea de la **selección de fallback que viaja a la REPL** porque el handoff en segundo plano no puede imprimir, es un detalle de UX real: MegaDaemon tiene delegación en segundo plano (delegate.rs) y debería poder preguntar al usuario que modelo usar sin robarle el stdin.

**Puerto directo:**

- `project-map/main.rs` (`citations`) -> `rust-core/src/re_engine.rs`.
- `src/auth.rs` (`Credential`) -> `rust-core/src/provider_catalog.rs`.
- `src/messages.rs` (`ToolCall`) -> `rust-core/src/credenciales.rs`.

## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Proyecto personal y opinionado**: el README pide explícitamente "No pull requests" y recomienda construir el propio agente; el valor esta en los patrones, no en el producto.
- **Ruta de configuración en el home del usuario**: ~/.oneloop/config.json y .oneloop/ en el directorio de trabajo; el propio código tiene cuidado de no crear .oneloop/ cuando el prompt corrio en un directorio cualquiera (modo one-shot), lo que es una buena senal de disciplina pero también un aviso de los efectos colaterales en disco.
- **5 estrellas y push muy reciente**: sin adopción ni issues; el diseño es lo que aporta.
- **Dependencia de rustyline y de CLIs externos**: el REPL y el modo one-shot dependen de una libreria de terminal con limitaciones conocidas (el propio código dice que rustyline exige las cuatro piezas del Helper).
