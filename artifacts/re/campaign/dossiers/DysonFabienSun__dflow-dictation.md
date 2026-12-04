# DysonFabienSun/dflow-dictation

- URL: https://github.com/DysonFabienSun/dflow-dictation
- License: MIT | Language: Rust (Windows) | Stars: 0 | Last push: 2026-11-30
- Size: 44 files (árbol HEAD; 22 en src/, 10 en assets/)

## Que es
Dictado para Windows respaldado por la suscripcion de ChatGPT que ya pagas: reutiliza el login de Codex CLI (incluidas cuentas Plus o Pro), sin suscripcion aparte ni clave de API de OpenAI.
Hay dos ejecutables: **dflow-dictation.exe**, con atajo global desde la bandeja, y **dflow.exe**, un bloc de notas tipo scratchpad con dictado integrado.
Además puede limpiar la transcripcion con la IA, y expone un **servidor MCP local** para que un agente del propio equipo appenda texto al bloc de notas.
Va dirigido a quién dicta código o texto largo y quiere el resultado ya puntuado, sin abrir el navegador.

## Stack
- **Rust** con cpal para el audio, egui para la interfaz, rmcp para el servidor MCP sobre stdio y reqwest para las peticiones HTTP.
- **Codex CLI** como vía de autenticación y como app server para la limpieza con el modelo.
- Endpoints privados de ChatGPT para la transcripcion y para el diccionario de voz.
- Proxy opcional con esquemas http, https y socks5, desactivado por defecto.
- Configuración en config/dflow.toml junto al ejecutable; cache en la carpeta contigua.

## Arquitectura
- **Consentimiento explícito para la nube**: en el primer arranque interactivo, **también al actualizar desde una versión sin ajustes de consentimiento**, hay que elegir entre "Enable cloud dictation" y "Continue without dictation"; el activado envia el audio del micro a OpenAI en chatgpt.com, y tras declinar el scratchpad sigue siendo usable en local.
- **Limpieza con plazo y vuelta al original**: al limpar se envia el tramo dictado y el vocabulario de la cuenta a un modelo a través del Codex App Server, con un plazo de 12 segundos; si la limpieza falla o vence el plazo, **se conserva la transcripcion original**; mientras aparece "Cleaning up" se puede pulsar Esc para quedarse con el original, y la bandeja copia el texto crudo al empezar la limpieza y lo sustituye por el editado cuando esta termina.
- **Ediciones del agente con concurrencia optimista por revisión**: las herramientas insert_after_line exigen el texto exacto de una línea única y la revisión obtenida de read_note; reemplazar la nota también exige su revisión; y las herramientas de edición devuelven un resultado "busy" mientras hay un panel abierto o una dictacion en curso. Además cada edición es deshacible y la captura y la limpieza se agrupan en un solo paso de deshacer.
- **Acceso del agente acotado a la sesión de Windows**: "Agent access is local to your Windows logon session", y arrancar con --no-agent-access lo desactiva para esa ventana; las herramientas pueden listar ventanas, insertar en el cursor, insertar después de una línea, reemplazar la nota y copiarla explícitamente, con el id de ventana cuando hay varias.
- **src/codex.rs** descubre el CLI de Codex buscando en el PATH y también en la disposicion del paquete npm (codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin/codex.exe), y el fichero de autenticación en $CODEX_HOME/auth.json o %USERPROFILE%/.codex/auth.json.
- **src/cache.rs** valida lo que carga del disco: si el texto de la nota contiene caracteres de control distintos del salto de línea, devuelve un error de datos invalidos en vez de aceptarlo.
- **Umbrales de pulsacion**: pulsar de nuevo el atajo en menos de dos segundos descarta la grabacion; mantenerlo 750 ms también la descarta, con una barra naranja que muestra cuanto llevas manteniendo.
- **Conservacion de la capitalizacion**: al pasar a minusculas, las palabras con mayusculas consecutivas (NASA, OpenAI) conservan su forma original.
- **src/clipboard.rs** usa un canal sincronizado con capacidad 4 y un hilo trabajador, de modo que copiar nunca bloquea el bucle de la interfaz.
- Instalación con recursos de Windows incrustados (embed_resource) para los dos ejecutables.

