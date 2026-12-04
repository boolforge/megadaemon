# tom758258/serial-tool

- URL: https://github.com/tom758258/serial-tool
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-30
- Size: 119 files

Herramienta Rust, pensada primero para Windows, para comunicacion cliente en bruto con UART/COM y TCP. Comparte un Core, una CLI/Worker de ingenieria y una app de escritorio Tauri 2. El Core sigue siendo portable donde se puede.

## Que es

Serial Tool transmite y recibe bytes exactos: texto UTF-8, hexadecimal o ficheros binarios sin tocar, con monitorizacion continua de recepcion. Soporta terminal interactiva y transmision periodica automatica, y un motor de **Sequence v1** con pasos declarativos (enviar texto, enviar bytes, enviar fichero en bruto, esperar, leer, leer hasta, repetir) que se pueden construir, validar, cargar, guardar y ejecutar. El README delimita el alcance con precision: es una herramienta de comunicacion y ejecucion, no un controlador de un dispositivo concreto, ni un orquestador de flujos, ni un decodificador de protocolos, ni una base de datos de registros de prueba.

## Stack

- Workspace Cargo con crates/serial-tool-core (transporte, ajustes, simulacion, runtime de sesion persistente, propiedad de la recepcion y ejecucion de secuencias) y crates/serial-tool-cli (operaciones de linea de comandos, terminal interactiva y adaptador HTTP/JSONL sobre el Core).
- apps/desktop/ es un **workspace Rust separado** (Tauri 2) con frontend React/TypeScript/Vite. El README lo dice: el escritorio usa el Core directamente, no la CLI ni el Worker.
- docs/ con 23 ficheros (architecture/, core/, cli/, desktop/, contracts/, help/), scripts/ con el build de Windows, la aceptacion de release y un generador de ayuda, licenses/.
- MIT.

## Arquitectura

La separacion en tres componentes con fronteras de propiedad documentadas es la decision de diseno central: el Core no sabe nada de la interfaz ni del protocolo de red; la CLI y el Worker lo envuelven; el escritorio lo usa directamente a traves de su adaptador Tauri. Hay un documento de contrato del Worker (docs/contracts/serial-worker-contract.md) que separa el **Common Worker Protocol v3** (el habla la maquina) del esquema de salida de la CLI y del manifiesto, que son distintos.

Hay tres modos de **finalizacion de recepcion**: por delimitador, por longitud fija y por hueco de inactividad. El primero es para el orquestador y el resto de comandos (CLI de standalone, escritorio, motor de secuencias) no cambian.

Las secuencias se versionan como **Sequence v1**, con pasos declarativos y validacion antes de ejecutarlas; el resultado de la ultima ejecucion se puede exportar en JSON, y el trafico del terminal se puede exportar en bytes crudos o en una transcripcion hexadecimal.

Para poder probar sin hardware hay un perfil de simulacion determinista, **loopback-v1**, y un perfil opcional de recepcion periodica que es solo para los trabajadores de simulacion. El motor de secuencias tiene un limite de historial en la interfaz (5000 entradas).

## Las tres mejores ideas

1. **Tres estrategias explicitas de fin de recepcion, como contrato y no como heuristica.** La idea: el sistema no tiene un unico modo de saber que un mensaje ha terminado; el fin de la recepcion se decide por delimitador, por longitud fija o por hueco de inactividad, y esa eleccion es parte del protocolo. Por que es buena: es el problema real de cualquier lector de flujo (el caso tipico es leer la salida de un comando y saber cuando ha acabado), y hacerlo explicito evita el clasico bucle que se queda esperando o que corta antes de tiempo. Es directamente aplicable al lado movil de MegaDaemon: la lectura de `logcat`, de `dumpsys` o de la salida de un `adb shell` tiene exactamente el mismo problema. Donde esta: el modulo de recepcion del Core y su contrato en docs/contracts/.

