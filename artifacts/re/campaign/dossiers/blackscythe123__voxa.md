# blackscythe123/voxa

- URL: https://github.com/blackscythe123/voxa
- License: Apache-2.0 | Language: Rust | Stars: 9 | Last push: 2026-11-30
- Size: 763 files

Habla en vez de escribir, en cualquier aplicacion. Pulsa un atajo, di lo que quieres escribir y Voxa lo convierte en texto con tu propia cuenta de ChatGPT y lo pega donde tienes el cursor: chats, correo, documentos, codigo, Claude Code, en cualquier sitio.

## Que es

Voxa es dictado nativo para Windows, Mac y Android. Es rapido y ligero (la tira aparece en unos 30 ms y usa alrededor de 65 MB de memoria), usa tu cuenta de ChatGPT como motor de transcripcion y pega el resultado en la aplicacion que tuvieras enfocada. En Android se instala como teclado de voz, y cada version desde la 1.0.0 se actualiza en su sitio conservando el historial y la sesion iniciada.

## Stack

- Workspace Cargo con core/ (91 ficheros) dividido en crates: voxa-core, voxa-chatgpt (el cliente web con reqwest, serde y rustls mas native-tls), voxa-update, voxa-ffi y voxa-nudge, voxa-store.
- android/ (326 ficheros) en Kotlin, con una app y sus pruebas instrumentadas; desktop/ (57) para el escritorio; tools/ (71) con las herramientas de comprobacion, licencias y lint; docs/ (204) con maquetas de interfaz, reviews y documentacion de verificacion.
- Apache-2.0. El propio proyecto publica sus licencias de forma verificable (ver idea 2).

## Arquitectura

El nucleo Rust es comun: la misma logica de sesion, actualizacion y almacenamiento se consume desde Android (a traves del crate de FFI, voxa-ffi) y desde el escritorio. La transcripcion usa el cliente web de ChatGPT, no la API, de modo que la cuenta propia del usuario es la que paga.

La parte mas disciplinada del repo es la bateria de pruebas instrumentadas de Android, que documenta cada una con su intencion en el comentario: la prueba de contraste, la prueba de la FFI del nucleo, la prueba de disposicion de la pantalla de inicio (**bloqueada por el propietario contra una maqueta concreta**, con cada recorte escalado y centrado y nunca bajo el avatar), la prueba del aspecto del teclado y la prueba de licencias.

El README explica con detalle el ciclo de instalacion por plataforma (el instalador de Windows sin privilegios de administrador, el primer arranque de macOS no notarizado que hay que autorizar en Ajustes del Sistema, el APK universal y el de ARM, la instalacion desde origen desconocido y el aviso de Play Protect, y la actualizacion en segundo plano: Windows instala cuando no se usa la app, Android descarga por wifi y pide un toque, mac avisa). Tambien documenta que las versiones anteriores a la 1.0.0 no se actualizaban y que el historial de las compilaciones de prueba no se conserva.

## Las tres mejores ideas

1. **Un test que distingue el fallo esperado del fallo temido.** La idea: la prueba instrumentada pregunta a chatgpt.com desde Android con el cliente Rust (reqwest con rustls) usando una cookie ficticia, y el resultado **bueno** esperado es signed out (una respuesta JSON sin token), no blocked; ademas se pregunta lo mismo a la pila HTTP de Android para comparar. Por que es buena: fija con precision cual es el fallo tolerable, de modo que un cambio de red que degrade el servicio se distingue de un cambio que lo rompe. Es la diferencia entre un test que dice que funciona y uno que dice que funciona hasta cierto punto y mas alla de ese punto. Es el patron que el banco de pruebas del instalador de MegaDaemon (119 escenarios) deberia aplicar: cada escenario debe declarar cual es el fallo tolerable. Donde esta: la prueba instrumentada de la FFI del nucleo en el modulo de pruebas de Android.

