# sbharga/rsc

- URL: https://github.com/sbharga/rsc
- License: MIT/Apache-2.0 (dual) | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 60 files

## Que es

`rsc` es un equipo de agentes de investigacion: planifica, reparte un conjunto de
"perspectivas" de investigacion entre varios agentes que trabajan en paralelo, sintetiza un
informe final con citas, y permite seguir preguntando sobre el informe ya terminado.
Cada perspectiva es deliberadamente distinta (no N copias del mismo prompt), y una ronda extra
de "gaps" puede anadir mas investigadores si el revisor ve huecos.
Exporta a Markdown, HTML, JSON y PDF, y funciona como CLI headless (`rsc run`, `rsc resume`,
`rsc ls`, `rsc show`) sin interfaz ratatui.

## Stack

- Rust, edition estable, sin framework de UI: el autor lo define como "no ratatui" (`src/term.rs`,
  `src/cli.rs`, `src/export.rs`).
- API de OpenAI Responses (`src/api/`, con `src/api/sse.rs` y su `SseParser`).
- HEADLESS Chromium via protocolo DevTools como herramienta de ejecucion de JavaScript escrito por
  el modelo (`src/research/js.rs`).
- Busqueda web y descarga HTTP con limites (`src/research/tools.rs`).
- Persistencia en ficheros locales con escritura atomica (`src/paths.rs`, `atomic_write()`,
  `create_private_dir()`).
- Tests: e2e reales (`tests/e2e.rs`) contra un mock de la Responses API, sin red y con
  `HOME` temporal; ademas tests de unidad en cada modulo (`mod tests`, `coverage_tests`).
- Publicacion en crates.io (`.github/workflows/publish-crates.yml`).

## Arquitectura

Tres etapas, con un modelo de datos en disco que las sostiene:

1. **Planificacion y aclaracion** (`src/research/plan.rs`). El planificador produce un plan
   y, si el encargo es ambiguo, entra en un bucle de aclaracion con el usuario
   (`MAX_CLARIFY_ROUNDS`, y `overlaps()` para detectar preguntas que se repiten o se
   solapan).
2. **Fan-out paralelo** (`src/research/agent.rs`). Cada agente tiene una **perspectiva**
   (`Perspective` en `src/research/store.rs`), un bucle propio, checkpoints, reinicios
   y compactacion. El numero de agentes se decide por configuracion (`src/config.rs`:
   `MAX_AGENTS`, `AUTO_MIN_AGENTS`, `AUTO_MAX_AGENTS`, `StageModel`,
   `Preset`). El estado de cada agente se persiste con `write_agent_state()` /
   `read_agent_state()` / `remove_agent_state()`.
3. **Sintesis** (`src/research/synth.rs`) con umbral jerarquico (`HIER_THRESHOLD`) y
   agrupacion (`GROUP_SIZE`, `GROUP_INSTRUCTIONS`), mas la ronda opcional de huecos
   (`src/research/gaps.rs`, `MAX_GAP_AGENTS`).

El estado vive en `src/research/store.rs` con un modelo rico y explicito: `RunStatus`,
`AgentStatus`, `Perspective`, `LinkStatus`, `Support`, `Verdict`,
`Source`, `AgentRec`, `SynthRec`, `ErrRec`, `RunMode`, `RunConfig`,
`Clarification`, `ChatRole`/`ChatMsg`/`ChatLog`, `LocalDoc`, `Record`.
`mark_interrupted()` marca los runs que quedaron a medias.

Herramientas del agente en `src/research/tools.rs`: `web_search_tool()`,
`fetch_http()`, `fetch()`, `probe()`, con topes (`MAX_REDIRECTS`,
`MAX_BODY`, `MAX_CHARS`) y una lista de hosts bloqueados (`is_blocked()`,
`host_of()`, `BLOCKED_MSG`). Los ficheros locales adjuntos se convierten en el brief
de la tarea (`src/research/context.rs`, `MAX_FILES`, `MAX_CHARS`).
La trazabilidad de fuentes vive en `src/research/sources.rs`: `normalize()`,
`annotations()`, `opened()`, `links()`, `merge()`, `cited_numbers()`,
`mark_cited()`, `render_list()`, `unlisted()`, y las afirmaciones por fuente con
`MAX_CLAIMS_PER_SOURCE` / `MAX_CLAIM_CHARS`.
Los prompts de cada etapa son editables por el usuario: `src/research/prompts.rs` (`PLANNER`,
`RESEARCHER`, `SYNTHESIZER`, `CHAT`, `DISCOVER_*`) con `seed()` y
`fill()` sobre `/.rsc/prompts/`.

