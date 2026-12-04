# rgdevment/Tisty

- URL: https://github.com/rgdevment/Tisty
- License: AGPL-3.0 | Language: Rust | Stars: 4 | Last push: 2026-12-03
- Size: 3500 files

## Que es

Una app de escritorio (Windows y macOS) que es a la vez un gestor de notas/documentos/tareas en Markdown plano y una **memoria de trabajo compartida con el agente**: el usuario y su agente leen y escriben en la misma memoria, en el mismo disco, en Markdown. Expone un servidor MCP local para que Copilot, Claude Code, Codex o Cursor retomen el trabajo donde lo dejaron, "una sección cada vez". Sin cuentas, sin suscripción, sin telemetría, sin servidor. La visualización es "Brainsty": un grafo 3D de todo el conocimiento, donde cada documento, tarea y etiqueta es un nodo.

## Stack

- **Rust**: crates/tisty-core/ (dominio: brain, agents, model, relay, docs, ics, store, history), crates/tisty-cli/ (el servidor MCP + hooks), crates/tisty-carrier/ (nube), crates/tisty-webdav/, crates/tisty-google/ (Drive), crates/tisty-onedrive/ (Graph), app/src-tauri/ (la app).
- **Frontend**: TypeScript (758 ficheros) + Biome; Vite; scripts de "engines" (page, paper, paced, oracle, served) en app/scripts/engines/.
- **App**: Tauri, con capabilities/default.json y capabilities/viewing.json (permisos por ventana).
- **MCP**: crates/tisty-cli/src/mcp.rs + 45 submódulos en crates/tisty-cli/src/mcp/ (113 ficheros).
- **Seguridad**: app/src-tauri/spare/{cloud,feed,updater}.pub — claves públicas de firma embebidas.
- **Tests**: nextest, .cargo/mutants.toml (mutation testing), guide-site con recorridos automatizados.
- **Docs**: una guía por idioma (en/, es/) con PDF y CSV de recorridos.

## Arquitectura

    crates/tisty-core/
      brain/        el grafo: network.rs, nodes.rs, linked.rs, card.rs, decided.rs,
                    reading.rs, alike/ (dictionary, likeness, spoken, tracks, typos, words)
      agents/       ficheros de agente: found.rs, gate.rs, hook_run.rs, hook_yes.rs,
                    agreeing.rs, joined.rs, homes.rs, builtin.rs (+ fixtures de AGENTS.md,
                    CLAUDE.md, SKILL.md, copilot-instructions.md)
      model/        tipos
      relay/        transporte
      docs/, ics/   documentos y calendarios
      store/, history/
    crates/tisty-cli/src/
      mcp.rs        el servidor MCP
      mcp/          45 verbos: saying, moving, opening, closing, reviewing, dropping,
                    handing, helping, remembering, relaying, prompting, ...
      hook.rs, hooks.rs, run_hook.rs
    crates/tisty-carrier/src/cloud/, tisty-webdav/, tisty-google/, tisty-onedrive/
    app/src-tauri/src/
      admitting.rs  el gate de admisión de dispositivos
      answers/      (153) las superficies que el agente puede leer
      wiring/       (47)

## Las tres mejores ideas

### 1. El gate de admisión: un dispositivo nuevo pide permiso con un CÓDIGO, y el MCP se cierra por defecto

**La idea.** El servidor MCP no está abierto a la red local: hay un proceso explícito de admisión. Un cliente nuevo pide entrar (admitting_ask), el usuario ve una pantalla con un código (admitting_shown), y decide: admitir de forma permanente (admitting_trust con el código), sólo este dispositivo (admitting_grant con el código), o rechazar (admitting_refuse). Se pueden listar los pendientes (admitting_look) y revocar una oferta (admitting_offer). Y lo crucial: **dentro del propio servidor MCP, la función admitted() se llama antes de atender cualquier petición** — si el dispositivo no está admitido, se devuelve Refused.

**Por qué es buena.** El fallo por defecto es "cerrado", y el cierre está en el *camino de la petición*, no en la configuración. Es el patrón correcto para cualquier superficie MCP.

**Dónde está.**
- app/src-tauri/src/admitting.rs — Admitted, Newcomer, admitting_ask(), admitting_shown(), admitting_trust(), admitting_cancel(), admitting_look(), admitting_offer(), admitting_grant(), admitting_refuse()
- app/src-tauri/src/admitting_test.rs
- crates/tisty-cli/src/mcp.rs — admitted(paths), Refused, turned_away(paths)

### 2. El MCP como superficie de VERBOS, con un único punto de "vetting"

**La idea.** En lugar de exponer "note.create" o "task.update", Tisty expone **verbos**: saying, moving, opening, closing, reviewing, dropping, handing, helping, prompting, relaying, remembering, mending, mistaking, placing, pressing, resuming, resurfacing, wholes, worded. Cada verbo es su propio módulo con su fichero y sus tests. Y todas las llamadas pasan por **vetted(name, params)**, que valida y devuelve o un Refused tipado; luego called() despacha. Hay además una categoría explícita de "solo lectura" (ONLY_READS, 4 herramientas) y un pointed() que dice qué herramienta requiere qué.

**Por qué es buena.** Dos cosas a la vez: (a) el vocabulario del MCP es el vocabulario del usuario, no de la base de datos, lo que hace que las herramientas de un agente se puedan componer; (b) **un único choke point de validación** con un tipo de error propio, en vez de validaciones dispersas.

