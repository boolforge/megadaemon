# y5ez3g/facadecode

- URL: https://github.com/y5ez3g/facadecode
- License: MIT | Language: Rust | Stars: 650 | Last push: 2026-12-03
- Size: 1017 files

## Que es

Orquestador multi-agente para VS Code: ejecuta el CLI propio de cada agente (Claude Code, Codex, otros), edita codigo y revisa cambios en la misma ventana del IDE, y deja que los agentes colaboren entre ventanas y entre maquinas. Usa las cuentas y los planes que ya tienes. Laextension incluye un "Facade Framework" (Rust) con un daemon que maneja los procesos de los agentes, mas una extension de VS Code en TypeScript. El slogan resume su tesis: el orquestador es una fachada sobre CLIs que ya existen.

## Stack

Dos piezas: framework/ (crates Rust: daemon, facade, rules, base) y extension/ (TypeScript para VS Code, con l10n en 14 idiomas: bundle.l10n.de.json, .es, .fr, .ja, .ko, .pl, .pt-br, .ru, .tr, .zh-cn, .zh-tw...). La extension se publica en VS Code Marketplace y Open VSX (facade.facadecode). El daemon Rust gestiona procesos de agentes y sus terminal, con soporte de Win32 (Win32Key). rules/ define reglas en codigo. CI en ci/ y .github/, AGENTS.md y SECURITY.md.

## Arquitectura

- framework/crates/daemon/src/agent/typist/mod.rs - la pieza mas grande (371 simbolos): Modes, BoxWrites, InputObservation, DeliveryWrite, Step, TypingAnswer, con wait, delivery, text, keys, sequence, validate_text. Traduce una intencion del agente a pulsaciones de teclado en una terminal, y **observa lo que el terminal responde** antes de decidir que ha delivering bien. Es escribir en un terminal sin terminal propia.
- framework/crates/daemon/src/agent/terminal.rs - gestion de la terminal: TerminalEvent, TerminalWait, DeliveryInput, CheckedInput, WriteFenceAction, EraseFence, prepare, install, detach, close_io. El "write fence" es la pieza clave: impide que dos escritores se pisen en la misma terminal.
- framework/crates/facade/src/attach.rs - el enganche a la terminal existente: ConsoleLease, ConsoleModes, AttachEnd, ScreenWatch, WatchedScreen, Win32Key, acquire, promote, forward_output. Se **toma prestada** la terminal del IDE en vez de crear otra.
- framework/crates/rules/src/lib.rs - el motor de reglas: Rule, McpRule, NativeRelayHost, ReadyTools, ConsoleRule, ManagedServer, record, perf_enter_ms, perf_line_ms, perf_wait_ms, console_typing, visible_rows. Las reglas se evaluan contra el estado real de la terminal.
- framework/crates/rules/src/input/mod.rs - lectura de la terminal: InputLine, LineCell, BoxPaint, PasteDrawing, PasteDisclosure, BoxReading, canonical_text, read_draft, frame_writes, logical_draft. Distingue lo que el usuario ha escrito de lo que ha pegado (PasteDisclosure), que es informacion de seguridad.
- framework/crates/base/src/platform/unix_process.rs - observacion de procesos: ProcessSnapshot, Presence, Watch, ProcessObservation, Observed, GroupSignal, exit_from_status, reap_child, peek_child_exit, waited_unreaped. Distingue "el proceso murio" de "todavia no lo he observado".
- framework/crates/base/src/model/ - el modelo comun: agent.rs, message.rs, machine.rs, terminal.rs, error.rs.
- framework/crates/daemon/src/store/messages.rs - persistencia con migraciones: DraftDigest, CleanupProgress, DraftProof, PasteHeader, KeptPaste, SendRoute, con migrate_withdrawals, migrate_send_routes, migrate_paste_evidence.
- framework/crates/base/src/platform/ - por sistema: sockets, ssh (authorization.rs, files.rs, keys.rs), service, install, console, files.

## Las tres mejores ideas

1. **Escribir en una terminal que no es tuya.** attach.rs toma una ConsoleLease sobre la terminal existente del IDE, ScreenWatch observa lo que se pinta y forward_output reenvia la salida. En vez de inventar un protocolo de IPC con cada CLI, Facade usa el hecho de que un CLI de agente es, en el fondo, un programa que escribe en un terminal. La idea es potentisima para MegaDaemon, que ya habla con CLIs reales: el acoplamiento por terminal es el denominador comun mas bajo.
2. **El write fence: dos escritores no se pisan.** terminal.rs -> WriteFenceAction, EraseFence, CheckedInput. Antes de escribir, el daemon comprueba que nadie mas esta escribiendo en esa terminal y que lo que va a escribir es lo que cree. Con dos agentes en paralelo, esto evita corrupcion silenciosa.
3. **PasteDisclosure: distinguir lo tecleado de lo pegado.** rules/src/input/mod.rs -> PasteDisclosure, PasteDrawing, KeptPaste, y store/messages.rs -> migrate_paste_evidence. Un pegado masivo en una terminal de agente es un patron de ataque (prompt injection via clipboard). El daemon lo registra como evidencia distinta de la pulsacion normal, y ademas lo persiste para poder auditarlo despues.

## Qué podría tomar MegaDaemon

- rust-core/src/agent_adapters.rs + rust-core/src/persistent_shell.rs: la idea de hablar con un CLI de agente por su terminal (con leases y fences) en vez de inventar un protocolo propio es la via mas barata de integrar los harnesses que MegaDaemon ya lanza.
- rust-core/src/tool_policy.rs + rust-core/src/gates.rs: PasteDisclosure es un caso concreto de gate: "la entrada viene de un pegado, no de una pulsacion". MegaDaemon puede aplicar el mismo criterio a la entrada de cualquier herramienta.
- rust-core/src/call_recorder.rs + rust-core/src/telemetria.rs: la persistencia con migraciones (migrate_paste_evidence, migrate_send_routes) muestra como evolucionar un almacen de eventos sin perder el historico. MegaDaemon tiene call_recorder.rs y necesita exactamente ese disciplina.
- rust-core/src/hooks_bridge.rs: las reglas se evaluan contra el estado real (ReadyTools, visible_rows), no contra una copia del prompt.

Ganancia: integracion con harnesses existentes por su interfaz mas primitiva (la terminal), sin middlewares propios, y con la seguridad de saber cuando el input viene de una persona o de un pegado.

**Puerto directo:**
- `rules/src/input/mod.rs` -> `rust-core/src/call_recorder.rs`
- `store/messages.rs` -> `rust-core/src/call_recorder.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Escribir en terminales ajenas es fragil**: la tecnica depende de secuencias de escape, del tamano de la ventana y del comportamiento del CLI. Es la mayor fuente de fallos del diseno. En MegaDaemon solo con adaptadores por CLI y tests con fixtures, nunca de forma generica.
- **Riesgo de prompt injection por portapapeles**: el propio repo lo reconoce con PasteDisclosure, pero la mitigacion es detectar, no prevenir. MegaDaemon tiene hooks_bridge.rs y agent_coding.rs donde esto importa.
- **Complejidad**: 1017 ficheros, framework con 4 crates, 14 idiomas. Tomar el patron (lease + fence + disclosure), no la extension.
