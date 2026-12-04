# ngirard/chatgpt-conversation-to-typst

- URL: https://github.com/ngirard/chatgpt-conversation-to-typst
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-02
- Size: 46 files (árbol HEAD; 17 en tests/, 13 en src/, 3 en reference/)

## Que es
Convertidor de una conversacion de ChatGPT (exportacion JSON de OpenAI o captura HTML de SingleFile) a un documento **Typst** autocontenido.
Conserva encabezados, tablas, código, citas y diagramas, e incluye en el archivo los módulos de presentacion y las imágenes locales; las etiquetas de los diagramas aparecen además como texto en el fuente Typst.
La conversión es **offline** y el formato de salida es reproducible: con --captured-at el documento es byte-identico entre ejecuciones.
Va dirigido a quién archiva o comparte conversaciones de ChatGPT como documento legible y maquetable, no como transcript crudo.

## Stack
- **Rust**, con exportacion a PDF como feature opcional (--features pdf) mediante el compilador de Typst y sus fuentes empaquetadas; sin esa feature el conversor es más pequeno y solo produce fuente Typst y assets.
- Binarios precompilados para Linux x86-64/ARM64, macOS Intel/Apple Silicon y Windows x86-64, con SHA256SUMS y **atestacion de procedencia de GitHub** verificable (gh attestation verify).
- **Parser de DOM propio** (src/dom.rs) con nodos, atributos y busqueda recursiva; sin navegador ni headless.
- Motor de plantillas **DIL** propio (src/dil.rs), acotado: expande plantillas, aritmetica, acceso a campos y condicionales.
- Referencia en **Python** (reference/) usada como oraculo en los tests.

## Arquitectura
- **src/lib.rs** define el contrato de la conversión (título, subtitulo, url de origen, captured_at, idioma, keep_utm, conversation_id, compile_pdf) y el catálogo de componentes que el renderizador reconoce: archive-document, user-prompt, agent-activity, agent-reasoning, source-pill, status-badge, callout-quote, rich-card, spec-field, split-row, metric-bar, archived-image, svg-diagram.
- **src/design.rs** separa **papel** (a4, a5, a6, us-letter, us-statement, quarter-letter) de **estilo** (archive, lecture, monochrome), y acepta un fichero JSON de diseño con presets y overrides por rol (body, density, fonts, palette, page margin). Los argumentos explicitos mandan sobre los identificadores del fichero, pero los overrides anidados del fichero se conservan y se mezclan por rol.
- **src/dil.rs** implementa el evaluador acotado con su propia representación de números (enteros como enteros, coma flotante con notación cientifica normalizada) y su propio JSON estilo Python.
- **src/markdown.rs** procesa markdown con límite de anidamiento explícito (ensure depth menor que 128) y reconoce en línea negrita, cursiva, código y enlaces.
- **src/components.rs** extrae colores de estilos inline o de variables CSS, conviertiendo rgba a hexadecimal.
- **src/dom.rs** es un mini-DOM: constructor por etiqueta, atributos, hijos, busqueda y recoleccion recursiva.
- **La conversión de export JSON** sigue los punteros parent desde current_node, resuelve las citas a partir de los resultados de herramientas y renderiza solo las respuestas visibles.
- **PDF**: la compilación **falla ante cualquier aviso de Typst** (no se aceptan avisos).

