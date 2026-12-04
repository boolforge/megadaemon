# star-whisper9/codex-status-light

- URL: https://github.com/star-whisper9/codex-status-light
- License: ninguna (sin fichero LICENSE en el arbol) | Language: Rust | Stars: 0 | Last push: 2026-12-01
- Size: 27 files

## Que es

Lee el estado local de las tareas Codex de la app de escritorio de ChatGPT para macOS, agrega
varias sesiones en un unico estado, y lo emite por terminal (JSON) o lo convierte en luz de
teclado (Feker Alice75, NuPhy Halo75 v2 y Halo96 v2, con variantes de receptor).
El objetivo es de una sola frase: saber de un vistazo, desde el teclado, si el agente esta
trabajando o esperando.
Es un proyecto de demostracion, en chino, de 27 ficheros.

## Stack

- Rust + toolchain, con Xcode Command Line Tools en macOS; `cargo build --locked`.
- Datos en `$CODEX_HOME` (o `/.codex`), configurable con `--codex-home`.
- CLI con modos: por defecto linea JSON en cada cambio de estado, `--once` (una lectura),
  `--seconds N`, y `--device alice75|halo75|halo96|halo75-rf`.
- Acceso HID a los teclados (VIA protocol) para el logo y el backlight.

## Arquitectura

- **Maquina de estados del dominio** (`src/state.rs`): "maquina de estados de tareas,
  independiente de la plataforma, del IPC y del dispositivo"; `Task`, `Snapshot`,
  `Status`, `Timing`, `StateMachine`, con sus tests.
- **Lectura de la base de la app de escritorio** (`src/chatgpt/desktop_db.rs`): "la tabla
  de actividad del escritorio registra los chats en curso; la tabla de historico aporta los
  resultados de turno ya persistidos"; `Desktop`.
- **Historico** (`src/chatgpt/history.rs`): `LATEST_IN_PROGRESS`, `Catalog`,
  `read()`.
- **IPC** (`src/chatgpt/ipc.rs`): `MAX_FRAME`, `Decoder`,
  `apply_patches()`, `Connection`.
