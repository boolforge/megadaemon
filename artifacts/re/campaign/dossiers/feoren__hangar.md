# feoren/hangar

- URL: https://github.com/feoren/hangar
- License: MIT | Language: Rust | Stars: 2 | Last push: 2026-12-03
- Size: 1729 files

Sala de control compartida para equipos que trabajan con agentes de codificacion. Cada persona corre sus agentes en su propia maquina y Hangar muestra en vivo que agente trabaja en que tarea y que ficheros cambia, deja reservar tareas y avisa antes de que dos agentes choquen. Todo lo que se comparte con el equipo va cifrado de extremo a extremo.

## Que es

Hangar no trae modelo ni hace llamadas API propias: ejecuta las herramientas que ya usas, con tus cuentas, en tu maquina. Detecta mas de veinte CLIs de agente (Claude Code, Codex CLI, Gemini CLI, Aider y otros) y tambien PowerShell, cmd y WSL. Cada sesion corre en segundo plano y sobrevive a un reinicio de Hangar, volviendo con su historial. La vista de inicio es una carta por repositorio con sus sesiones, cambios abiertos, ultimos commits y un calendario de commits del ultimo ano.

## Stack

- App de escritorio Tauri: src-tauri/ con 517 ficheros y src/ (frontend React, 843 ficheros).
- Dos crates propios para la parte compartida con el equipo: hangar-team-crypto (HPKE, ed25519-dalek, ChaCha20-Poly1305, HKDF, SHA-2, zeroize, subtle) y hangar-team-protocol (HMAC, SHA-2, HKDF, zeroize, normalizacion unicode).
- docs/ con 287 ficheros, tools/ (17), crates/ (37), .github/ (8).
- MIT. Producto en beta, segun avisa el propio README.

## Arquitectura

Cada sesion es un proceso de terminal (PowerShell, cmd, WSL o cualquier otro) que Hangar envuelve, con su icono, su carpeta, su modelo elegido al arrancar y su historial persistido. La sesion sigue viva mientras se trabaja en otra y reaparece con su historia tras reiniciar Hangar.

La parte de equipo es la que aporta las ideas: hangar-team-protocol define el formato de los mensajes y las claves derivadas, y hangar-team-crypto aporta el cifrado de extremo a extremo (HPKE para el acuerdo de claves, ed25519 para las firmas, ChaCha20-Poly1305 para el cifrado autenticado, HKDF para derivar). La normalizacion unicode en el crate de protocolo es un detalle pequeno pero real: sin ella, dos maquinas pueden calcular claves distintas a partir del mismo texto.

El frontend tiene una pantalla de cuenta (src/AccountSettings.tsx) con inicio de sesion por flujo de dispositivo (un codigo que se confirma en el navegador), la direccion del servidor plegada detras de una sola linea porque casi todos usan el servicio oficial, y la separacion explicita entre lo que ve la interfaz (el estado de la cuenta, el boton, la direccion) y lo que ocurre en el backend (los tokens, las peticiones, la apertura de paginas).

## Las tres mejores ideas

1. **Aviso de colision antes de que dos agentes toquen el mismo fichero.** La idea: Hangar sabe que ficheros esta tocando cada agente y avisa antes de que dos agentes reescriban el mismo fichero, en lugar de descubrir el conflicto cuando los diffs se mezclan. Por que es buena: con varios agentes en paralelo, la colision de ficheros es la causa numero uno de trabajo perdido, y detectarla antes es mucho mas barato que reconciliarla despues. Es el patron que le falta a la delegacion de MegaDaemon (`rust-core/src/delegate.rs`, `subagentes.rs`), que reparte tareas sin saber si dos agentes van a tocar lo mismo. Donde esta: el registro de ficheros por agente y el aviso de colision en la sesion compartida del equipo.

