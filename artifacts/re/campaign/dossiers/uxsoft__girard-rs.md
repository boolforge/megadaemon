# uxsoft/girard-rs

- URL: https://github.com/uxsoft/girard-rs
- License: Apache-2.0 | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 536 files

## Que es

Un orquestador de agentes de escritorio en Rust con GPUI, al estilo de la app de GitHub Copilot. Se inicia sesion con la suscripcion de Claude, ChatGPT o GitHub Copilot (o con cualquier endpoint compatible con OpenAI) y se ejecutan **varios agentes de codificacion en paralelo, cada uno en su propia carpeta**. Cada sesion elige su **harness** (Claude Code, Codex o Copilot CLI) y su **modelo** por separado. La unidad de trabajo es un tablero Kanban: una tarjeta por trabajo, con su worktree aislado, su sesion, su plan, su revision y su merge.

## Stack

- **Rust** (422 .rs) con GPUI (via gpui-kit) para la UI; crates/girard es la app, crates/agent_core el nucleo.
- **Nucleo (crates/agent_core)**: harness_spec.rs, models.rs, events.rs, tools.rs, rpc.rs, sse.rs, effort.rs, attachments.rs, cli_login.rs, container.rs, mcp.rs, process_tree.rs, read_only.rs, http.rs.
- **Un crate por harness**: crates/claude_harness/, crates/codex_harness/, crates/copilot_harness/, cada uno con driver.rs, events.rs, items.rs, launch.rs y permissions.rs (mas diagnostics/parse en el de Claude, account.rs en el de Codex).
- **Proveedores**: crates/bedrock/ con body.rs, profiles.rs y sso.rs (AWS Bedrock con SSO).
- **Auth de Copilot**: crates/copilot_auth/ (device.rs, session.rs, store.rs).
- **Navegador**: crates/girard/src/canvas/browser/ con cdp.rs, devtools.rs, host.rs, hub.rs y proxy.rs.
- **Instalacion**: Homebrew cask, .deb, AppImage; mise para el toolchain; .config/nextest.toml.
- **Docs**: DESIGN.md, PRODUCT.md, README con mucho detalle de flujo.

## Arquitectura

- crates/agent_core/        el nucleo: spec del harness, eventos, items, tools, rpc, sse,
-                           effort, attachments, login por CLI, container, mcp,
-                           process_tree, read_only
- crates/claude_harness/    driver, events, items, launch, permissions, diagnostics, parse
- crates/codex_harness/     driver, events, items, launch, permissions, account
- crates/copilot_harness/   driver, events, items, launch, permissions, read_only, mcp_log
- crates/bedrock/           body, profiles, sso
- crates/copilot_auth/      device, session, store
- crates/girard/            la app: agents.rs, agent_picker.rs, agent_settings/ (+ isolation.rs),
-                           allow_list.rs, automations.rs, canvas/, archive.rs, app_analytics.rs

## Las tres mejores ideas

### 1. El harness como DRIVER con eventos e items tipados: la abstraccion que permite N agentes con un solo nucleo

**La idea.** Cada harness (Claude Code, Codex, Copilot CLI) tiene su crate con la misma forma: driver.rs (la ejecucion), events.rs (los eventos que emite), items.rs (las unidades de contenido que produce), launch.rs (el arranque) y permissions.rs (los permisos que pide). Y hay un harness_spec.rs en el nucleo que declara que es un harness. La app no sabe de Claude: sabe de harness.

**Por que es buena.** Es la abstraccion correcta para un producto cuyo valor esta en soportar muchos agentes. La app, el tablero, la revision y el merge se escriben una vez; añadir un harness nuevo es añadir un crate con la misma forma. Y el contrato de permisos por harness (permissions.rs) evita que cada agente tenga su propia nocion de "pide permiso".

**Donde esta.**
- crates/agent_core/src/harness_spec.rs (el contrato)
- crates/{claude,codex,copilot}_harness/src/{driver,events,items,launch,permissions}.rs
- crates/agent_core/src/process_tree.rs (el arbol de procesos del harness)

### 2. El tablero como UNICA via de crear trabajo, con estados que corresponden a acciones reales

**La idea.** "The board is the only way to create project work sessions." Y los estados del tablero no son etiquetas: cada movimiento **hace algo**. Backlog/To Do: la tarjeta espera. Planning: **se crea la rama, el worktree y la sesion de planificacion** (y si el proyecto tiene un "worktree setup", se ejecuta antes y el agente arranca cuando termina). In Progress: **se aprueba el plan y arranca la implementacion**. Code Review: un segundo agente revisa y el jefe elige que hallazgos se arreglan. Merge: commit, merge al destino, push y fast-forward. Done: los worktrees se limpian y el estado se marca.

**Por que es buena.** Convierte un kanban en un **protocolo de ejecucion**: el estado del tablero ES la maquina de estados del trabajo, y no hay otro camino para crear una sesion. Eso evita el trabajo paralelo fuera del tablero, que es la fuente tipica de colisiones.

**Donde esta.**
- crates/girard/src/agents.rs y agent_picker.rs (la creacion por el tablero)
- El flujo documentado en el README (los pasos 3 a 7 del quick start)
- crates/girard/src/agent_settings/isolation.rs (el aislamiento por worktree)