**Dónde está.**
- crates/tisty-cli/src/mcp.rs — serve(), vetted(), called(), Refused, ONLY_READS, only_reads(), pointed(), turned_away(), written_or_read()
- crates/tisty-cli/src/mcp/ — los 45 módulos de verbo (brain/cards.rs, brain/search.rs, brain/ranking.rs, brain/project.rs, catalogue.rs, chores.rs, companion.rs, diary.rs, dropped.rs, each.rs, gists.rs, opening.rs, reviewing.rs, ...)
- crates/tisty-cli/src/mcp/tool_list.rs — el catálogo de herramientas

### 3. El "Brain": un grafo con búsqueda por similitud que tolera erratas

**La idea.** Notas, documentos y tareas no son filas en una tabla: son nodos de un grafo con conexiones (network.rs, nodes.rs, linked.rs). Sobre ese grafo hay una capa de búsqueda con **cuatro mecanismos distintos**: búsqueda por ranking, búsqueda por similidad (alike/likeness.rs), un diccionario de términos (alike/dictionary.rs), tolerancia a erratas (alike/typos.rs), rastreo de "trazas" y coincidencia fonética (alike/spoken.rs). Cada módulo tiene su test.

**Por qué es buena.** Resuelve el problema real de la memoria de agente: encontrar "lo que dijimos sobre esto" cuando el usuario no recuerda las palabras exactas. La tolerancia a erratas y el fonético son detalles que sólo se ocurren si el problema es real.

**Dónde está.**
- crates/tisty-core/src/brain/ — network.rs, nodes.rs, linked.rs, card.rs, decided.rs, reading.rs, own.rs, alike/ (dictionary.rs, likeness.rs, spoken.rs, tracks.rs, typos.rs, words.rs)
- crates/tisty-cli/src/mcp/brain/ — cards.rs, project.rs, ranking.rs, search.rs, tally.rs, zones.rs (la proyección MCP del grafo)

## Qué podría tomar MegaDaemon

**Punto de integración principal: rust-core/src/mcp_server.rs + rust-core/src/mcp_control.rs + rust-core/src/secretos.rs.**

1. **Fail-closed en el servidor MCP.** El MCP de MegaDaemon (mcp_server.rs, mcp_ext.rs, mcp_control.rs) expone herramientas al móvil y al cockpit. La idea de Tisty —que el servidor *compruebe la admisión antes de atender* y devuelva un error tipado en vez de un string— encaja directamente con la política de credenciales de MegaDaemon (que ya exige token en los endpoints de datos del cockpit). Concretamente: **ninguna tool MCP debería ejecutarse sin una comprobación previa de quién la pide**, y el fallo debe ser explícito y clasificado.
2. **Superficie de verbos + un único punto de vetting.** MegaDaemon tiene muchas tools repartidas entre mcp_server.rs, mcp_ext.rs, agent_coding.rs, adb_tool.rs, etc. Adoptar el patrón de Tisty: una función de vetting por entrada que valide (nombre, params) y devuelva un tipo de error propio, y un catálogo central (tool_list.rs) que describa qué tool necesita qué. Esto reduce el riesgo de que una tool nueva se cuelgue sin validación.
3. **Memoria de trabajo compartida con el agente, en Markdown, con búsqueda tolerante.** MegaDaemon tiene board.rs (tablón), notas de aprendizaje en agent_mejora.rs y skills.rs. La idea del "cerebro" (grafo + ranking + similitud + erratas) es una forma de que el agente **retome el trabajo donde lo dejó sin saber las palabras exactas**. Aplica bien a la memoria de trabajo del motor de delegación (delegate.rs) y a las notas de auto-mejora.

**Extra reutilizable:** la detección de ficheros de agente (AGENTS.md, CLAUDE.md, SKILL.md, copilot-instructions.md) con sus *fixtures* de forma (agents/fixtures/) y el gate que decide si un hook se ejecuta (agents/gate.rs, hook_run.rs, hook_yes.rs). MegaDaemon ya tiene skills.rs y hooks_bridge.rs; el patrón "fixture que fija la forma esperada + gate que la valida" es barato y reutilizable.

## Riesgos

- **Licencia AGPL-3.0**: la licencia **más restrictiva de la tanda**. AGPL obliga a que, si se modifica el programa y se ofrece por red, se publique el código modificado completo. Para MegaDaemon (que es un daemon que el usuario ejecuta y cuyo servidor de cockpit **sí** se expone por red/tunnel) esto es un problema real: **cualquier código derivado de Tisty que acabe en el daemon tendría que abrirse**. La consecuencia práctica: de este repositorio se pueden **documentar ideas** y poco más. No se debe portar código, ni siquiera fragmentos. El riesgo legal aquí es máximo comparado con MIT o Apache-2.0.
- **Sin stars, sin topics, autor único**: la validez de los patrones es real (el código está bien estructurado y tiene mutation testing), pero no hay evidencia de uso a escala.
- **Producto en otro plano**: Tisty es una app de notas; su conocimiento de agentes es de *integración* (leer/escribir memoria), no de *orquestación*. Lo transferible a MegaDaemon es la disciplina del gate y la superficie MCP, no la lógica de dominio.
- **Superficie grande**: 3500 ficheros, 153 en answers/ y 113 en mcp/ sólo. El coste de leerlo entero como referencia es prohibitivo; las ideas deben extraerse del subconjunto señalizado arriba.
- **Riesgo de imitación de vocabulario**: copiar el vocabulario de verbos de Tisty al MCP de MegaDaemon es una forma sutil de copiar diseño. La regla del proyecto es documentar la IDEA (un choke point de vetting, un fail-closed de admisión) y escribir el código propio.
