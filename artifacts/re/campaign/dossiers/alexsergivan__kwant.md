```bash
# alexsergivan/kwant

- URL: https://github.com/alexsergivan/kwant
- License: AGPL-3.0 | Language: Rust | Stars: 705 | Last push: 2026-12-03
- Size: 4302 files

## Que es
Equipo de bots de IA auto-alojado en un unico binario Rust (~40 MB con la web dentro): espacios, multiples cuentas, handoffs entre bots, aprobaciones humanas para pasos riesgosos y rutinas. El pitch es "Grok Bot, Claude Duet y OpenAI Dots, pero tuyos", y la frase que resume su tesis es que "done" significa que una comprobacion ha pasado, no que un bot lo ha dicho. Todo con AGPL-3.0, sin telemetria y sin registro.

## Stack
Rust puro con servidor HTTP embebido: axum, tokio, hyper, tower, tower-http, sqlx (SQLite), reqwest con tokio-rustls y rustls-native-certs, socket2. Seguridad: aes, argon2, ring, zeroize, hmac. Cosas de producto: rust-embed (la web dentro del binario), qrcode (emparejamiento por QR), pdf-extract, mail-parser y async-imap (notificaciones por email), image y webpki-roots. Escritorio macOS nativo (apps/mac/src/main.rs), protos en proto/, packs de bots en packs/, apps en apps/, docker/, deploy/ y packaging/. Frontend web en frontend/ y site/.

## Arquitectura
El nucleo esta en src/, con un src/db/ muy granular (decenas de tablas, una por concepto) y un src/server/ con los casos de uso.

- src/drivers/cli.rs - el driver de CLI: ProcessGroup, CliDriver, Isolation, own_process_group, kill_group, disarm, find_cli_binary. Cada bot corre en su propio grupo de procesos, y el driver puede matar el grupo completo sin tocar otros.
- src/drivers/api.rs - el driver de API: Prefix, History, ToolMenu, TurnResults, list_api_models, api_model_name, con deteccion de Ollama y OpenRouter.
- src/pocket/desk.rs - el modelo de "pocket": St, Gone, G, Made, Booking, Slot. Cada bot tiene una reserva (Booking) en el escritorio y puede quedarse sin sitio (Gone). Es la asignacion de trabajo entre bots con estado.
- src/sandbox/browser.rs - navegador aislado por persona: connect_cdp, guard_app_links, await_reply, code_for_key, PersonLease, CaptchaHit. Cada bot tiene su lease y su sesion de navegador, y un captcha se escala a la persona.
- src/server/browser_stream.rs - entrada de teclado/raton de baja latencia hacia el navegador: dispatch_input, release_pointer, Waiters, CdpTasks.
- src/server/continuity.rs - la regla de oro del producto: prompt_block, prompt_block_with, prompt_block_full, prompt_block_memories, SelfScope, TurnOrigin, SelfToolsApprover, offers_browser_sign_in. Antes de actuar, cada bot comprueba si lo que va a hacer lo ha hecho ya, si tiene permiso y si le toca escalar.
- src/server/dev/git.rs - ejecucion de git en la maquina: safe_config, ssh_command, poll_code, classify, Auth, Opts, Ran, Seen. Construye un comando git seguro (no shell libre) y distingue "no hay repo" de "error".
- src/db/ - persistencia por concepto: agent_connections.rs, always_allowed.rs, approval_modes.rs, bot_budget.rs, checkpoints.rs, decisions.rs, flight_school.rs, flight_school.rs, goals.rs, hires.rs, human_steps.rs, lessons.rs, missions.rs, mission_graph.rs, parked.rs, pocket.rs, profiles.rs, questions.rs, etc.
- apps/mac/src/main.rs - el cliente de escritorio macOS con su propio Asker para confirmaciones.

## Las tres mejores ideas

1. **"Done" significa que una comprobacion ha pasado, no que un bot lo ha dicho.** Es la idea central del producto y se implementa con tabla de checkpoints (src/db/checkpoints.rs), decisiones (src/db/decisions.rs) y el flujo de aprobaciones (src/db/approval_modes.rs, always_allowed.rs, human_steps.rs). Cada afirmacion de un bot tiene que ir acompanada de un checkpoint verificable. Es exactamente lo que le falta a un motor de delegacion que se fia de la palabra del subagente.
2. **Un grupo de procesos por bot, matable de golpe, con disarm.** src/drivers/cli.rs -> ProcessGroup, own_process_group, kill_group, disarm. Cada agente corre aislado en su grupo de procesos y el daemon puede apagarlo sin affectar a otros ni al propio daemon. Es la respuesta practica a "el subagente se ha quedado colgado en un bucle".
3. **Continuidad: el agente comprueba antes de actuar lo que ya hizo y lo que le autorizaron.** src/server/continuity.rs -> prompt_block (bloquea la accion), prompt_block_with, prompt_block_memories (recuerda de acciones previas) y SelfToolsApprover. El prompt del bot se reescribe con el contexto de autorizaciones y de memoria, de modo que la restriccion no es un filtro de salida sino parte del prompt.

## Que podria tomar MegaDaemon

- rust-core/src/agent_motor.rs + rust-core/src/subagentes.rs + rust-core/src/gates.rs: el patron de checkpoint verificable es la pieza que hace que "tarea completada" sea fiable en el motor de delegacion. Hoy MegaDaemon tiene gates de seguridad (gates.rs) pero no gates de verificacion de resultado: aqui la idea es un gate que exige evidencia.
- rust-core/src/coordination.rs + rust-core/src/service_bus.rs: el modelo de Booking/Slot de src/pocket/desk.rs es una asignacion de trabajo con estado y sin double-booking, aplicable al reparto de tareas entre los agentes de MegaDaemon.
- rust-core/src/agent_mejora.rs: src/db/flight_school.rs y src/db/lessons.rs guardan "lecciones" de los agentes; el motor de auto-mejora de MegaDaemon podria alimentarse de ahi en lugar de inventar su propio formato.
- rust-core/src/persistent_shell.rs: la gestion de grupos de procesos por agente (own_process_group, kill_group) encaja con el shell persistente que ya tiene MegaDaemon.

Ganancia: delegacion con resultado verificado, sin doble booking de tareas y conMate able de matar un subagente runaway sin arrastrar al resto.

## Riesgos

- **AGPL-3.0: el copyleft mas severo del lote.** AGPL obliga a publicar el codigo derivado INCLUDING cuando se ofrece como servicio por red. Para MegaDaemon (que es un daemon que se autohospeda y ofrece una Web UI) esto es un riesgo serio: enlazar codigo AGPL obligaria a abrir la parte derivada. **Conclusion: no portar codigo; solo estudiar el diseño e implementarlo de cero.**
- **Modulo src/db/ muy fragmentado**: decenas de ficheros de una tabla cada uno. Es codigo generado por un asistente a escala. Buena señal de que el enfoque "una tabla por concepto" escala, mala señal de curacion.
- **Producto comercial con doble licencia**: el repo tiene COMMERCIAL.md, o sea que la licencia publica y la comercial conviven. Leerlo antes de nada.
- **Multiples drivers y backends**: browser con CDP, CLI con grupos de procesos, API con varios proveedores. La superficie de mantenimiento es grande; si MegaDaemon adopta una idea, que sea la de checkpoint verificable, que es la de menor acoplamiento.
```

