# baoengineer/byom

- URL: https://github.com/baoengineer/byom
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-12-01
- Size: 71 files

## Que es

"Bring your own model": un router local minimo que hace que **Claude Code** pueda usar GPT (del plan de ChatGPT, con el login oficial de OpenAI y sin clave de API), GLM, Kimi, MiniMax, DeepSeek, Gemini, Groq, OpenRouter, Mistral, Cerebras, Together, xAI y modelos locales de Ollama o LM Studio. Claude Code **no se modifica**: sus tools, subagentes, hooks, servidores MCP, skills, modo plan y reanudacion de sesion siguen siendo los suyos. byom levanta un router en 127.0.0.1 que decide a que proveedor va cada peticion segun el ID del modelo.

## Stack

- **Rust** (30 .rs) en src/: accounts.rs, auth.rs, bridge.rs, catalog.rs, chat.rs, codexproxy.rs, config.rs, doctor.rs, launch.rs, pathrules.rs, providers.rs, relay.rs, request.rs, response.rs, roster.rs, routes.rs, skill.rs, sse.rs, store.rs, tui.rs, upstream.rs, usage.rs.
- **TUI propia** (tui.rs) para configuracion, con cuatro pestanas: Models, Providers, Roles y Usage.
- **Path guard**: contrib/byom-path-guard.py y contrib/test-path-guard.sh (un hook que protege rutas).
- **Instalacion**: Homebrew tap, cargo install, binarios con .sha256; instalacion con xattr -d por no estar notarizado en macOS.
- **Seguridad**: SECURITY.md, CODE_OF_CONDUCT.md.

## Arquitectura

- src/routes.rs      el mapa prefijo-de-modelo -> transporte y proveedor
- src/providers.rs   los proveedores
- src/upstream.rs    la conexion con el upstream
- src/relay.rs       el relay de Claude Code al router
- src/bridge.rs      el puente con Claude Code (y sus hooks)
- src/pathrules.rs   las reglas de rutas (con el path guard de Python)
- src/skill.rs       la skill que se carga en cada sesion
- src/roster.rs      el roster de modelos (principal, de fondo, de subagente)
- src/catalog.rs     el catalogo de modelos
- src/accounts.rs, src/auth.rs, src/store.rs   cuentas y credenciales
- src/request.rs, src/response.rs, src/sse.rs    la capa de protocolo
- src/usage.rs       peticiones, tokens y coste estimado
- src/doctor.rs      diagnostico
- src/launch.rs      el arranque de Claude Code con el router

## Las tres mejores ideas

### 1. El enrutado DECLARATIVO por prefijo de modelo

