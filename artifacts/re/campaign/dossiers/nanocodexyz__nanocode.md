# nanocodexyz/nanocode

- URL: https://github.com/nanocodexyz/nanocode
- License: MIT **o** Apache-2.0 (doble licencia en la raíz) | Language: Rust | Stars: 1022 | Last push: 2026-12-03
- Size: 10812 files (4070 `.rs`, 2263 `.h`, 1332 `.py`, 743 `.c`), 408 MB

## Que es
SDK en Rust para *agentes embebidos*: un único runtime que ejecuta los dos arneses de agentes más extendidos (Codex y Claude) con sus prompts y herramientas propias, y que corre lo mismo en terminal, servidor, Worker de Cloudflare, pestaña de navegador o aplicación de escritorio. Lo usan tanto personas (CLI `nc`) como gente que lo embebe en su producto (el mismo crate se exporta como módulo WebAssembly, binding Swift y biblioteca C). El objetivo declarado es que un agente sea **duradero**, barato en tokens y portable.

## Stack
Rust puro en un workspace enorme de crates (`crates/core/*`, `crates/runtime/*`, `crates/backends/*`, `crates/integrations/*`) más binarios en `bin/` (`nanocode`, `nanocode-sim`, `nanocode-fuzz`, `nc-build`, `nc-board`, `nc-lite`, `cua-driver`). Todo el `crates/core` está *forkeado* dentro del repo (incluye una implementación de Python y otra de JavaScript en `crates/patches/`). Dependencias externas mínimas: los crates propios. Instalación por script (`curl ... | sh`), paquete Nix y `cargo build --release -p nanocode`.

## Arquitectura
- **Núcleo de dominio**: `crates/core/agent`, `agent-types`, `dispatch`, `executor`, `process`, `durability`, `turnlog`, `gatelog`, `digest`, `zstd`, `http`, `tls`, `mcp`, `mcp-http`, `schema`, `tool-contracts`, `tool-provider`, `trace`, `tempo`.
- **Runtime**: `crates/runtime/agent`, `agent-config`, `tool-host`, `code-mode` (+ `code-mode-engine`), `workspace`, `durability`, `subagents`, `scope`, `board`, `dispatcher`, `board-sync`, `gates`, `live`, `log-query`, `hands`, `mcp-events`.
- **Backends intercambiables**: `crates/backends/claude`, `codex` y `antigravity`, cada uno con su cliente, sus tools y su agente durable (`crates/backends/claude/src/agent/durable.rs`).
- **Simulador**: `bin/nanocode-sim` — un banco de pruebas con fallos inyectados (`Crash`, `CrashGates`, `GateStore`) para verificar durabilidad y gates sin tocar el agente real.
- **TUI**: `crates/tui` (resaltado de sintaxis propio, `bin/nanocode/src/app.rs` con su máquina de estados de `AppEvent`/`TurnState`).

## Las tres mejores ideas
1. **El turno se registra en un journal y se puede terminar después de la muerte del proceso.** Cada llamada a modelo y cada llamada a herramienta queda en un log append-only con `Checkpoint`, `Event`, `OpenCall`, `Segment`, `Span`, `Retry`, `Phase` y `Resolution`; el `fold` (`crates/core/turnlog/src/fold.rs`) reconstruye el estado y el `writer` (`crates/core/turnlog/src/writer.rs`) sella páginas para poder retomarlas. La idea-fuerza: la durabilidad no es un "checkpoint" al final, es un log que se puede *reanudar en medio*. Dónde vive: `crates/core/turnlog/`, `crates/runtime/durability/src/session.rs` (`BeginStep`, `StepRecovery`, `OwnerWrite`).
2. **Code Mode: el modelo escribe UN programa que llama a todas las herramientas y sólo su resultado entra al contexto.** En vez de N turnos de herramienta con N resultados inflando la ventana, hay una celda de código que orquesta las llamadas y devuelve un único valor. El runtime es explícito (`CodeModeRuntime`, `CellRegistry`, `LiveCell`, `CellRelay`, `Yields`, `Limits`, `NestedCatalog`, `CodeModeControl`). Dónde vive: `crates/runtime/code-mode/src/code_mode/mod.rs`.
3. **"Hands": sin sandbox por sesión; el turno va a otro equipo sólo cuando la llamada lo necesita.** Un *hand* es un ejecutor remoto con nombre, token y directorio de trabajo, al que se le pide el enlace; el listener es loopback y el handshake es con token. La idea: la unidad de aislamiento es la *llamada*, no la sesión. Dónde vive: `crates/runtime/hands/` y la CLI `/hands listen`, `/hands select`.