2. **Perfil de simulacion determinista para poder probar el protocolo sin hardware.** La idea: hay un perfil que simula el dispositivo de forma determinista, de modo que el motor de secuencias, el Worker y la CLI se pueden probar en cualquier maquina y en cualquier CI, sin una placa conectada; el segundo perfil, de recepcion periodica, esta limitado a los trabajadores de simulacion para no contaminar los casos reales. Por que es buena: es lo que permite un banco de pruebas automatico de un protocolo de hardware, y el modo de simular es una decision de producto que se toma desde el principio y no como parche. Para MegaDaemon, que trabaja con ADB, hay un equivalente directo: un `adb_client.rs` con un doble de prueba que simula respuestas de `adb`. Donde esta: los perfiles de simulacion del Core y los tests de la CLI y del escritorio.

3. **Workspace Rust separado para el escritorio, con las fronteras de propiedad documentadas.** La idea: el Core vive en un workspace Cargo y la app Tauri en otro, y un documento de arquitectura explica la disposicion monorepo y los limites de propiedad; el escritorio consume el Core directamente, sin pasar por la CLI ni por el Worker. Por que es buena: evita que la app de escritorio dependa de la CLI (que arrastra el formato de salida por linea de comandos) y mantiene el Core compilable y testeable como libreria pura. Es una leccion aplicable al peso que ya tiene `rust-core/src/` de MegaDaemon: 265 modulos en un solo crate pueden empezar a necesitar esa separacion. Donde esta: docs/architecture/monorepo-layout.md y el Cargo.toml raiz con sus miembros y exclusiones.

## Qué podría tomar MegaDaemon

- Las **tres estrategias de fin de recepcion** son la idea mas util y mas barata: `rust-core/src/adb_client.rs` y `rust-core/src/movil/adb.rs` leerian la salida de comandos con una politica explicita de fin (delimitador, longitud o inactividad) en vez de un timeout generico. Es un cambio pequeno con efecto directo en la fiabilidad de `rust-core/src/agent_digest.rs`.
- El **perfil de simulacion determinista** encaja con `rust-core/src/`: un doble de ADB que responda como el dispositivo real permitiria el banco de pruebas automatico de las herramientas del movil (`adb_tool.rs`) sin un telefono conectado, que es justo lo que hoy hace imposible automatizar.
- La **separacion de workspaces con fronteras documentadas** sugiere que `rust-core/src/` podria separarse en un core sin dependencias de plataforma y un capa de plataforma, algo que ya se insinua con los subdirectorios `movil/`, `pc/`, `sys/` y `protocol_acp/`. El documento que falta es el equivalente de monorepo-layout.md.

- **Puerto directo:** `crates/serial-tool-core/src/session.rs` (`read_until_idle`) -> `rust-core/src/adb_client.rs`.
- **Puerto directo:** `crates/serial-tool-core/src/sequence.rs` (`validate`) -> `rust-core/src/script_sandbox.rs`.
- **Puerto directo:** `crates/serial-tool-core/src/lib.rs` (`transport`) -> `rust-core/src/agent_adapters.rs`.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Producto de escritorio y de hardware**: la mayor parte del valor es el Core de UART/TCP, que no aplica a un daemon movil. Lo transferible son los tres patrones (fin de recepcion, simulacion determinista, separacion de workspaces).
- **Windows primero**: hay un modulo especifico de WebView2 (webview2.rs) con su preflight, y el build es de Windows. En Android, la integracion de la WebView es otra historia.
- **Puertos y TCP crudos**:_serial_tool abre puertos de serie y streams TCP en crudo. Es legitimo (es la herramienta) pero es un componente que en un daemon movil solo tendria sentido con limites muy estrictos; el patron de `rust-core/src/tool_policy.rs` (contexto, argmax, timeout) es lo que habria que exigir.
- **Madurez**: 0 estrellas, 119 ficheros. Documentacion y contratos bien organizados, sin usuarios todavia.