**La idea.** El diagrama del README lo deja claro: el prefijo del ID de modelo decide el transporte. openai/* va al plan de ChatGPT con el login oficial; openai-codex/* va a Codex a traves de un CLIProxyAPI local (opcional); zai/*, kimi/*, minimax/*, deepseek/*, openrouter/*, ollama/*, lmstudio/* van a APIs compatibles con Anthropic, reenviadas; groq/*, gemini/*, mistral/*, cerebras/*, together/*, xai/* van a APIs compatibles con OpenAI, traducidas; claude-* va a Anthropic con clave o con el login del propio Claude Code (opt-in).

**Por que es buena.** El prefijo es un **namespace explicito**, legible por una persona y por un modelo. Añadir un proveedor no es codigo nuevo en el enrutador: es una regla mas. Y el diagrama del README **es** la especificacion del enrutador, lo que hace el sistema auto-documentado.

**Donde esta.**
- src/routes.rs (el mapa prefijo -> transporte)
- src/providers.rs y src/upstream.rs (los proveedores y sus conexiones)
- El diagrama del README (la especificacion legible)

### 2. Un subagente y una skill POR MODELO, cargados en cada sesion: el enrutado se hace visible en el prompt

**La idea.** "Each session loads a byom skill and one subagent per model, so you can say 'get a second opinion from GPT' or 'have a fast model scan these files', and Claude picks the right one." Es decir: el enrutado no es invisible; **cada modelo disponible se presenta al agente como un subagente con su rol**, y el propio agente elige.

**Por que es buena.** Convierte un router opaco en una capacidad del agente. Y aplica la idea de team-agents ("los agentes menos inteligentes para lo mecanico, los mas inteligentes para planificar") pero de forma automatica: el modelo disponible y su rol son parte del contexto de la sesion.

**Donde esta.**
- src/skill.rs (la skill que se carga en cada sesion)
- src/roster.rs (el roster con modelo principal, de fondo y de subagente) y src/catalog.rs
- src/launch.rs (la sesion se arranca con la skill cargada)

### 3. El path guard: el hook que protege rutas y se puede probar

**La idea.** Un hook en Python (contrib/byom-path-guard.py) impide que el agente toque rutas prohibidas, y **el propio hook tiene su script de pruebas** (contrib/test-path-guard.sh). En Rust, el equivalente es src/pathrules.rs y el modulo bridge.rs, que ademas tiene un doctor.rs para diagnosticar el estado.

**Por que es buena.** Un hook de proteccion de rutas es un gate de una clase que MegaDaemon tiene (tool_policy.rs, CapabilityClass), y la parte importante es que **esta probado**: un hook sin test es una suposicion. La idea de pathrules.rs en Rust (declarativo, testeable, en el binario) es la version mejor.

**Donde esta.**
- contrib/byom-path-guard.py y contrib/test-path-guard.sh (el hook y su test)
- src/pathrules.rs (las reglas, en Rust) y src/doctor.rs (el diagnostico)
- src/bridge.rs (el puente donde se engancha el hook)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/delegate.rs + rust-core/src/provider_catalog.rs + rust-core/src/llm_gateway.rs + rust-core/src/skills.rs.**

1. **El enrutado declarativo por prefijo de proveedor.** delegate.rs ya tiene un enrutado determinista con una tabla de cuentas y un EWMA de calidad. La idea de byom: **el prefijo del ID de modelo declara el transporte**, de modo que la tabla de enrutado sea **datos** (un mapa prefijo -> cuenta, transporte, formato de API, coste) y no codigo. Eso permitiria anadir una cuenta o un proveedor editando una tabla, y haria el enrutado explicable con una tabla. Con las cuentas de delegate.rs (Claude, Kimi, MiniMax, DeepSeek, ChatGPT/Codex, planes Google) el prefijo es una identificacion natural.
2. **Un subagente por cuenta, visible en el prompt.** byom carga en cada sesion una skill y un subagente por modelo. En MegaDaemon, delegate.rs enruta trabajo a cuentas; la idea es que **cada cuenta disponible se presente al agente como un rol** ("una segunda opinion en Kimi", "un escaneo rapido con MiniMax"), de modo que el agente elija en vez de que el daemon.opine. Esto conecta el motor de delegacion con meta_agent.rs.
3. **El path guard testeado.** MegaDaemon tiene hooks_bridge.rs y tool_policy.rs, pero la idea de byom aporta la disciplina: **el hook de proteccion tiene su propio script de pruebas**. Con la experiencia medida del proyecto (hooks que rompen al agente, y la regla de "un hook nunca debe hacer fallar al agente"), un test del hook es barato y necesario.

**Extra reutilizable:** el roster con tres ranuras (modelo principal, modelo de fondo, modelo de subagente) es exactamente el "tier" de team-agents pero explicito en el dato. Y la pestana Usage (peticiones, tokens, coste estimado) es el panel de coste que falta en el cockpit de MegaDaemon.

**Puerto directo:**

- `src/routes.rs` (`routes`) -> `rust-core/src/llm_gateway.rs`.
- `src/pathrules.rs` (`pathrules`) -> `rust-core/src/tool_policy.rs`.
- `src/skill.rs` (`skill`) -> `rust-core/src/skills.rs`.
- `src/roster.rs` (`roster`) -> `rust-core/src/delegate.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **1 star, sin topics, reciente, y el propio README dice que requiere macOS o Linux**: sin validacion externa y con poco uso.
- **La premisa es fragile**: byom depende de un endpoint de ChatGPT (via el login oficial) y de la tolerancia de Claude Code a hablar con un router local. Si Anthropic endurece, el producto se rompe. Para MegaDaemon, que ya vive de integrarse con Antigravity (endpoint no oficial), esta dependencia es **estructural**: cualquier idea de enrutado debe ir acompanada del coste de mantenimiento de esa dependencia.
- **El nombre "byom" y el giro de "usar GPT con Claude Code" son marcas de posicion**: hay unadimension legal y de terminos de servicio (ya anotada en varios repos de la tanda). La idea tecnica del prefijo no arrastra ese problema.
- **Riesgo de copiar la tabla de prefijos**: los nombres de prefijo son un detalle de la interfaz; lo transferible es el principio (namespace explicito por prefijo), no la tabla concreta.