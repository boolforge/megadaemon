# bayshores/godspeed

- URL: https://github.com/bayshores/godspeed
- License: AGPL-3.0 | Language: Rust | Stars: 30 | Last push: 2026-12-03
- Size: 2863 files (árbol HEAD; 1335 en crates/, 689 en src/, 374 en tests/, 275 en docs/)

## Que es
Aplicación de estudio que **no tiene modelo propio**: usa el agente que el usuario ya paga (Claude Code o Codex) como profesor, y guarda fuera del chat todo el estado del aprendizaje (lecciones, respuestas, confianza, grafo de conocimiento).
El problema que resuelve esta explícito en el README: al estudiar con Claude, cada chat nuevo olvidaba lo ya hecho; godspeed conserva ese contexto en un grafo y el agente ensena desde ahí.
Incluye espacios de estudio, ficheros (PDF, EPUB, código, grabaciones), plazos, rutas de aprendizaje, simulacros, chuletas, calculadora y un grafo de conocimiento visual con zoom.
Va dirigido a quién estudia con ayuda de una IA y quiere que la IA recuerde lo que ya sabe y lo que aun no.

## Stack
- **Rust** con un workspace grande (crates/ con 1335 ficheros, crates/agent/ para el pipeline de extracción) y **Tauri + React/Vite** en el shell de escritorio.
- Reescritura reciente desde Electron/Next.js a Rust + Tauri (v0.6.1): la tabla del README muestra el ahorro (Mac 202 MB a 49 MB, memoria del servidor en reposo de 71 MB a unos 10 MB), con las pantallas React intactas.
- Vendor: 113 ficheros en vendor/; integraciones en integrations/; hooks de git en .githooks/.
- Tests: tests/ con 374 ficheros, incluidos **golden tests** grabados desde la implementación Node original.
- Scripts de release y feeds en scripts/verify-release.ts.

## Arquitectura
- **Pipeline de extracción** (crates/agent/src/extraction/extraction.rs): es **el único escritor del grafo**. Cada tramo de una fuente (prosa de profesor aun no cubierta, o un fichero de notas troceado) se envia al extractor *con el grafo hasta ese momento y las ideas relacionadas en el prompt*; el extractor envia ideas nuevas, cadenas e ids de reaprendizaje en una sola llamada, y el merger (en gs_core) las añade a los libros.
- **Serialización por lock FIFO de servidor**: extracción y merge corren bajo un único lock FIFO, de modo que cada extractor ve todos los merges anteriores y **dos ejecuciones nunca acunan duplicados**. Los tramos de una fuente se ejecutan en orden, cada uno como su propio trabajo (fila de registro y registro de uso); un trabajo fallido deja su tramo para la siguiente ejecución sin perder los merges de los demas.
- **Contexto de extracción** (crates/agent/src/extraction/context.rs): define la vista que ve el modelo (solo la prosa dirigida al alumno, cada línea etiquetada con su id de mensaje) y el corte por presupuesto de tokens (caracteres entre 4, troceado voraz por línea, sin partir nunca una línea).
- **Deduplicacion sin modelo** (crates/agent/src/extraction/duplicate_check.rs): la busqueda local puntua cada proposicion nueva contra los hechos del grafo y una regla de gs_core marca las probables copias; **no se ejecuta ningún modelo** y, si la busqueda falla, el envío pasa (fail-open deliberado).
- **Hallazgos y contrato de envío** (crates/agent/src/extraction/findings.rs): los JSON Schema del tool de envío del extractor, las instrucciones y las "leyes" que el seam comprueba, más el levantamiento a la forma de hallazgos del merger.
- **Registro de trabajos** (crates/agent/src/extraction/extraction_runs.rs): fases (Waiting, Extracting, Merging, Grouping), origen (Chat, Notes, Topics), clave de aborto y estado por parte.
- **Libros (ledgers)** (crates/agent/src/extraction/ledgers.rs): puertos de almacenamiento del grafo (Nodes, Chains, checkpoints) con ambito opcional por espacio.
- **Golden tests** (crates/agent/src/extraction/golden_tests.rs): reproducen las salidas grabadas del servidor Node; todo lo que godspeed envia al agente, cada respuesta y cada fichero del grafo deben coincidir una vez normalizados los ids aleatorios y las marcas de tiempo.

