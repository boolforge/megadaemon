# fsmiamoto/reagent

- URL: https://github.com/fsmiamoto/reagent
- License: unknown (el README declara MIT; la API de GitHub no devuelve SPDX) | Language: TypeScript | Stars: 1 | Last push: 2026-04-28
- Size: 129 files

## Que es

ReAgent es un servidor MCP local que convierte la revision de codigo hecha por una persona
en el bucle de trabajo de un agente programador. El agente genera codigo; ReAgent levanta una
interfaz web estilo GitHub (arbol de ficheros, comentarios por linea, aprobar / pedir cambios)
en el navegador; la persona comenta; el agente recoge el veredicto y sigue.
El problema que ataca: dar feedback linea a linea sobre trabajo en curso es comodo en un PR
de GitHub pero desproporcionado para cambios locales, y se hace de forma torpe por chat.

## Stack

- TypeScript en todo el repo. Dos paquetes: el servidor (`src/`) y la UI (`ui/`).
- UI: React + Vite + Tailwind (`ui/package.json`, `ui/vite.config.ts`, `ui/tailwind.config.js`),
  con store propio en `ui/src/store/reviewStore.ts`, `settingsStore.ts`, `themeStore.ts`.
- HTTP: Express (`src/http/server.ts`), envuelto en una fachada (`src/http/facade.ts`).
- MCP: servidor propio sobre transporte stdio (`src/mcp/server.ts`).
- Tests: Vitest (unitarios en `tests/`) mas un segundo proyecto de Vitest para e2e
  (`vitest.config.ts` y `vitest.e2e.config.ts`, con `tests/e2e/*.e2e.ts`).
- Desarrollo: Bun (`bun install`, `bun run build`, `bun run test`, `bun run dev`).
- Publicacion: CLI en npm como `@fsmiamoto/reagent`; se consume con
  `npx -y @fsmiamoto/reagent@latest mcp`.
- Resaltado de diff con `prism` (`ui/src/lib/prism.ts`).

## Arquitectura

El repo separa de forma deliberada tres planos, y esa separacion es su arquitectura principal:

1. **Dominio** (`src/review/`): `session.ts` modela la sesion de revision (estado,
   comentarios, veredicto), `service.ts` orquesta el ciclo de vida, `store.ts` persiste.
   `src/models/domain.ts` define los tipos del dominio; `src/models/api.ts` los tipos que
   viajan por HTTP; `src/models/schemas.ts` la validacion. El dominio no sabe nada de HTTP
   ni de MCP.
2. **Adaptadores de entrada**: el servidor HTTP (`src/http/server.ts`, `src/http/routes.ts`)
   y el servidor MCP (`src/mcp/server.ts`, `src/mcp/tools/createReview.ts`,
   `src/mcp/tools/getReview.ts`) **consumen la misma fachada** (`src/http/facade.ts`),
   de modo que la logica de negocio no se duplica entre la UI web y el canal MCP.
3. **Fuentes de material a revisar**: `src/git/git.ts` extrae diffs de git (cambios sin
   commitear, un commit concreto, diff entre ramas) y `src/files/files.ts` revisa ficheros
   locales arbitrarios.

El subproceso se gestiona con un lock de instancia unica (`src/http/lock.ts`): `reagent start`
arranca el servidor (por defecto puerto 3636, configurable con `--port` o `REAGENT_PORT`),
`--detach` lo deja en segundo plano, `reagent status` y `reagent stop` lo controlan.
El MCP server (`reagent mcp`) habla con ese servidor ya vivo; no levanta uno por llamada.
La UI es una SPA de React que consume la API REST: `Dashboard`, `ReviewView`,
`DiffViewer`/`SimpleDiffViewer`/`SplitDiffView`/`UnifiedDiffView`, `FileTree`,
`ReviewPanel`, `CommentInput`/`CommentList`, `StatusBadge`, `ThemeToggle`.
Tambien hay `ui/src/components/markdown/CommentableBlock.tsx`, que permite comentar bloques
de markdown: de ahi sale la revision de **planes**, no solo de codigo.

## Las tres mejores ideas

