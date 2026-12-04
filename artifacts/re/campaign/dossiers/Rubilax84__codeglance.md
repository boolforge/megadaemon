# Rubilax84/codeglance

- URL: https://github.com/Rubilax84/codeglance
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03 (creado hoy mismo)
- Size: 119 files (104 `.rs`), 278 KB

## Que es
Un servidor MCP (y CLI) que enseña a un agente de código **la forma de un repositorio antes de que lea nada**: un mapa del proyecto (una línea por fichero), el contorno de un fichero con rangos de líneas, dónde se define un símbolo y su fuente. Al lado, `codeglance recall` busca en las transcripciones de sesiones de Claude Code, de modo que la compactación de contexto no pierde trabajo: una sesión nueva encuentra lo que hizo una anterior. El público es cualquier agente que hoy lee ficheros enteros de 600 líneas para usar un método.

## Stack
Rust (`cargo install codeglance`), edition moderna, `tree-sitter` con gramáticas de Rust, TypeScript y JavaScript, `rmcp` para el servidor MCP sobre stdio, `tokenizers` + Core ML (`objc2-core-ml`, sólo macOS) para las embeddings locales, `sha1_smol`, `clap`. `unsafe_code = "deny"` en lints. LTO thin y strip en release. Fuente canónica en GitLab, espejada en GitHub.

## Arquitectura
Módulos en `src/`: `repo/` (descubrimiento de repos y worktrees), `outline/` (contornos con tree-sitter), `lexical/` (búsqueda léxica), `vectors/` + `embed/coreml/` (búsqueda semántica), `similar/` (código parecido), `review/` (mapa de revisión), `recall/` (transcripciones), `search/`, `stats/` (uso), `hook/` con `grep_guard/`, y `embed/`. `tests/` con 28 ficheros. `scripts/coreml/` para entrenar o preparar el modelo.

## Las tres mejores ideas
1. **Leer por contorno: el agente ve el mapa y lee sólo el rango.** `map_file` devuelve cada clase, interfaz, tipo, enum, función y constante con su rango (`class OrdersService L8-212`, `method save L57-98`), y el agente lee `L57-98` en vez de las 212 líneas. La idea: **el coste de leer un repositorio se decide con un índice barato de símbolos**, no con el fichero entero. Dónde vive: `src/outline/` (tree-sitter), expuesta como `map_project`/`map_file`.
2. **Un hook que juzga las lecturas y siempre responde con la *respuesta*, no con un veto.** `codeglance hook` rehúsa un `Read` sin offset o un `cat` de un fichero de más de 150 líneas que `map_file` podría contornear; y cuando un `grep` busca *dónde se define* un símbolo, rehúsa la llamada y **responde con la definición** ("codeglance knows where `OrdersService` is defined under apps, libs..."). La idea: un hook que enseña la forma correcta de preguntar en vez de castigar. Dónde vive: `src/hook/` y `src/hook/grep_guard/`.
3. **La seguridad del hook es "no bloquear nunca": sale siempre con 0.** El hook analiza la línea de comandos (acepta `cd`, canaliza sólo a `head`/`tail`/`sort`/`cat`, entiende redirecciones, globs, heredocs y las comillas como lo hace la shell) y, si no entiende algo, **lo deja pasar**. La idea: un hook que puede tumbar al agente es un hook que se desactivará; uno que sólo asesora sobrevive. Dónde vive: `src/hook/grep_guard/`.

