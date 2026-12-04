# JiachengWu591/anchor

- URL: https://github.com/JiachengWu591/anchor
- License: MIT | Language: Rust | Stars: 2 | Last push: 2026-11-29
- Size: 75 files

Canal dedicado con **salida IP fija** para programas de IA (ChatGPT, Claude). Si el canal no esta disponible, esos programas se quedan **sin red en vez de conectar directamente**; el resto de programas del equipo conserva su red intacta. Solo Windows.

## Que es

anchor separa dos conceptos que casi todos los productos mezclan: la **linea** (por donde sale el trafico) y la **salida** (que IP ve el servicio). Las lineas pueden cambiar automaticamente, incluso hay varias, pero la salida es siempre la misma, de modo que la IP no varia. Lo mas importante es el modo de fallo: no construye TUN, no cambia rutas ni el proxy del sistema, y usa reglas de firewall por aplicacion para que cada programa de IA solo pueda hablar con el proxy local. Si el proxy no esta operativo o el nucleo no ha arrancado, ese programa se queda sin red en lugar de salirse por la via directa. Puede convivir con una VPN corporativa que exija estar siempre activa.

## Stack

- Workspace Cargo con crates: anchor-core (la logica pura), crates/agent (el agente de usuario con la bandeja y el panel), crates/cli y crates/svc (el servicio privilegiado que mantiene las reglas).
- Dependencias: anyhow, base64, chrono, clap, ctrlc, humantime, rusqlite, serde, serde_json, toml y toml_edit, ureq, windows-service, windows-sys y winreg.
- El nucleo de tunel es sing-box, con una entrada mixta en 127.0.0.1:17890.
- Documentacion de diseno en docs/p1b-decisions.md y pruebas con registros de maquina real en docs/test-report.md.
- MIT.

## Arquitectura

**crates/agent/src/health.rs** es el modulo de sondeo continuo: la red local se mide cada 10 segundos y la cadena completa cada 30. La red local se mide **en tres tramos** para poder atribuir un corte local: el router (un ping a la pasarela por defecto de la interfaz de salida), la salida del VPN (un apreton de manos TCP desde la interfaz de salida hacia el host de deteccion de conectividad) y el propio equipo (acceso sin proxy al host de deteccion). Cada tramo tiene su timeout y su intervalo de resolucion de DNS.

**crates/agent/src/exitguard.rs** ejecuta la verificacion de salida y el bloqueo (la maquina de estados vive en el core). Cuando se bloquea, el tiempo de espera de la consulta al servicio de eco es corto (4 s) para poder dar paso rapido; cuando se permite, es largo (8 s), con el motivo medido en el propio codigo: una conexion nueva a traves del VPN tarda de 3 a 5 segundos en completar el saludo TLS, asi que con 4 s cerca de una de cada cinco verificaciones periodicas se quedaria sin tiempo. Tras un cambio de red hay un periodo de calma de 500 ms antes de verificar, para no hacerlo a mitad del cambio de tunel.

**crates/agent/src/disconnects.rs** recoge los cortes de conexion leyendo el registro del nucleo en tiempo real, y hace una **ronda de sondeo extraordinaria** al detectar un corte, con una cadencia minima de 10 segundos entre rondas (un fallo suele traer una cadena de cortes). Los cortes interceptados mientras el canal estaba bloqueado se cuentan por bloqueada y se liquidan al desbloquearse, con un tope de 10 minutos de espera, para que el recuento este completo. La atribucion se hace despues, en una ventana de 15 segundos, comparando los sondeos y los eventos de antes y despues.

**crates/agent/src/guardpoll.rs** consulta cada minuto al servicio privilegiado y vuelca a la linea de tiempo los cambios de reglas, deduplicando por tiempo y tipo.

El **controlador de lineas** (en el core) decide el cambio con criterios explicitos: cambio por caida (la sonda de la linea actual falla), por inestabilidad (tasa de exito inferior al 90 por ciento en los ultimos 5 minutos frente a otra linea que no baja del 99), o por lentitud (latencia mediana 150 ms mayor y al menos un 50 por ciento mas alta, sostenida 5 minutos). Hay **histeresis**: no se cambia por inestabilidad ni por lentitud si hace menos de 2 minutos del ultimo cambio, y **no se vuelve atras** cuando la linea anterior se recupera. Se puede fijar una linea manualmente o anclarla (en ese caso, si se cae, solo se avisa). El sondeo es mas frecuente cuando hay trafico de IA.

## Las tres mejores ideas

1. **Separar la linea de la salida, y cambiar de linea sin cambiar de IP.** La idea: las lineas son rutas fisicas que pueden fallar y cambiar; la salida es la identidad de red que ve el servicio. Se pueden tener varias lineas conmutables y una salida fija, y el cambio de linea no interrumpe las conexiones ya establecidas ni altera la IP que ve el proveedor. Por que es buena: desdobla el problema real (continuidad del servicio) del problema aparente (variacion de IP), y permite tener redundancia sin el efecto secundario que suele hacer inviable el cambio. Es el patron que MegaDaemon necesita en rust-core/src/antigravity_gateway.rs y antigravity_endpoint.rs: **varias rutas, una identidad de salida estable**. Donde esta: la configuracion de grupos de lineas con selector y el controlador de lineas en el core, con la opcion de no interrumpir las conexiones existentes.