### 3. La tarjeta de resumen del coste y del tiempo, al terminar, con la sesion cerrada en solo lectura

**La idea.** Las transcripciones terminadas **se conservan en solo lectura** y acaban con una tarjeta de resumen: el coste estimado de la tarea a precios publicos de API, **el tiempo del agente repartido entre el modelo y las llamadas a herramientas**, el tiempo que estuvo esperando al usuario, y el tiempo total de planificacion a Done. En la tarjeta en curso se ve ademas el estado del worktree: commits por delante y por detras del destino (arrriba 3 abajo 5), lineas cambiadas desde que empezo la rama, ficheros sin commitear, y **Conflicts with main** cuando al fusionar el destino habria conflicto.

**Por que es buena.** Convierte dos preguntas que hoy se responden a ojo ("cuanto me costo" y "cuanto tiempo estuve esperando") en un dato permanente y comparable entre tareas. Y el detalle de "conflicto con main" es la metrica que de verdad predicts si una tarea se va a atascar.

**Donde esta.**
- crates/girard/src/archive.rs (las transcripciones terminadas en solo lectura) y su tarjeta de resumen
- crates/girard/src/agents.rs (los estados del worktree: commits, lineas, conflictos)
- crates/agent_core/src/attachments.rs y effort.rs (la medicion de effort y de coste)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/protocol_acp.rs + rust-core/src/acp_sesion_store.rs + rust-core/src/board.rs + rust-core/src/subagentes.rs.**

1. **El harness como driver con items y eventos tipados.** MegaDaemon ya tiene protocol_acp.rs (el esquema ACP vendorizado) y acp_sesion_store.rs. Adoptar la forma de girard: **un crate (o modulo) por agente, con driver/events/items/launch/permissions, y un spec comun**. La ventaja concreta para MegaDaemon: los permisos por harness (permissions.rs) allows que el gate unico de tool_policy.rs se especialice por harness sin que cada agente invente su propio idioma de permisos. Y el patron de items tipados es lo que permite que el cockpit (cockpit_server.rs) muestre el trabajo del agente de forma uniforme.
2. **El tablero como unica via de crear trabajo, con estados que ejecutan acciones.** El board.rs de MegaDaemon ya es el tablón. La idea: **mover una tarjeta a un estado EJECUTA la accion correspondiente** (crear worktree, arrancar planificacion, aprobar plan, pedir revision, mergear), y no solo la cambia visualmente. Con Autopilot (girard lo tiene: el tablero puede hacer los movimientos solo), el motor podria delegar las transiciones. Esto conecta directamente board.rs con delegate.rs y con subagentes.rs.
3. **La tarjeta de coste y tiempo al terminar.** MegaDaemon tiene price_table.rs, quota_guard.rs y el journal que lee agent_mejora.rs. La idea de girard: **cada tarea terminada deja una ficha con su coste, el tiempo en modelo, el tiempo en herramientas, el tiempo esperando al usuario y el tiempo total**. Con esa ficha, agent_mejora.rs deja de inferir ("los fallos se repiten") y puede **comparar tareas**: cual fue mas cara, cual espero mas al usuario, cual dio mas problemas. Es la medicion que hace falta para que la auto-mejora tenga un objetivo.

**Extra reutilizable:** el aviso de "Conflicts with main" calculado antes de la fusion (comparando con el destino tal y como se obtuvo por ultima vez) es una comprobacion barata que evita mergear a ciegas. Para MegaDaemon, cuyo historial documenta merges que revierten trabajo ya integrado, esta comprobacion automatica es directamente valiosa.

**Puerto directo:**

- `crates/agent_core/src/harness_spec.rs` (`harness_spec`) -> `rust-core/src/protocol_acp.rs`.
- `crates/codex_harness/src/permissions.rs` (`permissions`) -> `rust-core/src/tool_policy.rs`.
- `crates/girard/src/agents.rs` (`agents`) -> `rust-core/src/subagentes.rs`.
- `crates/girard/src/archive.rs` (`archive`) -> `rust-core/src/agent_mejora.rs`.

## Riesgos

- **Licencia Apache-2.0**: permiso de copia claro; puerto directo, con la cabecera NOTICE y la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **0 stars, sin topics, muy reciente, GPUI y macOS/Linux de escritorio**: la arquitectura es buena, pero el contexto es otro. MegaDaemon corre en Android y en un daemon de headless; la UI Kanban es de escritorio.
- **Superficie grande**: 536 ficheros para un orquestador. La profundidad de lectura por modulo no es posible en esta tanda; las ideas de arriba son las que la estructura del repo permite confirmar.
- **Autopilot es un riesgo**: dejar que el tablero mueva tarjetas solo es potente y peligroso. En MegaDaemon, con un motor que ya actua sobre un dispositivo real, la transicion automatica de estados debe tener la misma disciplina de gates que las demas acciones (tool_policy.rs, CapabilityClass).
- **El coste se estima a "precios publicos de API"**: util como referencia, pero no es el coste real del usuario (que puede tener una suscripcion). El numero es una estimacion y debe etiquetarse como tal; en un informe de gasto, confundir estimacion con hecho es exactamente el fallo que el modulo agent_motor.rs prohibe en MegaDaemon.