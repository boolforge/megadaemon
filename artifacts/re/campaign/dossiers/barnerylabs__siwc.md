# barnerylabs/siwc

- URL: https://github.com/barnerylabs/siwc
- License: MIT + Apache-2.0 (doble licencia en la raiz) | Language: Rust | Stars: 0 | Last push: 2026-11-27
- Size: 350 files (árbol HEAD; 266 en crates/, 65 en fuzz/)

## Que es
Biblioteca cliente independiente para que aplicaciones de escritorio y utilidades de línea de comandos en Rust **inicien sesión con la cuenta de ChatGPT del usuario** y envie peticiones que consumen el plan de esa cuenta.
El programa habla directamente con OpenAI: no hay backend que ejecutar, ni clave de API que pegar, ni facturacion API aparte, ni client ID de OAuth (OpenAI emite uno en el momento del registro).
El README es explícito sobre el límite: OpenAI ejecuta estas peticiones como una vista previa y decide que aplicaciones y cuentas pueden enviarlas.
Va dirigido a quién quiere que su herramienta de escritorio use la suscripcion del usuario, sin montar un servicio.

## Stack
- **Rust** como biblioteca, con **features** opcionales: https (transporte TLS) y keychain (almacen de credenciales en el almacen del sistema).
- **Keychain::open_sealed** para credenciales selladas en la clave del sistema y en ficheros sellados en una carpeta de la app.
- **Client** con AppName, almacen y transporte; **AccountState** con estados como SignedIn y RegistrationRejected; **ErrorKind** tipado (InvalidInput, Temporary, ClientRejected, StoreCorrupt, UnknownAccount).
- **Fuzzing** como parte del repositorio (65 ficheros en fuzz/).
- **Async sin dependencia de runtime**: los métodos asincronos se construyen sobre una funcion de fondo y el Future de la biblioteca estándar, de modo que corren en Tokio, smol, async-std o el executor de un toolkit de GUI, sin añadir runtime.

## Arquitectura
- **Política de nombre de la aplicación** (crates/siwc/src/app.rs y app/reserved.rs): el nombre debe ser el nombre real de la app tal como el usuario lo ve al iniciar sesión; **no hay default ni forma de iniciar sesión sin nombre**, para que ninguna app quede registrada con un marcador de posicion; se rechazan los nombres del proveedor y de la propia biblioteca (comparando en plegado, con el folding de letras con estilo aplicado antes de filtrar la puntuacion y las marcas combinantes eliminadas después de pasar a minusculas, para que también se ignore el punto que produce U+0130).
- **Caracteres invisibles rechazados**: los espacios "en blanco" (U+115F, U+1160, U+3164, U+FFA0) y los rangos de cero anchura,Directional Formatting y BOM se consideran no validos; la comparación más fuerte **no debe invalidar un registro ya existente**, de modo que un nombre historico sigue siendo valido; los tests enumeran esos caracteres y comprueban que ninguno pasa, y que un nombre ordinario con el mismo carácter en otra posicion si se acepta.
- **Varias cuentas en paralelo, cada una con su propio candado** (crates/siwc/src/client.rs): un almacen admite hasta 32 cuentas, cada una con su registro en el proveedor, su entrada de credenciales y su candado; el refresco se hace bajo el candado de esa cuenta, de modo que dos hilos o dos procesos sobre el mismo almacen **nunca gastan el mismo refresh token a la vez**; y "Every operation that touches tokens names its account; nothing falls back from one account to another".
- **Perdida de refresco asumida**: si la respuesta a un refresco se pierde o su sucesor no se puede guardar, un refresco posterior envia el token anterior otra vez, y entonces el proveedor puede pedir un nuevo inicio de sesión; el ejemplo del README muestra además el caso de cuenta rechazada (RegistrationRejected), que se olvida para que el siguiente intento la anada de nuevo.
- **Paquete sellado para mover una sesión a otra maquina** (crates/siwc/src/client/bundle.rs): cabecera magica y versión de formato, sal aleatoria PBKDF2, longitud de la etiqueta Poly1305, nonce AEAD y **PBKDF2-HMAC-SHA512 con 210.000 iteraciones, fijas en el código para que un paquete no confiable no pueda elegir un factor de coste caro**; longitud minima y maxima de la frase de paso, tamano maximo del paquete (96 KiB) y presupuesto compartido por todos los miembros del payload; al soltar el paquete se borra su buffer y Debug imprime solo su longitud en bytes.
- **La importacion exige identidad verificada antes de la primera operación del almacen** (bundle/tests.rs), y las pruebas usan un reloj y un proveedor falsos para que el resultado no dependa del tiempo real.
- **Reintentos acotados y con decisión de la aplicación** (crates/siwc/src/client/call.rs): si la API rechaza el token, se renueva **una vez** y se reenvia; si la API no puede servir la petición ahora, se reintenta con una espera que se duplica en cada intento y a la que se le quita una parte aleatoria de hasta la mitad; el límite maximo de espera se toma de Retry-After, y **una espera mayor termina la llamada con la negativa**, de modo que sea la app la que decida si esperar tanto.
- **Cancelacion al soltar el futuro**: el canceller se cancela en el Drop, de modo que el trabajo que hay detrás de un futuro abandonado se detiene.

