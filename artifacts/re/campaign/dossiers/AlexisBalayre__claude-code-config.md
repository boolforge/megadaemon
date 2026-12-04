# AlexisBalayre/claude-code-config

- URL: https://github.com/AlexisBalayre/claude-code-config
- License: MIT | Language: Rust | Stars: 3 | Last push: 2026-12-03
- Size: 244 files

## Que es

Una configuracion completa de Claude Code que se copia en cualquier repo: reglas por camino, skills, subagentes, **hooks deterministas** y una revision de PR multi-agente que corre en GitHub Actions. El README enuncia las tres apuestas del diseno: nada asume el stack del proyecto; **las reglas importantes son deterministas, no "prompted"** (los hooks cuestan 0 tokens y no meten un modelo en el bucle, asi que un agente no puede hablar su paso); y la revision de PR es un pipeline, no un prompt. Se instala con /adapt-to-project, que rellena el perfil del proyecto y poda lo que no aplica.

## Stack

- **Markdown** (80 .md) para reglas, agentes, skills y comandos; **TypeScript** (21 .ts) para el registro de hooks (register.tsx); **Rust** (103 .rs) en tools/hooks-rs, que implementa los hooks y la statusline.
- **Hooks deterministas** en tools/hooks-rs/src/ con su propio .cargo/mutants.toml (mutation testing).
- **AGENTS.md + CLAUDE.md**: la base tool-agnostic y la capa Claude Code que la importa.
- **project.env**: el perfil del proyecto (format/lint/typecheck/test/install, rutas generadas, patron de nombres, nombre del trunk).
- **rules/**: symlinks por camino que cargan docs/conventions/*.md solo cuando tocas ficheros que casan con el campo paths.
- **Statusline propia**: tools/hooks-rs/src/statusline.rs con directorio, rama (roja en main), modelo, nivel de esfuerzo, nombre de sesion, barra de uso de contexto, limites 5h/7d con cuenta atras, tokens y coste de sesion.

## Arquitectura

- AGENTS.md                  base agnostica (rol, mapa de convenciones, git)
- CLAUDE.md                  importa AGENTS.md y anade notas de Claude Code
- .claude/project.env        EL PERFIL: comandos, rutas generadas, nombres, trunk
- .claude/rules/             reglas por camino (core-conventions, testing-conventions)
- .claude/hooks/commands/    25 hooks: audit, board, comment-pruner, convention-spot-check,
-                           frozen-paths, gate-lock, git-safety, grant, launch-tick, lead,
-                           merge-poll, post-compact-state, protect-generated, push-gate,
-                           quality-checks, ready-check, source-check, store, tool-result-size,
-                           trunk-update, validate-file-naming, verify, worker-fence,
-                           worker-launch, worker-merge, worker-permission, worker-tmux, workers
- .claude/agents/             8 revisores + comment-pruner (review-correctness, review-perf,
-                           review-qa, review-quality, review-requirements, review-security,
-                           review-simplicity, review-validator)
- .claude/skills/            adapt-to-project, ci-and-agent-config, lead, pr-ci-review,
-                           review-retro, writing-for-agents
- .claude/worker/            worker-prompt.md, worker-settings.json, workers.tmux.conf
- .claude/spot-checks.tsv    los chequeos puntuales, como datos
- plugins/core/              4 agentes proactivos + 3 skills
- tools/hooks-rs/            la implementacion Rust de los hooks y la statusline

## Las tres mejores ideas

### 1. Las reglas importantes son DETERMINISTAS: un hook no se puede discutir

**La idea.** Los hooks se ejecutan sin modelo en el bucle y cuestan 0 tokens. Eles imponen el formato, el spot-check de convenciones, el nombre de los ficheros, la proteccion de los ficheros generados y **la regla de nunca commitear a main**. El README lo dice sin rodeos: "An agent cannot talk its way past a hook."

**Por que es buena.** Es la diferencia entre un gate y una instruccion. Una instruccion en el prompt es una sugerencia que un agente puede ignorar (o que un usuario puede ignorar); un hook es una condicion que se cumple o no. Y al no usar modelo, el gate es gratis y determinista.

**Donde esta.**
- .claude/hooks/commands/ (25 hooks; en especial git-safety.md, trunk-update.md, validate-file-naming.md, protect-generated.md, frozen-paths.md, quality-checks.md, convention-spot-check.md, push-gate.md)
- tools/hooks-rs/src/ (la implementacion en Rust, con mutation testing propio)
- .claude/settings.json (el registro de los hooks)

### 2. El perfil del proyecto en UN fichero, con una clave vacia que desactiva la comprobacion

**La idea.** Todo (comandos de formato, lint, typecheck, test, install, rutas generadas, patron de nombres de fichero, nombre del trunk) vive en project.env. Cada hook lo lee. Y la regla es que **una clave vacia apaga su comprobacion**, de modo que la ausencia de dato nunca es un fallo espurio. El comando /adapt-to-project (skills/adapt-to-project/SKILL.md) rellena ese perfil inspeccionando el repo y **poda lo que el proyecto no puede usar**.

**Por que es buena.** Es la diferencia entre una configuracion que se adapta a cada proyecto y una que hay que reescribir. Y el "perfil" como dato unico elimina la duplicacion de comandos en doc, hooks y scripts. Para MegaDaemon, que tiene gates repartidos y documentacion en varios sitios, un perfil unico es un buen patron.

**Donde esta.**
- .claude/project.env
- .claude/skills/adapt-to-project/SKILL.md
- .claude/spot-checks.tsv (los chequeos como dato, no como codigo)

### 3. La revision de PR como PIPELINE, con un validador que REFUTE los hallazgos debiles y sin canal de escritura al PR

**La idea.** Un preflight determinista resuelve el head del PR y el modo (review completo o incremental); luego **siete revisores con gate** reportan; despues un **validador refuta los hallazgos debiles**; y un script de poster escribe el resultado. El modelo **no tiene canal de escritura sobre el PR**, lo que es a la vez la defensa contra inyeccion y la razon por la que una ejecucion muerta publica igualmente "not reviewed".

**Por que es buena.** Tres cosas buenas en una: (a) separa la generacion de hallazgos de su validacion, con dos roles distintos; (b) el validador **refuta** en vez de acumular, que es lo que evita que un PR se llene de observaciones inutiles; (c) el aislamiento del canal de escritura convierte una instancia de prompt injection en un fallo contenido en vez de en un PR manipulado.

**Donde esta.**
- .claude/agents/ (los 7 revisores y review-validator.md)
- .claude/skills/pr-ci-review/{SKILL.md,REVIEW.md} y .claude/skills/review-retro/SKILL.md
- plugins/core/agents/ (convention-checker, migration-reviewer, security-reviewer, architecture-explainer)
- El workflow de GitHub Actions que ejecuta el pipeline

## Qué podría tomar MegaDaemon

**Punto de integracion principal: crates/gates/ + rust-core/src/hooks_bridge.rs + rust-core/src/tool_policy.rs.**

1. **La regla como hook determinista, no como prompt.** Esta es la idea central del dosier para MegaDaemon. El proyecto ya tiene crates/gates/ (una libreria sin dependencias que se ejecuta antes del build grande, en proceso y como binario md-gates) y ya tiene la regla de que un hook no debe romper al agente que lo ejecuta. Lo que falta es el **criterio explicito y por escrito** de que "las reglas importantes son deterministas": es decir, **cada invariante importante de MegaDaemon tiene un hook sin modelo**, no una instruccion en el prompt del agente. Concretamente, los hooks ya existentes (frozen-paths, protect-generated, tool-result-size, gate-lock, push-gate) son exactamente el patron, y la forma de declararlos como politica (en un project.env o su equivalente) los haria configurables y no dispersos.
2. **El perfil del proyecto como dato unico.** MegaDaemon tiene la misma dispersion: comandos en Makefile, en scripts/, en tools/, en el CI y en la documentacion. Un fichero de perfil (comandos de build, test, gate, rutas generadas, nombre del trunk) leido por todos los scripts y hooks, con la convencion de "clave vacia = comprobacion apagada", eliminaria la duplicacion y haria que un gate nuevo se activara por defecto en vez de por olvido.
3. **El validador que REFUTA los hallazgos.** Para el motor de auto-mejora (agent_mejora.rs) y para el sistema de revisiones (si lo hay), la idea es de dos roles: uno propone y otro **descarta** lo que no se sostiene. Hoy la evolucion de MegaDaemon produce hallazgos (60 defectos abiertos en AUDIT_ADVERSARIAL_V15.md) y el trabajo manual es filtrarlos. Un validador automatico que refute los hallazgos debiles antes de que lleguen al jefe es un ahorro real de tiempo y una mejora de la señal.

**Extra reutilizable:** la statusline de Rust (directorio, rama en rojo sobre main, modelo, esfuerzo, barra de uso de contexto, limites 5h/7d con cuenta atras, tokens y coste de sesion) es un panel de estado compacto que MegaDaemon podria usar tal cual en su cockpit: **el coste de la sesion y el uso de contexto, visibles sin pedir nada**. Y la idea de que el modelo no tenga canal de escritura (los hooks escriben, el modelo no) es un principio de contencion que aplica al MCP de MegaDaemon.

**Puerto directo:**

- `.claude/hooks/commands/gate-lock.md` (`gate-lock`) -> `crates/gates/`.
- `.claude/project.env` (`SOURCE_EXTENSIONS`) -> `rust-core/src/config_efectiva.rs`.
- `.claude/agents/review-validator.md` (`review-validator`) -> `rust-core/src/agent_mejora.rs`.
- `tools/hooks-rs/src/statusline.rs` (`statusline`) -> `rust-core/src/cockpit_server.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **3 stars, sin topics, muy reciente**: sin validacion externa. Ademas el propio README cuenta 7 skills donde la descripcion del repo dice 34: el repo esta en movimiento.
- **Es una configuracion de Claude Code, no un motor**: casi todo el valor esta en la disciplina (determinismo, perfil, pipeline), no en el producto. Traducirlo a MegaDaemon exige reescribirlo entero.
- **Riesgo de sobre-cargar el gate**: 25 hooks y un gate por turno slows el flujo y multiplica los puntos de fallo. MegaDaemon ya tiene un gate con muchas reglas (lang, higiene, sintaxis, propietario, unsafe); anadir mas reglas sin priorizacion es un riesgo real. La idea a tomar es "cada invariante importante tiene un hook sin modelo", **no** "25 hooks".
- **El /adapt-to-project depende de un modelo**: la adaptacion automatica del perfil al repo es una llamada a un agente. Para MegaDaemon, que debe funcionar con y sin LLM, la misma idea tiene que existir en version **determinista** (un escaner de ficheros que detecte el stack) y **con LLM** como refinamiento.