## Las tres mejores ideas
1. **Golden tests que fijan el contrato exacto de un pipeline LLM, incluidos sus prompts.** golden_tests.rs compara contra tests/golden/extraction.json: la misma leccion y notas sinteticas, los mismos turnos guionados, y "todo lo que godspeed envia al agente, cada respuesta y cada fichero del grafo debe coincidir"; los ids aleatorios y las horas se normalizan antes de comparar, y la variable GS_RECORD_GOLDEN=1 regraba las salidas. *Por que es buena:* un pipeline agentico es no determinista y por eso casi nadie lo testea; aquí se congela el contrato observable (peticiones y efectos) y se puede refactorizar el interior sin miedo. *Donde esta:* crates/agent/src/extraction/golden_tests.rs y tests/golden/extraction.json.
2. **Un único escritor del grafo, serializado con un lock FIFO, y trabajos con granularidad de tramo.** Extracción y merge ocurren bajo un lock FIFO de servidor, así que cada extractor ve todos los merges previos y nunca se acunan duplicados; los tramos de una fuente se ejecutan en orden y cada uno es un trabajo independiente con su fila de registro y su registro de uso, de modo que un fallo aislado no invalida lo ya mergeado. *Por que es buena:* el grafo de conocimiento es un sistema de escritura concurrente con estado compartido; el patrón (un solo escritor, FIFO, unidades de trabajo reanudables) es la forma barata y correcta de evitar corrupción y duplicacion. *Donde esta:* crates/agent/src/extraction/extraction.rs y extraction_runs.rs.
3. **Deduplicacion de conocimiento sin modelo, con fail-open explícito.** duplicate_check.rs puntua cada proposicion nueva contra los hechos existentes con busqueda local y una regla de gs_core; no llama al modelo y, si la busqueda falla, el envío se deja pasar con un aviso en stderr. *Por que es buena:* evita gastar un modelo entero para detectar copias, que es lo caro y además es local, y la decisión de dejar pasar cuando falla la comprobación esta documentada como intencional. *Donde esta:* crates/agent/src/extraction/duplicate_check.rs.

Extras notables: la **cobertura se calcula sobre una vista determinista** (solo la prosa del alumno, etiquetada por id de mensaje, que es exactamente lo que hashean las huellas de cobertura); y el **gate de release** (scripts/verify-release.ts) es el ultimo job del workflow de release y falla salvo que el borrador del release contenga exactamente los doce assets esperados, con los nombres mantenidos en un fichero aparte para que un renombrado en cualquiera de los dos rompa el gate.

## Qué podría tomar MegaDaemon
- **rust-core/src/agent_mejora.rs (motor de auto-mejora)**: la idea del **golden test que congela prompts y efectos observables** es de las más potentes de todo el lote. Concreto: en agent_mejora.rs se podría guardar un golden.json con los prompts exactos que el motor envia al modelo y los ficheros que produce, y un test que falle si cambia cualquiera; no se exige determinismo del modelo, sino del contrato. Ganancia: permite refactorizar el motor de mejora sin miedo y detecta regresiones de prompt silenciosas.
- **rust-core/src/subagentes.rs + rust-core/src/delegate.rs**: el patrón de **un solo escritor, lock FIFO y unidades de trabajo reanudables** es directamente aplicable al motor de delegación de MegaDaemon, donde varios subagentes podrían escribir en el mismo grafo de resultados. Concreto: serializar las escrituras al grafo de la delegación con una cola FIFO y registrar cada trabajo como fila, como hace extraction_runs.rs.
- **rust-core/src/message_tree.rs + rust-core/src/agent_digest.rs**: la idea de la **vista determinista y etiquetada** (solo la prosa útil, con id por línea) encaja con el digest de agente: el digest debería hashear exactamente las líneas que el modelo ve, para que la huella de contenido sea reproducible.
- **rust-core/src/board.rs + rust-core/src/board_schema.rs**: el **checklist de duplicados sin modelo** es un gate barato previo a escribir en el board: antes de insertar un hallazgo, puntuarlo contra los existentes y marcar probable duplicado. Reduce el ruido del board sin coste de modelo.
- **rust-core/src/self_update.rs**: la idea del **gate final de release**, un job que verifica que el artefacto publicado contiene exactamente lo esperado, es un patrón aplicable al auto-actualizador de MegaDaemon.

- **Sin fichero LICENSE en la raiz**: no hay cesion de derechos, asi que **no hay permiso de copiar**; el puerto pratico es **reimplementar** la idea (200-400 lineas por idea) en rust-core/src/, citando la ruta upstream como referencia.

**Puerto directo:**

- `crates/agent/src/extraction/golden_tests.rs` (`golden`) -> `rust-core/src/agent_mejora.rs`.
- `crates/agent/src/extraction/extraction.rs` (`with_graph_lock`) -> `rust-core/src/subagentes.rs`.
- `crates/agent/src/extraction/duplicate_check.rs` (`duplicate_check`) -> `rust-core/src/message_tree.rs`.

## Riesgos
- **Licencia AGPL-3.0**: **puerto directo** a rust-core/src/ permitido; el fichero portado conserva la cabecera AGPL y su aviso, y el conjunto enlazado queda copyleft tambien por la red (hay que decirlo en la licencia del daemon).
- **Complejidad muy alta**: 2863 ficheros, 1335 en crates, 374 de tests; la curva de aprendizaje del pipeline de extracción es empinada y su valor depende de un dominio (estudio) que MegaDaemon no tiene.
- **Falsos positivos de los golden tests**: congelar salidas de un LLM puede generar ruido cuando el modelo cambia de versión; el propio repo normaliza ids y horas, lo que mitiga pero no elimina.
- **El grafo de conocimiento es dominio-específico**: la confianza declarada por el alumno, las cadenas de ideas y el reaprendizaje espaciado son conceptos de pedagogia; el patrón transferible es el de pipeline serializado, no el modelo de dominio.
- **Vendor y terceros**: vendor/ con 113 ficheros e integrations/ traen licencias externas que habria que auditar una por una.
