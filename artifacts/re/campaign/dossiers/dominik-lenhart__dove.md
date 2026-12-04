# dominik-lenhart/dove

- URL: https://github.com/dominik-lenhart/dove
- License: Apache-2.0 | Language: Rust | Stars: 1 | Last push: 2026-11-27
- Size: 279 files

Un servidor MCP para todas tus bandejas de correo. Conecta el Gmail del trabajo, el iCloud privado, el buzon de informacion de tu hosting y los que quieras, y deja que Claude, ChatGPT, Codex o tus propios agentes busquen, lean, organicen y redacten en todos a la vez.

## Que es

Dove une varias cuentas IMAP y Gmail tras un unico endpoint MCP. Una busqueda cubre todas las bandejas, el resumen las ordena en una sola lista, los contactos se ordenan entre todas, y las respuestas se redactan en la bandeja donde vive el hilo. El agente no tiene tus contrasenas, solo ve las bandejas que su token le concede, y **no puede enviar ni borrar nada**: redacta borradores y tu pulsas enviar.

## Stack

- Rust con axum, tower, tokio, reqwest con rustls, rusqlite, mail-builder, mail-parser, scraper, unicode-normalization, email_address, chacha20poly1305, hmac, sha2, subtle, zeroize, getrandom, base64, jsonwebtoken, aws-lc-rs, keyring, rpassword, clap, tracing, uuid, time, ipnet y url.
- Estructura: src/ (127 ficheros), tests/ (80), deploy/ (21), docs/ (21).
- Apache-2.0.

## Arquitectura

**src/config.rs** define los modos de servicio: modo servidor (por defecto, detras de un proxy TLS inverso para hosts MCP remotos) y modo local (en el ordenador del propio usuario, para hosts MCP en la misma maquina). La direccion publica en modo local tiene que ser una IP literal, nunca localhost; las direcciones que no sean de loopback se rechazan; el directorio de estado se crea con permisos 0700 y pertenece al usuario del servicio; los secretos solo se referencian como rutas de fichero, nunca en el TOML. Y el arranque **falla cerrado ante cualquier comprobacion que no se supere**.

**src/audit.rs** es el registro de auditoria: solo-append y encadenado por hash. El detalle que lo hace notable es que **los registros no contienen contenido**: ni asuntos, ni cuerpos, ni direcciones, ni texto de consulta; las consultas aparecen solo como longitud mas una huella con clave. Cada registro guarda el hash del anterior, la funcion de verificacion recalcula la cadena entera, y la poda registra el limite retenido en los metadatos y **la poda se audita a si misma**.

**src/attachment_text.rs** extrae texto de los adjuntos en el momento de la ingesta (PDF, DOCX, ODT, texto plano y CSV) con una regla dura: **la extraccion no ejecuta nada**. No se procesan macros, scripts, formularios, ficheros incrustados, referencias externas ni entidades XML, y no se descarga nada. Ademas todas las entradas estan acotadas: el tamano del adjunto (comprobado antes de decodificar o copiar), el tamano descomprimido de cada entrada ZIP y de cada flujo PDF (una bomba zip se detiene en el tope y nunca reserva memoria de mas), el texto producido (caracteres por adjunto y por mensaje) y el tiempo de reloj de un mensaje (comprobado entre paginas, entradas ZIP y elementos XML).

**src/calendar.rs** es un lector minimo de iCalendar (RFC 5545) para las partes de calendario del correo: lee el primer evento del primer calendario a un resumen pequeno y acotado, **nunca evalua reglas de recurrencia, alarmas ni definiciones de zona horaria**, nunca descarga nada, y trata todo el texto como no confiable (lo limpia, lo deja en una sola linea y lo limita de longitud). Las direcciones de asistentes **se cuentan, no se devuelven**.

## Las tres mejores ideas

1. **Registro de auditoria encadenado por hash que no guarda contenido.** La idea: el registro guarda el hash del registro anterior y permite recalcular y verificar la cadena entera, pero los registros no llevan asuntos, cuerpos, direcciones ni texto de consulta; una consulta deja solo su longitud y una huella con clave. Por que es buena: separa las dos cosas que se mezclan siempre: querer saber que paso (auditoria) y querer guardar lo que paso (contenido). Con la huella con clave se puede correlacionar la misma consulta sin almacenar su texto, y la poda queda auditada como una operacion mas. Es el patron mas directamente aplicable a `rust-core/src/recordings.rs` y `rust-core/src/secretos.rs` de MegaDaemon, donde el registro de acciones existe pero podria filtrar contenido sensible. Donde esta: src/audit.rs (la estructura del registro, el calculo del hash encadenado, la funcion de verificacion, la poda auditada y los metadatos del limite retenido).