2. **Las licencias de lo que se distribuye, dentro del propio APK y visibles en la app.** La idea: el APK lleva el NOTICE de Apache-2.0 (seccion 4 d) y las licencias de todo lo que incluye, y la pantalla de licencias de los ajustes las muestra; la prueba que lo verifica se conduce a traves del arbol de accesibilidad. Por que es buena: convierte una obligacion legal en una funcion verificable del producto, y la conduce por la via que el usuario de verdad usa (la pantalla de ajustes), no por un fichero suelto. Es el tipo de comprobacion que el gate de propiedad intelectual de MegaDaemon exigiria: la atribucion se comprueba en el binario distribuido, no en un documento del repositorio. Donde esta: la prueba de licencias en Android y la documentacion de guardarrailes del proyecto.

3. **Nucleo Rust compartido entre Android y escritorio mediante FFI, en vez de dos implementaciones.** La idea: el nucleo (sesion, actualizacion, almacenamiento, cliente de ChatGPT) se escribe una vez en Rust y el shell de cada plataforma lo consume; en Android, la frontera es un crate de FFI con sus propias pruebas instrumentadas. Por que es buena: evita la divergencia entre plataformas y mantiene el cliente de red en un solo sitio, donde se puede probar. Es la misma disciplina que ya aplica MegaDaemon con `rust-core/src/` y el shell de Android, y el crate de FFI es el patron a copiar. Donde esta: core/voxa-ffi/ y core/voxa-core/, con las pruebas instrumentadas de FFI en Android.

## Qué podría tomar MegaDaemon

- La **distincion entre fallo esperado y fallo temido en los tests** es la idea mas transferible: el banco de 119 escenarios del instalador de MegaDaemon deberia declarar, para cada escenario, cual es el resultado tolerable (por ejemplo, que el daemon niegue la peticion con un codigo concreto en vez de colgarse). Con eso, el banco distinguiria una regresion de un entorno hostil.
- El **nucleo compartido con FFI** es lo que MegaDaemon ya hace: `rust-core/src/` es el nucleo y el shell Android lo enlaza. La leccion adicional es que la FFI debe tener sus propias pruebas instrumentadas en el dispositivo, no solo tests en el host, que es justo lo que Voxa hace.
- La **verificacion de licencias dentro del binario distribuido** es directamente aplicable al gate de propiedad intelectual del proyecto: el APK de MegaDaemon (`rust-core/src/apk_deobfuscator.rs`, `android/`) deberia llevar el NOTICE y las licencias de lo que incluye, y una comprobacion automatizada deberia verificarlo en el APK construido.

- **Puerto directo:** `android/app/src/androidTest/java/com/voxa/android/CoreFfiTest.kt` (`CoreFfiTest`) -> `rust-core/src/diagnostico.rs`.
- **Puerto directo:** `core/voxa-core/src/lib.rs` (`notices`) -> `rust-core/src/alerts.rs`.
- **Puerto directo:** `core/voxa-core/src/lib.rs` (`job`) -> `rust-core/src/job_queue.rs`.

## Riesgos


- **Licencia Apache-2.0**: permiso de copia claro; puerto directo, con la cabecera NOTICE y la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Usa la sesion web de ChatGPT para transcribir**: es la misma zona gris que el resto de la tanda (controlar el sitio web con una cuenta propia). Para MegaDaemon, con `rust-core/src/agent_voice.rs` y `voice_runtime.rs` ya presentes, la idea de la arquitectura es aprovechable; la via de autenticacion es la que hay que mirar con lupa.
- **Multiplataforma con mucho peso en Android**: 326 de 763 ficheros son Android. Para un daemon que ya es Android-first, es el repositorio mas cercano por plataforma del lote.
- **La app de Mac no esta probada en un Mac real** (lo dice el README) y la de Windows no esta notarizada. Un producto con tales Honestidad declarada es mejor que uno que lo oculte, pero son senales de que hay que usar las ideas con cuidado.
- **Madurez**: 9 estrellas y un proyecto en construccion activa; las pruebas instrumentadas son lo mas valioso que aporta.
