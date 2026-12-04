# alphaonedev/ai-memory-mcp

- URL: https://github.com/alphaonedev/ai-memory-mcp
- License: Apache-2.0 | Language: Rust | Stars: 60 | Last push: 2026-12-03
- Size: 1930 files

Sistema de memoria persistente para asistentes de IA. Funciona con cualquier IA que hable MCP: guarda lo que el asistente aprende en una base local, ordena los recuerdos por relevancia al recuperarlos y promociona automaticamente a almacenamiento permanente el conocimiento importante. Un binario Rust, con SQLite o PostgreSQL mas Apache AGE mas pgvector.

## Que es

Es el repositorio mas serio del lote en cuanto a rigor de proceso: 1930 ficheros, 525 de tests, 459 de documentacion, 86 de migraciones, un directorio de auditorias con 54 ficheros, vectores de conformance con 33, un SDK de 29, cookbook, benchmarks y multiples topologias de despliegue (de un solo nodo a multi-region). La version v0.9.0 se presenta como una entrega de endurecimiento de seguridad con 49 correcciones procedentes de una revision adversarial de cinco carriles.

## Stack

- Rust con axum, tokio, rusqlite, serde, schemars, uuid, zstd, tracing con appender, rustls, sha2, hmac, blake3, hex, subtle, ed25519-dalek, x25519-dalek, chacha20poly1305, hkdf, zeroize, rand_core y base64.
- Para el camino de PostgreSQL con grafo: Apache AGE mas pgvector. Candle (candle-core, candle-nn, candle-transformers) para el aprendizaje automatico en local.
- Estructura: src/ (379), tests/ (525), docs/ (459), migrations/ (86, con subcarpetas sqlite y postgres), deploy/ (85), audits/ (54), conformance/ (33, vectores de prueba), sdk/ (29), cookbook/ (23), benchmarks/ (16), benches/ (7), vendor/ (45), clients/ (4).
- Apache-2.0.

## Arquitectura

El servidor expone la memoria por MCP, por HTTP y por CLI, y las tres superficies comparten nucleo. La diferencia clave de la v0.9.0 es que **la atestation del agente es obligatoria por defecto en la escritura HTTP directa**: una peticion POST a la ruta de memorias (y la variante de lote) sin atestation se **rechaza con 403 y el codigo ATTESTATION_FAILED**, en vez de aceptarse con el nivel de confianza "claimed", salvo que el operador ponga explicitamente la variable de entorno que lo desactiva. Las superficies MCP y CLI son la via del operador como actor y siguen siendo permisivas por defecto; con esa variable puesta a 1 se vuelve estricta en todas. Y el README cuenta por que: la entrega GA de la v0.9.0 lo aplicaba en todas las superficies, lo cual era insatisfacible en hosts MCP, asi que se acoto por superficie.

El resto de la arquitectura es la de un motor de memoria con varias capas: una base de conocimiento en grafo, una capa de vectores con indice HNSW, y una primitiva de refinamiento recursivo con ganchos (el microbenchmark mide el coste por llamada en tres puntos de abanico de fuentes, porque cada fuente anade una insercion de enlace dentro de la misma transaccion).

**Los benchmarks son puertas de CI, no medidores de vanidad.** El mas revelador es el del recorrido del grafo: mide la latencia p50, p95 y p99 a profundidad 5 con un corpus fijo y **afirma que la variante con AGE debe ser al menos un 30 por ciento mas rapida en p95 que la variante con consultas CTE**, con el motivo escrito en el propio comentario: el unico motivo de arrastrar Apache AGE al substrato es la mejora de velocidad del recorrido, asi que si AGE no gana por un margen claro se quiere una senal en CI para poder **quitar la complejidad**. El benchmark de reconstruccion asincrona del indice fija el invariante de no bloquear las lecturas durante una reconstruccion de cien mil vectores (que en la version sincrona bloqueaba entre 3 y 10 segundos), con el p95 de busqueda por debajo de 35 ms durante la reconstruccion. Ambos benchmarks tienen una disciplina de omision declarada para cuando el entorno de CI no puede ejecutar la prueba completa.

## Las tres mejores ideas

1. **La atestation del agente es obligatoria por defecto en la escritura remota, y la superficie se declara.** La idea: una escritura que llega por HTTP sin atestation no se acepta de forma degradada, se rechaza con un codigo explicito; las superficies locales (MCP y CLI) se tratan como la via del operador y siguen siendo permisivas, con una variable de entorno que endurece el conjunto. Por que es buena: distingue el actor de confianza del actor remoto en lugar de aplicar la misma regla a todos y romper los casos legitimos (que es exactamente lo que paso en la entrega GA y que el README cuenta). Es la idea mas relevante del lote para MegaDaemon: protocol_acp/permisos.rs y gates.rs necesitan exactamente este matiz (quien actua: el daemon, el operador o un agente externo). Donde esta: la validacion de atestation en la ruta HTTP (con su codigo de error) y la logica de activacion por superficie.

