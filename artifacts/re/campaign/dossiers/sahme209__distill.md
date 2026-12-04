# sahme209/distill

- URL: https://github.com/sahme209/distill
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 55 files

Compresion de salida de shell sin perdida y a prueba de errores para agentes de codificacion. Se sits entre el agente y el shell: ejecuta el comando, quita el ruido, conserva cada error, aviso, fallo y linea de pila, y guarda la salida completa para que el agente pueda recuperar cualquier parte con un comando.

## Que es

Distill ataca un problema mundano pero caro: los agentes pagan tokens por cada byte que imprime un comando, y la mayor parte es ruido (barras de progreso, la misma linea repetida, prefijos de directorio, consejos de git). Distill actua como un proxy transparente del shell, comprimiendo la salida mientras garantiza que nada que indique un fallo se elimina nunca. La salida completa se guarda y se recupera bajo demanda, de modo que comprimir nunca significa perder datos.

## Stack

- Rust con dependencias minimas: clap, regex, serde, serde_json, toml y anyhow.
- Estructura: src/ (12 ficheros), filters/ (11 ficheros TOML de filtros declarativos), fixtures/ (18 salidas grabadas reales usadas como banco de pruebas), docs/ (4), examples/ y scripts/.
- El banco de pruebas son 17 salidas grabadas (15 capturas reales y 2 escritas a mano con la misma forma) y el README publica la tabla de tokens antes y despues por fixture, con la columna de lineas de error conservadas.
- MIT.

## Arquitectura

**src/engine.rs** es el motor, y su comentario de cabecera define la tuberia completa: normalizar, procesar, reemplazar, descartar, colapsar, deduplicar, apretar lineas en blanco, recortar lineas largas y, por ultimo, aplicar el presupuesto (cabecera mas cola mas lo protegido). El detalle que lo hace valioso: **cada linea de salida recuerda de que linea cruda vino**, de modo que los tramos omitidos pueden apuntar a rangos de linea exactos de la salida completa almacenada.

El motor define un patron de proteccion que marca como importantes las lineas de error, aviso, fallo, traza de pila y punteros del compilador; esas lineas sobreviven a las reglas de descarte y a los presupuestos de linea. Hay un regex aparte para eliminar secuencias de escape ANSI.

**src/filters.rs** define los filtros como especificaciones TOML declarativas, cargadas desde paquetes integrados en el binario, del directorio de configuracion del usuario y, de forma opcional, del repositorio actual. Cada filtro declara que prefijos de comando cubre (se saltan los flags entre palabras al comparar) y tambien cuando **no** debe aplicarse (si algun argumento empieza por un prefijo dado, o si ninguno empieza por el suyo). Hay una lista de argumentos que piden salida legible por maquina: **esa salida nunca se toca, pase lo que pase el filtro**.

**src/hook.rs** es el gancho para agentes, y su regla es la parte mas importante del repo: el gancho **solo reescribe un comando** (de tipo git status a distill run con ese comando), **nunca aprueba un comando por su cuenta**. Todas las reglas normales de aprobacion del agente, sus preguntas y su sandbox siguen aplicandose al comando reescrito, y un comando solo se reescribe cuando esas reglas dan el mismo veredicto que le dieron al comando original. Hay una tabla con los formatos de cable de cada agente soportado (Claude Code con su evento PreToolUse y la herramienta Bash, Codex, Copilot, Cursor, Gemini CLI y otros).

**src/init.rs** registra el gancho en la configuracion de cada agente: todos los destinos son ficheros JSON con una lista de entradas de gancho bajo una clave de evento, y las entradas pueden ser anidadas o planas segun el agente. El instalador solo anade o quita **su propia** entrada, guarda una copia de seguridad y escribe de forma atomica.

**src/gain.rs** produce los informes de ahorro, en terminal y en HTML, con series temporales y diagramas de barras dibujados como SVG en linea, sin libreria de graficos.

**src/config.rs** lleva la configuracion del usuario y las rutas: dias que se guardan las salidas completas, umbral por debajo del cual una salida pasa intacta (por tokens estimados), presupuesto de lineas por defecto, filtros que se pueden desactivar, y la carga opcional de filtros del repositorio, **desactivada por defecto con un motivo explicito: un repositorio que clones no debe decidir lo que ve tu agente**.

## Las tres mejores ideas

