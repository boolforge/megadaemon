# wandernb/omniterm

- URL: https://github.com/wandernb/omniterm
- License: GPL-3.0-or-later | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 774 files

Omni: una terminal macOS de una sola ventana, siempre viva, para agendar agentes interactivos de Claude Code y Codex. El daemon owns la agenda y los procesos de terminal; un dashboard nativo, un CLI scriptable omni y un servidor MCP por stdio se conectan al mismo planificador local.

## Que es

Omni es un planificador de sesiones de agente. Cada ejecucion es una sesion interactiva real de proveedor en su propia pestana; reiniciar la ventana no mata los terminales del daemon. Por encima hay un dashboard nativo, un CLI y un servidor MCP, de modo que el mismo planificador se puede consultar desde varias superficies.

## Stack

- Workspace Cargo en rust/ con crates omni-core, omni-platform y omni-ui-model, mas alacritty_terminal (terminal), gpui-kit (UI), rusqlite, jiff (fechas), libc, uuid, serde y serde_json. La ventana es GPUI nativa.
NaN
- El daemon se llama omnid y es el que posee la agenda y los procesos.
NaN
- El build descargable 0.14.1 usa todavia el motor basado en iTerm2; el codigo Rust actual ya usa GPUI y alacritty_terminal. El repo lo dice explicitamente, lo cual es una buena practica de honestidad de release.
- Sin licencia SPDX reconocible.

## Arquitectura

La separacion clave es entre el **daemon (omnid)**, que posee el estado y los procesos, y las **superficies** (ventana GPUI, dashboard, CLI omni, servidor MCP), que son clientes del planificador. Eso permite que la ventana se cierre y se reabra sin perder las sesiones.

helpers/ contiene la logica de negocio en Python, con nombres muy descriptivos:

- omni_accounts.py: normalizacion de nombres de cuenta, lectura atomica de JSON con permisos 600, y sobre todo **seleccion de cuenta por uso** (score, expire_windows con la ventana actual, select_account con cuenta actual, mapa de uso por nombre y cuentas preferidas), mas el formateo de porcentajes y de tiempo de reinicio, y la deteccion de shims.
- omni_blocks.py: lectura del final de la transcripcion con limite de bytes, extraccion de textos del asistente, deteccion de si el texto le pide algo a una persona (asks_person), deteccion de si la sesion ha avanzado (moved_on), y la extraccion de la meta declarada (stated_goal).
- omni_compact.py: motor de compactacion de la base SQLite con migraciones por lotes, checkpointing, empaquetado de vectores en int8, y funciones de verificacion y de conteo.
- omni_concepts.py: extraccion de conceptos (titulos, cuerpos, tags, workspaces), normalizacion de rutas, deteccion de hubs y de comunidades en un grafo de membresias.
- omni_codegraph.py: extraccion de un grafo de codigo por AST para Python y por patrones para otros lenguajes.
- omni_embeddings.py: embeddings locales con backend configurable, troceado de texto con solape y cache LRU.

## Las tres mejores ideas

1. **Seleccion de cuenta por estado de cuota, no por configuracion.** La idea: cuando hay varias cuentas, la cuenta que se usa se elige en funcion de su ventana de uso actual (score y expire_windows calculados sobre el ahora), con una preferencia por la cuenta actual y un conjunto de cuentas preferidas, y el sistema caduca la ventana (5 horas, semanal) en vez de suponerla. Por que es buena: la rotacion de cuentas deja de ser una tabla estatica y pasa a ser una politica que reacciona al estado real, con el detalle de que las ventanas caducadas se tratan como no informativas. Donde esta: helpers/omni_accounts.py (score, expire_windows, select_account, format_percent, format_reset).

