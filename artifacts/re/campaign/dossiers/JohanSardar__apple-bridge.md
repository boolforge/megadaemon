# JohanSardar/apple-bridge

- URL: https://github.com/JohanSardar/apple-bridge
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-12-03
- Size: 2368 files

## Que es

Un servidor MCP local que da a Claude Code, Codex, Cursor o cualquier agente acceso a los Mensajes, Mail, Calendario, Recordatorios, Contactos, Notas y Fotos del Mac. El problema que resuelve esta declarado en el README: "Most Mac MCP servers are thin AppleScript wrappers that stall for seconds, dump huge unpaged blobs into context, or claim a text was sent when it never went through." La respuesta: un store SQLite local sincronizado que responde en milisegundos, **verificacion de la entrega** de los mensajes contra la propia base de datos de Mensajes, y una superficie MCP deliberadamente pequena (17 herramientas, unas 5.375 tokens de definicion) que cubre mas de 100 operaciones.

## Stack

- **Rust** (589 .rs) + **Swift** (149 .swift) para el lado nativo macOS.
- **YAML** (336) para las tareas del banco de pruebas (lab/agent/tasks/*.yaml) y contratos.
- **SQLite local** sincronizado con las bases de datos del sistema (Messages, Mail, Calendar, Contacts, Notes).
- **Contratos dorados**: contracts/golden/*.json (catalog.json, collections.json, delegation.json, feed.json, ipc.json, iphone-pairing.json, json.json, mcp-json.json, mcp-sse.json, mcp-surface.json, messages.json, oauth.json, openapi.json, passkey.json, blob.json).
- **Diseno y specs**: design/SPEC.md, design/DECISIONS.md, design/MILESTONE-GATES.md, design/ROADMAP.md, design/PROGRESS.md, design/spec/*.md (uno por dominio), PRINCIPLES.md, GLOSSARY.md, SECURITY.md.
- **Banco de pruebas**: lab/TEST-INVENTORY.md, lab/HARNESS-CLASSIFICATION.md, lab/agent/ (codex.py, sim_suite.py, sim_world.py) con tareas en YAML.
- **Despliegue**: Homebrew tap, instalador curl con SHA-256, firmado y notarizado por Apple.

## Arquitectura

- contracts/golden/        la FORMA de cada superficie, fijada como JSON (golden = contrato de referencia)
- design/                  spec, decisiones, milestones con gates, y design/spec/*.md por dominio
- design/spec/permissions.md, messages.md, mail.md, contacts.md, notes.md, query.md,
-                    oauth.md, passkey.md, clock.md, capture.md, focus.md, maps.md,
-                    recordings.md, shortcuts.md, source-support.md, usage.md, vision.md
- lab/                    inventario de tests, clasificacion del harness, tareas yaml,
-                    simulador de mundo (sim_world.py) y suite (sim_suite.py)
- src/ (rust) + Swift (nativo)

## Las tres mejores ideas

### 1. Verificar la ACCION contra la base de datos del sistema, no contra el retorno de la API

**La idea.** Cuando el agente envia un mensaje, Apple Bridge no da el envio por bueno: **despues de enviar, consulta la propia base de datos de Mensajes** y comprueba la fila saliente, los indicadores de fallo y los acuses de entrega. La regla del README es literal: "an agent never tells you a text went through when it didn't".

**Por que es buena.** Es la diferencia entre "el codigo de salida fue 0" y "el efecto ocurrio". En cualquier agente que pueda actuar sobre un sistema externo (mandar un SMS, subir un fichero, hacer una compra, enviar un correo), el unico resultado creible es el estado real del destino. Y es barato: una consulta a una base de datos que ya existe.

**Donde esta.**
- El modulo de Messages en Rust (lectura de la base de datos de Mensajes tras el envio)
- design/spec/messages.md y design/spec/messages-send-policy-vectors.json (los vectores de politica)
- contracts/golden/messages.json (la forma esperada, fijada como contrato)

### 2. La superficie MCP como un PRESUPUESTO: 17 herramientas, 100+ operaciones, y la respuesta sized

**La idea.** La definicion MCP entera ocupa unas 5.375 tokens. Cada respuesta se mantiene por defecto en unas 2.000 tokens, **paginada**, y cuando falta un permiso de macOS la respuesta **lo dice en vez de devolver una lista vacia**. La eleccion es explicita: "Compact, agent-friendly MCP surface. 17 focused tools cover 100+ operations without blowing your context window."

**Por que es buena.** Trata el catalogo de herramientas como lo que es: un presupuesto que se paga en cada turno. Y el detalle de "permiso ausente en vez de lista vacia" evita el peor fallo de un agente: interpretar "no hay datos" como "no hay nada" y actuar en consecuencia.

**Donde esta.**
- La definicion de las 17 tools y sus esquemas (contratos en contracts/golden/mcp-surface.json y mcp-json.json)
- El recorte de respuestas y la paginacion (modulos de consulta en Rust)
- La distincion de permiso ausente: design/spec/permissions.md y el modulo de permisos

### 3. La admision con NIVELES y un panel nativo que no roba el foco

**La idea.** Cada agente nuevo debe ser aprobado en un panel nativo del Mac ("Allow"), que aparece sin robar el foco del teclado. Y el nivel de permiso se puede cambiar en cualquier momento: solo lectura (--level read), o preguntar antes de cada escritura (--level approve). El README lo resume asi: "Every new agent must be approved in a native Mac Allow panel (which never steals keyboard focus)."

**Por que es buena.** Combina tres cosas bien resueltas: aprobacion explicita, granularidad por nivel, y **no interrumpir el trabajo del usuario**. Ese ultimo punto es el que casi todos los otros ignoran, y el que mas afecta al uso diario.

**Donde esta.**
- El panel de aprobacion nativo (Swift) y el modulo Rust que lo expone
- design/spec/permissions.md
- contracts/golden/delegation.json e iphone-pairing.json (los contratos de admision)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/tool_policy.rs + rust-core/src/mcp_server.rs + rust-core/src/agent_motor.rs.**

1. **Verificar el efecto, no la llamada.** Este es el patron mas valioso del dosier para MegaDaemon. El modulo agent_motor.rs ya establecio que "un motor caido es un estado, no una respuesta"; la extension natural es: **una tool que dice "hecho" debe poder probar el hecho**. En el movil, donde todo se hace por ADB (adb_client.rs), una tool que "instala una APK" deberia poder comprobar que el paquete aparece con la version esperada, y una que "manda un mensaje" que el hilo existe. La forma concreta: un envoltorio de verificacion post-accion, con la comprobacion declarada por la propia tool.
2. **Presupuesto de tokens para el catalogo MCP.** MegaDaemon expone muchas tools (mcp_server.rs, mcp_ext.rs, adb_tool.rs y las de cada agente). Adoptar la disciplina de medir el coste del catalogo en tokens y de **paginar las respuestas**, mas la regla de "permiso ausente, no lista vacia". Esta ultima es una correccion semantica que evita el fallo clasico del agente: "no tengo permiso para el directorio" se responde como lista vacia y el agente concluye que el directorio esta vacio.
3. **Niveles de permiso conmutables en caliente.** tool_policy.rs ya tiene CapabilityClass (ReadOnly, WorkspaceWrite, ProcessExec, Network, Secrets, ReverseEng, Eid). La idea de apple-bridge es que **el nivel se pueda cambiar en cualquier momento** por el usuario, sin reiniciar el daemon, y que ese cambio se aplique a las herramientas MCP tambien. Con un panel de aprobacion por origen (cockpit, agente, CLI) se cierra el circulo con el perímetro de host visto en Troupe.

**Extra reutilizable:** los **contratos dorados** (contracts/golden/*.json) son una forma de fijar la forma de una superficie como datos, y verificarla en CI. Para MegaDaemon, que ya vendoriza un subconjunto estable del esquema ACP (acp_schema.rs), la misma disciplina aplicada al catalogo MCP daria una garantia de que el catalogo no crece sin control.

**Puerto directo:**

- `design/spec/permissions.md` (`permissions`) -> `rust-core/src/tool_policy.rs`.
- `contracts/golden/mcp-surface.json` (`full_agent_with_one_scope`) -> `rust-core/src/mcp_server.rs`.
- `design/spec/messages-send-policy-vectors.json` (`gated_tagged_text_is_allowed`) -> `rust-core/src/agent_motor.rs`.
- `lab/agent/tasks/reminders.yaml` (`reminders`) -> `rust-core/src/agent_mejora.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **solo macOS 26+ en Apple Silicon**: una parte importante del codigo (Swift, las APIs de Mensajes/Mail/Calendar, PhotoKit) no tiene equivalente en Android. El patron de ideas es transferible; el codigo, no.
- **1 star, sin topics, muy reciente**: sin validacion externa. La calidad del diseno (PRINCIPLES.md, contracts/golden, design/DECISIONS.md) es alta sobre el papel, pero no esta verificada por uso.
- **El banco de pruebas es de otro repo**: lab/ con tareas yaml y un simulador de mundo; el puerto son las tareas yaml y el harness, con su licencia.
- **Riesgo de complejidad**: 2368 ficheros para un "puente" a las apps del Mac. La arqueologia del repositorio sugiere que el precio de mantener una superficie grande es alto; para MegaDaemon, que ya tiene 259 modulos en rust-core, la leccion es tomar el patron de presupuesto y el de verificacion, no el volumen.