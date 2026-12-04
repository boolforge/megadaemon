# codewhale-hq/Codewhale

- URL: https://github.com/codewhale-hq/Codewhale
- License: MIT | Language: Rust | Stars: 41213 | Last push: 2026-12-03
- Size: 4821 files

## Que es

Un agente de programacion en Rust, de codigo abierto, para terminal, web y escritorio: cualquier
modelo, flotas multi-agente, MCP y plugins, **aislamiento a nivel de sistema operativo** y
"recibos" verificables de sesion.
Es el repositorio con mas estrellas de esta tanda con diferencia, y el unico que se presenta como
producto completo (instalador propio, crates.io, npm, documentacion multiidioma, changelog,
TUI con Ratatui).
La promesa que mas interesa aqui: **recibos** de sesion verificables. Cada sesion deja un
comprobante de lo que se hizo.

## Stack

- Workspace Cargo con crates por responsabilidad: `crates/cli`, `crates/config`,
  `crates/engine`, `crates/command-contract`, entre otros.
- TUI con Ratatui; instalador con `curl ... install.sh | sh`; publicado en crates.io
  (`codewhale-cli`) y en npm (`codewhale`).
- Documentacion en `docs/` con i18n (13 idiomas, entre ellos espanol) y `CHANGELOG.md`.
- Codecov, OpenSSF Scorecard, CI con workflows.

## Arquitectura

- **Motor de presupuesto de ruta** (`crates/engine/src/route_budget.rs`, `64 KB`):
  `known_route_limits()`, `route_supports_output_token_limit()`,
  `effective_max_output_tokens_for_turn()`, `effective_max_output_tokens_for_turn_with_window()`,
  `route_context_window_tokens()`, `route_inline_char_budget()`,
  `route_output_limit_tokens()`, `route_input_limit_tokens()`,
  `effective_max_output_tokens()`, `review_visible_text_reserve_percent()`,
  `route_output_reservation()`, `route_admission_input_ceiling_with_window()`,
  `request_output_cap_for_input()`, `route_context_budget()`,
  `compaction_threshold_for_route_at_percent()`, `auto_compact_default_for_route()`,
  y el tipo `OutputCeilingSource` con `output_ceiling_source()`.
