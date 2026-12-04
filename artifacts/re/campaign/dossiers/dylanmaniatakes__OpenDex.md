# dylanmaniatakes/OpenDex

- URL: https://github.com/dylanmaniatakes/OpenDex
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-27
- Size: 66 files

## Que es

Un espacio de trabajo de escritorio para chatear con modelos y trabajar sobre proyectos locales con un agente de codificacion. Se conecta a servidores de inferencia locales, APIs alojadas o herramientas de linea de comandos respaldadas por cuenta (Codex CLI para ChatGPT, Claude Code para Claude). El chat guarda las conversaciones en tu ordenador y funciona sin cuenta de OpenDex. Lo relevante para esta campana: **los servicios son independientes** (puedes elegir un proveedor distinto para chat, busqueda web, imagenes, voz y dictado), **editar un prompt crea una rama y conserva la conversacion original**, y hay un agente remoto emparejado que puede trabajar en un VPS mientras las herramientas locales siguen en tu maquina.

## Stack

- **Rust** (31 .rs) en src/: agent.rs, claude.rs, codex.rs, context.rs, desktop.rs, images.rs, memory.rs, state.rs, transcription.rs (con local.rs), voice.rs, web.rs, mcp.rs, backup.rs, workspace_bridge.rs, workspace_relay.rs y providers/{gemini,mod,remote,wire}.rs.
- **UI sin build**: ui/ con app.js, index.html, style.css y varios modulos (settings.js, dictation.js, history-search.js, icons.js, image-settings.js, mcp-context.js, voice.js, dom.js, backup-settings.js). Es un front unbundled, como dice el README.
- **Verificacion del release**: scripts/verify-release.py, scripts/release.sh, scripts/check.sh, scripts/bundle-macos.sh, scripts/build-manifest.py.
- **Iconos generados**: scripts/icon.swift (Swift, para el icono de macOS).

## Arquitectura

- src/providers/     mod.rs, wire.rs (el formato de la conversacion comun),
-                    remote.rs (los proveedores remotos), gemini.rs
- src/workspace_bridge.rs, workspace_relay.rs   el puente con el agente remoto emparejado
- src/agent.rs, src/context.rs, src/memory.rs     el agente, su contexto y su memoria
- src/claude.rs, src/codex.rs                     los adaptadores de CLI por cuenta
- src/backup.rs      las copias de seguridad
- src/transcription.rs (+ local.rs), src/voice.rs, src/images.rs
- src/mcp.rs         las conexiones MCP
- ui/                el front sin empaquetar

## Las tres mejores ideas

### 1. Los servicios independientes: un proveedor distinto para cada capacidad

**La idea.** "Independent services let you choose **separate providers for chat, web search, image generation, speech, and dictation**." No es un unico proveedor de IA con todo dentro: cada capacidad tiene su proveedor, su credencial y su adaptador (providers/wire.rs define el formato comun; providers/remote.rs y providers/gemini.rs los remotos).

**Por que es buena.** Es la descomposicion correcta: la busqueda web, la imagen y el dictado tienen proveedores y costes muy distintos del chat, y atarlos a un unico proveedor es una decision de la epoca de los chatbots unicos. Ademas, con la separacion, cada capacidad puede degradar por separado (sin busqueda web, el chat sigue funcionando).

**Donde esta.**
- src/providers/{mod,wire,remote,gemini}.rs (la abstraccion y sus adaptadores)
- src/transcription.rs con local.rs (el dictado, con variante local y remota) y src/voice.rs
- src/images.rs (la generacion de imagenes) y el bloque de web search en src/web.rs
- La seccion "Independent services" del README

### 2. Editar un prompt crea una RAMA y conserva la conversacion original

**La idea.** "In Model Chat, editing a prompt or retrying a reply **starts a branch and preserves the original conversation**. Branch from here is available in both modes." La conversacion se puede renombrar, exportar y anadirle instrucciones.

**Por que es buena.** Es la misma idea que la afinidad de conversacion de claudex pero en el otro sentido: **en vez de forbidir el cambio, se permite y se conserva el original**. Un historial ramificado permite explorar alternativas sin perder el camino, y es el modelo que necesita cualquier agente que proponga variaciones. Para MegaDaemon, cuyo historial esta en agent_loop.rs, la idea de **ramas en vez de sobrescritura** es muy pertinente (y encaja con compaction_epoch.rs, que ya marca epocas en vez de borrar).

**Donde esta.**
- src/context.rs (el contexto de la conversacion y sus ramas)
- src/state.rs y src/agent.rs (la maquina de estados de la conversacion)
- La seccion "Model Chat" del README (la creacion de rama al editar o reintentar)

### 3. El agente remoto emparejado, con las herramientas locales separadas de las remotas

