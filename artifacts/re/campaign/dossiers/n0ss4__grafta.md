# n0ss4/grafta

- URL: https://github.com/n0ss4/grafta
- License: MIT | Language: Rust | Stars: 2 | Last push: 2026-12-01
- Size: 340 files

Habla con tus ficheros de Figma a traves de la IA que ya usas (Claude, ChatGPT, Cursor, OpenCode). Pregunta que hay en un diseno, pide cambios, o pide codigo. Funciona en tu ordenador, sin internet y sin cuenta de Figma.

## Que es

grafta es un servidor MCP (mas un plugin de Figma) que deja al modelo abrir el fichero de Figma, leerlo exactamente y modificarlo. Lo que distingue al resto es la regla de los valores: **nunca se adivina**. Cada valor viene del fichero, y cuando grafta omite algo, lo dice. Los cambios se guardan como fichero nuevo, nunca sobre el original.

## Stack

- Workspace Cargo de 18 crates: kiwi, schema, figfile (el lector del formato de Figma), model, domain, app, design, slides, figjam, sites, disk, bridge, edge, memory, testkit, toolkit, render y mcp.
- figma-plugin/ (42 ficheros) es el plugin que corre dentro de la app de Figma; plugin/ y .claude-plugin/ son los empaquetados para Claude y Codex; npm/ y packaging/ la distribucion.
- Dependencias del crate bridge: tokio y tokio-tungstenite (WebSocket), serde_json, getrandom, futures-util.
- docs/ con guias, la referencia de herramientas y un documento de limites; fixtures/ para pruebas.
- MIT.

## Arquitectura

El diseno es de puertos y adaptadores: los crates de dominio (model, domain, design, slides, figjam, sites) definen que se puede hacer; **disk** es el adaptador a la maquina (implementa los traits de almacen de documentos y de fuente de imagen sobre el sistema de ficheros); **bridge** es el adaptador a la app de Figma; **edge** es el adaptador de las herramientas (la frontera con el modelo); **mcp** expone el servidor; y **render** produce la vista previa.

**crates/adapters/bridge/src/lib.rs** es la pieza fina: el puente escucha **solo en 127.0.0.1 y en ::1** (Figma resuelve localhost a ::1), sobre el **primer puerto libre de cinco**, para que puedan correr varios servidores a la vez y el panel mantenga una conexion con cada uno. Una conexion nombra su fichero una vez que la persona autoriza a ese grafta en el panel; a partir de ahi, cada llamada es un marco de texto JSON que se lleva a la app y se contesta alla, con las propias claves de resultado de la herramienta. **Del contenido del fichero no se guarda nada en el puente**: el puente es un rele sin estado.

**crates/adapters/edge/src/args.rs** define el contrato de argumentos de las herramientas: una lista de cadenas no vacias o ninguna; un parametro dado pero no como el de la pregunta se reporta con su nombre; y el resultado tiene tres controles de paginacion y coste: un limite de elementos, un cursor y un **presupuesto en bytes del resultado**, con el valor por defecto cuando no se indica. El cursor se valida por forma (un cursor que no es cadena no es cursor) y por vigencia (la lista dice si sigue siendo valido).

**crates/adapters/edge/src/batch.rs** es el fichero mas interesante del repo: un fichero de llamadas que se ejecutan **en orden contra un mismo toolkit**, de modo que un handle que abre la primera llamada sirve a las siguientes; es la forma de construir una escalera o un corpus dorado pasando por el mismo camino que sigue un modelo. Las referencias entre llamadas se escriben como cadenas con prefijo de dollar y separador de punto (por ejemplo, el campo de una pagina concreta del resultado de la llamada anterior), y una cadena que no empieza por ese prefijo seguido de digito se deja intacta.

## Las tres mejores ideas

