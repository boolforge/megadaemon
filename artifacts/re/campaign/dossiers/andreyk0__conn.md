# andreyk0/conn

- URL: https://github.com/andreyk0/conn
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 208 files

## Que es

Un binario local para un desarrollador que tiene muchas sesiones de Claude Code en paralelo. Un hook registra los eventos de sesion; un sitio en 127.0.0.1 muestra **que esta esperando al usuario** (una tarjeta por sesion, los enlaces resueltos, el estado de los pull requests de gh); y replay y snapshot informan de las transcripciones historicas y escriben comandos de reanudacion. Lo que lo hace unico es la noccion de **propiedad**: cuando varias sesiones comparten un ticket, un rollout o un seguimiento, cada una declara de quien es, para que la noticia llegue al dueno y no al que este mas cerca.

## Stack

- **Rust** (143 .rs) en src/: events/ (hook, log, parse, settings, fold), ledger/ (command, fold, guard, remind, shared, store), sessions/ (facts, launch, listing, proc, registry, resume, transcripts, windows), links/ (patterns, session), jira/, gh/ (cache, state), reviews/ (classify, github, headless, journal, slack, watch), map/, pam/ (entitlement, gcloud, grant, hierarchy, ids), state/ (builder, links, lock, notify, poller), pending/, replay/, snapshot/, saves/, answers.rs, config.rs, model.rs, cli.rs.
- **Proptest**: proptest-regressions/links/tests.txt (regresiones de los patrones de enlaces).
- **Integraciones**: Jira (leads, comentarios, hijos, resolucion), GitHub (estado de PR), Slack (hilos y revisiones), gcloud (pam).
- **Config**: ~/.config/conn/config.toml, con secciones [jira], [slack], [reviews]; el archivo se lee al arrancar.

## Arquitectura

- src/events/     el hook: parse, log (events.jsonl), fold (plegado), settings
- src/ledger/     el libro mayor: command, fold, guard, remind, shared, store
- src/sessions/   el registro de sesiones: registry, facts, proc, transcripts, resume
- src/links/      que cuenta como enlace (patrones + sesion)
- src/reviews/    la clasificacion de revisiones y su watchers
- src/state/      lock, poller, notify, links, builder
- src/pam/        gestion de privilegios: entitlement, grant, hierarchy, ids, gcloud
- src/map/, src/pending/, src/replay/, src/snapshot/, src/saves/

## Las tres mejores ideas

### 1. La PROPIEDAD declarada de los recursos compartidos entre sesiones

**La idea.** Cuando varias sesiones comparten un ticket, un rollout o un seguimiento, **cada sesion dice de quien es**: claim (tomar propiedad), claim --take (quitarsela a una sesion que aun puede estar corriendo), release, who (el dueno de un recurso, o todo lo que posee, esta desplegando y esperando). Y hay waits con condicion: conn wait rollout:checkout --then "vuelve a pasar los checks...", conn wait --until <fecha> --then "...", conn wait ABC-124 --then "rebaseate sobre el" (hasta que su dueno lo libere), conn wait --for "el proveedor elija hora" --then "aplica el cambio".

**Por que es buena.** Convierte la coordinacion entre sesiones de agentes en un protocolo explicito en vez de una convencion social. Resuelve un fallo muy real: cuando dos sesiones tocan el mismo recurso, la noticia llega a la sesion equivocada y ambas trabajan sobre lo mismo. El mecanismo de "wait --until" y "--for" es una forma de **espera con condicion declarada**, que es justo lo que le falta a un job queue ingenuo.

**Donde esta.**
- src/ledger/command.rs (claim, release, who, wait, rollout, answer)
- src/ledger/store.rs y src/ledger/fold.rs (el estado plegado del libro mayor)
- src/ledger/guard.rs (el hook PreToolUse que protege las herramientas de Jira)
- src/ledger/remind.rs (los recordatorios que genera el ledger)

### 2. La pagina de duenos que ABRE con las colisiones detectadas

**La idea.** La pagina "Owners" no empieza por la lista de recursos: empieza por **donde el trabajo colisiono**: tickets y hilos de Slack en los que mas de una sesion escribio en la ultima semana, o tickets escritos por una sesion que no era su duena, **leidos de las transcripciones**, con la hora, la sesion y las primeras palabras de cada escritura. Una sesion que participo en una de esas colisiones en el ultimo dia recibe un aviso rojo en su linea.

**Por que es buena.** Es la inversa de la vista habitual: en vez de "dime que poseo", "dime donde nos pisamos". Y detecta el problema leyendo la evidencia (las transcripciones) en vez de depender de que las sesiones declaren el conflicto. Es un detector de colisiones de verdad.

