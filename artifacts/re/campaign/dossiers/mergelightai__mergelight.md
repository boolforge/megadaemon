# mergelightai/mergelight

- URL: https://github.com/mergelightai/mergelight
- License: FSL-1.1 (source-available: ALv2 a los 2 anos) | Language: TypeScript | Stars: 0 | Last push: 2026-12-03
- Size: 303 files (árbol HEAD; 137 en `site/` y 133 en `packages/`)

## Que es
Mergelight hace *code review* de pull requests de GitHub usando la suscripcion de Claude, ChatGPT o Google AI que el usuario ya paga, ejecutandose en las GitHub Actions del propio repositorio.
El código revisado y el login de la IA nunca salen de la infraestructura del usuario: el producto es una Accion y un flujo de trabajo, no un SaaS que procesa tu código.
Incluye un servidor MCP propio para que el agente pueda leer código de forma segura, y una capa de proveedores (Claude Code, Codex, Antigravity `agy`) con la misma interfaz.
Va dirigido a equipos que ya pagan un plan de IA y quieren revisar PRs sin una factura por review.

## Stack
- TypeScript sobre Node (paquete `packages/mergelight/src`), sitio en `site/` (137 ficheros), flujos de GitHub Actions en `.github/` (8 ficheros).
- Servidor MCP sobre **stdio** (`src/mcp/server.ts`), implementado sin dependencias de protocolo: "It only has tools, so the protocol fits here with no dependencies".
- Proveedores como CLI ya autenticados: `claude` (Claude Code CLI), `codex`, `agy` (Antigravity CLI headless).
- Sin SDK de OpenAI/Anthropic en el camino de inferencia: se reusa el binario y su login.
- Publicación de comentarios vía la API de GitHub (`src/publish/diff-lines.ts`) y lectura de hallazgos vía `gh`.
- Licencia propia con clausula de "no comercial" y conversión automática a MIT a los 2 anos.

## Arquitectura
- `src/providers/index.ts` define el contrato común de proveedor (`cwd`, `prompt`, `schema`, `model`, `effort`, `logFile`, `timeoutMs`, `deadline`, `projectDocs`, `edit`) y el registro `PROVIDERS`.
- `src/providers/claude.ts`, `src/providers/codex.ts`, `src/providers/antigravity.ts` implementan ese contrato; cada uno sabe como autenticar, que herramientas limitar y como interpretar el error de límite de uso.
- `src/providers/agy-login.ts` localiza el *home* de cada corrida de Antigravity y lo aísla por uid, con permisos `0o700` y comprobación de propiedad vía `lstatSync` (carpeta real, no enlace simbolico).
- `src/mcp/code-server.ts` es el servidor de herramientas de solo lectura (read, search, find, list, y "ver un archivo tal como estaba en un commit anterior"), en Node puro, confinado al checkout.
- `src/mcp/server.ts` expone `list_findings` y `mark_finding_handled` para que un agente externo consuma y cierre los hallazgos de la revisión.
- `src/mcp/findings.ts` modela el hallazgo con campos ricos (`severity`, `likelihood`, `how_it_happens`, `what_breaks`, `fix`, `fix_cost`, `verdict`, `tier`, `rank`, `state`, `first_round`) y su estado de gestion.
- `src/publish/diff-lines.ts` decide en que líneas del diff puede GitHub aceptar un comentario inline, para no perder la revisión entera por una línea invalida.

## Las tres mejores ideas
1. **Aislamiento del login de la IA respecto al checkout no confiable, con lectura de código por MCP en lugar de shell.** El README de `antigravity.ts` documenta que `agy` no tiene modo de solo lectura y que obedece a ficheros del directorio de trabajo (`.agents/mcp_config.json`, `.agents/hooks.json`): todo eso se elimina *antes* de arrancar (`removeAgyFiles`), se le da un home nuevo con solo el login, y se le pasa un hook propio que solo deja pasar herramientas de lectura dentro del checkout. *Por que es buena:* en CI, el código del PR es código no confiable ejecutandose junto a credenciales; la mayoria de herramientas trata esto como un detalle. Aquí es el problema central y esta resuelto por diseño. *Donde esta:* `packages/mergelight/src/providers/antigravity.ts`, `src/mcp/code-server.ts`, `src/providers/agy-login.ts`.
2. **Resolución de enlaces simbolicos con `realpath.native` en vez del `realpath` de JavaScript, y lectura del camino real ya validado.** El comentario documenta el ataque: un symlink `evil -> up/../passwd` junto a `up -> /etc` y un `passwd` senuelo pasaria una comprobación hecha con el `realpath` textual de Node (que resuelve `up/..` como texto) pero abriria `/etc/passwd`. La solucion: seguir los enlaces con el sistema operativo (`realpath.native`) y leer *la ruta real que la comprobación vio*, nunca el enlace. *Por que es buena:* es un bypass de path traversal real y sutil, y la defensa esta escrita en el código en lugar de en un documento. *Donde esta:* `packages/mergelight/src/mcp/code-server.ts` (resolución de `roots`).
3. **Taxonomía de errores de cuota que distingue "plan agotado" de "modelo agotado".** `src/providers/codex.ts` define una clase de error con `plan`, `resets` y `modelOnly`: el caso "solo se agoto el modelo X, puede que otro modelo tenga saldo" se reporta de forma distinta a "la clave de API se quedó sin crédito", y el mensaje dice explícitamente que la API key "no tiene plan" para que nadie busque un uso de plan inexistente. *Por que es buena:* convierte el fallo opaco de un proveedor en una **accion concreta** (nombrar otro modelo, esperar al reinicio, cambiar a API key), que es exactamente lo que un orquestador necesita para reintentar solo. *Donde esta:* `packages/mergelight/src/providers/codex.ts`.