2. **Bloquear en vez de reintentar en claro, con verificacion de la salida antes de dar paso.** La idea: ante un cambio de red o un reinicio del nucleo, el canal de IA se bloquea primero; se comprueba que la IP de salida coincide con la linea base registrada y solo entonces se abre. Mientras esta abierto se vuelve a verificar periodicamente, y si la IP deja de coincidir, se vuelve a bloquear hasta que vuelva a la base. Por que es buena: es el patron fail-closed con verificacion, que es lo que evita el fallo silencioso descrito en toda la tanda (la app que vuelve a conexion directa cuando el tunel parpadea). Es la idea central de agent-watch tambien, y es directamente aplicable a rust-core/src/antigravity_gateway.rs y a sqlite_mitm.rs. Donde esta: crates/agent/src/exitguard.rs y la maquina de estados de bloqueo en el core.

3. **Atribuir los fallos midiendo por tramos, con el corte explicado en el registro.** La idea: cuando un programa de IA pierde la conexion, el sistema mide por separado el tramo local (router, salida del VPN, propio equipo) y la cadena completa (desde el nucleo hasta la salida), y clasifica el corte en Wi-Fi, banda ancha, VPN, nucleo, linea, salida o servicio servidor. Para eso hace una ronda de sondeo extraordinaria al detectar el corte y liquida la atribucion en una ventana de 15 segundos con los datos de antes y despues. Por que es buena: convierte un sintoma (no me carga) en un diagnostico accionable (el tramo que falla) y avisa **que tramo se ha bloqueado y que hacer**. Es el patron que le falta al diagnostico de rust-core/src/cockpit_doctor.rs y de doctor.rs. Donde esta: crates/agent/src/health.rs (los tres tramos), crates/agent/src/disconnects.rs (la recogida, la ronda extraordinaria y la liquidacion) y la clasificacion en el core.

## Qué podría tomar MegaDaemon

- El **fail-closed con verificacion de salida** es la idea de mayor valor: el gateway de rust-core/src/antigravity_gateway.rs deberia, al levantar el tunel, comprobar que la IP de salida es la esperada antes de dar paso, y bloquear si no coincide. Es la garantia que el usuario necesita para confiar en el daemon, y evita el modo de fallo peor (creer que hay tunel cuando no lo hay).
- La **atribucion de fallos por tramos** encaja con rust-core/src/cockpit_doctor.rs y con doctor.rs: cuando el agente no puede hablar con el proveedor, el daemon deberia poder decir si el problema es la red del movil, el tunel, el proxy o el servicio, en vez de decir connection error. Es informacion accionable para el usuario del movil.
- La **separacion de rutas y de identidad** aplica a rust-core/src/provider_retry.rs: si hay varias rutas (movil, PC, nube, servicio de reenvio), la **identidad de salida** deberia ser estable para el usuario, aunque la ruta cambie por debajo.

- **Puerto directo:** `crates/agent/src/exitguard.rs` (`NET_SETTLE`) -> `rust-core/src/provider_retry.rs`.
- **Puerto directo:** `crates/agent/src/disconnects.rs` (`burst`) -> `rust-core/src/bloqueo_tramos.rs`.
- **Puerto directo:** `crates/agent/src/health.rs` (`CHAIN_EVERY`) -> `rust-core/src/telemetria.rs`.
- **Puerto aplicado (2026-12-04)**: la pieza vive en `rust-core/src/bloqueo_tramos.rs`, con 7 tests propios, en el commit 3d5076b. Va en un modulo propio y no en `quota_guard.rs` porque ese modulo lo comparten varias piezas y no se edita a lo bruto.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Solo Windows y muy atado a sing-box, al firewall de Windows y a los servicios de Windows**: el servicio privilegiado con windows-service y las reglas por aplicacion no existen en Android. En MegaDaemon el equivalente seria rust-core/src/movil/ con las reglas de red por app, que es un mecanismo distinto. La idea es portable; la implementacion, no.
- **Dependencia de un proxy local (sing-box)**: el producto lo exige y delega en el. Para un daemon movil, depender de un binario externo que el usuario debe instalar es un problema de producto.
- **La regla de firewall por aplicacion es el nucleo del diseno**: en Android, las reglas por aplicacion son posibles con la API de red de las aplicaciones, pero la gestion y la precision son distintas. El codigo de este repo es de escritorio y no aplica al movil: la idea se traslada, el fichero no.
- **Madurez**: 2 estrellas y 75 ficheros, pero con una disciplina de pruebas y registros de maquina real que es la mejor de la tanda (docs/test-report.md). La documentacion de decisiones por fases permite leer el razonamiento, que es donde esta el valor.