**La idea.** "A paired Hermes connection can handle approved tasks on a VPS while OpenDex continues to run **workspace tools locally**." Es decir: el reparto es explicito. La parte que consume recursos del servidor va al servidor; **las herramientas de espacio de trabajo siguen en tu maquina**. Y "approved tasks" significa que el trabajo remoto necesita aprobacion.

**Por que es buena.** Es la separacion de recursos bien resuelta: no todo va al mismo lado porque el agente remoto es el que tiene la CPU y el espacio, pero los ficheros del usuario siguen siendo del usuario. Para MegaDaemon, que ya separa el movil (con ADB) del PC (con el relay), es el mismo reparto, y el nombre de los ficheros lo confirma: workspace_bridge.rs (el puente) y workspace_relay.rs (el relay).

**Donde esta.**
- src/workspace_bridge.rs y src/workspace_relay.rs (el puente y el relay)
- src/agent.rs (la seleccion de donde corre cada parte)
- La seccion "Connect a remote agent" del README

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/agent_loop.rs + rust-core/src/compaction_epoch.rs + rust-core/src/protocol_acp.rs + rust-core/src/llm_gateway.rs.**

1. **El historial como ramas, no como sobrescritura.** MegaDaemon ya tiene compaction_epoch.rs (la compactacion no borra: marca una epoca). La idea de OpenDex da el paso siguiente: **cuando el usuario o el agente reintenta o edita una instruccion, se crea una rama y el original se conserva**. Concretamente en agent_loop.rs: el historial pasa a ser un arbol de turnos con ramas, y el continuar por defecto es la ultima rama. El beneficio es inmediato: se puede ver que paso si el hacia esto, y el motor de auto-mejora puede comparar ramas.
2. **Los servicios independientes, con degradacion por capacidad.** llm_gateway.rs y provider_catalog.rs de MegaDaemon tratan el proveedor como una cosa unica. La idea: **cada capacidad (chat, busqueda, transcripcion, imagen) tiene su proveedor y su estado**, y la UI muestra cual esta disponible. Para el caso de MegaDaemon, la capacidad critica es el chat y las secundarias son las tools; pero el patron se aplica al motor local frente a la nube: si el motor local esta caido, la transcripcion y el chat siguen con lo que haya, cada uno con su estado.
3. **El agente remoto con las herramientas locales separadas.** workspace_bridge.rs y workspace_relay.rs son la misma separacion que MegaDaemon necesita entre el movil y el PC. La idea concreta: **cada tool declara donde se ejecuta** (en el movil, en el PC o en el relay), y el reparto es explicito en la declaracion de la tool, no en el codigo que la invoca. Eso permitiria que el motor de delegacion (delegate.rs) enrute **la parte de la tarea que corresponde a cada maquina**, no solo a cada cuenta de LLM.

**Extra reutilizable:** la verificacion del release como script separado (scripts/verify-release.py + scripts/release.sh + scripts/check.sh) es una forma de que el gate de release sea un artefacto ejecutable y testeable. MegaDaemon ya tiene tools/acceptance_release.sh, que es el mismo patron; la idea anade el script de verificacion en Python, que es mas comodo de extender que un script de shell largo.

**Puerto directo:**

- `src/context.rs` (`context`) -> `rust-core/src/agent_loop.rs`.
- `src/providers/wire.rs` (`completion_message`) -> `rust-core/src/provider_catalog.rs`.
- `src/workspace_bridge.rs` (`Bridge`) -> `rust-core/src/coordination.rs`.
- `src/backup.rs` (`backup`) -> `rust-core/src/state_dir.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **0 stars, sin topics, reciente, y la plataforma probada es solo macOS en Apple Silicon**: sin validacion externa. El build es ad-hoc signed and distributed without notarization, lo que el README reconoce.
- **El front sin empaquetar limita la sofisticacion**: para una app de escritorio compleja (diffs en linea, aprobaciones, busqueda global, ramas) el HTML+JS plano se queda corto; el repo lo sabe y por eso dice unbundled frontend. Para MegaDaemon, cuyo cockpit ya es HTML plano, la limitacion es la misma y la solucion tambien.
- **Producto de escritorio con cuentas de Claude/ChatGPT**: la misma dependencia de endpoints y de terminos de servicio que el resto de la tanda. Para MegaDaemon, cuyo motor de delegacion se apoya en la misma premisa, esto es un riesgo sistematico y no local.
- **El paralelismo con la separacion movil/PC de MegaDaemon es analogico, no identico**: la topologia de MegaDaemon (movil, tunnel, relay) tiene problemas medidos que no aparecen aqui (la key en una ruta, el tunnel que daba NXDOMAIN). La idea del reparto por declaracion de tool es buena; resolver la topologia es otra cosa.