Extra: el flag `projectDocs` esta **desactivado por defecto** porque el checkout es el del PR: su autor podría escribir en `AGENTS.md` o en una skill lo que los revisores deben saltarse o lo que cuenta como "aprobado" para un check del equipo. Las convenciones del equipo llegan al prompt desde la rama base.

## Qué podría tomar MegaDaemon
- **`rust-core/src/antigravity_bridge.rs` / `rust-core/src/agyshim.rs` / `rust-core/src/hooks_bridge.rs`**: MegaDaemon ya tiene puente a Antigravity (`antigravity_bridge.rs`) y `agyshim.rs`. La idea a importar es el **perfil de ejecución saneado**: antes de lanzar un agente externo contra un workspace no confiable, eliminar sus ficheros de configuración (MCP/hooks/skills) del workspace y darle un home propio con solo el login. Concreto: un `exec_sanitized` en `antigravity_bridge.rs` + validación de permisos 0700 como la que hace `agy-login.ts`.
- **`rust-core/src/mcp_server.rs` / `rust-core/src/mcp_control.rs`**: MegaDaemon tiene su propio MCP. La idea de las **herramientas de lectura confinadas al directorio de trabajo, con resolución de symlinks por `realpath` del sistema** encaja como un modo "read-only" del servidor MCP de MegaDaemon: hoy `script_sandbox.rs` y `sandbox_linux.rs` controlan la ejecución; aquí el control es sobre la *lectura*. Ganancia: evitar que un agente lea ``/.ssh` o `/etc/passwd` a través de enlaces simbolicos sembrados en el proyecto.
- **`rust-core/src/provider_retry.rs` / `rust-core/src/quota_guard.rs`**: portar la taxonomía de error (plan vs modelo vs sin-plan) para que el reintento automático de MegaDaemon pueda *elegir otro modelo* en lugar de rendirse. Concreto: un enum `ProviderLimit { PlanExhausted{resets}, ModelExhausted{model}, NoCredit, NoPlan }` en `provider_retry.rs`.
- **`rust-core/src/board.rs` / `rust-core/src/board_schema.rs`**: el modelo de hallazgo (`severity`, `likelihood`, `how`, `what_breaks`, `fix`, `fix_cost`, `verdict`, `tier`, `state`) es un esquema de hallazgo reutilizable: MegaDaemon ya tiene `board_schema.rs`; añadir `tier` / `state` / `fix_cost` daria al board priorizacion real en vez de una lista plana.
- **`rust-core/src/hooks_bridge.rs`**: el patrón de "hook que deja pasar solo un subconjunto de herramientas" es una política de herramientas; en MegaDaemon la implementación natural es `tool_policy.rs` con una allow-list por perfil de ejecución (lectura vs. edición).

**Puerto directo:**

- `packages/mergelight/src/providers/antigravity.ts` (`antigravityLoginMessage`) -> `rust-core/src/antigravity_bridge.rs`.
- `packages/mergelight/src/mcp/code-server.ts` (`realRoots`) -> `rust-core/src/mcp_server.rs`.
- `packages/mergelight/src/providers/codex.ts` (`limitFrom`) -> `rust-core/src/provider_retry.rs`.

## Riesgos
- **Licencia FSL-1.1 (source-available, no OSI)**: uso con condiciones y paso a ALv2 dos anos despues de cada version; hay que leer el fichero LICENSE.md antes de portar. La idea se puede reimplementar sin depender de la cesion de derechos.
- **Riesgo de seguridad de las propias herramientas**: el `mcp/code-server.ts` es la parte más sensible del repo; cualquier regresion en la comprobación de symlinks abre lectura arbitraria. Es exactamente el tipo de componente que no debe trasplantarse a ciegas.
- **Muy poca senal de madurez**: 0 estrellas, push muy reciente, sin issues ni historico visible; la calidad esta garantizada por el estilo del código, no por la adopción.
- **Dependencia fuerte de CLIs de terceros** (Claude Code, Codex, `agy`) cuyas opciones y rutas cambian entre versiones: la capa de proveedor hay que revalidarla en cada actualizacion.
- **El proyecto es de EE review de PRs**: su nocion de "hallazgo" esta atada a `gh` y a la API de comentarios de GitHub; el valor transferible es el *modelo de hallazgo* y el *aislamiento*, no la integración concreta.