2. **Cifrado de extremo a extremo con un crate de protocolo separado del de criptografia.** La idea: el protocolo del equipo (serializacion, claves derivadas, HMAC, normalizacion unicode) vive en un crate, y la criptografia (HPKE, ed25519, ChaCha20-Poly1305) en otro, de modo que el formato del mensaje se puede evolving sin tocar la criptografia y viceversa. Por que es buena: son dos cosas que cambian por motivos distintos y con ritmos distintos; separarlas permite revisar el protocolo sin auditar criptografia y cambiar la criptografia sin romper el formato. Es la misma disciplina de separacion que usa MegaDaemon entre modulos. Donde esta: crates/hangar-team-crypto/ y crates/hangar-team-protocol/.

3. **La vista de inicio por repositorio, con un calendario de commits propio.** La idea: en vez de una lista de sesiones, la pantalla de inicio muestra una carta por repositorio con sus sesiones, los cambios abiertos, los ultimos commits, los servidores de desarrollo levantados y un calendario de actividad con los dias de la semana y una leyenda; el calendario se recarga cuando cambia el conjunto de carpetas conocidas, que pueden llegar despues del primer render. Por que es buena: convierte una lista de procesos en una vista de trabajo, y el detalle de recargar cuando cambia la entrada evita un estado incoherente en el primer pintado. Es un patron aplicable a la Web UI de MegaDaemon (`webui.rs`) y a la vista de repos de `board.rs`. Donde esta: el componente de calendario de actividad y la logica de recarga por clave de carpetas en el frontend.

## Qué podría tomar MegaDaemon

- El **aviso de colision de ficheros** es la idea de mayor rendimiento inmediato: `rust-core/src/delegate.rs` y `subagentes.rs` reparten trabajo entre agentes sin conocer el solape de ficheros, y `rust-core/src/board.rs` podria mantener un registro de ficheros reservados por tarea y avisar antes de repartir. Es el guard que falta en el motor de delegacion.
- El **cifrado de extremo a extremo para lo compartido** encaja con `rust-core/src/mesh.rs`: si el movil y el PC comparten notas, tareas o estado del agente, ese trafico va cifrado con acuerdo de claves y firma, y el crate de protocolo separado del de criptografia es la forma de organizarlo. `rust-core/src/secretos.rs` y `signing_vault.rs` son los aliados naturales.
- La **separacion protocolo/criptografia** como criterio de organizacion encaja con `rust-core/src/protocol_acp/`, que ya separa sesion, transporte, permisos y updates: la misma idea aplicada a la parte de reparto de tareas.

- **Puerto directo:** `src-tauri/src/claims.rs` (`Overlap`) -> `rust-core/src/solape_ficheros.rs`.
- **Puerto directo:** `crates/hangar-team-protocol/src/lib.rs` (`ENVELOPE_VERSION`) -> `rust-core/src/service_identity.rs`.
- **Puerto directo:** `src/ActivityCalendar.tsx` (`ActivityCalendar`) -> `rust-core/src/webui.rs`.
- **Puerto aplicado (2026-12-04)**: la pieza vive en `rust-core/src/solape_ficheros.rs`, con 6 tests propios, en el commit 3d5076b. Va en un modulo propio y no en `delegate.rs` porque ese modulo lo comparten varias piezas y no se edita a lo bruto.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Producto de escritorio de escritorio, no daemon**: la mayor parte del valor es la UI (panel, calendario, tarjetas). Para MegaDaemon, que es un daemon con Web UI, solo las ideas de colision, cifrado y estructura de crates son aprovechables.
- **Beta declarado y multi-agente con escritura concurrente**: el propio README avisa de que las funciones pueden cambiar y quedan rugosidades. La combinacion de varios agentes escribiendo en el mismo repositorio es precisamente donde un producto en beta puede perder datos; las ideas hay que tomarlas con reservas sobre su madurez.
- **Criptografia propia con HPKE y ed25519**: las primitivas elegidas son correctas y hay crate auditado (subtle, zeroize), pero implementar el acuerdo de claves es delicado. Para MegaDaemon, que ya tiene `cert_vault.rs` y `signing_vault.rs`, la leccion es la estructura de crates, no la implementacion.
- **Madurez**: 2 estrellas. Producto en beta sin validacion amplia.