**Donde esta.**
- src/model/work_items.rs y src/model/followups.rs (la agregacion de trabajo)
- src/reviews/journal.rs y src/reviews/classify.rs (la lectura de las transcripciones para detectar escrituras concurrentes)
- src/state/links.rs y src/links/session.rs (los enlaces y a que sesion pertenecen)

### 3. Fijar una respuesta a una pregunta del usuario para que sobreviva al scroll

**La idea.** conn answer --question "por que hay dos bloqueos" fija la respuesta a la pregunta que el usuario hizo, con el texto por entrada estandar. La sesion la guarda, se lista bajo su tarjeta, y **la tarjeta de la sesion dice en todas partes cuantas respuestas hay sin leer**; abrir la pagina las marca como leidas.

**Por que es buena.** Resuelve el problema de la informacion que se pierde: la explicacion de por que se hizo algo, escrita una vez y perdida en el scroll. Y el contador de "sin leer" convierte la explicacion en algo con estado, no en texto muerto. Para un daemon de agentes, la idea es: **las decisiones del agente deben quedar fijadas y pendientes de lectura, no solo escritas en un log**.

**Donde esta.**
- src/answers.rs (el almacenamiento de las respuestas)
- src/ledger/command.rs (el subcomando answer) y src/ledger/remind.rs (el recuento de pendientes)
- src/state/notify.rs (la notificacion de "tienes N sin leer")

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/coordination.rs + rust-core/src/board.rs + rust-core/src/message_tree.rs + rust-core/src/subagentes.rs.**

1. **La propiedad declarada de los recursos, con espera por condicion.** MegaDaemon coordina agentes (subagentes.rs, coordination.rs, message_tree.rs) y tiene un tablón (board.rs). La idea: **cada recurso compartido (una tarea del tablón, una sesion de antigravity, un APK en analisis) tiene un dueno declarado**, y un agente que quiere tomarlo declara la intencion; si otro lo posee, la peticion **queda en espera con su condicion** (hasta una fecha, hasta que su dueno lo libere, hasta que se cumpla un evento) y **se reanuda sola**. Es una generalizacion de resume_after = reset_at que ya existe en quota_guard.rs, aplicada a la coordinacion entre agentes. El campo de espera con condicion es el mismo concepto y ya esta medido en el proyecto.
2. **La vista que abre con las colisiones.** El tablón de MegaDaemon (board.rs) podria abrir con **donde colisiono el trabajo**: tareas tocadas por mas de un agente en la ultima hora, leidas del journal, con la hora, el agente y las primeras palabras de la escritura. Eso convierte el tablón de una lista de estados en un detector de colisiones, que es lo que de verdad duele en una flota.
3. **El hook que nunca rompe al agente que lo ejecuta.** El README lo dice: "Neither ever fails the agent that runs it." Es una regla de cortesia que MegaDaemon ya aplica en sus hooks (hooks_bridge.rs) pero que conviene tener escrita como invariante y testeada: **un hook de telemetria o de seguridad nunca puede hacer fallar la sesion del agente**. El caso limite es el guard: un PreToolUse que protege una herramienta (como el de Jira en conn) si puede bloquear la herramienta, ese es un gate, no un hook, y la distincion conviene explicitarla.

**Extra reutilizable:** el patron de plegado (fold) de un flujo de eventos (src/events/fold.rs, src/ledger/fold.rs) es el patron clasico de un event sourcing ligero: se guardan los eventos crudos y el estado se deriva. Encaja con el historial de MegaDaemon y con la idea de Octopus (ledger append-only), pero con menos ceremonia.

**Puerto directo:**

- `src/ledger/command.rs` (`claim`) -> `rust-core/src/coordination.rs`.
- `src/ledger/fold.rs` (`fold`) -> `rust-core/src/board.rs`.
- `src/answers.rs` (`answers`) -> `rust-core/src/agent_mejora.rs`.
- `src/reviews/journal.rs` (`journal`) -> `rust-core/src/board.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **0 stars, sin topics, muy reciente**: sin validacion externa. Ademas es una herramienta muy personal (el nombre del repo lo dice: "you have the conn").
- **Depende de un agente concreto (Claude Code) y de su hook**: el mecanismo de captura de eventos es especifico. Para MegaDaemon, que ya tiene su propio ACP y sus hooks, la idea a tomar es el modelo de propiedad, no la recoleccion.
- **Multiples integraciones (Jira, Slack, GitHub, gcloud)**: una parte grande del codigo es integracion, no coordinacion. Lo que se transfiere es la capa de propiedad y colisiones.
- **Riesgo de sobre-modelar la coordinacion**: para un daemon personal con pocos agentes, un ledger de propiedad puede ser mas burocracia que problema. La version ligera (una tabla de "dueno" por recurso en el board) ya aporta el 80% del beneficio.