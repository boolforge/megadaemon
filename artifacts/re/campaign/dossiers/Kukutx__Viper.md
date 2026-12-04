# Kukutx/Viper

- URL: https://github.com/Kukutx/Viper
- License: unknown (sin LICENSE en la raiz; devmate/ MIT, tradepilot212/ MIT, xuanshu/ AGPL-3.0) | Language: JavaScript/TypeScript | Stars: 2 | Last push: 2026-12-03
- Size: 983 files

## Que es

No es un proyecto sino un **contenedor de proyectos**: un unico repositorio que aloja tres herramientas MCP distintas, cada una en su carpeta, con su propio toolchain, sus propias dependencias, su licencia y su CI. DevMate es un runtime MCP local-first (ficheros, busqueda, Git, comandos, diagnosticos del editor, agentes de codificacion locales) distribuido como extension de VS Code, plugin de Obsidian y CLI. TradePilot 212 es una app MCP de broker (Cloudflare Workers) con preparacion de ordenes y confirmacion explicita para cada orden real. XuanShu es un motor de calendario chino auditable con API REST y servidor MCP.

## Stack

- **Node.js/JavaScript** (301 .mjs, 208 .ts, 46 .tsx), **Python** (114) para XuanShu.
- **MCP** como contrato comun de las tres herramientas.
- **Runtime de DevMate**: runtime/ con agents/ (acp.mjs, claude.mjs, codex.mjs, common.mjs), engines/ (browser-control-*, godot-*, automation-manifest), capabilities.mjs, coordination.mjs, connection-recovery.mjs, auth-client.mjs.
- **Extensiones**: devmate/chrome-extension/ (bridge.js, capabilities.js, popup.js, renew.js), devmate/obsidian-plugin/ (con su propio runtime embebido y un indice del vault: vault-index-core.js, vault-graph-core.js, path-policy.js).
- **Mercado de plugins de Claude Code**: .claude-plugin/marketplace.json, con instalacion via /plugin marketplace add Kukutx/Viper.

## Arquitectura

- .github/workflows/<carpeta>*.yml   el CI de cada proyecto, disparado solo si cambia esa carpeta
- .github/workflows/viper.yml        el gate UNICO de validacion del PR
- .github/dependabot.yml             dependencias por carpeta
- .claude-plugin/marketplace.json    el marketplace de plugins
- manifest.json, versions.json       el manifiesto de Obsidian, sincronizado con tools/obsidian-manifest.mjs
- devmate/          (Node, MIT)  runtime + extension VS Code + plugin Obsidian + CLI
- tradepilot212/    (TS, Cloudflare Workers, MIT)
- xuanshu/         (Python + JS vanilla, AGPL-3.0)

## Las tres mejores ideas

### 1. Un gate UNICO de validacion que agrega N checks por proyecto

**La idea.** Cada proyecto tiene su propio workflow (.github/workflows/<carpeta>*.yml) que se dispara solo cuando esa carpeta cambia. Ademas, viper.yml corre en **cada pull request hacia main**, invoca los checks de los proyectos que el PR toca y reporta **un unico check, "Validation Gate"**, que es el que exige la proteccion de rama.

**Por que es buena.** Es la solucion al problema de "la proteccion de rama exige un check, pero cada subproyecto tiene los suyos": un unico check agregado mantiene la proteccion simple sin perder la granularidad. Y el nombre del check es el que aparece en la UI de GitHub, asi que el equipo ve exactamente por que se bloquea un PR.

**Donde esta.**
- .github/workflows/viper.yml (el gate agregado, con el job changes y el gate)
- .github/workflows/devmate.yml, tradepilot212.yml, xuanshu.yml (los checks por proyecto)
- El README explica como mover un workflow a la raiz y convertir su trigger de pull_request en workflow_call, con defaults.run.working-directory por carpeta

### 2. Traer un repositorio CON su historial git, dentro del monorepo, sin perder el blame

**La idea.** Cuando se incorpora un proyecto, el codigo se trae con git filter-repo --to-subdirectory-filter para traerlo **con todo su historial**, de modo que git log -- <carpeta> y git blame siguen llegando a su primer commit. El README documenta el procedimiento completo, incluido el merge --allow-unrelated-histories y el ajuste de los triggers del workflow.

**Por que es buena.** El historial es el conocimiento. Un monorepo que borra la historia de sus componentes pierde la capacidad de responder "por que se cambio esto", que es justo lo que hace falta cuando se audita una decision.

**Donde esta.**
- La seccion "Adding a project" del README (el procedimiento con filter-repo, merge, git mv del workflow y el ajuste de paths)
- .github/workflows/viper.yml (el trabajo que consume el resultado)

