# askane-co/askane

- URL: https://github.com/askane-co/askane
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-11-29
- Size: 186 files

## Que es

Lenguaje de scripting experimental compilado a bytecode, escrito en Rust con cero dependencias externas, con una VM en sandbox, 63 modulos de biblioteca estandar (media, motor 2D/3D), LSP y un IDE de Windows. El binario de Windows son 7,5 MiB en un unico fichero. El README es transparente: el lenguaje y su runtime se disenaron y construyeron en colaboracion con Gemini y ChatGPT, y se publican para que cualquiera pueda inspeccionar la VM, ejecutar benchmarks, probar el sandbox y sugerir mejoras. Es el caso mas claro del lote de "IA que escribe software y luego hay que auditar".

## Stack

Rust sin ninguna dependencia de terceros (el paquete Cargo.toml solo declara el propio crate). Windows nativo: RegisterClassExW, waveOutOpen y las APIs de audio de Win32, mas un motor grafico propio (gfx.rs con X11 y HWND). Parser propio (src/parser.rs) y compilador a bytecode (src/vm.rs). Editor con resaltado de sintaxis propio (src/gui.rs), LSP y un Askane Studio v2. Documentacion: docs/SYNTAX.md (la especificacion del lenguaje), docs/diagnostics.md, ROADMAP.md, SECURITY.md, SECURITY_AUDIT.md y TERMS.md. Benchmarks en bench/ y ejemplos en examples/ con extension .ask.

## Arquitectura

- src/vm.rs - la maquina virtual (313 simbolos): CallFrame, ProfileEntry, TryHandler, SandboxSnapshot, CleanupKind, CleanupEntry, con err_arith_int, err_cmp_int, err_oob, err_index, err_call_overflow, err_call_type y el soporte de "grandes positional bits". El SandboxSnapshot y el CleanupKind son lo importante: la VM puede tomar una foto del estado y deshacer lo que hizo una operacion fallida.
- src/parser.rs - el parser: Parser, parse_program, parse_program_recover, synchronize, parse_stmt_list, is_needs_stmt, is_defer_stmt, looks_like_sandbox. El parser se recupera de los errores (parse_program_recover + synchronize) y ademas tiene una categoria de sentencia "sandbox": el lenguaje tiene sintaxis explicita para pedir permiso.
- src/modules/gfx.rs - el motor grafico: ActiveTarget, TargetFrame, TextDraw, FrameState, X11State, Hwnd, con bind_budget, with_budget_opt, current_camera, is_headless_enabled. Hay un presupuesto de recursos (bind_budget) y un modo headless: el mismo codigo sirve para renderizar y para testear sin pantalla.
- src/modules/ui.rs - el sistema de widgets: Theme, LayoutRect, WidgetKind, WidgetNode, WidgetRuntimeState, TextDrawCmd, con light, parse_color_val, parse_color_str.
- src/modules/geom.rs y src/modules/audio.rs - modulos de conversion y sonido: as_vec2, as_vec3, as_vec4, as_quat; make_handle_def, make_voice_handle, make_music_handle, make_bus_handle, extract_handle_id.
- src/gui.rs - el IDE y el LSP: scan_project_tree, find_project_root_for, parse_error_line_col, gui_flag_allowed, compose_permission_flags.
- src/audio_backend.rs - el backend de audio: SinkKind, AudioStateSnapshot, MusicSlot, EngineInstance, WAVEFORMATEX, con waveOutOpen y waveOutWrite.

## Las tres mejores ideas

1. **Snapshot de sandbox y limpieza al fallar.** vm.rs -> SandboxSnapshot, CleanupKind, CleanupEntry: la VM toma una foto antes de una operacion peligrosa y, si falla, deshace. Es un patron de transactional rollback dentro de un interprete, y el motor de auto-mejora de MegaDaemon (que ejecuta cosas y tiene que poder deshacer) lo necesita igual.
2. **El presupuesto de recursos es explicito en el modulo, no en el llamante.** gfx.rs -> bind_budget y with_budget_opt: el modulo sabe cuanto cuesta cada operacion cara y el codigo que la llama decide. Es el patron de "coste declarado en el punto de uso" que evita los runaway de tokens y de CPU.
3. **El parser se recupera y el lenguaje tiene una categoria "sandbox".** parser.rs -> parse_program_recover, synchronize y looks_like_sandbox. Un parser que reintenta tras un error y un lenguaje donde el sandbox se pide explicitamente en el codigo. La idea de que el permiso se exprese en el programa (y no solo en la policy del host) es la que hace auditable una IA que ejecuta codigo.

## Qué podría tomar MegaDaemon

- rust-core/src/script_sandbox.rs: el patron SandboxSnapshot + CleanupEntry es una version lightweight de transactional rollback para el sandbox de scripts de MegaDaemon.
- rust-core/src/tool_policy.rs + rust-core/src/gates.rs: el presupuesto por operacion (bind_budget) y el permiso declarado en el codigo, no solo en la configuracion.
- rust-core/src/agent_mejora.rs: cuando el motor de auto-mejora ejecuta un parche y falla, la capacidad de deshacer es la diferencia entre "intento" y "cambio".
- rust-core/src/re_engine.rs: el motor de analisis de MegaDaemon podria compartir el patron de error recuperable con sincronizacion, para no perder el analisis completo por un fichero roto.

Ganancia: ejecucion con rollback, costes declarados por operacion, y permisos expresados de forma auditable en el propio codigo ejecutado.

**Puerto directo:**
- `src/vm.rs` (`make_large_positional_bits, err_arith_int, err_cmp_int) -> `rust-core/src/script_sandbox.rs`
- `src/parser.rs` (`parse_program, parse_program_recover, synchronize) -> `rust-core/src/tool_policy.rs`
- `src/modules/gfx.rs` (`reset_state, module, bind_budget) -> `rust-core/src/agent_mejora.rs`
- `src/modules/ui.rs` (`light, reset_state, module) -> `rust-core/src/re_engine.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Es codigo generado con IA, sin revision humana completa**: el README lo admite. Una VM con sandbox, sistema de ficheros y ejecucion nativa es exactamente el caso donde un error de la IA es un fallo de seguridad. La advertencia es explicita, pero exige auditoria.
- **Cero dependencias**: es una virtud y un riesgo. Sin crates de auditoria de terceros ni fuzzing externo, y con su propio parsing, la superficie es enteramente propia y hay que revisarla.
- **Madurez y alcance**: 186 ficheros, 1 estrella, un solo lenguaje de scripting propio. Lo que aporta a MegaDaemon (rollback y presupuestos) es pequeño y se puede reimplementar sin copiar nada.
