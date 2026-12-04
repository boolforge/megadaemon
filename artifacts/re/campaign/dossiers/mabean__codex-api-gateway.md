# mabean/codex-api-gateway

- URL: https://github.com/mabean/codex-api-gateway
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-11-25
- Size: 74 files (árbol HEAD; 45 en scripts/, 15 en docs/, 3 en src/)

## Que es
Gateway local que permite a clientes compatibles con OpenAI y con Anthropic usar los upstreams de Codex/ChatGPT y de Claude a través de una única URL base.
Expone POST /v1/responses, POST /v1/chat/completions y POST /v1/messages, más un endpoint de conteo de tokens, el catálogo de modelos y un endpoint de salud del proceso local.
El README lo marca como experimental: maneja credenciales OAuth locales y esta pensado para desarrollo de un solo usuario en 127.0.0.1; **no debe exponerse a una LAN ni a internet**.
Va dirigido a quién quiere usar su suscripcion de ChatGPT o de Claude desde cualquier cliente compatible, sin venderla como API.

## Stack
- **Rust** (toolchain estable) con SQLite y TLS con rustls.
- Autenticación por un **fichero de auth local de Codex** (normalmente ~/.codex/auth.json); para los modelos Claude, login de Claude Code, ANTHROPIC_OAUTH_TOKEN o ANTHROPIC_UPSTREAM_API_KEY. El README aclara que una clave de API de OpenAI por si sola no da acceso al backend de ChatGPT/Codex.
- Soporta JSON y respuestas en streaming, los flujos de texto de Claude Code y el bucle de herramientas Edit, Read, Write y Bash.
- **Suite de contrato en Python** (scripts/) que extrae el comportamiento real de un binario de Claude Code fijado por huella y lo usa como oraculo.
- Instalación por cargo build --release; ejemplo de arranque con --port y --auth-path.

## Arquitectura
- **Tabla de endpoints**: /v1/responses (Responses de OpenAI sobre el backend Codex/ChatGPT), /v1/chat/completions, /v1/messages (Anthropic Messages, enrutado por familia de modelo), /v1/messages/count_tokens, /v1/models y /health.
- **Enrutado por familia de modelo dentro del mismo endpoint**: los modelos claude-* van al upstream de Anthropic; los GPT y demas estilo Codex van al upstream de Codex/ChatGPT. Un solo punto de entrada, dos upstreams.
- **El gateway no ejecuta ninguna herramienta**: declara el conjunto Edit, Read, Write y Bash para que el bucle del cliente las Maneje, pero el gateway no las ejecuta. Para las peticiones a Codex con Anthropic Messages, ToolSearch es un mecanismo de **descubrimiento en el cliente**: las declaraciones diferidas pasan a estar disponibles tras una llamada ToolSearch declarada y correlacionada, las referencias a una herramienta declarada soportada se convierten en salidas de texto con esquema, y las referencias no soportadas, no declaradas o no relacionadas reciben un **400 estructurado**.
- **Conteo de tokens con capacidad declarada por upstream**: el endpoint da los conteos directos de Anthropic y **Codex devuelve un 404 estructurado** para la estimacion del cliente, en vez de inventar un número.
- **Huella fijada del binario de Claude Code** (scripts/claude_contract_extract.py): se verifica el SHA-256 del binario contra un perfil fijado ("expected pinned Claude Code 2.1.329 darwin-arm64"), se comprueba la firma Mach-O (cffaedfe0c000001, arm64) y se localiza la seccion __BUN; las posiciones son offsets de byte, nunca indices decodificados.
- **Verificación de rangos de bytes** (scripts/claude_contract_p4.py y p5.py): cada rango se comprueba contra el hash del módulo, el hash del span de bytes y el offset absoluto, de modo que el contrato queda atado al binario exacto y no a una suposicion.
- **Casos obligatorios con orden y unicidad comprobados**: los guiones de contrato exigen que la lista de casos tenga exactamente los identificadores esperados, sin reordenarlos ni duplicarlos ("missing, reordered or duplicate mandatory P3 case"), y que cada caso tenga su expectativa positiva.
- **Aislamiento del entorno de prueba**: el arnes construye una política de sandbox que deniega la lectura de las rutas sensibles (auth.json de Codex, .claude, .aws, .config, Library/Keychains y una ruta canario) y fija HOME, TMPDIR, XDG_CONFIG_HOME, PATH y RUST_LOG para que la prueba no toque nada real.
- **Higiene de dependencias** (scripts/check_crate_age.py): recorre el Cargo.lock, consulta crates.io y avisa de las crates registry demasiado viejas, con una lista de excepciones.
- **Credenciales de API que nunca viajan por línea de comandos** (apps/pickaxe-cli/src/ai_cmd.rs, mismo patrón): la clave se lee de una variable de entorno (--key-env) o de la entrada estándar (--key-stdin).

