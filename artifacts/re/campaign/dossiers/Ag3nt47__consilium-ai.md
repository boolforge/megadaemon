# Ag3nt47/consilium-ai

- URL: https://github.com/Ag3nt47/consilium-ai
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-12-03
- Size: 402 files

## Que es

Mesh de IA multi-agente local-first: convierte varios ordenadores (Windows, macOS, Linux) en una "mente colmena" que trabaja en el mismo proyecto. Mezcla asistentes cloud (Claude Code, Codex, Gemini CLI) con modelos locales (Ollama, LM Studio), reparte el trabajo en un tablero compartido, y detiene al humano para aprobar instalaciones, borrados o comandos de administracion. Hay un directorio self-improvement/ que sugiere que el propio sistema aprende de su historial.

## Stack

Tauri 2 con frontend React/TypeScript (src/), backend Rust en src-tauri/src/ y una capa de UI en ui/. Ademas hay un directorio tools/ con scripts en varios lenguajes (Python, TS, PowerShell, shell) y un install.sh / install.ps1. Dependencias Rust: tokio, serde, y crates de GUI de macOS (objc2). Informes: scripts/, docs/, CONSILIUM.md, PRIVACY.md, SECURITY.md, THIRD_PARTY_NOTICES.md. Tests en tests/.

## Arquitectura

- src-tauri/src/link.rs - el enlace entre maquinas: LinkIo, LinkStream, LinkReadHalf, LinkWriteHalf, RouteEvidence, LinkConnection, con local_addr, remote_addr, local_interface, local_identity, remote_endpoint, bluetooth_address, verified_receiver_interface. Cada conexion lleva evidencia de ruta, no solo una direccion.
- src-tauri/src/peer_sync.rs - la sincronizacion entre pares: Mirrors, BoardSnapshot, Sync, PeerResourceReport, Verdict, Shared, con last_human, may_address, may_react, notify, admit, is_mirror, origin. Distingue lo que el humano dijo de lo que otro agente dijo, y no deja que un par se auto-notifique en bucle (is_mirror).
- src-tauri/src/council.rs - el consejo: Reply, Host, Turn, State, Shared, WorkerExitGate, con resolve_agent, ask, event, thinking, installed, validate_ci_wait, remember, tasks. El WorkerExitGate es la pieza interesante: no se puede dar por cerrado un turno hasta que el worker ha salido de verdad.
- src-tauri/src/engine.rs - el motor de turnos: TurnState, AgentActivity, Ui, Task, Spawn, MakeHost, con try_agent_slot y wait_for_agent_slot. Hay un limite de slots por maquina: los agentes esperan turno.
- src-tauri/src/agents.rs - el catalogo de agentes: Kind, AgentInfo, UsageStatus, UsageMeter, UsageWindow, con is_api, provider_of, api_provider, installed, builtin, is_local. Distingue agentes CLI de agentes API y de modelos locales.
- src-tauri/src/prompt.rs - la construccion del contexto: TranscriptPart, Limits, GitOutput, WorkspaceSnapshot, Context, WaitReply, con git_capture_until y summary_from_status. Resume el estado del repo antes de pedirle nada al agente.
- src-tauri/src/store.rs - la persistencia append-only: TokenUsage, TokenUsageReport, Event, ConversationMeta, TurnProbe, con replace_file y write_atomic.
- self-improvement/ - la parte de auto-mejora, que es exactamente lo que MegaDaemon tiene en agent_mejora.rs.

## Las tres mejores ideas

1. **Distinguir la voz del humano de la voz de un par.** peer_sync.rs -> last_human, may_address, may_react y is_mirror: cuando el mesh sincroniza, no propaga automaticamente lo que dijo otro agente como si lo hubiera dicho el humano. Sin esa distincion, un bucle de agentes se amplifica y el usuario recibe ruido. Es un problema real en cualquier enjambre, y MegaDaemon lo tiene en mesh.rs y peers.rs.
2. **Un turno no se cierra hasta que el worker sale.** council.rs -> WorkerExitGate y validate_ci_wait. La idea: "el agente ha terminado" no es "el proceso ha terminado"; el gate comprueba la salida real antes de dar el turno por cerrado. Con esto se evita el clasico "el subagente dijo que acabo pero dejo un proceso colgado".
3. **Slots por maquina con espera.** engine.rs -> try_agent_slot y wait_for_agent_slot: la maquina tiene un limite de agentes concurrentes y los que exceden esperan. Es el control de concurrencia que evita que un swarm_local llame a 20 APIs a la vez y dispare los limites del proveedor.

## Qué podría tomar MegaDaemon

- rust-core/src/mesh.rs + rust-core/src/peers.rs + rust-core/src/coordinacion.rs: la distincion humano/peer/mirror es la pieza que evita que el enjambre de MegaDaemon se autoamplifique. Incorporar el concepto de "espejo" al modelo de eventos.
- rust-core/src/agent_motor.rs + rust-core/src/subagentes.rs: WorkerExitGate (no cerrar turno hasta salida real) y el limite de slots por maquina encajan directamente con el motor.
- rust-core/src/agent_mejora.rs: el directorio self-improvement/ es el mismo terreno. La idea de que el motor Aprenda de sus propios fallos y lo deje en disco, de forma revisable, es la que ya implementa el motor de auto-mejora de MegaDaemon.
- rust-core/src/contexto.rs / prompt.rs: el patron de "resumir el estado del workspace antes de preguntar" (summary_from_status, git_capture_until) es lo que hace util un prompt de agente en un repo grande.

Ganancia: un enjambre que no se autoamplifica, que no pierde el rastro de quien dijo que, y que no deja procesos colgados ni revienta las cuotas por concurrencia.

**Puerto directo:**
- `src-tauri/src/link.rs` (`tcp, local_addr, remote_addr) -> `rust-core/src/mesh.rs`
- `src-tauri/src/peer_sync.rs` (`last_human, may_address, may_react) -> `rust-core/src/agent_motor.rs`
- `src-tauri/src/council.rs` (`resolve_agent, ask, event) -> `rust-core/src/agent_mejora.rs`
- `src-tauri/src/engine.rs` (`idle, event, turn) -> `rust-core/src/contexto.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Madurez**: 1 estrella, 402 ficheros, sin tags visibles. Tratar como prototipo; el valor esta en los patrones (peer/human, exit gate, slots), no en el codigo.
- **Riesgo de seguridad en el mesh**: enlazar maquinas por red local con codigo ejecutable (los agentes ejecutan comandos) exige autenticacion mutua. Link.rs tiene RouteEvidence y local_identity, lo que sugiere que hay identidad de maquina, pero hay que verificarlo antes de copiar el patron.
- **Ejecucion remota de comandos**: el producto detiene al humano para aprobar instalaciones, borrados y comandos de admin. Si MegaDaemon replica la idea, el gate de aprobacion debe ser real (gates.rs), no una casilla de la UI.