2. **Extraccion de adjuntos que no ejecuta nada y con todos los limites por delante.** La idea: al extraer texto de un adjunto se comprueba el tamano antes de decodificar, se acota el tamano descomprimido de cada entrada ZIP y de cada flujo PDF (para que una bomba zip no pueda reservar memoria), se acota el texto producido y se comprueba el tiempo de reloj entre paginas, entradas y elementos; y no se procesa ninguna parte activa (macros, scripts, formularios, ficheros incrustados, referencias externas, entidades XML) ni se descarga nada. Por que es buena: es un limite de extraccion, no un filtro de contenido: el diseno hace que el peor caso no se pueda alcanzar en lugar de confiar en detectar el caso malo. Para MegaDaemon, que procesa APK, DEX y XML en `rust-core/src/apk_deobfuscator.rs` y `axml_parser.rs`, esta disciplina de acotar antes de decodificar es directamente aplicable. Donde esta: src/attachment_text.rs (la nota de que la extraccion no ejecuta nada y el conjunto de limites).

3. **Contar en lugar de devolver, cuando el dato es un dato de terceros.** La idea: al resumir un evento de calendario, el numero de asistentes se cuenta pero no se devuelven las direcciones; el texto se limpia, se limita a una linea y se acota la longitud, y no se interpretan recurrencias ni zonas horarias. Por que es buena: resuelve el conflicto entre dar una respuesta util y no filtrar datos de terceros que el agente no necesita para la tarea. Es un patron de minimizacion de datos aplicado a la salida de las herramientas, que es donde se pierde la privacy. Donde esta: src/calendar.rs (el recuento de asistentes y el tratamiento del texto no confiable) y src/audit.rs para la huella con clave.

## Qué podría tomar MegaDaemon

- El **registro sin contenido con huella con clave** encaja de forma natural con `rust-core/src/recordings.rs` y con el paquete de auditoria de ergon: el daemon puede registrar que hizo (operacion, resultado, duracion, hash del artefacto) sin volcar consultas ni datos del usuario, y la cadena de hashes permite demostrar que el registro no se ha manipulado.
- La **acotacion antes de decodificar** es la leccion mas util para el modulo de analisis de APK de MegaDaemon: un ZIP con una entrada comprimida enorme (el clasico bomb) puede reventar el movil. `rust-core/src/apk_deobfuscator.rs` y `backup_raw.rs` deberian comprobar el tamano descomprimido de cada entrada antes de reservar memoria, con un tope que corte la operacion en vez de agotar la RAM.
- El **fallo cerrado en el arranque** (se niega a arrancar si una comprobacion no se supera) y el **estado 0700 con secretos solo por ruta** son reglas que MegaDaemon deberia escribir de forma explicita en `rust-core/src/state_dir.rs` y `secretos.rs`.

- **Puerto directo:** `src/audit.rs` (`record_hash`) -> `rust-core/src/auditoria_cadena.rs`.
- **Puerto directo:** `src/attachment_text.rs` (`extract_message`) -> `rust-core/src/contexto.rs`.
- **Puerto directo:** `src/calendar.rs` (`parse`) -> `rust-core/src/gasto_datos.rs`.
- **Puerto materializado (2026-12-04)**: la pieza vive en `rust-core/src/auditoria_cadena.rs`, con 6 tests propios, en el commit 6ed8c0b. Va en un modulo propio y no en `recordings.rs` porque ese modulo lo comparten varias piezas y no se edita a lo bruto.

## Riesgos


- **Licencia Apache-2.0**: permiso de copia claro; puerto directo, con la cabecera NOTICE y la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Producto de servidor de correo, no de daemon movil**: el grueso del codigo (IMAP, Gmail, proxy TLS, despliegue) es de servidor. Lo transferible son los tres patrones de arriba, que son de disciplina mas que de producto.
- **Manejo de credenciales de correo**: el producto tiene credenciales de IMAP y OAuth de Google de usuarios. Es un objetivo de altisimo valor (una credencial de correo da acceso a todo lo demas que has pedido). Su mitigacion (token por agente, boveda, boveda cifrada, auditoria sin contenido, borradores en vez de envios) es exactamente la que hay que mirar; y hay que verificar que no se ve en el log de auditoria.
- **Diferencia entre el diseno y el estado**: el README y los comentarios citan numeros de especificacion (por ejemplo el 6.7 o el 8.4), lo que sugiere un diseno escrito y un estado de implementacion parcial. Lo aqui descrito sobre los limites de extraccion esta en el codigo, asi que se ha podido leer; otras partes se describen en la documentacion y no se han verificado.
- **Madurez**: 1 estrella, 279 ficheros, con 80 de tests. Producto joven pero con una disciplina de seguridad muy por encima de la media de la tanda, que es justo lo que lo hace valioso como referencia.