## Las tres mejores ideas
1. **Consentimiento explícito, con la opcion de no consentir y seguir usando la parte local.** El primer arranque (incluido tras una actualizacion desde una versión sin consentimientos) obliga a elegir, y declinar no desactiva la aplicación: el scratchpad sigue funcionando en local. *Por que es buena:* es la forma correcta de separar "enviar audio a un tercero" de "usar la aplicación", y evita el fallo de consentimientos que se repreguntan o que se asumen. *Donde esta:* src/app.rs (la operación SetConsent) y src/config.rs (el campo cloud_dictation, opcional y nullable) y la seccion de consentimiento del README.
2. **La limpieza con IA tiene plazo y siempre conserva el original si algo falla.** Hay un límite de 12 segundos, Esc cancela, y si falla o vence el plazo el texto crudo se mantiene y se copia. *Por que es buena:* una mejora cosineada por un modelo nunca debe ser la única copia del texto que el usuario ha dictado; con el plazo y el vuelta al original, la degradacion es segura. *Donde esta:* src/cleanup.rs (el DEADLINE, la comprobación de cancelacion y el login de Codex) y el flujo de copia en src/clipboard.rs.
3. **La edición por parte del agente es optimista y revocable: revisión obligatoria, resultado "busy" si hay otra operación en curso, y deshacer agrupado.** Toda edición que cambia la nota exige la revisión leida previamente, y las herramientas rechazan actuar mientras hay un panel abierto o una dictacion activa, devolviendo busy en vez de pisar el trabajo. *Por que es buena:* es el patrón correcto para que un agente externo edite un documento que el usuario esta usando al mismo tiempo: la revisión detecta el conflicto, el busy evita la carrera y el undo permite revertir. *Donde esta:* src/agent.rs (las herramientas Edit con revisión, InsertAfterLine y Replace) y el modelo de operación en src/app.rs.

Extra: el **descubrimiento del CLI de Codex en la disposicion del paquete npm**, además del PATH, es un detalle práctico que evita el fallo "no encuentro codex" en instalaciones reales de Windows.

## Qué podría tomar MegaDaemon
- **rust-core/src/credenciales.rs + rust-core/src/antigravity_sessions.rs + rust-core/src/api_registry.rs**: la idea del **consentimiento explícito y por funcion, con la alternativa local siempre disponible**, es aplicable a las credenciales de MegaDaemon: preguntar explícitamente por el uso de la suscripcion de Antigravity o de Codex antes de enviar nada a un tercero, con la opcion de no consentir sin perder el resto de la funcionalidad. Concreto: en api_registry.rs, un flag de consentimiento por proveedor con valor nulo (sin decidir) que se consulta antes del primer uso.
- **rust-core/src/mcp_server.rs + rust-core/src/mcp_control.rs**: la idea de la **edición optimista por revisión con resultado busy y deshacer agrupado** es directamente aplicable a las herramientas MCP de escritura de MegaDaemon: cualquier agente que modifique estado compartido (board, notas, ficheros) debe traer la revisión que leyo y recibir busy si hay una operación en curso. Concreto: en mcp_control.rs, un token de revisión por recurso.
- **rust-core/src/agent_voice.rs + rust-core/src/voice_runtime.rs**: la idea del **plazo maximo para el post-proceso con vuelta al original** es aplicable al pipeline de voz de MegaDaemon: si el modelo no responde a tiempo, se entrega la transcripcion cruda.
- **rust-core/src/store_manager.rs + rust-core/src/state_dir.rs**: la idea de **validar lo que se carga de disco y rechazar datos invalidos en vez de aceptarlos** (caracteres de control no permitidos) es aplicable al estado persistido de MegaDaemon: cargar y validar antes de usar.

**Puerto directo:**

- `src/app.rs` (`SetConsent`) -> `rust-core/src/gates.rs`.
- `src/cleanup.rs` (`DEADLINE`) -> `rust-core/src/agent_loop.rs`.
- `src/agent.rs` (`Edit`) -> `rust-core/src/agent_coding.rs`.

## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Muy atado a Windows**: tray, atajos globales, cpal, egui y el modelo de ventanas; la idea del consentimiento y de la revisión son portables, el resto no.
- **Depende de endpoints privados de ChatGPT** para transcripcion y diccionario: el README reconoce que "endpoint or authentication changes can interrupt these features". Es una dependencia fragil que hay que Azeruar.
- **Envia audio del microfono a un tercero**: aunque con consentimiento explícito y proxy desactivado por defecto, es una decisión de producto que hay que revisar en el contexto de MegaDaemon.
- **0 estrellas, push reciente, sin tests visibles**: el valor esta en los tres patrones (consentimiento, plazo con vuelta al original, edición por revisión).
