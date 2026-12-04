# jensse/syncbook

- URL: https://github.com/jensse/syncbook
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-30
- Size: 21 files

## Que es

Sincroniza un cuaderno dibujado a mano en un reMarkable entre el ordenador y la tableta. Descarga por SSH los ficheros del cuaderno y los renderiza a PNG o SVG, y empuja de vuelta una pagina modificada de forma segura: copia de seguridad primero y verificacion por hash despues. Sin cuenta en la nube de reMarkable, sin app de escritorio y sin USB, basta con que la tableta sea alcanzable por WiFi o LAN y tenga SSH activado. El autor lo describe como un whiteboard compartido con varias personas: la forma de pensar visualmente y de comunicarlo con los agentes.

## Stack

Rust con dependencias minimas: anyhow, clap, dirs, serde_json, sha2 y un perfil de release con strip. No reimplementa el formato binario "lines v6" del reMarkable: delega el transporte al binario ssh y scp reales (hereda la gestion de host keys y el ssh-agent del usuario) y el render a rmc y cairosvgvia uv. Para PDF usa las utilidades de poppler (pdftoppm y pdftotext). El README.md del repo es, en si mismo, unas notas de trabajo: el propio README empieza con la confesion de que son notas para el README de verdad.

## Arquitectura

- src/main.rs - el nucleo: Cli, Commands, con main, ensure_ssh_host_configured, host_block_exists, shellexpand_tilde, prompt, ssh_output, ssh_run, scp_down. La funcion ensure_ssh_host_configured verifica que la tableta esta en el known_hosts y pregunta antes de aceptar una clave nueva.
- src/notes.rs - el modelo de pagina: Rect, Ink, TextLine, PageNotes, con union, grow, touches, distance, w, h, read_ink, attr. La geometria de la tinta (rectangulos que crecen y se tocan) es lo que permite saber donde hay contenido.
- src/pushpdf.rs - el envio de PDFs: Entry, con parse_library, list, place, metadata, pushpdf, lib. Los tests del propio modulo (reads_the_library_without_the_trash, a_new_name_becomes_a_document_at_the_top) describen el comportamiento esperado.
- examples/ y un HTML de apoyo.

## Las tres mejores ideas

1. **Delegar el transporte y el formato a las herramientas que ya existen.** syncbook no reimplementa el formato binario del reMarkable ni el protocolo SSH: llama a ssh y scp reales y a rmc y cairosvg. La consecuencia practica es que hereda gratis la gestion de host keys, del ssh-agent y de las actualizaciones de las herramientas de render, sin mantener nada. Es la lesson mas transferable del lote: un daemon debe usar el sistema en vez de reimplementarlo.
2. **Copia de seguridad antes de escribir y hash despues.** El README lo declara como la garantia: backup first, hash-verify after. Es la disciplina minima para escribir en el dispositivo de otra persona (y es la misma que un daemon necesita al tocar un fichero de configuracion de un tercero).
3. **La geometria de la tinta para saber que hay en la pagina.** notes.rs -> Rect, Ink y grow/touches/distance: el contenido de un trazo a mano se modela como rectangulos que crecen y se tocan entre si. La idea (representar un trazo humano de forma geometrica y no como pixeles) es lo que permite dibujar encima y detectar zonas vacias.

## Qué podría tomar MegaDaemon

- rust-core/src/adb_client.rs + rust-core/src/android.rs: delegar en las herramientas del sistema en vez de reimplementar el protocolo. En el caso del movil, el analogue es usar adb y el shell del dispositivo antes que escribir un driver propio.
- rust-core/src/backup_engine.rs + rust-core/src/backup_io.rs: la secuencia backup primero, hash-verify despues, como garantia de escritura en el dispositivo o fichero de otro.
- rust-core/src/util_fs.rs: la deteccion de configuracion de host existente antes de conectar (ensure_ssh_host_configured) y la expansion de rutas con tilde.
- rust-core/src/npu_cv.rs + rust-core/src/retro_gfx.rs: la idea de representar trazos y formas de forma geometrica (no como bitmap) para poder editar y comparar.

Ganancia: delegar en las herramientas del sistema, con backup y verificacion por hash en toda escritura remota, y representacion geometrica en vez de raster para lo que se dibuja.

**Puerto directo:**
- `src/main.rs` (`main, ensure_ssh_host_configured, host_block_exists) -> `rust-core/src/adb_client.rs`
- `src/notes.rs` (`union, grow, touches) -> `rust-core/src/backup_engine.rs`
- `src/pushpdf.rs` (`parse_library, list, place) -> `rust-core/src/util_fs.rs`

## Riesgos

- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **SSH a un dispositivo con una contrasena temporal**: la guia inicial pide la contrasena root de un solo uso y la sustituye por una clave publica. Hay que comprobar los permisos de authorized_keys (el propio README avisa de que sshd los ignora si estan demasiado abiertos). Es un manual de seguridad util, no un riesgo.
- **Escribir en el dispositivo de otra persona**: el backup y el hash verifican, pero un render con un nombre equivocado puede pisar un documento. El modulo pushpdf tiene tests precisamente para eso.
- **Madurez y alcance**: 21 ficheros, 0 estrellas, un solo autor, y el propio README admite que no es el documento final. El valor es conceptual (delegar y verificar), no de codigo.
