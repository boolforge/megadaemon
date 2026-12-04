# Electron-libre/cardinal

- URL: https://github.com/Electron-libre/cardinal
- License: MIT | Language: Rust | Stars: 5 | Last push: 2026-12-03
- Size: 785 files (árbol HEAD; 337 en issues/, 240 en crates/, 65 en docs/, 52 en specs/)

## Que es
Un único harness de agente reutilizado en muchos proyectos: el repositorio contiene las skills de Claude Code, los hooks, los checks, las recetas opcionales de just y el CI que un proyecto necesita para que un agente trabaje sus issues con seguridad.
El binario cardinal copia esos ficheros a cada proyecto y **avisa cuando una copia se ha desviado** del origen.
El flujo diario es orientado a issues: crear, priorizar, abrir un worktree por issue, dejar que el agente prepare un plan, pararse una vez para la validación del usuario, entregar test, código, docs, revisión y commit, y cerrar el issue.
Va dirigido a equipos que quieren que sus agentes trabajen con el mismo rigor en todos sus repositorios, sin reescribir las convenciones en cada uno.

## Stack
- **Rust**: workspace con crates/cardinal (la CLI y la lógica), crates/cardinal-ui (interfaz de terminal) y crates de herramientas.
- Formato de harness: **skills** de Claude Code, **rules** en .claude/rules, **hooks** allow/ask/deny, ficheros **managed** y ficheros **seed**, y una configuración por proyecto en .claude/cardinal.toml.
- Recetas **just** agrupadas por dominio (cardinal.just, issues.just, specs.just, commits.just, review.just), importadas unas a otras segun las features activas.
- CI en .github/workflows/cardinal.yml, más **specs/** (52 ficheros) y ADRs numerados que documentan cada decisión.
- Sesiones de Claude Code en tabs de zellij o como sesiones de fondo (claude --bg), elegibles por configuración.

## Arquitectura
El repo se divide en un **origen** (source) y **proyectos** (project):
- **files/managed**: ficheros que el harness posee y sobrescribe (skills, hooks, reglas).
- **seed/**: ficheros *del proyecto* que el harness crea solo si faltan, y nunca vuelve a escribir (los "project-owned").
- **entries/**: entradas de hooks y reglas allow/ask/deny que se inyectan en la configuración del proyecto.
- **cardinal sync** copia los managed y siembra los seed; **cardinal check** detecta la deriva (ficheros modificados localmente) y avisa; **cardinal update** fija la revisión (rev) en .claude/cardinal.toml y vuelve a sincronizar.
- **crates/cardinal/src/gate.rs** implementa el hook nativo de pre-commit que ejecuta el gate de revisión: mueve el pre-commit que el usuario ya tenia a pre-commit.user y **nunca lo sobrescribe**; cuando la fuente deja de gestionar el gate, sync lo retira y devuelve el hook del usuario. Un línea marcadora distingue el hook instalado del del usuario, y se escribe en cada revisión, manteniendo el nombre antiguo para que una versión vieja no mueva el hook del usuario y se dispare en bucle.
- **crates/cardinal/src/memory.rs** mide el presupuesto de memoria que Claude Code carga al arrancar (los CLAUDE.md, .claude/rules, AGENTS.md y los ficheros personales fuera de git que se cargan pero no se miden), siguiendo los saltos de import que hace Claude Code.
- **crates/cardinal/src/config.rs** reescribe la rev de la configuración en su sitio, dejando el resto de líneas intactas, y rechaza nombres de revisión con caracteres de control.
- **crates/cardinal-ui/** expone una pantalla de terminal con milestones, cola de issues, worktrees y medidas; las sesiones se abstraen detrás de un modo (zellij o sesiones de fondo), con llamadas acotadas en el tiempo y la lectura del ajuste personal desde el worktree principal (la copia en un worktree sobreviviria al cambio).
- **CI** comprueba en main y en cada PR que las copias y las specs estan al dia, además del formato de los mensajes de commit.
- **Evaluación**: cardinal run session-metrics, rule-breaches y delivered-quality responden a "hizo esta revisión al agente mejor?".

## Las tres mejores ideas
1. **Managed frente a seeded: el harness distingue lo que posee de lo que solo crea una vez, y detecta la deriva.** El origen tiene ficheros *managed* (que se sobrescriben) y ficheros *seed* (del proyecto, que solo se crean si faltan), y cardinal check detecta cuando una copia gestionada se ha modificado localmente. *Por que es buena:* es el problema real de compartir configuración entre repositorios: sin propiedad explícita, o el harness pisa el trabajo del equipo, o el equipo deja de actualizar el harness. Con la distincion y el chequeo de deriva, ambos casos son visibles. *Donde esta:* la estructura files/managed, seed/ y entries/ del repositorio origen, y los comandos sync y check de crates/cardinal/src/main.rs.
2. **El hook del usuario se preserva siempre, con una línea marcadora que sobrevive a las actualizaciones.** El gate de pre-commit mueve el hook existente del usuario a pre-commit.user, nunca lo sobrescribe, escribe una línea que identifica el hook instalado y la mantiene entre revisiones para evitar el bucle con versiones antiguas, y cuando el harness deja de gestionar el gate devuelve el hook al usuario. *Por que es buena:* el punto debil de la infraestructura de agentes pisa el hook de commit del equipo y nadie se da cuenta; el patrón de guardar-restaurar con marcador es barato y reversible. *Donde esta:* crates/cardinal/src/gate.rs (la lógica de pre-commit y de pre-commit.user).
3. **Medir el presupuesto de memoria que el agente carga al arrancar, separando lo que se mide de lo que solo se carga.** memory.rs contabiliza los ficheros CLAUDE.md, las rules y los AGENTS.md, distingue los ficheros personales (fuera de git, cargados pero nunca medidos) y sigue los saltos de import que hace Claude Code. *Por que es buena:* el contexto de arranque crece sin que nadie lo note y acaba comiendo la ventana del modelo; medirlo en el sitio donde el harness lo define permite poner un límite y detectarlo en CI. *Donde esta:* crates/cardinal/src/memory.rs (las tablas de rutas por directorio y el calculo del presupuesto).

Extra: la **evaluación del propio harness** (session-metrics, rule-breaches, delivered-quality) convierte el "mi agente mejoro?" en una pregunta con metricas, no en una impression.

## Qué podría tomar MegaDaemon
- **rust-core/src/skills.rs + rust-core/src/gates.rs**: la idea del **modelo managed/seeded con detección de deriva** es aplicable directamente al reparto entre el harness de MegaDaemon (que trae skills, gates y plantillas comunes) y el proyecto del usuario (que tiene sus propias reglas). Concreto: en skills.rs, marcar cada skill como gestionada o sembrada, y añadir un comando de comprobación que detecte las copias modificadas y lo indique en el board. Ganancia: los gates de MegaDaemon dejan de depender de que el usuario no los toque.
- **rust-core/src/hooks_bridge.rs + rust-core/src/tool_policy.rs**: la idea del **hook del usuario preservado con marcador** aplica a los hooks de MegaDaemon: antes de instalar un hook, renombrar el del usuario y guardarlo; si el hook gestionado se retira, devolverlo. Concreto: un gestor de hooks en hooks_bridge.rs con la regla de no sobrescribir y restauracion.
- **rust-core/src/contexto.rs + rust-core/src/compaction_epoch.rs**: la idea de **medir el presupuesto de memoria de arranque y separar lo medido de lo solo cargado** es directamente aplicable al contexto de MegaDaemon: un informe de "cuanto contexto consumes al arrancar y de donde" permitiria un gate de presupuesto de contexto.
- **rust-core/src/agent_mejora.rs**: la idea de la **evaluación del propio harness** (metricas de sesión, violaciones de reglas, calidad entregada) es el paralelo directo del motor de auto-mejora de MegaDaemon: en vez de medir si el agente mejoro, medir si el *harness* mejoro.
- **rust-core/src/repo_updates.rs + rust-core/src/self_update.rs**: la idea de **fijar una revisión del origen y sincronizar contra ella, con aviso de deriva**, encaja con la actualizacion del propio harness en MegaDaemon.

**Puerto directo:**

- `crates/cardinal/src/main.rs` (`Command`) -> `rust-core/src/skills.rs`.
- `crates/cardinal/src/gate.rs` (`LEGACY_HOOK`) -> `rust-core/src/hooks_bridge.rs`.
- `crates/cardinal/src/memory.rs` (`Loaded`) -> `rust-core/src/contexto.rs`.

## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Altamente acoplado a Claude Code**: las rutas de memoria, el formato de skills, los hooks y el trabajo con zellij dependen de como Claude Code carga su contexto. La idea (presupuesto de arranque) es portable; las rutas concretas no.
- **Dualizacion del estado**: el harness gestiona ficheros en cada proyecto y el proyecto tiene los suyos; con 337 ficheros de issues y 240 de crates, la superficie de conflictos es grande.
- **Poder real sobre el git del usuario**: el gate de pre-commit puede bloquear commits. Un gate mal calibrado es un FASTgate al desarrollo; el diseño lo resuelve con waived-review, pero el riesgo existe.
- **5 estrellas y push muy reciente**: sin adopción ni issues públicos; el valor esta en la disciplina de diseño (propiedad, deriva, preservacion), no en el código.