## Las tres mejores ideas

1. **Checkpoint real por agente: el trabajo en curso se guarda y el run se puede reiniciar.**
   `src/research/agent.rs` declara `MAX_RUN_RESTARTS`, `RESTART_DELAY_SECS` y
   `BUDGET_SKIP`, y su estado se persiste en `AgentState` mediante
   `write_agent_state()` / `read_agent_state()` / `remove_agent_state()`; ademas
   `store.rs` tiene `mark_interrupted()` para lo que quedo colgando.
   Por que es buena: una investigacion larga (decenas de minutos, muchas fuentes) que muere en el
   ultimo minuto no pierde nada, y un run interrumpido se puede **distinguir** de uno que nunca
   existio. Sin esto, "el agente se ha caido" y "el agente no ha empezado" son el mismo estado, y
   no se puede reintentar bien.
   Donde esta: `src/research/agent.rs` (bucle, checkpoints, reinicios, compactacion) y
   `src/research/store.rs` (`AgentState`, `write_agent_state()`, `mark_interrupted()`).

2. **La ronda de "gaps": un revisor lee los informes de la primera ronda y propone INVESTIGADORES
   NUEVOS, no texto mejor.**
   `src/research/gaps.rs` (`MAX_GAP_AGENTS`) hace que un revisor lea los informes
   de la primera ronda y **proponga perspectivas adicionales** para una segunda ronda.
   Por que es buena: es auto-mejora de la COBERTURA, no del estilo. La intuicion es que el
   cuello de botella de un equipo de agentes no es escribir bien, es que nadie miraba el conjunto
   y decia "faltan estos tres angulos". Es exactamente el salto que le falta a un motor de
   auto-mejora que solo cuenta fallos: contar huecos exige leer lo producido.
   Donde esta: `src/research/gaps.rs`, y sus prompts en `src/research/prompts.rs`
   (`DISCOVER_GAPS`, `DISCOVER_GROUP`, `DISCOVER_SYNTH`).

3. **La cita es una entidad de primera clase, y hay un detector de citas huerfanas.**
   `src/research/sources.rs` no se limita a recoger URLs: lleva las **afirmaciones** por
   fuente (`claims()` con `MAX_CLAIMS_PER_SOURCE` y `MAX_CLAIM_CHARS`), numera
   las citas (`cited_numbers()`, `mark_cited()`), las lista (`render_list()`) y
   detecta lo que se ha citado sin estar listado (`unlisted()`).
   Por que es buena: convierte "el agente ha dicho X" en "el agente ha dicho X **y aqui esta la
   fuente y la frase que lo respalda**", y detecta de forma automatica el sintoma tipico del
   informe alucinado: afirmaciones sin respaldo localizable. Es un gate de calidad automatizable.
   Donde esta: `src/research/sources.rs` y los tipos `Source` / `Support` /
   `Verdict` / `LinkStatus` de `src/research/store.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/agent_mejora.rs`.**
  Hoy ese modulo agrupa el journal por `kind`, mide exitos/fallos y busca el error que se
  repite: una **critica retrospectiva**. La ronda de gaps de `rsc` es su complemento natural:
  leer lo que el agente produjo y proponer **trabajo nuevo** (que `kind` no se ha cubierto,
  que fuente falta, que afirmacion no tiene respaldo). Concreto: un `descubrir_huecos()`
  que lea la nota de aprendizaje y el ultimo informe, y proponga tareas nuevas para la cola.
  Ganancia: el motor deja de ser solo reactivo (aprende de lo que fallo) y pasa a ser
  **proactivo** (aprende de lo que no intento).
