# mufeedvh/code2prompt

- URL: https://github.com/mufeedvh/code2prompt
- License: MIT | Language: Rust | Stars: 7777 | Last push: 2026-11-27
- Size: 357 files

Convierte tu base de codigo en un unico prompt para un modelo grande. Es una herramienta de ingenieria de contexto: ingestiona repositorios y los formatea para LLMs, tanto para copiar contexto a mano como para construir agentes o servir un MCP.

## Que es

code2prompt recorre un arbol de ficheros, filtra lo que no aporta, cuenta tokens con el tokenizador real del modelo y renderiza el resultado con plantillas. Es de los proyectos de referencia de la tanda por adopcion: casi 7800 estrellas, con SDK de Python (code2prompt-rs), servidor MCP, plantillas y un mapa de entidades del codigo.

## Stack

- Workspace Cargo: crates/code2prompt-core (46 ficheros, la libreria), crates/code2prompt (42, el binario), crates/code2prompt-python (16, el binding para Python).
- Dependencias del core: ignore (respeto de .gitignore), git2 (estado del repositorio), globset, handlebars (plantillas), termtree (arbol), tiktoken-rs (conteo real de tokens), rayon (paralelismo), chardetng y encoding_rs (deteccion de codificacion), content_inspector y bracoxide (deteccion de binarios y de relleno), csv, derive_builder y toml.
- El mapa de entidades usa sem-core (parseadores de tree-sitter) bajo la feature entity-map.
- website/ con 226 ficheros (el sitio con su documentacion), .agents/ y skills/.
- MIT.

## Arquitectura

**crates/code2prompt-core/src/analysis.rs** es un buen ejemplo de separacion de responsabilidades: el modulo calcula topologia y estructura y **no sabe nada de arte ASCII, de colores ni de como se dibuja un arbol**. El tipo de entrada declara explicitamente que, por arquitectura limpia, no contiene artefactos visuales: solo describe las propiedades del nodo y su posicion en la jerarquia. Los metadatos de entrada indican si el nodo es el ultimo hijo de su padre y si tiene hijos visibles tras el filtrado, que es justo la informacion que necesita el dibujante.

**crates/code2prompt-core/src/configuration.rs** define la configuracion como objeto sin estado, clonable y compartible entre sesiones, construida con un constructor con validacion (la propia documentacion incluye el ejemplo de uso del builder).

**crates/code2prompt-core/src/builtin_templates.rs** incrusta las plantillas como recursos estaticos dentro del binario, para que el crate funcione instalado desde crates.io sin acceso a la estructura del codigo fuente. Es un detalle pequeno que evita un fallo de instalacion muy comun.

**crates/code2prompt-core/src/entity_map.rs** extrae las entidades estructurales (funciones, clases, metodos) de cada fichero con los analizadores de tree-sitter de sem-core, y las expone a las plantillas por fichero y como agregado code_map de primer nivel, de modo que un prompt puede incluir un esquema compacto del repositorio en lugar del contenido completo. El modulo declara que sem-core es offline y sin telemetria, de modo que activar la feature no cambia la postura de privacidad.

