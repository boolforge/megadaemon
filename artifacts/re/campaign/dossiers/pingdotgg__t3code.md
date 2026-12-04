# pingdotgg/t3code

- URL: https://github.com/pingdotgg/t3code
- License: MIT | Language: TypeScript | Stars: 88499 | Last push: 2026-12-03
- Size: 34113 files (24502 en .repos/, codigo de terceros vendorizado; unos 9600 propios)

Plataforma de escritorio y servidor que **conduce agentes de codigo ya instalados en tu maquina** (Claude Code, Codex, Cursor, OpenCode, Antigravity y cualquiera que hable ACP) y expone una unica interfaz multi-cliente: escritorio, web y movil. El hilo es la unidad de trabajo; cada hilo vive en su propio worktree de git.

## Que es

Un control plane de agentes de programacion: no vende tokens ni revende nada, se conecta con las suscripciones que el usuario ya tiene y las usa como backend de codificacion. La misma sesion se abre desde el escritorio, desde la web o desde el movil, y desde el movil se aprueban los pasos que el agente pide.

## Stack

- TypeScript en todo el stack, con **Effect** (effect) como marco de efectos: Effect.gen, Effect.all, Stream, FileSystem, Path, ChildProcess, Option. Es la eleccion dominante del repo.
- Monorepo apps/ mas packages/: apps/server (el daemon), apps/desktop (capa fina con boot.ts, preload.ts y caches de compilacion), apps/mobile (React Native), apps/marketing.
- packages/contracts para los tipos compartidos cliente/servidor.
- Lint propio como plugin de oxlint: oxlint-plugin-t3code/ con unas 30 reglas de estilo y de politica del producto.
- evals/ (66 ficheros) y native/ (71) para pruebas y bindings nativos.
- Se instala con brew, winget, scoop, nix, .deb o curl | sh; el comando t3 levanta el servidor y abre la web.

## Arquitectura

El **servidor** (apps/server/src/) es el corazon: server.ts, bootstrap.ts, serverLifecycleEvents.ts, serverRuntimeStartup.ts, serverRuntimeState.ts, serverOwnership.ts (un unico dueno del puerto, con legacyServerOwner.ts para migrar de versiones previas), socketHeartbeat.ts, serviceLauncher.ts. La capa de orquestacion vive en apps/server/src/orchestration-v2/, con adaptadores de proveedor en apps/server/src/orchestration-v2/Adapters y el catalogo de modelos en model-manifest.json.

Las fronteras estan escritas como documentos normativos: docs/internals/01_architecture.md, 02_effect-services.md, 03_providers.md, 04_environment-auth.md y 05_remote.md. Hay **checkpointing** en apps/server/src/checkpointing/, y auth, mcp, guest, assets y workspace son directorios de frontera de seguridad. apps/server/src/provider/ implementa la homologacion ACP de agentes de terceros.

El **escritorio** (apps/desktop/src/) es una capa fina: boot.ts, preload.ts, compileCache.ts, serverCompileCache.ts, cliCompileCache.ts, linuxSecretStorage.ts, mac-permission-preload.ts, preview-pick-preload.ts y preview-pip-preload.ts (picture-in-picture), legacyLocalStorageMerge.ts.

## Las tres mejores ideas

1. **La arquitectura escrita como documento normativo y aplicada automaticamente por ruta.** La idea: cada documento de docs/internals/ declara las fronteras arquitectonicas, y .coderabbit.config.ts mapea *patrones de rutas* a *documento que debe respetarse*, de modo que el revisor automatico recibe la regla vigente junto al diff. Por que es buena: convierte un documento de arquitectura en un gate ejecutable sin escribir un linter a medida. Donde esta: .coderabbit.config.ts (bloque DOC_RULES) y docs/internals/01_architecture.md hasta 05_remote.md.

2. **Plugin de lint con reglas de politica del producto, no de estilo.** La idea: un oxlint-plugin-t3code propio con reglas como no-untranslated-copy, no-low-value-comments, no-unreasoned-state-sync, no-frame-waits-in-browser-tests, no-polling-loop-in-tests, require-registered-list-scroll, no-global-process-runtime o no-hermes-unsupported-apis. Por que es buena: la mayoria de repos tienen linters de estilo; este codifica *decisiones* (todo texto visible debe estar traducido, los tests de navegador no deben hacer polling, los scrolls deben registrarse). Donde esta: oxlint-plugin-t3code/index.ts (el mapa rules) y oxlint-plugin-t3code/utils.ts (helpers de AST con Option).

3. **Aislamiento por worktree de git integrado en el modelo de hilo.** La idea: cada hilo de conversacion es un worktree; el diff se revisa y el commit, push y pull request salen del propio producto. Por que es buena: separa por diseno el trabajo paralelo de agentes, y hace del cambio del agente un objeto revisable con historial. Donde esta: apps/server/src/checkpointing/, apps/server/src/orchestration-v2/ y la parte de git por hilo del servidor.

## Qué podría tomar MegaDaemon

La idea 1 es la de mayor rendimiento y encaja con rust-core/src/gates.rs: si las fronteras de arquitectura de rust-core/src/ estan escritas como documento, un gate puede leerlas y aplicarlas por ruta de fichero, como el par .coderabbit.config.ts mas docs/internals/. En concreto rust-core/src/gates.rs podria anadir reglas del tipo tocar antigravity_*.rs exige tocar docs/internals/, y rust-core/src/cfg_lifter.rs seria el sitio natural donde generar esas tablas de rutas.

La idea 2 sugiere ampliar rust-core/src/hooks_bridge.rs con reglas de lint propias de MegaDaemon: proibir texto sin traducir en la Web UI (ya existe i18n.rs) y hacer que los tests de webui no usen esperas por frame.

La idea 3 apunta a rust-core/src/git_ops.rs y a rust-core/src/board.rs: MegaDaemon ya tiene tablero de tareas; darle a cada tarea un worktree aislado con su propio diff y su propio commit es un salto natural hacia agent_loop.rs.

- **Puerto directo:** `.coderabbit.config.ts` (`DOC_RULES`) -> `rust-core/src/gates.rs`.
- **Puerto directo:** `oxlint-plugin-t3code/rules/no-untranslated-copy.ts` (`isCopy`) -> `rust-core/src/i18n.rs`.
- **Puerto directo:** `apps/server/src/orchestration-v2/http.ts` (`OrchestrationProjectShell`) -> `rust-core/src/board.rs`.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Trademark separado del codigo**: la licencia MIT cubre el codigo pero no la marca T3 Code; cualquier fork debe renombrar. No aplica a MegaDaemon, pero avisa de que MIT mas marca es un patron habitual.
- **Monstruosidad del arbol**: 34k ficheros, de los cuales 24.5k son .repos/ (third-party vendorizado, con su propia carpeta third-party-licenses/). Copiar ese patron es riesgo legal y de mantenimiento, y ademas las licencias de los vendidos son heterogeneas.
- **Riesgo tecnico**: Effect es un framework con curva de aprendizaje alta y un perfil de concurrencia particular; MegaDaemon esta en Rust con async y no debe adoptar Effect, solo las ideas de frontera y de lint.
- **Deuda de diseno**: el volumen de ficheros de apps/server/src (serverRuntimeState.ts, serverLifecycleEvents.ts y companhia) sugiere una descomposicion por estados que MegaDaemon deberia evitar: preferible menos modulos con responsabilidades claras.