## Las tres mejores ideas
1. **Un solo endpoint que enruta por familia de modelo y que declara por upstream lo que no puede hacer.** /v1/messages manda claude-* a Anthropic y los modelos estilo Codex al backend de ChatGPT, y el conteo de tokens devuelve un 404 estructurado para Codex en vez de estimar. *Por que es buena:* es la forma de que un cliente único use varias suscripciones sin saber cual es cual, sin mentir sobre las capacidades: el 404 es información, no un fallo. *Donde esta:* la tabla de endpoints del README, el enrutado de /v1/messages y el endpoint count_tokens.
2. **El gateway declara herramientas pero no las ejecuta, y el descubrimiento diferido de herramientas se valida con un 400 estructurado.** ToolSearch es un mecanismo de descubrimiento en el cliente: las declaraciones diferidas solo pasan a estar disponibles tras una llamada ToolSearch declarada y correlacionada, y cualquier referencia no declarada o no relacionada recibe un 400. *Por que es buena:* separar "describir capacidades" de "ejecutar" es lo que permite que un gateway sea un proxy seguro; y validar la correlacion evita que el modelo invoque herramientas que no existen. *Donde esta:* la seccion de /v1/messages del README y la lógica de referencias correlacionadas.
3. **Contratos fijados a una huella de binario, con rangos de bytes verificados por hash y casos obligatorios ordenados.** La suite extrae el comportamiento real de un binario de Claude Code con SHA-256 fijado, comprueba la firma Mach-O y la seccion __BUN, y después verifica cada fragmento de código extraido contra el hash de su módulo, su offset absoluto y su span de bytes; además exige que la lista de casos tenga exactamente los identificadores esperados, en orden y sin duplicados. *Por que es buena:* es el patrón más riguroso del lote para "hacer que mi proxy se parezca al original": no basta con probar la salida, hay que probar el artefacto exacto del que se extrajo la referencia. *Donde esta:* scripts/claude_contract_extract.py, scripts/claude_contract_p4.py y p5.py, y las comprobaciones de caso en p2 y p3.

Extra: la **política de sandbox del arnes de pruebas**, que deniega explícitamente la lectura de los directorios de credenciales y de una ruta canario, con HOME y PATH de mentira: las pruebas de gateway no pueden tocar el equipo del usuario ni sus tokens.

## Qué podría tomar MegaDaemon
- **rust-core/src/antigravity_gateway.rs + rust-core/src/llm_gateway.rs**: la idea del **enrutado por familia de modelo en un único endpoint, con capacidad declarada por upstream** encaja con el gateway de MegaDaemon. Concreto: en llm_gateway.rs, un catálogo por proveedor que declare que operaciones soporta cada uno (por ejemplo, conteo de tokens o respuestas en streaming) y que devuelva un error estructurado y honesto en las que no soporta.
- **rust-core/src/tool_policy.rs + rust-core/src/mcp_server.rs**: la idea de **declarar herramientas sin ejecutarlas, y validar las referencias** es aplicable: si el modelo cita una herramienta no declarada o no relacionada con el descubrimiento previo, la petición debe fallar con un 400/estrUCTURADO, no ejecutarse ni ignorarse en silencio.
- **rust-core/src/re_engine.rs + rust-core/src/proto_regen.rs**: la idea de los **contratos fijados a una huella de binario, con rangos verificados por hash**, es directamente aplicable al trabajo de RE de MegaDaemon: cuando se extrae una funcion de un binario como referencia, se ata al SHA-256 del binario y a los offsets verificados, de modo que la referencia no se pueda reutilizar sobre una versión distinta.
- **rust-core/src/crypto_scan.rs + rust-core/src/secretos.rs**: la idea de **leer las claves de una variable de entorno o de la entrada estándar, nunca de la línea de comandos**, es una regla de higiene que MegaDaemon debería aplicar a cualquier invocacion de CLI con credenciales.
- **rust-core/Cargo.lock**: la idea de la **puerta de antiguedad de dependencias** es un control de cadena de suministro barato que se puede automatizar en CI de MegaDaemon.

**Puerto directo:**

- `src/main.rs` (`route_anthropic_model`) -> `rust-core/src/antigravity_gateway.rs`.
- `src/main.rs` (`normalize_tools_for_codex`) -> `rust-core/src/tool_policy.rs`.
- `scripts/claude_contract_extract.py` (`digest`) -> `rust-core/src/re_engine.rs`.

## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Zona de riesgo legal y de condiciones de servicio**: el gateway convierte una suscripcion de ChatGPT o de Claude en algo parecido a una API para clientes de terceros. El propio README lo limita a uso local de un solo usuario, pero cualquier ampliacion es un problema de condiciones de servicio, no solo técnico.
- **Depende de endpoints no documentados**: el backend de Codex/ChatGPT y los flujos de Claude Code son internos y cambian; por eso la suite de contrato esta fijada a una huella de binario, lo cual es a la vez su strength y su fragilidad (hay que re-fijar en cada actualizacion).
- **El código fuente del gateway es minimo (3 ficheros en src/)**: la mayor parte del repositorio son los guiones de contrato, lo que sugiere que el valor esta en el método de verificación más que en el producto.
- **1 estrella, push reciente**: sin adopción; el valor esta en los tres patrones (enrutado honesto, declaracion sin ejecución, contratos con huella).