1. **Las lineas que indican fallo estan protegidas por definicion, no por configuracion.** La idea: hay un conjunto de lineas (errores, avisos, fallos, trazas de pila, punteros del compilador) que ninguna regla de descarte ni ningun presupuesto pueden eliminar. Por que es buena: la compresion de salidas es un juego entre ahorro y perdida de informacion, y si la perdida la decide el filtro, tarde o temprano un filtro se come el error. Anclar la proteccion en el motor garantiza que el ahorro nunca degrade la deteccion de fallos. Es el patron que le falta a cualquier resumidor de salidas de agente. Donde esta: src/engine.rs (el patron de proteccion y la regla de que esas lineas sobreviven a las reglas de descarte y a los presupuestos).

2. **El gancho reescribe pero nunca aprueba.** La idea: el proxy solo sustituye el comando por su equivalente comprimido; el veredicto de permiso lo sigue dando el agente, y el comando reescrito solo se usa si el agente habria aprobado el original con el mismo resultado. Por que es buena: es la unica manera de interponerse en el camino del shell sin convertirse en un agujero de seguridad: el proxy no gana permisos nuevos y el sandbox sigue aplicando. Es la misma disciplina que aplica el gate de propiedad intelectual de MegaDaemon: una capa intermedia no puede ampliar lo que se permite. Donde esta: src/hook.rs (la regla de reescritura frente a aprobacion) y src/filters.rs (la lista de argumentos de salida legible por maquina que nunca se alteran).

3. **Cada linea recuerda su origen, y lo omitido se puede recuperar por rango.** La idea: el motor mantiene la correspondencia entre cada linea de la salida destilada y la linea cruda de la que procede, de modo que un tramo omitido se puede pedir con un rango exacto de la salida completa. Por que es buena: convierte la compresion en algo reversible a demanda y hace que la promesa de no perder nada sea verificable por el agente y no una frase de marketing. Es la diferencia entre un filtro que esconde y uno que comprime. Donde esta: src/engine.rs (el pipeline y el mantenimiento de la correspondencia) y el comando de recuperacion de la salida completa.

## Qué podría tomar MegaDaemon

- La **proteccion de lineas de fallo** es aplicable de inmediato a rust-core/src/agent_digest.rs y a las capturas de salida que el daemon inyecta al modelo: los digests de comandos ejecutados en el movil (adb, logcat, dumpsys) tienen el mismo problema de ruido. Una regla de proteccion en el digest separaria lo accionable del ruido.
- El **gancho que reescribe pero no aprueba** es el patron exacto para rust-core/src/hooks_bridge.rs y para script_sandbox.rs: cualquier transformacion que MegaDaemon aplique a un comando del usuario debe conservar el veredicto de permiso del gate original. Es la forma de integrar una compresion de salidas en tool_policy.rs sin abrir un agujero.
- La **correspondencia con la salida cruda** encaja con rust-core/src/recordings.rs: si el digest guarda el tramo que resume y el indice de donde salio, el usuario puede pedir el original con precision. Es la diferencia entre un log y una traza consultable.

- **Puerto directo:** `src/engine.rs` (`PROTECT`) -> `rust-core/src/tool_policy.rs`.
- **Puerto directo:** `src/hook.rs` (`rewrite`) -> `rust-core/src/hooks_bridge.rs`.
- **Puerto directo:** `src/permissions.rs` (`decide`) -> `rust-core/src/veredicto_permisos.rs`.
- **Puerto materializado (2026-12-04)**: la pieza vive en `rust-core/src/veredicto_permisos.rs`, con 8 tests propios, en el commit 6ed8c0b. Va en un modulo propio y no en `gates.rs` porque ese modulo lo comparten varias piezas del gate y no se edita a lo bruto.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Filtros por repositorio, con el riesgo que el propio repo reconoce**: cargar filtros desde el repositorio permite que un proyecto decida que ve el agente. La opcion esta desactivada por defecto y el motivo esta escrito en el codigo, lo cual es una buena leccion; si MegaDaemon adopta algo parecido, la regla debe ser que solo el usuario decide.
- **Falsos positivos en el patron de proteccion**: si el patron de error marca de mas, el ahorro se desploma; si marca de menos, se pierde informacion critica. El banco de 17 fixtures con su tabla de tokens antes y despues y de lineas de error conservadas es exactamente la forma de validar esto, y es el metodo que MegaDaemon deberia imitar para cualquier gate nuevo.
- **Dependencia del formato de salida de cada herramienta**: los filtros se ajustan a como escriben cargo, pytest, npm o git. Un filtro desactualizado pierde su efecto, aunque el motor siga siendo seguro. Es un coste de mantenimiento permanente, que hay que reconocer.
- **Madurez**: 0 estrellas, 55 ficheros, push reciente. El producto es pequeno, focused y con un banco de pruebas real: buena senal, sin usuarios todavia.