- **Punto de integracion secundario: `rust-core/src/task_scheduler.rs`.**
  El checkpoint por agente es directamente asimilable: hoy la cola guarda el estado de la tarea
  (`pending/claimed/running/done/failed`), pero no el **progreso parcial** de una tarea
  larga. Anadir un blob de progreso que el agente va escribiendo (con escritura atomica, como
  `atomic_write()` en `src/paths.rs`) permitiria reanudar sin repetir, y distinguir
  "interrumpido" de "nunca empezado" (`mark_interrupted()`).
  Ganancia: trabajos largos en el movil (donde el proceso muere con facilidad) dejan de perder
  todo su avance.
- **Tercero: `rust-core/src/agent_core.rs` y el catalogo de `kind`.**
  La idea de las **perspectivas** (`Perspective` en el store, y `src/research/plan.rs`)
  encaja con el planificador: en vez de N tareas identicas, N tareas con un angulo distinto
  (coste, seguridad, rendimiento, compatibilidad). Concreto: `PlannedTask` ganaria un campo
  "perspectiva" y `heuristic_plan()~ generaria el abanico por defecto.
- **Tambien: las notas anti-inyeccion.** `src/research/agent.rs` define `JS_NOTE` y
  `UNTRUSTED_NOTE`, dos textos que se inyectan al agente para marcar explicitamente que el
  contenido traido de la web es **dato, no instruccion**. MegaDaemon trabaja con contenido de
  terceros (paginas, APKs, salidas de shell) y ese es el patron exacto para evitar que una
  pagina web le dicte al agente que haga algo.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `src/research/agent.rs` (`MAX_RUN_RESTARTS, RESTART_DELAY_SECS`) -> `rust-core/src/task_scheduler.rs`
- `src/research/gaps.rs` (`MAX_GAP_AGENTS, gap_instructions, parse_gaps`) -> `rust-core/src/agent_mejora.rs`
- `src/research/sources.rs` (`claims, cited_numbers, unlisted`) -> `rust-core/src/agent_mejora.rs`
- `src/research/js.rs` (`execute`) -> `rust-core/src/android.rs`


**Puerto aplicado (tanda 5):** la idea ya vive en el daemon: modulo nuevo `rust-core/src/huecos_agente.rs` (no se edita a bruto `rust-core/src/agent_mejora.rs, que es compartido), con 5 tests en el crate aislado (al mutar el codigo cae el test) y el `pub mod` en el commit 182d837.

## Riesgos

- **Licencia dual MIT/Apache-2.0** (ficheros `LICENSE-MIT` y `LICENSE-APACHE` leidos). Veredicto de puerto: permiso de copia claro; se porta a `rust-core/src/` bajo una de las dos (Apache-2.0, por su aviso de patente) y la atribucion se anota en el aviso de licencias del daemon.
- **Portabilidad del codigo:** puerto directo a `rust-core/src/task_scheduler.rs`, `rust-core/src/agent_mejora.rs`, `rust-core/src/android.rs`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Antiguedad del modelo de lenguaje:** el repo trabaja contra la API de OpenAI Responses, con
  SSE y llamadas a web search. Parte del diseno depende de capacidades concretas de ese proveedor
  (razonamiento, busqueda, herramientas), asi que la idea hay que traducirla, no copiarla.
- **Madurez:** 0 estrellas, unico autor. Los tests e2e son solidos (mock real, sin red), pero la
  base de usuarios es cero: tratar las ideas como **hipotesis a validar**, no como patron probado.
- **Riesgo de coste:** un fan-out de N agentes con busqueda web y compactacion puede multiplicar el
  gasto. El repo lo acota con `MAX_AGENTS`, `AUTO_MIN_AGENTS`/`AUTO_MAX_AGENTS`,
  `BUDGET_SKIP` y topes de caracteres. Anyadirlo a MegaDaemon exige el mismo cuidado:
  `rust-core/src/delegate.rs` ya tiene `estimate_cost_usd()` y `estimate_task_tokens()`.
- **Limites del analisis:** se leyeron el README, el arbol completo (60 ficheros) y la superficie
  publica de 22 ficheros Rust. No se leyeron las implementaciones (`src/research/agent.rs`
  son 17 KB, `src/research/store.rs` 23 KB, `src/research/js.rs` 22 KB) ni los
  prompts completos. El comportamiento exacto del checkpoint y de la ronda de gaps es
  NO VERIFICADO en detalle.