2. **Compactacion de la base local con migracion por lotes, checkpoint y verificacion.** La idea: la base de transcripts local crece sin limite; el motor la compacta migrando por lotes (con progreso y parada opcional), empaquetando vectores en int8, guardando un checkpoint para poder retomar, y terminando con una verificacion y un conteo. Por que es buena: un daemon movil escribe mucho (registros, capturas, digests) y una compactacion con checkpoint es lo que evita que el almacenamiento se llene a mitad de una operacion. Donde esta: helpers/omni_compact.py (migrate, migrate_v3, compact, compact_sidecar, verify, counts, el checkpoint).

3. **Deteccion de si la sesion ha avanzado y de si pide intervencion humana.** La idea: en lugar de limitar el tiempo, el sistema lee el final de la transcripcion con tope de bytes, comprueba si el tamano ha cambiado (moved_on) y si el texto del asistente contiene una pregunta a una persona (asks_person); de ahi sale la meta declarada y si la sesion esta en bucle (looping_goal). Por que es buena: convierte una heuristica de tiempo en una heuristica semantica sobre el estado real del agente, que es lo que un planificador necesita para saber si debe reintentar, preguntar o esperar. Donde esta: helpers/omni_blocks.py (transcript_tail, assistant_texts, asks_person, moved_on, stated_goal, looping_goal).

## Qué podría tomar MegaDaemon

- La **compactacion con checkpoint** es la idea mas urgente para MegaDaemon: `rust-core/src/sqlite_mitm.rs`, `state_dir.rs` y `store_manager.rs` gestionan el estado del movil, y `rust-core/src/recordings.rs` escribe mucho. Un compactador por lotes con checkpoint y verificacion, siguiendo el esquema de la idea, evitaria que el movil se quede sin espacio. Encaja en `rust-core/src/store_manager.rs`.
- La **seleccion de cuenta por cuota con ventanas que caducan** es la version sana de la rotacion de cuentas: en vez de rotar a ciegas, se elige por estado real y se ignoran las ventanas vencidas. En MegaDaemon, `rust-core/src/quota_guard.rs` y `gasto_datos.rs` ya miden consumo; esta idea les daria una politica de seleccion, no solo un bloqueo.
- La **heuristica semantica sobre la transcripcion** (moved_on, asks_person) sugiere que `rust-core/src/agent_loop.rs` y `cola_mensajes.rs` podrian decidir si un turno esta vivo no por timeout sino por progreso observable en el log del agente (`logs`, `agent_digest.rs`).

- **Puerto directo:** `helpers/omni_accounts.py` (`select_account`) -> `rust-core/src/api_registry.rs`.
- **Puerto directo:** `helpers/omni_compact.py` (`compact`) -> `rust-core/src/compaction_epoch.rs`.
- **Puerto directo:** `helpers/omni_blocks.py` (`asks_person`) -> `rust-core/src/agent_loop.rs`.

## Riesgos


- **Licencia GPL-3.0**: el fichero se copia, pero el conjunto enlazado queda copyleft: hay que decirlo en la licencia del daemon.
- **Codigo Python en un producto Rust**: la logica de negocio mas interesante (la de helpers/) esta en Python, con lo que eso implica para un daemon Rust. La idea es portable, la implementacion no; y Adoptar Python en MegaDaemon seria un retroceso.
- **Heterogeneidad del repo**: mezcla un motor iTerm2 (el binario publicado), un motor Rust GPUI (el codigo actual) y una capa Python (forge/). Es una transicion sin cerrar; el propio README lo declara. Tomar ideas de un repo en transicion exige verificar que la idea sigue viva en el codigo actual.
- **Riesgo de cuentas y cuotas**: la rotacion por cuota vuelve a tocar credenciales de suscripcion, area en la que MegaDaemon tiene antecedentes de riesgo (Antigravity). La idea de la politica de seleccion es sana; la parte de credenciales hay que revisarla aparte.
- **Madurez y alcance**: 0 estrellas, push reciente, y un producto de escritorio macOS. Casi nada es portable a un daemon Android.
