# bobmatnyc/trusty-tools

- URL: https://github.com/bobmatnyc/trusty-tools
- License: MIT | Language: Rust (workspace multi-crate) + Python | Stars: 24 | Last push: 2026-12-03
- Size: 14129 files (árbol HEAD; 11572 en crates/, 769 en docs/, 515 en scripts/, 502 en content/, 458 en python/)

## Que es
Workspace de Rust que consolida todo el ecosistema de herramientas "trusty-*": busqueda de código, memoria, análisis, orquestación, revisión e interfaces de operador, en un único workspace de Cargo.
El punto de entrada es el **Architect**: no se configura ninguna crate a mano, se instala el instalador (que monta el harness) y luego "tm architect" configura el resto porque sabe que hace cada crate.
El flagship es **trusty-mpm**: orquestación al estilo PM sobre sesiones de Claude Code, con gestion de sesiones multi-proyecto, reenvio de hooks, un servidor MCP expuesto a las sesiones, un dashboard TUI y un bot de Telegram.
Incluye **trusty-memory**, un motor de memoria a largo plazo con indice vectorial HNSW en Rust puro persistido en redb, embeddings con fastembed y una UI Svelte embebida.
Va dirigido a quién quiere un ecosistema unificado de agentes con memoria, orquestación y análisis, en lugar de un dozen de herramientas sueltas.

## Stack
- **Workspace de Cargo** con muchas crates; el inventario vivo de paquetes se obtiene de cargo metadata.
- **HNSW** (hnsw_rs) + **redb** + **fastembed** para el indice vectorial; SQLite y PostgreSQL en otros componentes.
- **Tauri** para la UI de memoria (Svelte).
- Python para la parte de exportacion, verificación de contenido y utilidades del Architect.
- Contenido versionado en content/ con manifesto y changelog propios; scripts en scripts/ como puertas de calidad.

## Arquitectura
- **trusty-mpm** (Meta-Harness Multi-Agent Orchestration): orquestación tipo PM de sesiones de Claude Code, delegando tareas de código a agentes especialistas como trusty-code (tcode); gestion de sesiones multi-proyecto con reenvio de hooks; servidor MCP expuesto a las sesiones de Claude Code; dashboard TUI (tm tui) y bot de Telegram (tm telegram pair).
- **trusty-memory**: indice HNSW persistido en redb con embeddings de fastembed, busqueda semantica sobre todas las memorias guardadas, y UI Svelte embebida.
- **El Architect** es el configurador: sabe que crate hace que y cambia los ajustes que le pidan. Los comandos son "recipes" (tm architect, tm start, tm launch, tm fleet init).
- **Puertas de contenido** (scripts/check_content.py): el versionado solo significa algo si se fuerzan tres hechos -- cada asset miembro declara su propia versión, content/manifest.toml lista esas versiones bajo una versión de bundle que nunca es menor que ninguna de ellas, y un cambio en un miembro aterriza bajo una versión de bundle que ninguna release previa de content/v* ha usado. El propio script lo dice: "Nothing checked any of that before this script." También valida que content/ solo contenga las carpetas permitidas, sin symlinks ni ficheros no regulares, y sin rutas fuera del patrón permitido.
- **Exportacion con lista blanca, reescritura y puerta de fuga** (scripts/architect_export.py): exporta con un manifiesto de allow-list, aplica una tabla opcional de reescritura (FROM, TAB, TO, literal y sensible a mayusculas, el FROM más largo primero) y después ejecuta la tabla compartida de patrones de fuga (scripts/architect_leak_patterns.txt) más un fichero deny obligatorio fuera del árbol sobre el contenido y la ruta de cada fichero preparado. Se rechazan las rutas de instancia (local/, owner/, records/, inbox/, docs/briefs/, .env*, .mcp.json), los scripts de setup de instancia, los symlinks y el "..", aunque esten listados. "Nothing is written unless the gate is clean; --dry-run writes nothing at all."
- **Manifiesto de procedencia** (scripts/architect_bundle_meta.py): escribe python/trusty-architect/provenance.json con {schema, prototype_commit, export_manifest, export_manifest_sha256, files}, donde files mapea cada par fuente/enviado a su sha256; además registra el sha256 de cada fixture de test.
- **Historial de bytes por fila sembrada**: un registro con una línea DEST<TAB>SHA256 por versión de bytes que "tm fleet init" ha enviado para cada fila semilla, de modo que una copia vieja sin editar (segura para refrescar) se distingue de una edición del propietario (que se conserva).
- **Filtro de tests de assets** (scripts/check_asset_test_filter.py): recorre los objetivos de lib, bin y test de cada crate desde sus raices de módulo, encuentra cada asset LEIDO en código de test y falla si una fila de la lista no lo cubre; además falla si una fila nombra un objetivo inexistente o si una fila seleccionada ningún test ("a renamed test must not pass vacuously").

