# IndexFlowing/AgentBridge

- URL: https://github.com/IndexFlowing/AgentBridge
- License: MIT | Language: Rust (+ web en TypeScript) | Stars: 3 | Last push: 2026-12-01
- Size: 196 files (árbol HEAD; 99 en src/, 38 en web/, 13 en .agent/, 12 en tests/)

## Que es
Puente MCP local que conecta una IA remota con fuerte capacidad de razonamiento (el **Brain**) con el agente de programacion que ya tienes en tu maquina (el **Executor**), para que uno pensa y el otro ejecuta.
El Brain solo lee el código y hace el plan; el Executor modifica ficheros, ejecuta comandos y lanza tests dentro del workspace.
El README es explícito sobre la división: "让一个 AI 负责思考，让本地 Coding Agent 负责执行" (cita del README original en chino; en castellano: que una IA se encargue de PENSAR y el agente de codificacion local de EJECUTAR).
Va dirigido a quién quiere la capacidad de razonamiento de un modelo grande (Claude, ChatGPT, Gemini) sin darle acceso de escritura a tu maquina.

## Stack
- **Rust** con un nucleo (src/core.rs), capa de infraestructura (src/infra.rs: almacenamiento, configuración y supervisor de demonio del sistema operativo) y adaptadores (src/adapters.rs) que exponen la CLI y la API REST.
- **Servidor MCP Streamable HTTP** en 127.0.0.1:8040/mcp; la Web es solo un plano de control visual.
- **SQLite** para los datos de ejecución (proyectos, ejecutores, instantaneas de tareas, OAuth) y config.toml para el arranque.
- **OAuth 2.1** con código de autorizacion, PKCE y **registro dinamico de cliente**, para las conexiones MCP propias de ChatGPT y Gemini.
- Web en TypeScript con vitest y jsdom; migraciones de base de datos propias; empaquetado debian e imágenes.

## Arquitectura
- **Tres capas con límites declarados en tabla**: Brain (listar y cambiar de proyecto, inspeccionar directorios, buscar, leer ficheros, redactar un C2C PLAN, llamar a task_start, revisar diffs y resultados de tests) **solo puede acceder al workspace por herramientas MCP de solo lectura, no puede ejecutar shell arbitrario ni modificar ficheros**; AgentBridge (servidor MCP, gestion de proyectos y ejecutores, runtime de tareas, OAuth 2.1, protocolo C2C, registro de resultados) **no escribe código de negocio y no expone al Brain las operaciones de escritura de gestion**; Executor (implementa el PLAN en el workspace) soporta oficialmente OpenCode; otros ejecutores solo pueden registrarse.
- **Sandbox de solo lectura por raiz de proyecto**: aísla por proyecto, rechaza la evasion de rutas y los ficheros sensibles.
- **Protocolo C2C estructurado**: solo se pasan PLAN y REVIEW compactos; **no se traslada código fuente** entre el Brain y el Executor.
- **ProjectHub multi-proyecto**: un solo proceso aloja varios repositorios locales, cada uno con su propio TaskRuntime.
- **Runtime de tareas**: task_start, task_status y task_cancel, con terminación segura del árbol de procesos.
- **Versión como única fuente de verdad**: "agentbridge --versión"; ni el README ni la documentación fijan números de versión, para no desincronizarse con Cargo.toml.
- **Separacion de configuración**: lo de arranque (host, puerto, allow_any_host, autenticación, logs) en ~/.agentbridge/config.toml; los datos de ejecución en ~/.agentbridge/agentbridge.db.
- **Controladores REST deliberadamente finos**: los ficheros de la API web declaran en su cabecera que son "Strictly Thin < 25 lines" y delegan en un servicio (por ejemplo ProviderService, que traduce sus errores a códigos HTTP).
- La Web de control es accesible **solo por loopback**.

