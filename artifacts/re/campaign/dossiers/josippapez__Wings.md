# josippapez/Wings

- URL: https://github.com/josippapez/Wings
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 1143 files

## Que es

Un workspace de terminal para agentes de codificacion (Claude Code, opencode) en macOS, nativo y escrito en Rust. Los proyectos viven en una barra lateral junto a los agentes que estan corriendo en ellos, y cada proyecto tiene pestanas y panes partidos de terminales reales. La UI la dibuja GPUI (el framework de Zed) y las terminales corren sobre libghostty-vt (la biblioteca de terminal de Ghostty). Los plugins se ejecutan en un sandbox QuickJS, sin navegador.

## Stack

- **Rust** (813 .rs) en apps/native/: GPUI para la ventana, libghostty-vt para el terminal, QuickJS para los plugins.
- **Binarios separados**: apps/native/src/bin/wings.rs (la app), wings-embed.rs, wings-plugin-worker.rs (el worker del sandbox), wings-terminal-server.rs.
- **Plugins** con WASM (38 ficheros .wasm) y paginas renderizadas (apps/native/pages/).
- **Agentes**: integracion con Claude Code y OpenCode; el propio Wings expone un servidor MCP que se inyecta al arrancar el agente.
- **Cuentas**: plugin de cuentas de Claude (que cuenta usa cada proyecto).
- **Reglas del propio repo para agentes**: .claude/rules/{builds,moving-parts,page-design,performance}.md, .claude/skills/{wings-cli-sign-in,wings-page-design,wings-performance,wings-plugin}/SKILL.md, .claude/hooks/*.py y .sh con sus tests.

## Arquitectura

- apps/native/src/
-   layout.rs, actions.rs, agents.rs, hotkey.rs, host.rs, markdown.rs
-   data_dir/            con data_dir/migrate.rs (migracion del perfil)
-   diff/                visor de diffs: comments.rs, patch.rs, rows.rs, stack.rs,
-                       viewer/ (compose, content, data, file_list, helpers, input, rows,
-                       stacked, state, threads, words), worktree.rs
-   page/                superficies por pagina: board_view.rs, code_view.rs, bench_view.rs...
-   installed/            que plugins estan instalados
-   bin/                 wings.rs, wings-plugin-worker.rs, wings-terminal-server.rs, wings-embed.rs
- plugins (WASM + paginas)

## Las tres mejores ideas

### 1. El workspace es DIRECCIONABLE por el agente: el propio MCP deja al agente pilotar los otros panes

**La idea.** Wings inyecta su servidor MCP en Claude Code y en OpenCode cuando arranca. A partir de ahi, el agente puede: listar los otros panes y **leer lo que muestran**, abrir una pestana y ejecutar un comando en ella, mandar un mensaje al agente de otro pane, buscar sesiones pasadas, y enviar una notificacion al usuario. Ademas, el plugin de herramientas se invoca desde la linea de comandos con wings <plugin> <tool>.

**Por que es buena.** Convierte el workspace en algo que el agente puede observar y actuar sobre, no solo una pantalla. Es la diferencia entre "el agente escribe codigo" y "el agente dirige un equipo de agentes en panes distintos". Y el hecho de que el mismo plugin se pueda llamar desde la CLI y desde el MCP significa que no hay dos rutas de ejecucion que mantener.

**Donde esta.**
- apps/native/src/agents.rs (integracion con los agentes)
- apps/native/src/bin/wings.rs (arranque del MCP e inyeccion en la configuracion del agente)
- apps/native/src/actions.rs (las acciones exposed al MCP)
- apps/native/src/page/ (las paginas que el agente puede escribir y leer)

### 2. El resumen de una linea de cada agente, calculado EN LOCAL, noAskeado al agente

**La idea.** Cada agente tiene un resumen de una linea de "en que esta trabajando", y ese resumen lo escribe **el Mac**, con el modelo on-device de Apple o con un modelo local de Ollama. El usuario no necesita preguntar al agente que esta haciendo.

**Por que es buena.** Resuelve el caso de uso real de supervisear una flota de agentes (muchos paneles, poca informacion) sin gastar cuota de un modelo de pago ni enviar el contenido del trabajo a un tercero. Y la UI puede ordenar por "necesita atencion" (el atajo global salta al agente que te necesita).

**Donde esta.**
- apps/native/src/agents.rs y apps/native/src/host.rs (el resumen se calcula en la maquina)
- apps/native/src/hotkey.rs (el salto global al agente que necesita atencion)
- README: "Each agent has a one-line summary of what it's working on, written on your Mac by Apple's on-device model or a local Ollama model."

### 3. Los plugins en un sandbox QuickJS, en un proceso separado, y solo con lo aprobado

**La idea.** Un plugin puede anadir badges, barras laterales, pestanas, bloques y acciones, y puede responder a los hooks de Claude Code. Pero corre en un sandbox QuickJS **sin navegador**, en un proceso aparte (wings-plugin-worker.rs), y "can only do what you approved".

**Por que es buena.** El aislamiento real (proceso separado + sandbox sin DOM) limita el radio de explosion de un plugin de terceros. Para MegaDaemon, que carga plugins (plugin_data.rs) y expone hooks (hooks_bridge.rs), el modelo de "plugin en un proceso con permisos declarados" es el norte.

**Donde esta.**
- apps/native/src/bin/wings-plugin-worker.rs (el worker del sandbox)
- apps/native/src/installed/ (que plugins estan y con que permisos)
- apps/native/src/page/ (las superficies que un plugin puede anadir)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/subagentes.rs + rust-core/src/panel.rs + rust-core/src/hooks_bridge.rs + rust-core/src/plugin_data.rs.**

1. **El estado de cada subagente como resumen de una linea calculado localmente.** subagentes.rs ya expone listar, obtener, promover, degradar y cancelar subagentes, pero no tiene una vision compacta de "que esta haciendo cada uno". La idea de Wings: **cada subagente publica un resumen de una linea**, y ese resumen lo produce un motor local (no un LLM de pago) o, si no hay motor local, el propio subagente lo declara al hacer su primer tool call. El cockpit podria asi mostrar una lista de subagentes con su estado real, que es exactamente lo que el modulo agent_motor.rs ya hace con el motor local peroextended a cada subagente.
2. **El panel como superficie direccionable por el agente.** MegaDaemon tiene board.rs (tablón) y coordina agentes. La idea de Wings: **el agente puede leer el estado de los otros agentes activos y enviarles un mensaje**, no solo esperar a que acaben. Eso encaja con service_bus.rs y con el opt-in mutuo que ya documenta subagentes.rs. Con el cuidado de que la lectura del estado de OTRO agente sea un permiso explicito (mismo criterio que CapabilityClass).
3. **Plugins en un proceso separado con permisos declarados.** plugin_data.rs y hooks_bridge.rs de MegaDaemon dan a los plugins acceso al daemon. Adoptar el patron: **el plugin corre en un proceso separado con su propio sandbox**, y los permisos que tiene son los que el usuario aprobo, no los del daemon. Es una mejora de seguridad de alto impacto y de bajo coste conceptual.

**Extra reutilizable:** la idea de que el mismo plugin se ejecute desde el MCP y desde la CLI (wings <plugin> <tool>) es un buen patron de MegaDaemon: las tools MCP (mcp_server.rs) y los comandos del daemon deberian compartir una unica capa de operaciones, no dos implementaciones.

**Puerto directo:**

- `apps/native/src/agents.rs` (`agents`) -> `rust-core/src/subagentes.rs`.
- `apps/native/src/bin/wings-plugin-worker.rs` (`plugin-worker`) -> `rust-core/src/plugin_data.rs`.
- `apps/native/src/actions.rs` (`actions`) -> `rust-core/src/coordination.rs`.
- `apps/native/src/diff/comments.rs` (`comments`) -> `rust-core/src/board.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Solo macOS y Apple Silicon**: GPUI + libghostty-vt sonDecision tecnicas que no aplican al movil Android de MegaDaemon. **La arquitectura es transferible, la pila no.**
- **0 stars, sin topics, muy reciente**: la validez de las ideas es teorica; el README es la unica evidencia.
- **El resumen local presupone un modelo on-device**: en Android, el equivalente seria un modelo local en el dispositivo (que el movil de MegaDaemon podria no tener). El fallback (que lo declare el propio agente) hay que disenarlo aparte.
- **GPUI y QuickJS son dependencias pesadas**: incorporar un framework de UI nativo y un motor JS como sandbox es una decision de arquitectura mayor, no una pieza pequena. Lo transferible es el patron de aislamiento, no las librerias.