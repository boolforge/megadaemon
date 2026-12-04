# openai/chatgpt-retrieval-plugin

- URL: https://github.com/openai/chatgpt-retrieval-plugin
- License: MIT | Language: Python | Stars: 21288 | Last push: 2024-07-04
- Size: 122 files

## Que es
Backend de recuperación semántica standalone que permite a ChatGPT (Custom GPTs, function calling, Assistants API, y el ya deprecado modelo de plugins) consultar documentos personales u organizacionales en lenguaje natural. Se positioningó como la alternativa cuando quieres control granular del troceado, del modelo de embeddings y del tamaño de chunk, cosas que ChatGPT nativo no te deja tocar. El repo está **archivado**.

## Stack
Python + FastAPI (`server/main.py`, `local_server/main.py`), pydantic para los modelos (`models/models.py`, `models/api.py`), un `DataStore` abstracto con 16 backends vectoriales. Docker para los ejemplos. Tests de integración por proveedor bajo `tests/datastore/providers/`.

## Arquitectura
- `datastore/datastore.py` — la interfaz abstracta `DataStore` (upsert, query, delete) que todo backend implementa.
- `datastore/factory.py` — `get_datastore()`: lee la variable de entorno `DATASTORE` y devuelve la implementación correspondiente, con `match` de Python 3.10+ y carga perezosa (los imports de cada proveedor ocurren dentro del caso, no al importar el módulo).
- `datastore/providers/*_datastore.py` — 16 adaptadores: Chroma, LlamaIndex, Pinecone, Weaviate, Milvus, Zilliz, Redis, Azure CosmosDB, Qdrant, Azure AI Search, MongoDB Atlas, Postgres/pgvector, Supabase, Elasticsearch, AnalyticDB.
- `services/chunks.py` — troceado de documentos; `services/extract_metadata.py` — extracción de metadatos; `services/pii_detection.py` — detección de PII; `services/openai.py` — llamada a embeddings.
- `models/models.py` / `models/api.py` — `Document`, `Metadata`, y los modelos de request/response de la API.
- `.well-known/ai-plugin.json` — el manifiesto del plugin; `server/main.py` — endpoints `/upsert`, `/query`, `/delete`.
- `examples/` — configuraciones de autenticación (no-auth, oauth, service-http, user-http) y un ejemplo de "memory".

## Las tres mejores ideas
1. **Factory con carga perezosa de providers** (`datastore/factory.py`, `get_datastore()`). El env var decide el backend; el import del módulo concreto está *dentro* del caso del `match`, así que instalar un solo provider no arrastra el resto de dependencias. *Por qué es buena*: hace que "supportar 16 vector DBs" no signifique "instalar 16 SDKs". *Dónde*: `datastore/factory.py`.
2. **Interfaz mínima `DataStore` que abstrae la búsqueda** (`datastore/datastore.py`). Toda la lógica de chunking, embeddings y citación vive *arriba* del datastore; el backend sólo sabe insertar y buscar. *Por qué es buena*: permite auditar la política de recuperación en un solo sitio y cambiar de backend sin tocar el pipeline. *Dónde*: `datastore/datastore.py` (clase `DataStore`), implementado en cada `providers/*_datastore.py`.
3. **Detección de PII como servicio transversal** (`services/pii_detection.py`). Antes de indexar, se escanea el documento y se marca o redacta lo sensible. *Por qué es buena*: el RAG es el punto donde el dato privado se convierte en fuga; tratar la PII como paso de pipeline obligatorio y no como afterthought es lo correcto. *Dónde*: `services/pii_detection.py`, invocado desde el camino de upsert.

## Qué podría tomar MegaDaemon
- **Capa de conocimiento de MegaDaemon**: si el daemon mantiene memoria persistente, el patrón "una interfaz mínima `KnowledgeStore` + N backends detrás de una factory con carga perezosa" permite añadir DuckDB/LanceDB/SQLite-FTS5 sin tocar el motor. Punto de integración: `rust-core/src/` — el módulo de almacenamiento de memoria del daemon, más un `enum StoreBackend` con variants que se resuelven en runtime (equivalente Rust de la `match` de la factory).
- **PII como paso obligatorio**: antes de persistir cualquier artefacto de conversación o cualquier fichero leído por un agente al almacén, pasar por un detector de PII/redactor. Si MegaDaemon ya tiene un módulo de redacción en el camino de logs, extenderlo a la ruta de *ingesta de memoria* cierra un agujero real.
- **Carga perezosa de features**: aplicar la misma idea a los providers de modelos (Anthropic/OpenAI/Gemini/Ollama) que MegaDaemon ya tiene: registrar el backend en una tabla en vez de compilar condicionalmente, para que el binario del daemon no arrastre SDKs innecesarios.

## Riesgos
- **Licencia MIT**: sin restricciones reales de copia. Pero el principio del proyecto (documentar, no transcribir) sigue vigente: **no copiar el código** de `datastore/providers/` ni de `services/`. Se documentan las ideas (interfaz mínima, factory perezosa, PII-first).
- **El repo está archivado** y el API de plugins de ChatGPT está deprecado. La arquitectura (datastore abstracto + servicios) sigue viva; el punto de entrada (plugin manifest) no.
- **Riesgo de sobre-ingeniería**: 16 backends para un daemon es demasiado. La idea que seDQ debe extraerse es la *interfaz + factory*, no el catálogo.
- **Deuda de seguridad**: era un plugin abierto a internet con autenticación opcional; los ejemplos incluyen "no-auth". No copiar ese postura.