### 3. La recuperacion de conexion como modulo explicito del runtime

**La idea.** El runtime de DevMate tiene ficheros dedicados a la conexion y a su recuperacion (runtime/connection.mjs, connection-recovery.mjs, connection-verify.mjs, connection-choices.mjs, cloudflare-connection.mjs, engine-state.mjs, coordination.mjs), y los motores de navegador tienen su propio runtime y sus propios esquemas (engines/browser-control-schemas.mjs, engine-io.mjs, browser-snapshot.mjs).

**Por que es buena.** Separa "hablar con el host" de "que hacer con el host", y hace que la recuperacion sea una funcion del runtime y no un try/catch disperso. Es el mismo requisito que tiene MegaDaemon con su cadena movil-tunnel-relay.

**Donde esta.**
- devmate/runtime/connection.mjs, connection-recovery.mjs, connection-verify.mjs, connection-choices.mjs
- devmate/runtime/coordination.mjs, engine-state.mjs
- devmate/runtime/engines/browser-control-{core,runtime,snapshot,actions,schemas}.mjs y engine-io.mjs

## Qué podría tomar MegaDaemon

**Punto de integracion principal: crates/gates/ + .github/workflows/ de MegaDaemon + rust-core/src/hooks_bridge.rs.**

1. **El gate unico de validacion, con los checks por area.** MegaDaemon tiene ya la biblioteca crates/gates/ (que corre en proceso y como binario md-gates) y un CI con varios jobs. La idea de Viper es aplicable: **un unico check "Validation Gate" que agregue los gates que apliquen a los ficheros tocados**, porque el CI de MegaDaemon ya suffered de merges que revierten trabajo (constante en la memoria del proyecto: "los merges en masa a main revierten el trabajo ya integrado"). Un gate agregado y nombrado hace visible por que se bloquea un PR.
2. **La disciplina de "traer codigo con su historia".** Cuando MegaDaemon integre codigo de fuera (el parche del endpoint del LS, los ficheros de Antigravity asimilados), el patron de filter-repo conserva el blame. Con el historial, cualquier auditoria futura puede responder por que existe cada linea.
3. **La recuperacion de conexion como modulo.** El canal movil-tunnel-relay de MegaDaemon (duckdns.rs, daemon_socket.rs, http_transfer.rs) tiene la misma fragilidad que el runtime de DevMate. Extraer "conectar, verificar, recuperar" en un modulo con casos nombrados es una mejora directa.

**Extra reutilizable:** el marketplace de plugins (.claude-plugin/marketplace.json) es una forma de publicar N herramientas instalables con un comando, con sus propias versiones. Para los plugins de MegaDaemon (plugin_data.rs) es una idea de distribucion, no de codigo.

**Puerto directo:**

- `.github/workflows/viper.yml` (`Validation Gate`) -> `crates/gates/` (reimplementar: no hay permiso de copiar).
- `devmate/runtime/connection-recovery.mjs` (`connection-recovery`) -> `rust-core/src/daemon_socket.rs` (MIT: copiar con atribucion).
- `devmate/runtime/capabilities.mjs` (`capabilities`) -> `rust-core/src/tool_policy.rs` (MIT: copiar con atribucion).

## Riesgos

- **Sin LICENSE en la raiz**: los tres subproyectos traen la suya (devmate/ MIT, tradepilot212/ MIT, xuanshu/ AGPL-3.0), asi que no hay una cesion global. Veredicto de puerto: desde devmate/ y tradepilot212/ se copia con atribucion; desde xuanshu/ el fichero portado lleva cabecera AGPL y el conjunto enlazado queda copyleft; lo que este en la raiz del monorepo se reimplementa.
- **Codigo muy heterogeneo** (Node, TS, Python, Workers, WASM de Godot): el repositorio es un contenedor, no un proyecto. La profundidad de analisis por subproyecto esta limitada en esta tanda; el dosier se centra en la organizacion del repositorio, que es donde esta el valor transferible.
- **0 stars, sin topics**: la validez de las ideas organizativas es teorica.
- **El motor de Godot (engines/godot-*) es un producto entero dentro de un producto**: escala la complejidad por debajo de la superficie visible. Advertencia para no copiar la forma "un repo con N productos" sin el filtro de gate agregado, que es lo que lo hace manejable.
- **Riesgo de mezclar domains**: un MCP de broker (TradePilot 212) dentro del mismo repo que un runtime local crea superficies de riesgo muy distintas. Para MegaDaemon, cuya mission es RE en dispositivos, la leccion es mantener cada superficie con su licencia y su CI aislados.