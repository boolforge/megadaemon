# LOUST-PRO/LLMmempipe

- URL: https://github.com/LOUST-PRO/LLMmempipe
- License: Apache-2.0 | Language: Rust | Stars: 2 | Last push: 2026-11-27
- Size: 28 files

Compila exportaciones ruidosas de LLM (ChatGPT, Claude, Gemini) en JSONL y Markdown eficientes en tokens, para Claude Code, Projects y runtimes de agente. Binario unico en Rust.

## Que es

El problema que resuelve: te exportas 50 MB de conversaciones de ChatGPT y tienes un JSON lleno de identificadores de mensaje internos, UUID de mapeo y hilos duplicados; pegarlo en un proyecto o pasarlo por linea de comandos quema tokens y diluye la atencion. LLMmempipe normaliza esas exportaciones (y las sesiones JSONL locales de Claude Code) a una forma compacta, en JSONL listo para Claude Code o en Markdown jerarquico listo para Projects.

## Stack

- Rust con dependencias minimas: serde, serde_json, chrono, seahash, sha2, regex, anyhow, thiserror, clap, tokio, indicatif, mas assert-json-diff, tempfile y pretty_assertions para tests.
- Estructura: src/ (16 ficheros), src/adapter/ (5, uno por origen), src/pipeline/ (7), tests/ (4) y src/test_fixtures.rs.
- Apache-2.0. Estado declarado: MVP entregado hasta la v0.5.0, con la v0.6.0 como un lote de metadatos y licencia; superficie de CLI estable, tipos de contrato publicos y CI en verde.

## Arquitectura

El pipeline tiene cinco etapas visibles en el README: **elimina el ruido de interfaz, los prompts de sistema y los mensajes rotos o vacios**; **redacta secretos y datos personales (la regla E) antes de que nada toque el disco**; **desduplica con hash FNV-1a mas similitud de token de Jaccard (umbral 0,85)**; **puntua cada memoria con 0,4 por aciertos, 0,3 por recencia y 0,3 por peso de tipo**; y **escribe JSONL y/o Markdown jerarquico** agrupado por pista de proyecto o identificador de hilo.

**src/adapter/chatgpt.rs** es la pieza tecnicamente mas interesante: el export de ChatGPT trae un `mapping` que es un **arbol de nodos no lineal** (editar un mensaje anterior del usuario crea una rama; regenerar una respuesta del asistente crea otra rama), y el campo `current_node` identifica la punta de la rama activa. El adaptador **recorre la cadena de padres hacia atras hasta la raiz y luego hacia delante** para reconstruir el hilo lineal en el orden correcto. Sin eso, el contexto linealizado seria incorrecto.

**src/adapter/claude_code.rs** lee el formato JSONL que el propio Claude Code ya deja en disco y lo normaliza a la misma forma, con lo que el proyecto forma un ciclo virtuoso con un indexador FTS5 interno.

**src/lib.rs** expone una superficie de libreria publica (modulos adapter, config, pipeline y test_fixtures) para que otras herramientas (servidores MCP, plugins de Claude Code, indexadores RAG) consuman el pipeline sin depender de la forma de la CLI. Los tests de la libreria cubren que el hash de contenido es determinista, que difiere para entradas distintas, que el slug acota la longitud, que los valores por defecto tienen umbrales seguros y que los patrones de secreto basicos estan incluidos.

**src/test_fixtures.rs** es un detalle de cultura de ingenieria que merece la pena: los secretos de prueba son **falsos pero realistas**, y el fichero documenta por que no son reales (la clave de ejemplo de AWS es la que Amazon publica en su documentacion; la clave falsa de Anthropic tiene caracteres alfabeticos y digitos contiguos, mientras que las reales tienen alrededor de 93 caracteres base62 aleatorios). Es la forma correcta de tener un banco de pruebas de redaccion que no contenga secretos de verdad ni son falsos.

## Las tres mejores ideas

1. **La redaccion ocurre antes de que nada toque el disco (regla E).** La idea: la etapa de redaccion de secretos y datos personales se ejecuta **antes** de la escritura de cualquier fichero de salida, de modo que no existe ningun momento en el que un secreto este en disco, ni siquiera de forma transitoria. Por que es buena: el orden de las etapas no es un detalle de implementacion, es la garantia; si la redaccion se hiciera despues (o como filtro de lectura), habria una ventana en la que el secreto existe en el sistema de ficheros. Es el patron que `rust-core/src/secretos.rs`, `crypto_scan.rs` y `redact_forma.rs` de MegaDaemon deberian declarar de forma explicita, y es justo lo que el gate de propiedad intelectual exige: que el material sensible no llegue nunca a un artefacto intermedio. Donde esta: src/pipeline/scrubber.rs y la etapa del pipeline descrita en el README.

