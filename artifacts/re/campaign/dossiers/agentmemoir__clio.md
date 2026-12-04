# agentmemoir/clio

- URL: https://github.com/agentmemoir/clio
- License: Apache-2.0 | Language: Rust | Stars: 6 | Last push: 2026-12-03
- Size: 2799 files (árbol HEAD; 2422 en crates/, 139 en benchmarks/, 139 en scripts/)

## Que es
Memoria a largo plazo gobernada para agentes de codificacion: un servidor MCP local-first en Rust donde el agente guarda lo que aprende (convenciones, decisiones, preferencias) y recibe de vuelta las partes relevantes en sesiones posteriores.
La diferencia clave es que **cada escritura se comprueba antes de almacenarse**: hay admision (categoría, puntuacion, duplicados), se mantienen los hechos observados separados de las creencias inferidas, y se registra cuando cada uno fue cierto.
Habla MCP, así que funciona con Claude Code, Codex, OpenCode, Cursor, GitHub Copilot, **Antigravity**, Hermes y cualquier otro cliente MCP.
Va dirigido a quién quiere que el agente no olvide entre sesiones, pero sin que la memoria se convierta en un vertedero de texto.

## Stack
- **Rust** en un workspace grande (2422 ficheros en crates/), con SQLite o PostgreSQL como almacen, y indice de recuperacion hibrido (palabra clave, embedding y reranker).
- **Servidor MCP** en stdio (clio mcp stdio) y HTTP, con las herramientas store, retrieve y compose_context.
- **Instalación por harness**: el propio binario invoca el comando de cada cliente (claude mcp add, codex mcp add, opencode mcp add --global, cursor, github copilot, **agy mcp add** para Antigravity, hermes mcp add) y escribe en la ruta de configuración que corresponda a cada uno.
- Paquete de skills **clio-mcp** instalado en la carpeta de skills del agente.
- **hooks.d/** con comprobaciones de pre-commit (self-test del runner, aceptación del lookup de tests, self-test del gate, alcance del lint, pin de toolchain) y **benchmarks/** con baseline, ejecución y diff de perfiles.
- Documentación de comandos y configuración en docs/, y una carpeta skills/ con 19 entradas.

## Arquitectura
- **Admision antes de almacenar**: el diagrama muestra agent -> servidor -> admision (categoría, score, duplicados) -> almacen, y una flecha punteada de "rechazado, con un motivo" de vuelta al servidor. El ejemplo del README muestra la puntuacion de admision en la salida (admission_score 0.7, 0.7958...).
- **Categorías obligatorias**: cada memoria necesita una de task_spec, schema, tool_config, output_constraint o persona.
- **Tipos epistemicos y validez temporal**: cada fila guarda epistemic_kind (fact o belief), source_type (por ejemplo agent_inferred) y valid_from / valid_until. El README lo dice sin rodeos: la primera memoria es un hecho y la segunda una creencia que el agente infirio, y se queda marcada como tal.
- **Recuperacion hibrida**: ranking por palabra clave, embedding y reranker; el ejemplo muestra una coincidencia lexical con su puntuacion.
- **compose_context** devuelve un bloque de contexto **dentro de un presupuesto de tokens**.
- **Instalación y desinstalacion idempotentes por harness**: "Both clio install and clio uninstall --harness <name> are safe to run twice: each prints what it did, such as installed or already installed, and uninstall removes only Clio's entry." Los nombres ignoran mayusculas y se aceptan alias (claude-code, vs code).
- **hooks que nunca se tragan un fallo**: el patrón se repite en los cinco hooks de hooks.d/: si el proceso sale con código distinto de cero pero no imprime veredicto, el hook **imprime la salida que lo causo** en lugar de tragarsela. El comentario lo explica: "An exit status on its own sends the reader to the wrong place", y el único fallo que el filtro puede esconder es el self-test que muere a medias con un traceback, que no lleva ninguno de los patrones buscados.
- **Benchmarks con veredicto**: baseline.py, run.py (con suite, particion canary, max-probes, judge y generator por nivel) y profile_diff.py, que compara ajustes entre dos informes y devuelve el conjunto de ajustes que difieren, tratando como cambio también los que solo existen en un lado.

## Las tres mejores ideas
1. **La admision es un gate explícito con motivo, no un filtro silencioso.** Cada escritura pasa por una fase de admision (categoría obligatoria, puntuacion, detección de duplicados) y, si no se admite, vuelve al servidor **con el motivo**, sin almacenarse. *Por que es buena:* es la diferencia entre una memoria y un vertedero: el control esta antes del almacenamiento y es explicable, de modo que el agente puede corregir su propia solicitud en lugar de escribir a ciegas. *Donde esta:* la etapa Admission del diagrama y el admission_score en la salida de clio remember.
2. **Hechos y creencias separados, con validez temporal.** Cada memoria registra si es un hecho observado o una belief inferida por el agente, su source_type, y el intervalo valid_from / valid_until en el que fue cierta. *Por que es buena:* una memoria sin epistemica mezcla "el usuario dijo que usa cargo nextest" con "creo que el usuario prefieres X", y a los dos meses el agente trata ambos como igual de certain. Con el tipo epistemico y la vigencia, el agente puede ponderar y dejar de usar lo que caduco. *Donde esta:* las columnas epistemic_kind y source_type, el flag --epistemic-kind belief y --source-type agent_inferred del CLI, y el par valid_from / valid_until del almacen.
3. **La desinstalacion borra solo lo suyo y es idempotente.** uninstall --harness removes only Clio's entry, y tanto install como uninstall se pueden ejecutar dos veces sin dano, informando de lo que hicieron (installed, already installed). *Por que es buena:* todo instalador de skills y de integraciones MCP acaba tocando ficheros de configuración ajenos; el contrato de "solo lo mio, y las dos veces" es la forma barata de no romperle el entorno al usuario. *Donde esta:* el gestor de instalación por harness y su uninstall.

Extra: el **hook que imprime la salida que lo causo cuando no hay veredicto**, repetido en los cinco hooks, evita el peor fallo de un hook: fallar sin decir por que.

## Qué podría tomar MegaDaemon
- **rust-core/src/agent_core.rs + rust-core/src/agent_mejora.rs + rust-core/src/gates.rs**: la idea de la **admision con motivo antes de escribir en la memoria** es la que más encaja con el motor de auto-mejora de MegaDaemon. Concreto: en agent_mejora.rs, antes de guardar una leccion aprendida, exigir categoría (spec, schema, tool_config, output_constraint, persona), calcular una puntuacion de admision, comprobar duplicados y, si no se admite, devolver el motivo para que el agente lo corrija. Ganancia: el motor deja de acumular lecciones redundantes o irrelevantes, que es su fallo típico.
- **rust-core/src/board.rs + rust-core/src/message_tree.rs**: la idea del **tipo epistemico y la vigencia temporal** es aplicable al board de MegaDaemon: cada fila podría decir si es un hecho observado, una decisión tomada o una inferencia del agente, y desde cuando es valida, de modo que el digest no presente como vigente una conclusión caducada.
- **rust-core/src/skills.rs + rust-core/src/antigravity_bridge.rs + rust-core/src/agyshim.rs**: la idea de la **instalación idempotente por harness que solo toca su propia entrada** es directamente aplicable: MegaDaemon instala skills en Claude Code, Codex, OpenCode y Antigravity, y debe garantizar que su uninstall no borra nada ajeno y que instalarlo dos veces no rompe nada. Concreto: el mismo contrato en skills.rs, con el comando de agente correspondiente a cada runtime (incluido agy mcp add, que escribe en ~/.gemini/config/mcp_config.json).
- **rust-core/src/hooks_bridge.rs**: la idea de los **hooks que siempre imprimen un veredicto y, si no lo hay, imprimen la salida causante** es una mejora de calidad directa para los hooks de MegaDaemon: un hook que falla en silencio es peor que uno que no existe.
- **rust-core/src/mcp_server.rs + rust-core/src/contexto.rs**: la idea de **compose_context con presupuesto de tokens** es la misma que necesita el ensamblador de contexto de MegaDaemon: devolver un bloque ajustado al presupuesto, no todo lo recuperado.

**Puerto directo:**

- `crates/clio-admission/src/decision.rs` (`Candidate`) -> `rust-core/src/agent_core.rs`.
- `crates/clio-store/src/sqlite_memory.rs` (`map_item_columns`) -> `rust-core/src/board.rs`.
- `crates/clio/src/agent_harness.rs` (`remove_argv`) -> `rust-core/src/skills.rs`.

- **Puerto aplicado (2026-12-04):** la idea ya esta en CODIGO dentro de MegaDaemon: `rust-core/src/admision_memoria.rs` (modulo propio, con test), cableado en `rust-core/src/lib.rs`; upstream: agentmemoir/clio, `crates/clio-admission/src/decision.rs` (`Candidate`).
## Riesgos
- **Licencia Apache-2.0**: permiso de copia claro; **puerto directo** a rust-core/src/, con la cabecera NOTICE, el aviso de licencia y la declaracion de modificacion (patron docs/ACP_VENDOR_LICENSE.md).
- **Estado 0.2.0 pre-1.0**: el propio README avisa de que comandos e interfaces pueden cambiar entre releases.
- **Superficie de instalación amplia**: clio modifica la configuración de seis o siete harnesses distintos, cada uno con su formato y su ruta; cada uno es un punto de rotura y hay que mantenerlo.
- **El modelo de memoria depende del cliente MCP**: si el agente no llama a store, no hay memoria; el README lo asume explícitamente ("the agent decides what to store and when to recall it") y eso es una fuente de variabilidad que no se puede corregir desde el servidor.
- **Doble escritura por harness**: el servidor registrado se añade a cada cliente, de modo que el mismo agente puede tener varias instancias de Clio configuradas en harnesses distintos; el comportamiento de "la memoria que gana" no queda claro en el README.
