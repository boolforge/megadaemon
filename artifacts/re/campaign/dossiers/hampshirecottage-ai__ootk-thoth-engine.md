# hampshirecottage-ai/ootk-thoth-engine

- URL: https://github.com/hampshirecottage-ai/ootk-thoth-engine
- License: MIT | Language: Python | Stars: 1 | Last push: 2026-12-03T23:57:36Z
- Size: 408 files

## Que es
Motor de lecturas de tarot Thoth (Golden Dawn) que hace el trabajo determinista de la mesa y deja la interpretación al LLM. Calcula dignidades elementales, aspectos, correspondencias de Liber 777 y hasta el Opening of the Key, y escribe un único prompt reproducible (semilla repetible) para ChatGPT/Claude. Tiene CLI, web app y base de datos de lecturas.

## Stack
Python con `pyproject.toml` (paquete `src/ootk/`), plantilla web propia (`static/`, JS vanilla en `static/js/`), Postgres para las lecturas (`database/schema.sql`, `render.yaml` para el despliegue en Render), CLI en `src/ootk/cli.py` (`__main__.py`). Deploy con `deploy/start.sh`. Documentos AGENTS.md/CLAUDE.md y `research/` con experimentos.

## Arquitectura
- `src/ootk/shuffle.py`: barajado determinista por semilla; `src/ootk/spreads.py`: definición de los 12 órdenes (mazos, casas, signos, decanos) y sus coordenadas.
- `src/ootk/book_t.py`, `src/ootk/rules.py`, `src/ootk/decans.py`: las tablas canónicas (dignidades, correspondencias, decanos) como datos puros.
- `src/ootk/analysis.py`: capa de análisis (balance elemental, topología platónica, distribución hebrea) sobre las tablas.
- `src/ootk/report.py`: render del informe/prompt Markdown y de su export HTML; `src/ootk/atlas.py` y `src/ootk/visual.py`: las vistas 3D (Cubo del Espacio, sólidos).
- `src/ootk/routes/` (pages, readings, journal, admin, site): la web; `src/ootk/db.py`: persistencia.
- `src/ootk/journal.py`, `src/ootk/lockout.py`, `src/ootk/chance.py`: diario de lecturas y mecánicas de azar/seguridad.
- `research/ai_check.py` y amigos: experimentos para medir qué parte del prompt ayuda de verdad.

## Las tres mejores ideas
1. **Ablación por componentes del prompt.** En `src/ootk/report.py` la constante `COMPONENTS` enumera cada capa del prompt ("elements", "astrology", "hebrew", "tree", "courts", "numerology", "geometry"...) y `choose_components` deja excluir cualquiera de ellas; el README explica que la base de comparación es el prompt "cards only" (`research/ai_check.py`). Por qué es buena: convierte un prompt largo en un experimento controlado y permite *medir* qué capas aportan, en vez de acumular contexto por superstición. DÓNDE: `src/ootk/report.py` (constante `COMPONENTS`, función `choose_components`) y `research/ai_check.py`.
2. **Determinismo total por semilla.** `src/ootk/shuffle.py` + `src/ootk/spreads.py`: la misma semilla produce siempre el mismo reparto, y *cada operación re-baraja el mazo entero* manteniendo la orden original de la semilla en la primera. Por qué es buena: hace que cualquier regresión sea atribuible al código y no al azar, y permite reproducir un informe histórico byte a byte. DÓNDE: `src/ootk/shuffle.py`, `src/ootk/spreads.py` (`spread_segments`, `operation_number`).
3. **Afirmar la fuente de verdad de cada tabla y declarar el conflicto en la salida.** Los comentarios de `src/ootk/analysis.py` (`MAJOR_ELEMENTS`, `PLATONIC_SOLIDS`) y de `src/ootk/report.py` (`MAPPING_LABEL`, `MAPPING_NOTE`) fijan explícitamente qué tabla manda y por qué (p. ej. "Thoth / Crowley; el Emperador va en Tzaddi y la Estrella en Heh"), y el informe lo declara en la cabecera para que un LLM que conoce el árbol no lo lea como un error. Por qué es buena: en dominios con conflicto de convención, *declarar el conflicto en la salida* es lo que evita que el modelo "corrija" los datos. DÓNDE: `src/ootk/report.py` (`MAPPING_LABEL`, `MAPPING_NOTE`), `src/ootk/analysis.py`.

## Qué podría tomar MegaDaemon
- **Ablación de capas de prompt en el motor de auto-mejora**: `rust-core/src/agent_mejora.rs` y `rust-core/src/agent_digest.rs` podrían montar variantes del prompt de sistema (con/sin reglas de tool, con/sin contexto de memoria, con/sin digest) y puntuar cada variante con el mismo judge, eligiendo la que gana. Es la traducción directa del patrón `COMPONENTS`/`choose_components`.
- **Determinismo por semilla en el motor de delegación**: `rust-core/src/agent_motor.rs` y `rust-core/src/agent_loop.rs` podrían derivar una semilla determinista de (delegación, objetivo, iteración) para que un run sea reproducible y auditable; hoy, si la llamada al modelo tiene sampling, comparar dos versiones del motor es imposible.
- **Convención declarada en la salida**: en `rust-core/src/telemetria.rs` o en el informe que produce `agent_digest.rs`, emitir una cabecera que fije la convención usada (versiones de prompt, modelo efectivo, modo de gate) para que el LLM y el operador no interpreten mal los datos.
- **Tablas de referencia como datos puros versionados** (`src/ootk/book_t.py`, `rules.py`): el mismo enfoque sirve para el catálogo de herramientas de `tool_policy.rs` o el catálogo de modelos de `model_catalog.rs`.

- **Puerto directo:** `src/ootk/report.py` (`COMPONENTS / choose_components`) -> `rust-core/src/agent_mejora.rs`.
- **Puerto directo:** `src/ootk/analysis.py` (`analyze_elemental_balance / calculate_elemental_dignities`) -> `rust-core/src/agent_mejora.rs`.
- **Puerto directo:** `src/ootk/shuffle.py` (`operation_number`) -> `rust-core/src/agent_loop.rs`.
- **Puerto directo:** `src/ootk/report.py` (`MAPPING_LABEL / MAPPING_NOTE`) -> `rust-core/src/agent_digest.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Dominio ajeno**: la mitad del valor es el conocimiento esotérico (Liber 777, Book T), que no aporta a MegaDaemon; lo transferible es la *estructura* (datos puros / capa de análisis / render / experimentos).
- **Escala**: 1 star, ~1 MB de Python, un solo autor; no hay tests visibles ni CI en la lista de ficheros. Tratar como fuente de ideas, no como referencia de calidad de ingeniería.
- **Postgres obligatorio** para el diario: no es un componente a imitar, sólo uno a evitar si MegaDaemon quiere algo embebido.