2. **Desduplicacion en dos fases: hash rapido y similitud semantica como segundo filtro.** La idea: primero una huella FNV-1a del contenido (barato, elimina duplicados exactos) y despues similitud de token de Jaccard con un umbral configurable (0,85 por defecto), que captura duplicados casi semanticos. Por que es buena: separa el coste del caso trivial del caso caro, y hace que el segundo filtro solo tenga que trabajar sobre lo que el primero no resolvio. Es un patron general de limpieza de datos que aplica a lo que MegaDaemon indexa (por ejemplo, `rust-core/src/recordings.rs` o las capturas de `chatgptc`). Donde esta: src/config.rs (el umbral de Jaccard configurable y su rango) y el modulo de deduplicacion del pipeline.

3. **Puntuacion explicita y ponderada para elegir que se conserva.** La idea: cada memoria recibe una puntuacion que combina tres componentes con pesos declarados (aciertos por uso, 0,4; recencia 0,3; peso de tipo 0,3), y por debajo de un minimo configurable la memoria se descarta. Por que es buena: cuando hay que recortar, la decision debe ser una formula explicita y con pesos visibles, no una sensacion; y los pesos se pueden ajustar por el operador. Es el mismo criterio que el presupuesto por clase de dato que aparecia en el dossier de AI-Proxy, y encaja con `rust-core/src/agent_digest.rs`. Donde esta: la etapa de puntuacion del pipeline y el umbral minimo de senal en la configuracion.

## Qué podría tomar MegaDaemon

- La **regla E (redactar antes de escribir)** es la idea mas transferible del lote para el gate de propiedad intelectual: cualquier artefacto intermedio que el daemon produce (digests, informes, exportaciones de `agent_digest.rs`, los registros de `recordings.rs`) debe pasar por la redaccion **antes** de existir en disco. `rust-core/src/redact_forma.rs` y `secretos.rs` son los sitios donde declarar esa invariante.
- La **desduplicacion en dos fases** encaja con el indice de `rust-core/src/state_dir.rs` y con las capturas y logs duplicados del movil: hash primero, similitud despues, con umbral configurable.
- La **puntuacion ponderada para recortar** encaja con el presupuesto de `agent_digest.rs` y con `gasto_datos.rs`: un digest con puntuacion (frescura, tipo, frecuencia) es mas defendible que un truncado por longitud.

- **Puerto directo:** `src/pipeline/scrubber.rs` (`scrub`) -> `rust-core/src/crypto_scan.rs`.
- **Puerto directo:** `src/pipeline/dedup.rs` (`jaccard`) -> `rust-core/src/agent_digest.rs`.
- **Puerto directo:** `src/pipeline/signals.rs` (`score`) -> `rust-core/src/profile_analysis.rs`.

## Riesgos


- **Licencia Apache-2.0**: permiso de copia claro; puerto directo, con la cabecera NOTICE y la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Procesa exportaciones de terceros en formato no documentado**: el formato del export de ChatGPT puede cambiar sin aviso (la propia funcion lo reconoce como limitacion del MVP). El parser es una dependencia fragil; en MegaDaemon, el equivalente son los parsers de APK y DEX de `rust-core/src/`, con el mismo aviso.
- **El hash FNV-1a es para identificacion, no criptografico**: sirve para deduplicar, no para integridad. Si el proyecto lo usa tambien como huella de auditoria, seria un error. Hay que distinguir las dos cosas (sha2 esta tambien en las dependencias, para lo que si lo necesita).
- **Riesgo de privacidad en la materia prima**: el producto ingiere el historial completo del usuario y lo redistribuye en formato compacto. La regla E mitiga secretos y datos personales, pero el historial de un LLM contiene la vida entera de quien lo usa: el fichero de salida debe seguir siendo tratado como material sensible.
- **Madurez**: 2 estrellas, 28 ficheros, un MVP declarado. Producto pequeno con una CI verde y una superficie de libreria publica, lo cual es buena senal de disciplina para algo tan temprano.
