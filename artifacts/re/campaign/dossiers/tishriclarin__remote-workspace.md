# tishriclarin/remote-workspace

- URL: https://github.com/tishriclarin/remote-workspace
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-27
- Size: 56 files

Companion SSH local-first y proveedor de herramientas MCP, solo en Rust, para una sesion de ChatGPT o Codex ya existente. **Estado: solo desarrollo.**

## Que es

El companion nativo corre en el dispositivo del usuario y se conecta a hosts SSH explicitamente autorizados. Para la distribucion global de ChatGPT, la arquitectura prevista es que el plugin se conecte a un gateway MCP publico HTTPS estable y que el usuario empareje un companion Rust instalado aparte, que mantiene las credenciales SSH en local y abre conexiones salientes. El README es explicito en el estado: **la configuracion por si sola no establece conectividad**.

## Stack

- Workspace Rust en companion/: serde, serde_json, ssh2 (libssh2 incrustado), chacha20poly1305, chrono, sha2, tempfile, argon2, rpassword y zeroize.
- gateway/ es un workspace aparte con axum, tokio, serde_json, subtle y reqwest.
- installer/ con la pagina web de instalacion y deteccion de plataforma, browser/, skills/, config/ con esquema JSON del perfil de host y configuracion de protocolos, testlab/ (un banco de pruebas con QEMU), scripts/ y docs/.
- MIT.

## Arquitectura

El modelo es **local-first con credenciales en el dispositivo**. El companion expone herramientas acotadas de solo lectura: alias de host, conectividad, sistema y arquitectura del host, y uptime, con verificacion fijada de la clave del host SSH y autenticacion por clave o por agente SSH. La ejecucion arbitraria de shell, la escritura de configuracion, la boveda cifrada en Rust y las apps nativas de Android e iOS **no estan implementadas todavia**.

Las reglas de diseno que si estan escritas y son el valor real del repo: SSH es el transporte por defecto y Telnet esta deshabilitado; las operaciones de solo lectura y el modo seguro son la linea base; las operaciones que cambian estado exigiran autorizacion en el dispositivo y aprobacion explicita; las credenciales van en una boveda cifrada en el dispositivo y **las copias de seguridad deben cifrarse antes de sincronizarse**.

**gateway/src/bin/device.rs** es el agente de dispositivo saliente: se ejecuta explicitamente en la misma maquina que el companion, **no tiene puertos de entrada**, y todas las ordenes SSH siguen siendo ejecutadas por el companion Rust. Ademas tiene una lista blanca de nombres de herramienta (estado del gateway, estado de la boveda, listar hosts, comprobar conexion, plataforma del host, uptime): cualquier otra se rechaza.

**gateway/src/main.rs** implementa el gateway MCP con inscripcion explicita de dispositivos y sondeo saliente acotado: una cola de tamano maximo 32, un cuerpo de peticion maximo de 64 KiB, y un mapa de peticiones pendientes con canales de un solo uso para emparejar respuesta con peticion. La autorizacion distingue el token de portador del usuario y el token de dispositivo.

## Las tres mejores ideas

1. **Lista blanca de herramientas en el agente de dispositivo, no en el gateway.** La idea: el binario que se ejecuta en el dispositivo (el que tiene acceso a las claves SSH y al motor de ejecucion) declara de forma estatica la lista de herramientas que puede invocar; el gateway no puede pedir nada fuera de esa lista aunque este comprometido. Por que es buena: acota el peor caso en el lado que tiene el poder, no en el lado que lo pide. Es el patron correcto para `rust-core/src/protocol_acp/permisos.rs` y para `rust-core/src/tool_policy.rs` de MegaDaemon: la restriccion tiene que estar donde se ejecuta la accion. Donde esta: gateway/src/bin/device.rs (la constante con los nombres permitidos y la funcion de ejecucion que la consulta).

