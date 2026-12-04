# SourceShift/rahyab

- URL: https://github.com/SourceShift/rahyab
- License: MIT/Apache-2.0 (dual) | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 163 files

## Que es

"rahyab" (persa: "guia") es un **atlas de funcionalidad y planificador de proximos pasos** para
aplicaciones web, construido a partir de tu codigo y de tus especificaciones.
Tres piezas: (1) un indice determinista de cada pagina, seccion y accion que tu frontend publica
(tree-sitter sobre TSX: rutas, puertas de navegacion, `data-testid`, llamadas `fetch`)
reconciliado con los recorridos que describen tus specs en Markdown; (2) una evaluacion de
predicados de completitud por nodo para hallar la **frontera** de cada usuario (lo desbloqueado y
no hecho); (3) un pathfinder de la frontera a la meta del recorrido que ordena candidatos por
valor esperado.
Para agentes: emite un kickoff de implementacion por hueco (`planned`, `contradicts`,
`broken`, `undocumented`) y se distribuye como plugin de Claude Code.

## Stack

- Rust, un solo binario;.store SQLite; cache por hash de contenido.
- Workspace Cargo: `crates/core`, `crates/extract-ts`, `crates/docs-md`,
  `crates/cli`, `crates/plugin-api`.
- Analisis estatico con tree-sitter sobre TS/TSX.
- **Todo es plugin** (extractores, parsers de docs, proveedores LLM, reconciliadores, fuentes de
  estado, scorers, renderers, verificadores, integraciones): built-in o externo sobre JSON-RPC
  en cualquier lenguaje.
- Budget en dolares estricto en cada pasada de LLM; el LLM solo ve rebanadas pequenas y
  responde si/no.

## Arquitectura

- **Extractor de codigo** (`crates/extract-ts/src/routes.rs` con `RouteFact`,
  `read_route()`, `attribute_value()`, `attribute_node()`; y
  `crates/extract-ts/src/config.rs` con `ProjectCfg`, `NavCfg`, `TestidCfg`).
- **Parser de specs** (`crates/docs-md/src/config.rs` con `JourneyMarker`,
  `DocsCfg`).
- **Almacen del grafo de producto** (`crates/core/src/store.rs`, `82 KB`:
  `Store` con `SCHEMA`) y configuracion del proyecto (`crates/core/src/config.rs`:
  `Config`, `ProjectConfig`, `Router`, `NavConfig`, `TestidConfig`,
  `DocsConfig`, `JourneyMarker`, `IndexConfig`, `ExternalPluginConfig`,
  `DEFAULT_TIMEOUT_MS`, `DEFAULT_MAX_PAYLOAD_BYTES`).