## Las tres mejores ideas
1. **Un candado por cuenta, de modo que el mismo refresh token nunca se gasta dos veces.** Cada cuenta tiene su propio candado en el almacen, y el refresco se serializa bajo ese candado; el almacen admite hasta 32 cuentas en paralelo. *Por que es buena:* dos procesos (la app y su CLI) o dos hilosMachining sobre el mismo almacen de credenciales son la norma, y un refresh concurrente invalida la sesión de forma inexplicable. Además la regla de "nada cae de una cuenta a otra" evita el fallo más grave: usar el token de la cuenta equivocada. *Donde esta:* crates/siwc/src/client.rs (el lock por cuenta, la límite de 32 y la regla de no fallback) y crates/siwc/src/client/accounts.rs.
2. **El coste del cifrado lo fija el código, no el paquete.** El factor PBKDF2 (210.000 iteraciones) esta fijo en el código precisamente para que un paquete no confiable no pueda elegir un factor de coste caro, y el buffer se borra al soltar y Debug imprime solo la longitud. *Por que es buena:* es la defensa clasica frente a los archivos de credenciales que se descargan de otros sitios: el atacante no controla tu coste de CPU. *Donde esta:* crates/siwc/src/client/bundle.rs (las constantes de iteraciones, longitud minima y maxima y el tamano maximo) y sus tests.
3. **Los reintentos se acotan y el Retry-After se respeta sin decidir por la aplicación.** Si la API no puede servir la petición, el espera crece de forma exponencial con una parte aleatoria (para no sincronizar reintentos de varios clientes) y el límite se toma de la cabecera Retry-After; si el proveedor pide esperar más de lo que el módulo considera razonable, la llamada **termina con la negativa** y la app decide. *Por que es buena:* es la política de reintento correcta para un cliente de API: ni boucle infinito ni espera absurda, y la decisión de negocio (esperar o no) se queda en la aplicación. *Donde esta:* crates/siwc/src/client/call.rs (los parámetros de espera y Refusal::with_retry_after).

Extra: la **política de nombres reservados con normalizacion Unicode sería** (caracteres en blanco, marcas combinantes, plegado de letras con estilo) es un recordatorio de que las validaciones de nombres deben hacerse sobre la forma normalizada, no sobre la cadena cruda.

## Qué podría tomar MegaDaemon
- **rust-core/src/credenciales.rs + rust-core/src/api_registry.rs + rust-core/src/service_identity.rs**: la idea del **candado por credencial** es directamente aplicable al almacen de cuentas de MegaDaemon (que ya gestiona Antigravity, Codex y Claude). Concreto: en credenciales.rs, un candado por cuenta y una regla de no-fallback entre cuentas, más un límite de cuentas por almacen. Ganancia: evita el fallo silencioso de invalidar una sesión por un refresco concurrente.
- **rust-core/src/secretos.rs + rust-core/src/cert_vault.rs**: la idea del **coste de derivacion fijado en el código** es aplicable al sellado de material sensible de MegaDaemon (backup_vault.rs, signing_vault.rs, cert_vault.rs): el factor de trabajo no puede venir del fichero que se valida.
- **rust-core/src/provider_retry.rs + rust-core/src/quota_guard.rs**: la idea de la **política de reintentos acotada, con espera aleatoria parcial y decisión de negocio en el llamante** es aplicable: en provider_retry.rs, un parámetro de espera maxima por defecto y un refusal tipado que el gate pueda convertir en "esperar" o "cambiar de cuenta".
- **rust-core/src/antigravity_bridge.rs + rust-core/src/agyshim.rs**: la idea del **nombre de la aplicación real, sin valores por defecto**, aplica a como MegaDaemon se presenta ante Antigravity o ante los proveedores: un nombre honesto y verificable, no un marcador.
- **rust-core/src/agent_adapters.rs**: la idea del **async sin dependencia de runtime** es útil para los adaptadores de MegaDaemon, que deben poder correr en el runtime de la app y en el de la CLI.

**Puerto directo:**

- `crates/siwc/src/client.rs` (`lock_patience`) -> `rust-core/src/credenciales.rs`.
- `crates/siwc/src/client/bundle.rs` (`check_bundle_envelope`) -> `rust-core/src/secretos.rs`.
- `crates/siwc/src/client/call.rs` (`call_cancellable`) -> `rust-core/src/provider_retry.rs`.

## Riesgos
- **Doble licencia MIT + Apache-2.0**: **puerto directo** a rust-core/src/ permitido; el fichero portado conserva el aviso de la licencia elegida (una de las dos, con su cabecera).
- **Depende de un servicio en vista previa**: el README dice que OpenAI ejecuta estas peticiones como preview y decide que aplicaciones y cuentas pueden enviarlas. Es una dependencia que puede desaparecer de un dia para otro; el propio cliente no puede garantizar nada.
- **Zona de condiciones de servicio**: consumir el plan del usuario desde una app de terceros es exactamente el caso que OpenAI se reserva el derecho a filtrar.
- **0 estrellas, push reciente**: sin adopción; el valor esta en los tres patrones (candado por cuenta, coste fijado, reintentos acotados).