## Las tres mejores ideas
1. **Pruebas diferenciales contra una implementación de referencia: mismo input, mismos bytes.** scripts/compare_reference.py ejecuta la referencia en Python y el binario en Rust sobre el mismo caso, en directorios temporales separados, y compara el resumen por stdout, el conjunto de rutas del árbol de ficheros y **el contenido byte a byte de cada fichero**. *Por que es buena:* es la forma más fuerte de probar una reescritura sin escribir un solo test de caso concreto, y detecta cualquier divergencia de formato, incluidos los detalles triviales. *Donde esta:* scripts/compare_reference.py (la comparación de árboles y bytes) y el directorio reference/.
2. **Reproducibilidad por opcion explícita, con una cadena de respaldo documentada.** Con --captured-at el documento es identico byte a byte entre ejecuciones; si no se indica, el conversor usa, en este orden, los metadatos de SingleFile, la fecha del nombre de fichero o la fecha local. *Por que es buena:* sin esto, cualquier diff entre dos exportaciones es ruido; con esto, el archivo es una foto reproducible del contenido. *Donde esta:* la resolución de captured_at en src/lib.rs y en src/main.rs, y la opcion --keep-utm para decidir si se conservan los parámetros de seguimiento.
3. **El diseño como dato, con overrides por rol y una precedencia clara.** El fichero JSON de diseño fija papel y estilo y permite sobrescribir por rol (body, density, fonts, palette, page); los argumentos de línea de comandos ganan sobre los identificadores del fichero, pero los overrides anidados se conservan siempre y se mezclan por rol. *Por que es buena:* separa el tema del contenido y permite que un usuario cambie la tipografia sin perder el resto de su configuración; además hace el diseño versionable. *Donde esta:* src/design.rs (DesignOptions, load, la mezcla de overrides) y el fichero de diseño de ejemplo del README.

Extra: el **evaluador DIL acotado** (plantillas, aritmetica, campos y condicionales, con límite de anidamiento) es la forma correcta de tratar con el lenguaje embebido en el contenido de origen sin eval de código arbitrario.

## Qué podría tomar MegaDaemon
- **rust-core/src/agent_mejora.rs + rust-core/src/re_engine.rs**: la idea de la **prueba diferencial byte a byte contra una implementación de referencia** es aplicable donde MegaDaemon tenga un motor que se esta reescribiendo (por ejemplo re_ir.rs o el digest de agente): guardar la salida de la versión anterior como oraculo y comparar byte a byte durante la transicion. Ganancia: migrar un motor sin miedo a regresiones silenciosas.
- **rust-core/src/agent_digest.rs**: la idea del **diseño como dato con overrides por rol** es aplicable a los informes de MegaDaemon (digest de agente, informe de gates): un fichero de configuración de informe con estilo y overrides por rol permitiria a cada consumidor tener su propio formato sin tocar el código.
- **rust-core/src/daad_ir.rs + rust-core/src/pattern.rs**: la idea del **evaluador acotado con límite de anidamiento** encaja con el evaluador de expresiones de MegaDaemon (daad_ir.rs): nada de eval genérico, un subconjunto explícito y acotado.
- **rust-core/src/telemetria.rs + rust-core/src/gasto_datos.rs**: la idea de la **reproducibilidad por marca temporal explícita** es un requisito para cualquier informe de telemetria comparable entre ejecuciones; y la cadena de respaldo documentada (primero el metadato, luego el nombre, luego el reloj) evita el now por defecto que rompe los diffs.
- **rust-core/src/self_update.rs**: la idea del **lanzamiento con SHA256SUMS y atestacion de procedencia verificable** es directamente aplicable al auto-actualizador de MegaDaemon: publicar sumas de comprobación y una atestacion de build, y verificarlas antes de instalar.

**Puerto directo:**

- `scripts/compare_reference.py` (`compare`) -> `rust-core/src/agent_mejora.rs`.
- `src/lib.rs` (`Options`) -> `rust-core/src/agent_digest.rs`.
- `src/design.rs` (`DesignOptions`) -> `rust-core/src/daad_ir.rs`.

## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Muy específico de dominio**: convertir una conversacion de ChatGPT a Typst es un caso de uso estrecho; solo las ideas transversales (pruebas diferenciales, diseño como dato, reproducibilidad) son transferibles a MegaDaemon.
- **Dependencia de APIs y formatos externos**: el export JSON de OpenAI y el marcado de SingleFile no son estables; el conversor reconoce también marcado antiguo de conversation-turn, lo que indica que hay que mantener compatibilidad con formatos que cambian.
- **El evaluador DIL es un riesgo de seguridad si se extiende**: hoy esta acotado (plantillas, aritmetica, campos, condicionales) y con límite de anidamiento; cualquier ampliacion hacia funciones o acceso a objetos convertiria el conversor en un evaluador arbitrario.
- **0 estrellas y push reciente**: sin adopción; el valor esta en las prácticas de verificación.