1. **Un lote de llamadas con sustitucion de referencias, ejecutado en orden sobre un mismo contexto.** La idea: en vez de inventar un formato de plan con DSL propio, un lote es una lista de llamadas que comparten el estado (un handle abierto por la primera llamada lo reutilizan las siguientes) y se referencian entre si con una sintaxis de referencia a un campo de un resultado anterior, resuelta por ruta con clave o indice. Por que es buena: hace que un procedimiento de varios pasos sea un artefacto **determinista y reutilizable**, y por eso puede servir tanto para construir un corpus de pruebas como para ejecutar una tarea repetible. Es la pieza que mas se parece a un motor de planes y a un banco de pruebas. Donde esta: crates/adapters/edge/src/batch.rs (la sustitucion de referencias, el prefijo de referencia y el separador de ruta) y crates/adapters/edge/src/args.rs.

2. **El presupuesto del resultado como parametro de primera clase.** La idea: cada llamada declara cuantos bytes puede ocupar su resultado, ademas del limite de elementos y del cursor, y el valor por defecto se aplica cuando no se indica. Por que es buena: el contexto del modelo es el recurso escaso; hacer del presupuesto parte del contrato de la herramienta (y no un recorte posterior) permite que la herramienta elija que incluir, en vez de que el pipeline la recorte a ciegas. En MegaDaemon es el patron que falta en `rust-core/src/agent_digest.rs`. Donde esta: crates/adapters/edge/src/args.rs (el control de presupuesto y su validacion con rango).

3. **Puente sin estado, con autorizacion por conexion y puertos multiples.** La idea: el puente que da acceso al documento abierto no almacena nada del documento; cada conexion declara que fichero maneja y solo despues de que la persona lo autorice en el panel; y se escuchan varios puertos locales para que varias instancias convivan. Por que es buena: el componente mas expuesto (el que toca ficheros del usuario) tiene la menor cantidad de estado posible, lo que reduce tanto el riesgo de filtracion como el de corrupcion. Donde esta: crates/adapters/bridge/src/lib.rs y sus tests, que usan un cliente WebSocket que hace de panel.

## Qué podría tomar MegaDaemon

- El **lote de llamadas con referencias** es la idea mas transferible: `rust-core/src/agent_loop.rs` podria aceptar un plan como lista de pasos encadenados, donde el paso N puede usar el resultado del N-1, de modo que una tarea larga (analizar un APK: extraer, desofuscar, listar, inventariar) sea un artefacto unico, repetible y auditable. Encaja con `rust-core/src/re_engine.rs`, con `task_scheduler.rs` y con el banco de escenarios que ya tiene el instalador.
- El **presupuesto por resultado** encaja con `rust-core/src/agent_digest.rs` y con `gasto_datos.rs`: los digests que se inyectan al modelo deberian declarar su presupuesto de bytes en el propio contrato.
- El **puente sin estado con autorizacion por conexion** es el patron de `rust-core/src/movil/canal.rs` y del `protocol_acp/permisos.rs`: la autorizacion se concede a una conexion concreta y el componente no acumula estado del recurso.

- **Puerto directo:** `crates/adapters/edge/src/batch.rs` (`substitute`) -> `rust-core/src/agent_motor.rs`.
- **Puerto directo:** `crates/adapters/edge/src/args.rs` (`budget`) -> `rust-core/src/agent_core.rs`.
- **Puerto directo:** `crates/adapters/bridge/src/lib.rs` (`Bridge`) -> `rust-core/src/mesh.rs`.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Dependencia del formato propietario de Figma**: el crate figfile lee el formato de Figma, que no es un formato documentado de forma estable. Si Figma cambia su formato, el producto se rompe. Cualquier idea que dependa de leer un formato propietario con una libreria propia tiene ese riesgo; en MegaDaemon el paralelo es el formato de APK y DEX, que ya se trabaja con `rust-core/src/apk_deobfuscator.rs` y `dex_decompile.rs`.
- **Superficie de ataque local**: un servidor MCP que da acceso a ficheros de diseno y acepta conexiones en loopback. Grafta responde con controles (autorizacion en el panel, sin persistencia, solo loopback); al portarlo hay que mantenerlos.
- **2 estrellas y producto joven**: la calidad del diseno (puertos y adaptadores, contratos de argumentos con tests) es alta para ser tan temprano, pero no hay validacion en produccion.
- **Casi nada es portable**: el dominio es diseno grafico. El valor esta en los tres patrones (lote con referencias, presupuesto, puente sin estado), no en el codigo.