## Qué podría tomar MegaDaemon
- **Durabilidad real en el bucle del agente.** `rust-core/src/agent_loop.rs` y `rust-core/src/acp_sesion_store.rs` guardan estado de sesión, pero un *turn log* con `Event`/`Span`/`Retry` y reanudación a mitad de turno cambiaría el comportamiento ante caídas: hoy un proceso que muere pierde el turno. Concreto: `rust-core/src/agent_loop.rs` + `rust-core/src/acp_sesion_store.rs`, con el mismo criterio de `crates/core/turnlog` (`Checkpoint`, `OpenCall`).
- **Code Mode para el motor de coding.** `rust-core/src/agent_coding.rs`, `rust-core/src/code_ast.rs` y `rust-core/src/tool_policy.rs` son el sitio natural: una celda de código que encadena llamadas a herramientas y devuelve un único resultado al modelo reduce el número de turnos y el contexto. Concreto: `rust-core/src/agent_coding.rs`.
- **El gate como log paralelo.** `crates/core/gatelog/` trata el rastro del gate como un stream propio, paralelo al del turno. MegaDaemon tiene `crates/gates/` (Rust) con salida por CI; un gatelog append-only permitiría auditar qué gate corrió, con qué resultado y sobre qué commit. Concreto: `crates/gates/src/lib.rs` + `rust-core/src/devlog.rs`.
- **El simulador de fallos como banco de pruebas del daemon.** `bin/nanocode-sim` (`Crash`, `CrashGates`) es exactamente el banco que falta para probar la Durabilidad de `rust-core/src/agent_loop.rs` y `rust-core/src/coordination.rs` sin esperar a que un proceso real muera.


**Puerto directo:** `crates/runtime/code-mode/src/code_mode/mod.rs` (`CodeModeRuntime`, `CellRegistry`, `Limits`) -> `rust-core/src/agent_coding.rs` (Code Mode: una celda llama a todas las herramientas y sólo su resultado entra al contexto).

**Puerto directo:** `crates/core/turnlog/src/fold.rs` (`Checkpoint`, `Event`, `OpenCall`, `Segment`) -> `rust-core/src/agent_loop.rs` (turnlog durable: reanudar un turno a la mitad).

**Puerto directo:** `crates/core/turnlog/src/writer.rs` (`seal`, `Partitioned`, `Sections`) -> `rust-core/src/logs.rs` (writer append-only con páginas selladas).

**Puerto directo:** `crates/runtime/durability/src/session.rs` (`BeginStep`, `OwnerWrite`, `StepRecovery`) -> `rust-core/src/acp_sesion_store.rs` (paso de turno con dueño y recuperación).

## Riesgos
- **Doble licencia en la raíz (`LICENSE-MIT` + `LICENSE-APACHE`)**: puerto directo eligiendo una de las dos, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`). La parte propia es reutilizable, pero el repo **forquea dentro** una implementación de Python y otra de JavaScript (`crates/patches/`) y muchos crates `core` reimplementados: cada fork arrastra su propia licencia y sus obligaciones de atribución, así que `crates/patches/` y los crates reimplementados quedan fuera del puerto.
- **Code Mode reduce la auditabilidad**: si una celda de código llama a diez herramientas, el rastro por llamada se esconde dentro de un programa. En un daemon con gates de propiedad intelectual y de seguridad, eso es un punto ciego serio. Debe compensarse con un log por llamada aunque la celda lo oculte al modelo.
- **"Hands" es ejecución remota con token**: buen patrón, superficie de ataque enorme. En MegaDaemon, el equivalente (`rust-core/src/movil/`, `rust-core/src/persistent_shell.rs`, `adb_tool.rs`) ya mueve acciones a un móvil: el token y el aislamiento tienen que ser explícitos o es una puerta abierta.
- **Peso**: 408 MB y 10.812 ficheros. El repo de MegaDaemon no puede alojar esto; la reutilización es de *ideas*, y además las ideas son de arquitectura (durability, code mode, hands), no de código.
- **Madurez**: repo joven (creado 2026-07-15) con 6 issues abiertos y un `last push` de hace horas; el diseño todavía se mueve.