## Qué podría tomar MegaDaemon
- **Contornos con rangos como herramienta MCP de primera clase.** MegaDaemon tiene `rust-core/src/code_ast.rs`, `rust-core/src/mass_re.rs` y `rust-core/src/pattern.rs`. Añadir un "mapa del repo" (una línea por fichero con símbolos y rangos) al servidor MCP del daemon reduciría el gasto de contexto de forma medible. Concreto: `rust-core/src/code_ast.rs` + `rust-core/src/mcp_server.rs`.
- **El hook que asesora y nunca bloquea.** `rust-core/src/hooks_bridge.rs` conecta MegaDaemon con los hooks de otros agentes. La regla "si no entiendes la llamada, déjala pasar; y siempre responde 0" es la que evita que un hook de MegaDaemon rompa la herramienta del usuario. Concreto: `rust-core/src/hooks_bridge.rs`.
- **Recuperar la sesión después de una compactación.** `codeglance recall` busca en las transcripciones para que nada se pierda al compactar. MegaDaemon tiene `rust-core/src/compaction_epoch.rs` y `sync_chats.rs`: un "brief de lo que se estaba haciendo" recuperable del propio historial es exactamente lo que necesita el motor de auto-mejora (`agent_mejora.rs`) para no perder el contexto al reiniciar. Concreto: `rust-core/src/compaction_epoch.rs` + `rust-core/src/agent_mejora.rs`.
- **Cargar siempre las herramientas MCP sin configuración.** `_meta: {"anthropic/alwaysLoad": true}` en cada herramienta para que el agente las tenga en el prompt desde el primer turno, sin depender del "tool search". Concreto: `rust-core/src/mcp_server.rs`.
- **Degradación honesta: semántico en local cuando se puede, léxico cuando no.** `src/lexical/` + `src/vectors/` con Core ML sólo en macOS y "sin el modelo, `recall` ordena por palabras". La idea: **degradar de forma explícita y documentada**, nunca fingir la capacidad que no hay. Concreto: `rust-core/src/search`/indexadores de `rust-core/src/`.


**Puerto directo:** `src/outline/rust.rs` (`Outliner`, `outline`, `items`, `public`) -> `rust-core/src/code_ast.rs` (contorno de símbolos con rangos de línea para leer por tramos).

**Puerto directo:** `src/hook/read_guard.rs` (`ReadGuard`, `refusal`, `refusal_output`, `whole_reads`) -> `rust-core/src/hooks_bridge.rs` (hook que rehúsa la lectura completa y devuelve el contorno como entrada).

**Puerto directo:** `src/hook/grep_guard/pattern.rs` (`Wanted`, `wanted`, `keywords`, `name_of`) -> `rust-core/src/diagnostico.rs` (reconocer en un grep la búsqueda de una definición).

**Puerto directo:** `src/recall/mod.rs` (`Recall`, `search_sessions`, `session_dir`) -> `rust-core/src/compaction_epoch.rs` (recuperar la sesión anterior tras una compactación).

**Ya está en código:** `rust-core/src/lectura_guardada.rs` (commit `ed5cc41`), 11 tests propios en verde (crate aislado); destino `rust-core/src/hooks_bridge.rs`. Guard de lectura: el hook puede negar la lectura de un fichero largo de una vez y dice cual es el camino corto (rango de lineas o indice).

**Ya está en código:** `rust-core/src/lectura_guardada.rs` (commit `ed5cc41`), 11 tests propios en verde (crate aislado); destino `rust-core/src/hooks_bridge.rs`. guard de lectura: no tragarse un fichero largo de una vez

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`). La parte de Core ML es específica de macOS y se sustituye por el indexador léxico.
- **Repo de un día y 0 estrellas**: nada está probado por terceros. La lectura honesta es "diseño interesante recién publicado", no "referencia consolidada".
- **Dependencia de gramáticas de tree-sitter**: un mapa de símbolos sólo es tan bueno como su parser; con lenguajes no soportados el outine degrada (y hay que decirlo). El README es explícito sobre las limitaciones (semántica sólo en macOS).
- **El hook intercepta herramientas de terceros**: tocar `~/.claude/settings.json` y juzgar `Read`/`Bash` del usuario es invasivo. En MegaDaemon eso exige el mismo cuidado que `rust-core/src/hooks_bridge.rs` y una vuelta atrás clara ("se puede desactivar").
- **Riesgo de reglas mal interpretadas**: la lógica del `grep_guard` (qué es "un grep que busca una definición") es heurística; un falso positivo hace que el agente reciba una negativa donde no la hay, y un falso negativo deja al agente leyendo 600 líneas. Conviene medirlo antes de activarlo por defecto.