2. **Dispositivo siempre saliente, con cola acotada y sin puertos de entrada.** La idea: el dispositivo se registra en el gateway y mantiene una conexion saliente autenticada; las peticiones del gateway se encolan en el dispositivo (con maximo de elementos) y las respuestas se emparejan con su peticion mediante canales de un solo uso, con un limite de tamano de cuerpo. Por que es buena: elimina la necesidad de que el movil tenga una direccion publica o un puerto abierto, que es el problema que bloquea de verdad a los agentes moviles. Con `rust-core/src/mesh.rs` y `movil/canal.rs` de MegaDaemon, este es el patron a adoptar: **el movil nunca escucha; el daemon escucha, el movil se conecta**. Donde esta: gateway/src/main.rs (la cola, el mapa de pendientes y los limites) y gateway/src/bin/device.rs (la ausencia de puertos de entrada).

3. **Honestidad radical sobre el estado, escrita en el README y en el propio codigo.** La idea: el README declara que es solo desarrollo, que no se ha verificado ninguna instalacion en un dispositivo real, que los artefactos de CI son compilaciones de desarrollo sin firmar y no aplicaciones desplegadas, y que la configuracion por si sola no establece conectividad. El manual de la CLI y la documentacion repiten el aviso. Por que es buena: en ingenieria inversa y en la campana de documentacion, un repo que dice lo que no tiene es infinitamente mas utilizable que uno que promete. Es la actitud que el gate de propiedad intelectual de MegaDaemon exige: distinguir lo verificado de lo supuesto. Donde esta: la cabecera del README, docs/ y la nota de los comandos planeados (setup, install, host add, doctor, mcp).

## Qué podría tomar MegaDaemon

- La **lista blanca de herramientas en el lado ejecutor** es la idea mas directamente aplicable: `rust-core/src/protocol_acp/permisos.rs` y `rust-core/src/tool_policy.rs` deberian declarar, en el modulo que ejecuta, el conjunto exacto de acciones permitidas, de modo que un gateway o un cliente remoto no pueda ampliarla por configuracion. Es tambien el patron que el gate de propiedad intelectual exige.
- El **movil siempre saliente con cola acotada** encaja con `rust-core/src/mesh.rs` y con `movil/canal.rs`: el patron de cola con limite y de emparejamiento de respuestas es lo que permite al daemon hablar con el movil sin abrir puertos en el movil. Los limites (32 elementos, 64 KiB) son valores que habria que recalibrar, no copiar.
- La **boveda cifrada con copias de seguridad cifradas antes de sincronizar** es un requisito que `rust-core/src/secretos.rs`, `cert_vault.rs` y `backup_vault.rs` de MegaDaemon ya tienen resuelto en parte: la regla de que una copia que sale del dispositivo va cifrada es un invariante que conviene escribir de forma explicita y verificar.

- **Puerto directo:** `gateway/src/bin/device.rs` (`ALLOWED`) -> `rust-core/src/tool_policy.rs`.
- **Puerto directo:** `gateway/src/main.rs` (`MAX_QUEUE`) -> `rust-core/src/cola_mensajes.rs`.
- **Puerto directo:** `gateway/src/bin/device.rs` (`execute`) -> `rust-core/src/mesh.rs`.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Madurez muy baja y declarada**: el propio repo dice que no hay gateway publico, ni emparejamiento autenticado, ni reenvio de companion, ni boveda cifrada en Rust, ni apps moviles, ni ejecucion de shell. **La mayor parte de lo que se documenta aqui es arquitectura prevista, no codigo funcionando.** Cualquiera idea debe leerse con esa advertencia, y asi queda escrito en este dosier.
- **Credenciales SSH y ejecucion remota**: es un producto cuyo nucleo es dar a un modelo remoto acceso a un host. La mitigacion (lista blanca, solo lectura por defecto, sin puertos de entrada, boveda en el dispositivo) es el conjunto correcto; sin ella seria un peligro, y por eso hay que portar la mitigacion entera, no solo la idea.
- **Riesgo de la boveda**: el repo declara que la boveda cifrada en Rust no esta implementada, aunque el codigo ya importa chacha20poly1305 y argon2. Una boveda a medio hacer es peor que no tenerla.
- **Tamano del proyecto**: 56 ficheros. Es un esqueleto bien pensado, no un producto.