- **CLI por comando, cada uno su informe** (`crates/cli/src/~/BT~): `index.rs`
  (`IndexReport`), `docs.rs` (`DocsReport`, `Duplicate`,
  `ChangedSection`), `gaps.rs` (`GAPS_FOUND`), `export.rs`
  (`renderer_of()`), `check.rs`, `schemas.rs` (`export()`), `init.rs`,
  `plugin_toml.rs`, `cli.rs` (`Cli`, `Command`, `PluginsCommand`).
- **Contrato de plugins** (`crates/plugin-api/`) con test de ida y vuelta del vector de
  estado (`crates/plugin-api/tests/state_vector_round_trip.rs`).

## Las tres mejores ideas

1. **El LLM solo responde si/no, y solo ve rebanadas; el calculo es codigo puro y determinista.**
   El README lo formula: "el LLM solo ve rebanadas pequenas y responde preguntas de si/no";
   el pathfinding y la ordenacion por valor esperado ocurren con "cero LLM en el momento de la
   peticion"; y cada pasada de LLM tiene un **presupuesto en dolares estricto**.
   Por que es buena: reparte el trabajo donde cada herramienta es buena. El LLM es caro,
   lento y no determinista: se usa para el juicio ("¿esto contradice la spec?"), no para el
   calculo ("¿que nodos quedan?"). El calculo se hace con codigo, y por tanto es repetible,
   auditable y gratis. Y el presupuesto por pasada evita la sorpresa de coste.
   Donde esta: la arquitectura de extractores y reconciliadores (`crates/extract-ts/`,
   `crates/docs-md/`, `crates/core/src/store.rs`) y los limites de
   `crates/core/src/config.rs` (`DEFAULT_TIMEOUT_MS`, `DEFAULT_MAX_PAYLOAD_BYTES`).

2. **Cada milestone tiene una lista de GATES contados, y el estado se publica como "10/10 gates".**
   El README lleva una tabla de estado donde cada hito se cierra con el recuento de sus gates
   ("M0 ... done - 10/10 gates", "M1 ... done - 12/12 gates", "M2 ... done - 10/10 gates").
   Por que es buena: convierte el avance en un hecho verificable y no en una sensacion. Y hace
   que el criterio de "hecho" sea explicito y publicado: si el gate falla, el hito no esta, y se sabe
   exactamente cual. Es la misma disciplina de "un gate que siempre pasa es un gate roto" que ya
   sostiene el motor de gates de MegaDaemon, pero aplicada al **progreso** y no solo al codigo.
   Donde esta: la tabla de hitos del README y, en codigo, la capa de verificacion de
   `crates/cli/src/check.rs`.

3. **Todo lo que el producto hace es un plugin, con un contrato verificado por un round-trip del
   vector de estado.**
   Los extractores, parsers de docs, proveedores LLM, reconciliadores, fuentes de estado,
   scorers, renderers, verificadores e integraciones son todos plugins, built-in o externos
   sobre JSON-RPC **en cualquier lenguaje**. El contrato se verifica con
   `crates/plugin-api/tests/state_vector_round_trip.rs`, un test de **ida y vuelta** del
   vector de estado.
   Por que es buena: dos efectos. Uno: el nucleo no crece, todo lo especifico se mueve a un
   plugin. Dos, mas importante: el round-trip del vector de estado demuestra que el estado que
   entra en un plugin y el que sale son equivalentes, lo que es la unica garantia que hace
   aceptable un protocolo de plugins. Sin ese test, un plugin externo puede corromper el estado
   silenciosamente.
   Donde esta: `crates/plugin-api/` y su test `tests/state_vector_round_trip.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/agent_core.rs`.**
  La division "juicio con LLM / calculo con codigo" es exactamente la queMegaDaemon ya insinua
  con `heuristic_plan()` frente a `llm_plan()` en `agent_core.rs`, pero sin
  regla explicita. Concreto: declarar en cada `kind` que parte es judgement (LLM) y que
  parte es determinista, y hacer que el camino determinista sea el **por defecto** y el LLM solo
  se use cuando la duda lo justifique (y con presupuesto). Ganancia: menos llamadas, mas
  reproducibilidad y una factura predecible.
- **Punto de integracion secundario: `crates/gates` y `rust-core/src/gates.rs`.**
  El patron de "hito con N gates contados" se puede aplicar al **backlog de MegaDaemon**: cada
  capacidad del catalogo (`rust-core/src/capability.rs`) podria declarar sus gates, y
  `self_test()` (que ya devuelve `{ok, gates, count}`) daria el recuento. Eso da
  una foto honesta de lo que esta terminado: "38/41 capacidades con sus gates en verde".
  Ganancia: progreso verificable en lugar de estimaciones.
- **Tercero: `rust-core/src/capability.rs` + `crates/hooks-payload` / `crates/injector-payload`.**
  La idea de "todo es plugin sobre un contrato con round-trip" es el camino natural para que
  MegaDaemon acepte modulos externos (el proyecto ya tiene crates de payload). Concreto: definir
  el contrato de una capacidad (que entradas, que salida, que estado toca) y verificar con un
  test de ida y vuelta del vector de estado, igual que hace rahyab con sus plugins JSON-RPC.
  Ganancia: los plugins deja de ser un contrato de palabra y pasa a ser un contrato probado.
- **Tambien: presupuesto por pasada de LLM.** Ya existe en MegaDaemon el estimador
  (`delegate.rs:519 estimate_cost_usd()`), pero la idea es aplicarla **a cada llamada**,
  con un tope duro: si la pasada se pasa del presupuesto, se recorta o se cancela. Es el mismo
  guardarrail que kaeso implementa en su gateway.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `crates/extract-ts/src/routes.rs` (`RouteFact, read_route`) -> `rust-core/src/apk_inventory.rs`
- `crates/cli/src/gaps.rs` (`run, GAPS_FOUND`) -> `rust-core/src/agent_mejora.rs`
- `crates/plugin-api/tests/state_vector_round_trip.rs` (`state_vector_round_trip, traits_are_dyn_compatible, assert_object_safe`) -> `crates/gates`
- `crates/core/src/config.rs` (`DEFAULT_TIMEOUT_MS, DEFAULT_MAX_PAYLOAD_BYTES`) -> `rust-core/src/capability.rs`

## Riesgos

- **Licencia dual MIT/Apache-2.0** (ficheros `LICENSE-MIT` y `LICENSE-APACHE` leidos). Veredicto de puerto: permiso de copia claro; se porta a `rust-core/src/` bajo una de las dos (Apache-2.0, por su aviso de patente) y la atribucion se anota en el aviso de licencias del daemon.
- **Portabilidad del codigo:** puerto directo a `rust-core/src/apk_inventory.rs`, `rust-core/src/agent_mejora.rs`, `crates/gates`, `rust-core/src/capability.rs`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Madurez: pre-0.1.** El README lo dice sin rodeos: "Pre-0.1, en active development. Nothing is
  released yet; expect breaking changes until 0.1." 0 estrellas, creado el 2026-12-02, es decir
  **ayer**. Los gates por hito son una promesa de proceso, no una costumbre todavia.
- **Riesgo de las dependencias de analisis estatico:** tree-sitter sobre TSX es un stack pesado
  (gramaticas, WASM o binarios nativos). En un daemon Android eso tiene un coste de tamano y de
  mantenimiento que no aplica a este caso de uso.
- **Limites del analisis:** se leyeron el README completo (4.4 KB) y la superficie publica de 22
  ficheros Rust de 163. No se leyeron las implementaciones de `crates/core/src/store.rs`
  (`82 KB`) ni los extractores. Los nombres y las firmas son verificados; el algoritmo de
  pathfinding y de valor esperado es NO VERIFICADO en detalle.