**crates/code2prompt-core/src/file_processor/** tiene un procesador por tipo: el de CSV extrae las cabeceras y **una sola fila de muestra**, con lectura en flujo para no cargar ficheros grandes en memoria y con repliegue al texto crudo si el parseo falla; el de texto por defecto detecta la codificacion con chardetng, convierte a UTF-8 de forma con perdida y sustituye las secuencias invalidas.

## Las tres mejores ideas

1. **El modelo de topologia no contiene artefactos visuales; el dibujante es otra capa.** La idea: el analisis produce una estructura (nodo, padre, si es ultimo hijo, si tiene hijos visibles) sin ningun caracter de dibujo, y la representacion en arbol se construye aparte. Por que es buena: permite reutilizar el analisis para otros formatos (JSON, JSONL, salida para maquinas) y hace que el arbol dibujado y el mapa de entidades no puedan desincronizarse. Para MegaDaemon, `rust-core/src/agent_digest.rs` y `board.rs` pueden tener el mismo problema con los diagramas de tareas. Donde esta: crates/code2prompt-core/src/analysis.rs (los tipos de entrada y sus metadatos) y el dibujante, en otro modulo.

2. **Un resumen semantico del codigo como alternativa al contenido completo.** La idea: con los analizadores de tree-sitter, se extraen las entidades estructurales (funciones, clases, metodos) de cada fichero y se expone un esquema compacto por fichero y un agregado de todo el repositorio, de forma que un prompt puede llevar el mapa en vez del texto. Por que es buena: es la diferencia entre gastar 200k tokens en el contenido y gastar 20k en el indice, con la opcion de pedir el contenido de un solo fichero cuando haga falta. Es exactamente el problema que tiene el motor de auto-mejora de MegaDaemon cuando resume un repositorio antes de tocarlo (`rust-core/src/agent_mejora.rs`, `re_engine.rs`). Donde esta: crates/code2prompt-core/src/entity_map.rs (la extraccion y la exposicion por fichero y agregada).

3. **El procesador por tipo decide cuanta informacion merece un fichero, no el formulario.** La idea: cada tipo de fichero tiene un procesador con su propia politica (un CSV aporta cabeceras y una fila de muestra, no miles de filas; un binario se detecta y se descarta; un texto se normaliza con deteccion de codificacion), y el processor decide el presupuesto de informacion por tipo. Por que es buena: el presupuesto de tokens se gasta donde aporta, y la decision queda en codigo y es testeable, no en la cabeza de quien escribe el prompt. Es el mismo criterio de la proteccion de lineas de error de distill, visto desde el lado de la entrada. Donde esta: crates/code2prompt-core/src/file_processor/ (el procesador de CSV y el de texto por defecto).

## Qué podría tomar MegaDaemon

- El **mapa de entidades del codigo** es lo mas aplicable: `rust-core/src/code_ast.rs` ya existe en MegaDaemon, y el motor de auto-mejora (`agent_mejora.rs`) podria consumir un indice de entidades en lugar del texto completo de cada fichero, con la opcion de bajo a la fuente solo cuando el agente va a tocarlo. Es la misma politica de presupuesto que ya se aplica a las salidas (distill), pero del lado de la entrada.
- La **separacion del modelo de topologia respecto del dibujante** encaja con `rust-core/src/agent_digest.rs` y con la Web UI (`webui.rs`): el digest puede producir una estructura de tareas y relaciones, y la interfaz decidir como la dibuja.
- El **procesador por tipo con presupuesto propio** es el patron para las herramientas de MegaDaemon que devuelven datos grandes (listados de APK, inventario de permisos, logs de sistema): cada tipo de dato deberia traer su politica de recorte en el propio contrato de la herramienta, como ya se vio en el dossier de grafta.

- **Puerto directo:** `crates/code2prompt-core/src/entity_map.rs` (`extract_entities`) -> `rust-core/src/code_ast.rs`.
- **Puerto directo:** `crates/code2prompt-core/src/analysis.rs` (`TokenMapEntry`) -> `rust-core/src/agent_digest.rs`.
- **Puerto directo:** `crates/code2prompt-core/src/file_processor/csv.rs` (`CsvProcessor`) -> `rust-core/src/util_text.rs`.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Producto oriented a escritorio y a lagestion de contexto de un LLM**: su valor para MegaDaemon es conceptual (el mapa de entidades), no funcional. MegaDaemon no necesita generar prompts de repositorio.
- **Dependencia de sem-core y de tree-sitter**: son crates externos con su propio ritmo; el mapa de entidades no viene incluido y es una feature opcional. Si MegaDaemon quisiera tomarlo, habria que evaluar la dependencia y no solo la idea.
- **Manejo de credenciales en el codigo del usuario**: cualquier herramienta que recorre el arbol de un repositorio puede acabar leyendo ficheros con secretos. code2prompt tiene filtros y el bloque ignore, pero el riesgo existe. MegaDaemon, con `rust-core/src/crypto_scan.rs` y `secretos.rs`, deberia aplicar esa exclusion a cualquier indexacion de codigo que haga.
- **Madurez relativa**: 7777 estrellas y push reciente, lo que da confianza en la adopcion; el numero de estrellas es, ademas, una medida de popularity, no de calidad.