- **Unico planificador de ruta por turno** (`crates/engine/src/turn_route_plan.rs`):
  `TurnRoutePlanRequest`, `PlannedTurnRoute`, `TurnRoutingSource`,
  `plan_turn_route()`. El comentario del modulo lo dice sin rodeos: "The single shared
  turn-route planner (#1004)".
- **Configuracion por proveedor, con clave estable** (`crates/config/src/provider_config_keys.rs`):
  `ProviderConfigField`, `parse_provider_config_key()`,
  `parse_custom_provider_config_key()`, `is_builtin_provider_config_id()`,
  `builtin_provider_kind_for_config_id()`, `parse_model_context_window_key()`,
  `provider_config_key()`, `get_provider_config_value()`,
  `get_provider_config_display_value()`, `parse_context_window()`,
  `set_provider_config_value()`, `unset_provider_config_value()`,
  `insert_provider_config_values()`.
- **Parseo con recibo** (`crates/config/src/config_store.rs`):
  `ConfigStore`, `parse_config_toml_str()`, `parse_config_toml_with_receipt()`,
  `parse_config_toml_canonical()`, `toml_error_location()`,
  `config_toml_error_location()`, `tool_launcher_in_profiles()`,
  `reject_unmanaged_tool_launcher()`.
- **Contrato de comando** (`crates/command-contract/src/config_policy.rs`), con el principio
  escrito en el propio modulo: "Policy/status observations only. Hosts own persistence, runtime
  services and I/O." Es decir: el contrato solo observa; el anfitrion es dueno de persistencia,
  servicios e I/O.

## Las tres mejores ideas

1. **El techo de tokens no es un numero: es un numero CON SU ORIGEN, y el origen se consulta.**
   `crates/engine/src/route_budget.rs` no devuelve un entero pelado: define
   `OutputCeilingSource` y `output_ceiling_source()`, y sus funciones vienen en
   variantes "con ventana" (`effective_max_output_tokens_for_turn()` frente a
   `..._with_window()`, `route_context_budget_with_window()`,
   `compaction_threshold_for_route_at_percent_with_window()`). Ademas hay constantes que
   declaran la precedencia: `API_MAX_OUTPUT_TOKENS`, `MIN_REQUEST_OUTPUT_TOKENS`,
   `DEEPSEEK_MAX_EFFORT_MAX_OUTPUT_TOKENS`, `UNCATALOGUED_COMPAT_MAX_OUTPUT_TOKENS`,
   `ANTHROPIC_UNKNOWN_MAX_OUTPUT_TOKENS`, `CODEX_OAUTH_MAX_OUTPUT_TOKENS`.
   Por que es buena: cuando un turno sale truncado, la pregunta es "por que?" y con la
   procedencia se responde sin adivinar: estaba limitado por la ventana del modelo, por el
   catalogo del proveedor, por un valor por defecto o por la sesion OAuth. Ademas el techo se
   combina con la reserva de lo que ya se ve en pantalla (`review_visible_text_reserve_percent()`)
   y con el umbral de compactacion, de modo que el presupuesto de salida se calcula **descontando
   lo que ya se ha gastado**, no desde cero.
   Donde esta: `crates/engine/src/route_budget.rs`.

2. **Un UNICO planificador de ruta por turno, consultado por todos.**
   `crates/engine/src/turn_route_plan.rs` centraliza la decision en
   `plan_turn_route()`, con `TurnRoutePlanRequest`, `PlannedTurnRoute` y
   `TurnRoutingSource` (la fuente de la decision, otro enum de procedencia).
   Por que es buena: en un agente con motor, gateway, TUI, subagentes y plugins, cada uno
   necesita saber modelo, presupuesto y ruta. Si cada uno decide, se contradicen. El numero de
   issue que aparece en el comentario ("#1004") sugiere que **centralizarlo fue una correccion
   aprendida a golpes**, que es exactamente el tipo de deuda que conviene documentar.
   Donde esta: `crates/engine/src/turn_route_plan.rs`.

3. **El contrato de comando OBSERVA; el anfitrion es dueno de la persistencia y del I/O.**
   `crates/command-contract/src/config_policy.rs` enuncia el principio en su primera linea:
   "Policy/status observations only. Hosts own persistence, runtime services and I/O." Y la
   configuracion se manipula con claves estables y funciones explicitas
   (`parse_provider_config_key()`, `set_provider_config_value()`,
   `unset_provider_config_value()`, `insert_provider_config_values()`), y el parseo
   devuelve un **recibo** con la ubicacion del error (`parse_config_toml_with_receipt()`,
   `toml_error_location()`, `config_toml_error_location()`).
   Por que es buena: separa la regla de su ejecucion, y permite que el mismo contrato lo usen
   la TUI, la CLI, el servidor web y los plugins sin que ninguno se lleve la persistencia. Y el
   recibo de parseo convierte "configuracion invalida" en "configuracion invalida **en la linea
   42**".
   Donde esta: `crates/command-contract/src/config_policy.rs`,
   `crates/config/src/config_store.rs`, `crates/config/src/provider_config_keys.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/llm_gateway.rs` y `rust-core/src/delegate.rs`.**
  La idea del techo con procedencia encaja exactamente con lo que ya hace
  `delegate.rs` (`price_provenance()`, `pricing_ledger()`, `pricing_stale()`,
  `estimate_cost_usd()`, `effective`). Lo que se puede sumar es el **origen del
  limite de tokens**: hoy `estimate_task_tokens()` estima, pero el tope final que se pide
  al proveedor no lleva etiqueta. Concreto: un enum `TokenCeilingSource` (ventana del
  modelo, max del proveedor, ajuste por tarea, techo de la cuenta) devuelto junto al numero, que
  se adjunte a la traza (`anotar_traza()`, `chat_completions_con_traza()`).
  Ganancia: un turno truncado deja de ser un misterio.
- **Punto de integracion secundario: `rust-core/src/agent_core.rs` + `rust-core/src/llm_gateway.rs`.**
  El planificador unico: hoy el motor elige ruta y el gateway la ejecuta, y cada uno tiene su
  opinion sobre el modelo. Concreto: un `plan_turn_route()` en
  `rust-core/src/agent_core.rs` que devuelva la ruta planeada (modelo, presupuesto,
  proveedor, motivo) y que el gateway la ejecute sin volver a decidir. Ganancia: una sola
  verdad sobre el turno.
- **Tercero: `rust-core/src/agent_core.rs` y el contrato de `execute()`.**
  La regla "el contrato observa, el anfitrion persist e I/O" es lo que hace que
  `execute(kind, payload) -> {ok, summary, detail}` sea reutilizable: el dispatcher no
  deberia escribir en disco ni hacer I/O, deberia devolver la observacion y dejar que el
  anfitrion (el daemon, el cockpit, el MCP) la persistan. Y el "recibo" con ubicacion del
  error se podria aplicar al parseo de payloads (`llm_gateway.rs:181 parse_messages()`) y
  al catalogo de capacidades (`capability.rs`).
- **Tambien: "session receipts" verificables.** El README lo ofrece como rasgo distintivo.
  MegaDaemon tiene ya el journal del planificador (`task_scheduler.rs`) y la nota de
  aprendizaje (`agent_mejora.rs`): unirlas en un unico recibo por sesion (que se hizo,
  con que resultado, a que coste, con que reglas de presupuesto aplicadas) seria el equivalente
  exacto de la promesa del producto.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `crates/engine/src/route_budget.rs` (`OutputCeilingSource, output_ceiling_source, effective_max_output_tokens_for_route`) -> `rust-core/src/delegate.rs`
- `crates/engine/src/turn_route_plan.rs` (`plan_turn_route, PlannedTurnRoute`) -> `rust-core/src/agent_core.rs`
- `crates/config/src/config_store.rs` (`parse_config_toml_with_receipt, config_toml_error_location`) -> `rust-core/src/capability.rs`
- `crates/config/src/provider_config_keys.rs` (`ProviderConfigField, set_provider_config_value`) -> `rust-core/src/provider_catalog.rs`



**Puerto aplicado (tanda 5):** la idea ya vive en el daemon: modulo nuevo `rust-core/src/techo_salida.rs` (no se edita a bruto `rust-core/src/delegate.rs`, que es compartido), con 6 tests en el crate aislado (al mutar el codigo cae el test) y el `pub mod` en el commit 182d837.

**Puerto aplicado (tanda 5, ola 3):** la idea ya vive en el daemon: modulo nuevo `rust-core/src/origen_ruta.rs` (no se edita a bruto `rust-core/src/agent_core.rs`, que es compartido), con 4 tests en el crate aislado (al mutar el codigo cae el test) y el `pub mod` en el commit a7e3efe.

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Portabilidad del codigo:** puerto directo a `rust-core/src/delegate.rs`, `rust-core/src/agent_core.rs`, `rust-core/src/capability.rs`, `rust-core/src/provider_catalog.rs`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Madurez (a favor):** 41213 estrellas, creado el 2026-01-19, documentacion en 13 idiomas,
  codecov, scorecard, crates.io y npm. Es el unico de la tanda con masa critica. Aun asi, el ritmo
  de cambio (rama `main`, changelog activo, `#1004` referenciado en un comentario)
  implica APIs que se mueven.
- **Riesgo de complejidad:** `route_budget.rs` son 64 KB y `provider.rs` de kaeso son
  257 KB: la tendencia del ecosistema es hacia modulos gigantes. La idea (procedencia, planificador
  unico) es buena; la forma (un fichero de 257 KB) no hay que copiarla.
- **Limites del analisis:** se leyeron el README (11 KB) y la superficie publica de 22 ficheros
  Rust de 4821. No se leyeron las implementaciones de `route_budget.rs` ni de
  `turn_route_plan.rs`, ni los ficheros de i18n. La estructura de las APIs es verificada; su
  semántica exacta (que valores toma `OutputCeilingSource`, cuando se aplica cada uno) es
  NO VERIFICADA.