- **Dispositivos** (`src/device/`): `alice75.rs` ("canal VIA Logo del Alice75; solo
  fija parametros de ejecucion, no envia comandos de guardado a la EEPROM"), `halo75_rf.rs`
  ("informe estandar de luz de teclado del receptor Halo75 v2; cada fotograma fija un estado y
  entre fotogramas solo se toma el mas reciente"), `halo96.rs` ("salida de backlight
  principal del Halo96 v2; al salir restaura el efecto, la velocidad y el color previos a la
  toma de control"), `color.rs` (`via_color()`, con `BLUE`, `GREEN`,
  `RED`, `ORANGE`) y `hid.rs` (`12 KB`).

## Las tres mejores ideas

1. **La maquina de estados del dominio es independiente de la plataforma, del IPC y del
   dispositivo.**
   `src/state.rs` lo declara explicitamente: la maquina de estados de tareas no depende de
   la plataforma, ni del IPC, ni del dispositivo; sus tipos son `Task`, `Snapshot`,
   `Status`, `Timing` y `StateMachine`, con sus propios tests.
   Por que es buena: separa el **que** (el agente esta en curso, en espera, terminado) del
   **como se observa** (una base de datos local, un IPC con parches, un LED). Con esa
   separacion, anadir un destino (una web, una notificacion, otro LED) es trivial, y la logica
   se testea sin hardware ni red.
   Donde esta: `src/state.rs`.

2. **Los eventos llegan como parches que se aplican a un estado, no como instantaneas que se
   releen.**
   `src/chatgpt/ipc.rs` define `Decoder`, `apply_patches()` y
   `MAX_FRAME` (el limite por trama): el estado se mantiene vivo aplicando parches
   sucesivos.
   Por que es buena: releer el estado completo en cada cambio es caro y, sobre todo, **pierde
   cambios**: con un flujo de parches, el estado local es siempre el ultimo aplicado. Y el
   limite por trama impide que un evento hostil (una trama gigante) agote la memoria.
   Donde esta: `src/chatgpt/ipc.rs`.

3. **Un recurso externo se toma con medida y se DEVUELVE al salir.**
   `src/device/halo96.rs`: "al salir restaura el efecto, la velocidad y el color previos a
   la toma de control". Y `src/device/alice75.rs`: "solo fija parametros de ejecucion, no
   envia comandos de guardado a la EEPROM", es decir, no toca el almacenamiento permanente del
   dispositivo. Y `src/device/halo75_rf.rs` documenta el ritmo de fotogramas (`PULSE`,
   `GAP`, `RENEW`).
   Por que es buena: es la disciplina de "tomar prestada una cosa prestada y devolverla". Un
   daemon que cambia el brillo del movil, el volumen o el estado de una app deberia tener la
   misma regla: guardar el valor anterior al tomar el control y restaurarlo al soltar, y no
   escribir nunca en el almacenamiento permanente del sistema sin que el usuario lo pida.
   Donde esta: `src/device/halo96.rs`, `src/device/alice75.rs`,
   `src/device/halo75_rf.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/brightness.rs` (o el modulo que
  controle el brillo).**
  La idea de tomar el control de un recurso del sistema y devolverlo al salir es exactamente el
  contrato que necesita el shim de brillo del movil: guardar el valor previo, asertar el
  valor pedido, y restaurar cuando el daemon deja de actuar. Concreto: un
  `guard_state()`/`restore()` que se ejecute en el apagado y tambien cuando la
  bateria baje (el modulo `power_policy.rs` ya decide cuando no hacer trabajo pesado).
  Ganancia: el usuario no se queda con el brillo cambiado porque el daemon murio.
- **Punto de integracion secundario: `rust-core/src/agent_motor.rs` y
  `rust-core/src/task_scheduler.rs`.**
  La idea de la maquina de estados del dominio separada del transporte: el estado real
  ("el agente esta corriendo", "espera aprobacion", "termino") deberia estar en un modulo que no
  dependa de ni del cockpit ni de la Web UI ni del IPC. Concreto: un `Status` +
  `Snapshot` en el nucleo, y que cada vista (cockpit, MCP, terminal) sea un consumidor.
  Ganancia: se puede consultar el estado igual desde todos los canales y testearlo sin UI.
- **Tercero: `rust-core/src/antigravity_sessions.rs`.**
  La idea de los parches aplicados a un estado vivo. Si el estado de las sesiones de Antigravity
  llega como parches (o se puede derivar asi), el daemon puede mantenerlo al dia sin releer la
  base cada vez.
- **Alcance del puerto:** sin fichero LICENSE no hay cesion de derechos: el puerto es la REIMPLEMENTACION del comportamiento (200-400 lineas por idea) en los modulos destino del bloque de puerto; de las citas se toman la idea y los nombres, no el codigo.

**Puerto directo:**

Sin cesion de derechos: las lineas siguientes son el mapa de QUE reproducir y DONDE, no de fichero a copiar (reimplementacion de 200-400 lineas por idea).

- `src/state.rs` (`StateMachine, Status, Snapshot`) -> `rust-core/src/agent_motor.rs`
- `src/chatgpt/ipc.rs` (`Decoder, apply_patches, MAX_FRAME`) -> `rust-core/src/agent_digest.rs`
- `src/device/halo96.rs` (`Halo96, open, open_model`) -> `rust-core/src/brightness.rs`
- `src/device/alice75.rs` (`Alice75, open, with_transport`) -> `rust-core/src/brightness.rs`

## Riesgos

- **Sin fichero LICENSE en el arbol: no hay cesion de derechos, no hay permiso de copiar.** El puerto practico es reimplementar: 200-400 lineas por idea, tomando la idea y el comportamiento medido de los ficheros y simbolos citados.
- **Madurez: proyecto de demostracion.** 0 estrellas, 0 issues, creado el 2026-11-12, 27
  ficheros, README en chino. El codigo esta bien estructurado (separacion de dominio, IPC y
  dispositivo), pero no hay uso ni comunidad.
- **Riesgo de plataforma:** macOS, HID, VIA protocol y la base de datos de la app de ChatGPT
  son todo especifico. Nada portable salvo las ideas.
- **Limites del analisis:** se leyeron el README (7.3 KB, en chino) y la superficie publica de 17
  ficheros Rust de 27 (casi todos). No se leyeron las implementaciones. El comportamiento exacto
  de la maquina de estados y de los dispositivos es NO VERIFICADO.