2. **Un benchmark que existe para poder quitar la complejidad.** La idea: la puerta de CI del recorrido del grafo exige una mejora minima medida (al menos un 30 por ciento en p95), y el comentario deja escrito que si la dependencia no gana ese margen, la senal sirve para **eliminar la dependencia**, no para justificarla. Por que es buena: es la practica contraria a la de acumular tecnologia sin medir; convierte la complejidad en algo con fecha de revision. Para MegaDaemon, con 265 modulos y un stack de dependencias grande, el criterio es directamente aplicable: cada dependencia que aporta una garantia deberia tener una prueba que demuestre que la garantia sigue aportando, y que si deja de aportarla se pueda quitar. Donde esta: benches/age_vs_cte.rs (la asercion del umbral y la nota sobre la complejidad) y benches/hnsw_rebuild_async.rs (el invariante de lecturas no bloqueantes).

3. **El invariante de no bloquear las lecturas, medido durante la operacion que lo rompe.** La idea: en vez de medir el rendimiento en reposo, el benchmark lanza la reconstruccion del indice y, **mientras dura**, mide la latencia de busqueda (200 busquedas) y exige que el p95 se mantenga por debajo de 35 ms, frente a los 3 a 10 segundos de bloqueo de la version sincrona. Por que es buena: es la forma de proteger una garantia de concurrencia (el sistema responde mientras actualiza) con un numero, y ese numero puede ser el criterio de aceptacion de cualquier cambio de motor. Para MegaDaemon, que reindexa mientras el agente pregunta (rust-core/src/app_intel.rs y apk_inventory.rs), es exactamente el invariante que hay que proteger. Donde esta: benches/hnsw_rebuild_async.rs (el protocolo de la medicion durante la reconstruccion y el umbral).

## Qué podría tomar MegaDaemon

- La **atestation por superficie (operador frente a agente remoto)** es la idea de mayor valor para el gate de propiedad intelectual: el gate de rust-core/src/gates.rs deberia distinguir quien escribe (el propio daemon en su auto-mejora, el operador desde la Web UI, un agente externo via protocol_acp/) y aplicar reglas distintas. Un certificado de escritura con hash, como el de gptme (gptme/attestation.py), combinado con esta regla de superficie, cerraria el circulo.
- El **criterio de puerta con umbral minimo medido** es el modelo para las dependencias de MegaDaemon: si el motor de re (re_engine.rs, re_decompilers.rs) se apoya en un motor externo para una garantia concreta, deberia existir una prueba que mida esa garantia y un umbral escrito, de modo que la dependencia se pueda retirar si deja de aportar.
- El **invariante de no bloquear durante una operacion pesada** encaja con el reindexado del daemon: el daemon reindexa el movil mientras el agente consulta (app_intel.rs, apk_inventory.rs, sqlite_mitm.rs). La regla de que la p95 de consulta se mantenga por debajo de un numero mientras se reconstruye el indice es la que evita que el daemon se cuelgue en el movil.

- **Puerto directo:** `src/handlers/accept_provenance.rs` (`resolve_from_headers`) -> `rust-core/src/procedencia_acceso.rs`.
- **Puerto directo:** `src/cli/model_attest.rs` (`enroll_signable_bytes`) -> `rust-core/src/signing_vault.rs`.
- **Puerto directo:** `src/handlers/memories.rs` (`get_memory`) -> `rust-core/src/store_manager.rs`.
- **Puerto aplicado (2026-12-04)**: la pieza vive en `rust-core/src/procedencia_acceso.rs`, con 8 tests propios, en el commit 3d5076b. Va en un modulo propio y no en `credenciales.rs` porque ese modulo lo comparten varias piezas y no se edita a lo bruto.

## Riesgos


- **Licencia Apache-2.0**: permiso de copia claro; puerto directo, con la cabecera NOTICE y la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Escala de producto muy por encima de MegaDaemon**: multi-tenant, multi-region, ocho topologias de despliegue, PostgreSQL con AGE, un SDK, un cookbook y vectores de conformance. MegaDaemon es un daemon monousuario en un movil. Adoptar el alcance es un error; adoptar los patrones, no.
- **Complejidad real del modulo**: el indice HNSW, el grafo AGE, el aprendizaje automatico con Candle, la atestation con varios algoritmos y 86 migraciones son superficies que un daemon movil no puede pagar. El repo aporta ademas una leccion util: cuando la complejidad no se justifica, el propio benchmark da la senal para quitarla.
- **Riesgo de privacidad**: el sistema guarda de forma persistente lo que la IA aprende del usuario, con atestation y niveles de confianza. Es la misma materia prima que el motor de auto-mejora de MegaDaemon (agent_mejora.rs) va a producir, y por eso la regla de atestation por superficie es directamente relevante.
- **Madurez con senal fuerte**: 60 estrellas, push reciente, version v0.9.0 con una revision adversarial de cinco carriles documentada. Es el repositorio mas serio de la tanda en cuanto a proceso, y el mas dificil de copiar en su conjunto: el valor esta en tres ideas concretas, no en el producto.