1. **Protocolo MCP de dos pasos: "abrir la conversacion" y "recoger el veredicto" van separados.**
   La herramienta `create_review` (`src/mcp/tools/createReview.ts`) crea la sesion y
   devuelve una URL; la herramienta `get_review` (`src/mcp/tools/getReview.ts`) devuelve
   el resultado ya completado, con la opcion de esperar (`reagent get <id> --wait`).
   Por que es buena: el agente **nunca se queda bloqueado dentro de una llamada MCP** esperando a
   un humano. Envia la peticion, sigue trabajando con lo que tenga, y vuelve a preguntar mas tarde.
   Eso convierte en un paso asincrono normal cualquier gate humano ("aprobame este plan antes de
   tocar el codigo") que normalmente colgaria el bucle del agente.
   Donde esta: `src/mcp/tools/createReview.ts`, `src/mcp/tools/getReview.ts`, y la CLI
   `reagent review` / `reagent get` de `src/index.ts`.

2. **Fachada unica entre dominio, HTTP y MCP: la logica de revision se escribe una sola vez.**
   `src/http/facade.ts` es la unica puerta de entrada al dominio, y tanto las rutas HTTP
   (`src/http/routes.ts`) como las herramientas MCP la usan. `src/models/domain.ts`,
   `src/models/api.ts` y `src/models/schemas.ts` son tres capas distintas.
   Por que es buena: cambiar la forma de la respuesta HTTP no toca el dominio, y anadir un
   transporte nuevo (otro CLI, un canal de mensajeria) no obliga a reimplementar la maquina de
   estados de la revision. Es la respuesta directa a "maximiza la reutilizacion de codigo".
   Donde esta: `src/http/facade.ts`, `src/models/domain.ts`, `src/models/api.ts`,
   `src/mcp/server.ts`.

3. **Lock de instancia unica y servidor detach, para que la herramienta no paga el arranque.**
   `src/http/lock.ts` garantiza que solo hay un servidor de revision activo; `--detach` lo
   deja corriendo; `reagent status --json` y `reagent stop --force` completan el ciclo.
   Por que es buena: el caso de uso real es "el agente pide revision, el humano revisa en el
   navegador mientras el agente sigue". Un servidor en segundo plano con estado consultable
   convierte la revision en un **objeto persistente con identificador**, no en una llamada.
   Esa misma idea (objeto persistente + consulta posterior) es la que necesita MegaDaemon para
   cualquier gate humano.
   Donde esta: `src/http/lock.ts`, `src/http/server.ts`, `src/index.ts`.

## Que podria tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/mcp_server.rs` + `rust-core/src/mcp_ext.rs`.**
  MegaDaemon ya expone herramientas MCP (`tool_definitions()`, `dispatch_tool()`,
  `handle_rpc()`, `run_stdio_mcp_server()`). Anadir el par
  `plan_review_create` / `plan_review_get` seria el equivalente del patron de dos pasos:
  el agente abre una sesion de revision sobre el `Plan` que produce `agent_core.rs`
  (`Plan`, `PlannedTask`), la persona lo aprueba o pide cambios en el cockpit
  (`rust-core/src/cockpit_server.rs`, que ya tiene UI movil y autenticacion fail-closed con
  `X-Seere-Auth-Token`), y el agente recoge el veredicto con una llamada posterior.
  Gana: un gate humano real (el gate de propiedad intelectual que vigila esta campana seria el
  primer consumidor) sin bloquear nunca el bucle del agente.
- **Punto de integracion secundario: `rust-core/src/task_scheduler.rs`.**
  El estado de una sesion de revision encaja como un `Task` mas del planificador, con su journal
  y su `record(kind, outcome)`: la aprobacion seria un outcome registrado, y
  `agent_mejora.rs` (`analizar()`, `aprender()`) podria contar de verdad cuantas
  revisiones se aprobaron a la primera, metrica de calidad del agente que hoy no existe.
- **Reutilizable como patron, no como codigo:** la idea de que la capa de dominio se escriba una
  sola vez y los transportes (HTTP, MCP) sean adaptadores. En MegaDaemon, `agent_core.rs`
  (`execute(kind, payload) -> {ok, summary, detail}`) es ya un despachador; aplicarle el
  patron de fachada (dominio -> fachada -> transportes) evitaria que `mcp_ext.rs`,
  `cockpit_server.rs` y `sshd.rs` carguen cada uno su copia de la logica de negocio.
- **Codigo no reutilizable:** todo esta en TypeScript con Bun/Express/React. No hay nada que
  portar a Rust tal cual; lo que se take es el **protocolo y la forma de la API**, no las lineas.

## Riesgos

- **Licencia:** el README declara MIT, pero la API de GitHub no devuelve SPDX y el arbol no lista
  un fichero `LICENSE` en la raiz: NO VERIFICADO que exista el texto de la licencia.
  Verificarlo antes de tomar nada. Si resulta ser MIT, no hay problema de compatibilidad con el
  proyecto.
- **No se puede copiar codigo:** aunque la licencia lo permitiera, el stack es TypeScript/Bun y
  los ficheros de interes son React/Express; portarlos a Rust no procede. Solo la idea.
- **Madurez:** 1 estrella, 4 issues abiertas, creado en noviembre de 2025 y **sin push desde el
  2026-04-28** (siete meses de inactividad frente a la fecha de esta campana). El diseno es
  referencia, pero la ejecucion puede estar parada: verificar que los tests siguen en verde antes
  de citarla como referencia viva.
- **Riesgo tecnico de seguridad:** el servidor expone la revision en el navegador. El repo
  gestiona el bind y el puerto (`--host`, `REAGENT_HOST`), pero no se ha leido el codigo de
  autenticacion: NO VERIFICADO si el puerto por defecto exige token. En MegaDaemon la regla es
  fail-closed (`X-Seere-Auth-Token`, token 0600 en `<state_dir>/cockpit_token`): cualquier
  cosa que se tome de aqui debe entrar por esa puerta, nunca abrir un puerto sin autenticar.
- **Analisis limitado:** se leyeron el README y el arbol completo; no se leyeron los ficheros
  fuente de `src/` ni de `ui/`. Los nombres de funcion citados proceden de los nombres de
  fichero y de las herramientas MCP declaradas en el README.