## Las tres mejores ideas
1. **Separar razonamiento y ejecución en dos agentes con un puente que no es de confianza para ninguno de los dos.** El Brain no puede escribir; el Executor no razona sobre el código entero; y el puente no escribe código de negocio ni expone al Brain las operaciones de gestion. *Por que es buena:* es la forma de sacar partido de un modelo potente sin darle el control de la maquina, y hace explícita la superficie de confianza de cada pieza. *Donde esta:* la tabla de las tres capas en el README, el módulo de herramientas MCP de solo lectura y src/adapters/api/ (la capa REST).
2. **El protocolo entre el razonador y el ejecutor transporta planes, no código.** El C2C intercambia PLAN y REVIEW compactos y no mueve el código fuente. *Por que es buena:* el cuellos de botella real de un agente no es la latencia del modelo sino el volumen de código que se arrastra por el contexto; un protocolo que solo lleva el plan y la revisión mantiene el contexto del Brain pequeno y hace que el Executor vea el workspace real. *Donde esta:* la especificacion del protocolo C2C y el ejecutor (src/adapters/ y el arranque de opencode run).
3. **La versión se consulta, no se escribe en los documentos.** Ni el README ni el resto de la documentación fijan números de versión; la única fuente es el binario (agentbridge --versión), precisamente para no desincronizarse con Cargo.toml. *Por que es buena:* es un detalle pequeno que elimina una clase entera de documentación falsa, y es trivial de imitar en el README de MegaDaemon y en los módulos que describen versiones. *Donde esta:* la seccion "版本事实来源" del README (en chino: la fuente de verdad de los hechos de version; cita del README original) y src/main.rs (la impresión de la versión).

Extra: los **controladores REST de menos de 25 líneas** que delegan en un servicio con traducción de errores: una regla de grosor que evita que la capa HTTP se llene de lógica de negocio.

## Qué podría tomar MegaDaemon
- **rust-core/src/agent_core.rs + rust-core/src/delegate.rs + rust-core/src/tool_policy.rs**: la idea del **Brain de solo lectura y el Executor con escritura, con un puente que no escribe código** es directamente aplicable al motor de delegación de MegaDaemon. Concreto: en delegate.rs, definir un rol de agente de solo lectura (analiza, planifica, revisa) y otro de ejecución (aplica el plan), de modo que el subagente que razona no tenga permisos de escritura, y que el motor que coordina no separe las dos cosas. Ganancia: se puede usar un modelo de razonamiento fuerte sin darle acceso al dispositivo.
- **rust-core/src/mcp_server.rs + rust-core/src/gates.rs**: la idea del **sandbox de solo lectura con raiz de proyecto y rechazo de evasion de rutas y de ficheros sensibles** es la contraparte del gate de escritura de MegaDaemon: un modo de solo lectura con lista negra de ficheros (claves, bases de datos, historiales) encaja con gates.rs.
- **rust-core/src/protocol_acp.rs + rust-core/src/acp_sesion_store.rs**: la idea del **protocolo estructurado que transporta plan y revisión en vez de código** es applicable al motor de delegación: el subagente de razonamiento devuelve un plan estructurado (un esquema), y el ejecutor lo aplica; el contexto del razonador se mantiene pequeno.
- **rust-core/src/job_queue.rs + rust-core/src/cola_mensajes.rs**: la idea del **runtime de tareas con terminación segura del árbol de procesos** es aplicable a la cola de trabajos de MegaDaemon (job_queue.rs, cola_mensajes.rs): matar el árbol, no solo el proceso padre.
- **rust-core/README.md**: la idea de la **versión consultada y no escrita** es una mejora de higiene de documentación gratuita.

**Puerto directo:**

- `src/adapters/api.rs` (`ApiState`) -> `rust-core/src/agent_core.rs`.
- `src/adapters/api/executors.rs` (`available_executors`) -> `rust-core/src/mcp_server.rs`.
- `src/main.rs` (`main`) -> `rust-core/src/protocol_acp.rs`.

## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Madurez muy baja**: 3 estrellas, push muy reciente, README que declara Desktop y Tray **deprecados** y que solo OpenCode esta soportado de verdad (los demas ejecutores "solo pueden registrarse").
- **La división de responsabilidades es buena pero sucia en la práctica**: si el Brain no puede escribir, el Executor tiene que entender el plan en un formato compacto; ese formato es la parte que hay que acertar y no hay forma objetiva de medirlo en el repositorio.
- **Riesgo de prompt injection con los dos lados**: aunque el Brain solo lea, lo que lee puede traer instrucciones hostiles, y el Executor aplica el plan sin más contexto. El aislamiento por roles no exime de validar el plan.
- **Superficie de autenticación**: OAuth 2.1 con registro dinamico de cliente para conectores propios de terceros es más complejo de lo que parece y hay que auditarlo.