## Las tres mejores ideas
1. **La versión del bundle nunca puede ser menor que la de ninguno de sus miembros, y un cambio exige un bundle nuevo.** El gate de contenido fuerza tres hechos a la vez (versión propia de cada asset, bundle que las lista y no baja, y cambio que aterriza bajo una versión de bundle sin usar). *Por que es buena:* es la forma de que "he actualizado el harness" signifique algo comprobable, en lugar de una carpeta de markdown que se actualiza a mano y se queda vieja. *Donde esta:* scripts/check_content.py (la validación del manifiesto y las reglas de [bundle]).
2. **Exportar solo lo permitido, reescrito, y con una puerta de fuga obligatoria sobre contenido Y ruta.** La exportacion pasa por allow-list, tabla de reescritura, tabla compartida de patrones de fuga y un deny file obligatorio fuera del árbol; los symlinks, el ".." y las rutas de instancia se rechazan aunque esten en la lista, y no se escribe nada si la puerta no queda limpia. *Por que es buena:* es un control de fuga de datos de nivel industrial aplicado a un caso que normalmente se resuelve a ojo. Y aplica igual a MegaDaemon, que exporta artefactos de RE y memoria a disco compartido. *Donde esta:* scripts/architect_export.py, scripts/architect_leak_patterns.txt y scripts/check_content.py.
3. **Un historial de bytes por fila sembrada, para distinguir "copia vieja sin tocar" de "edición del propietario".** El registro guarda una línea DEST-TAB-SHA256 por cada versión de bytes enviada, de modo que una actualizacion puede refrescar lo que nadie toco y preservar lo que el propietario edito. *Por que es buena:* el problema clasico de los sistemas que distribuyen ficheros de configuración a muchos repos: o pisas el trabajo del usuario, o no actualizas nada. Con el hash por versión, la decisión se toma sola. *Donde esta:* scripts/architect_bundle_meta.py (el subcomando history y el fichero seed_history.tsv) y scripts/architect_bundle_meta.py (provenance con export_manifest_sha256).

Extra: el filtro de tests de assets que **falla cuando una fila de la lista selecciona ningún test** evita que un test renombrado pase por vacuidad y deje de ejecutarse en silencio.

## Qué podría tomar MegaDaemon
- **rust-core/src/skills.rs + rust-core/src/agent_mejora.rs**: la idea del **versionado de bundle con regla de no-regresion** es directamente aplicable al contenido de MegaDaemon (skills, plantillas de prompts, playbooks de gates). Concreto: en skills.rs, un manifiesto por bundle con la versión de cada skill y la comprobación de que el bundle nunca baja; un cambio de skill exige versión de bundle nueva. Ganancia: el motor de auto-mejora puede publicar mejoras de prompt sin romper a los que ya dependian de la versión anterior.
- **rust-core/src/crypto_scan.rs + rust-core/src/secretos.rs**: la idea de la **puerta de fuga obligatoria sobre contenido y ruta antes de exportar** es la protección que MegaDaemon necesita en sus rutas de exportacion (RE, memoria, artefactos). Concreto: en crypto_scan.rs, aplicar el mismo filtro (patrones de fuga + deny de rutas de instancia + rechazo de symlinks y de "..") a cualquier escritura de un artefacto fuera del directorio de trabajo.
- **rust-core/src/repo_updates.rs + rust-core/src/self_update.rs**: la idea del **historial de bytes por elemento sembrado** es aplicable a la distribucion de ficheros de configuración de MegaDaemon a múltiples maquinas o repos: guardar el hash de lo que se instalo, refrescar lo intacto y preservar lo editado.
- **rust-core/src/hooks_bridge.rs + rust-core/src/gates.rs**: la idea del **filtro de tests que falla cuando una lista deja algo sin cubrir o cuando una fila no selecciona nada** es un meta-gate muy aplicable a los gates de MegaDaemon: un gate cuya lista de checks queda vacia debe fallar, no pasar en silencio.
- **rust-core/src/delegate.rs + rust-core/src/agent_adapters.rs**: la idea del **Architect que conoce cada módulo y configura el resto** es la misma que tiene MegaDaemon en ~catalogo_vivo.rs~ y ~capacidades.rs~: un único punto que conoce el mapa completo del sistema y puede reconfigurarlo.

**Puerto directo:**

- `scripts/check_content.py` (`frontmatter_versions`) -> `rust-core/src/skills.rs`.
- `scripts/architect_export.py` (`forbidden`) -> `rust-core/src/crypto_scan.rs`.
- `scripts/architect_bundle_meta.py` (`build_provenance`) -> `rust-core/src/repo_updates.rs`.

## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Escala extrema**: 14129 ficheros, con 11572 en crates y 769 en docs. Es un monorepo de una organización, no el tamaño de un proyecto: trasplantar ideas es viable, trasplantar el repo no.
- **Coste de las puertas de calidad**: el gate de contenido, el de assets y el de fuga son scripts que hay que mantener; si nadie los ejecuta en cada cambio, el sistema de versiones se vuelve decorativo (el propio README lo reconoce: "Nothing checked any of that before this script").
- **Heterogeneidad**: Rust y Python en el mismo repo, con un módulo "Architect" en Python que genera contenido para crates Rust. Es una división de trabajo útil pero con coste de empaquetado.
- **Acoplamiento a Claude Code**: el flagship orquesta sesiones de Claude Code mediante hooks, que es justo la parte que se rompe con cada actualizacion del cliente.
