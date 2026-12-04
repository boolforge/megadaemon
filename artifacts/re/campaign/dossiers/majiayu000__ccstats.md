# majiayu000/ccstats

- URL: https://github.com/majiayu000/ccstats
- License: MIT | Language: Rust | Stars: 14 | Last push: 2026-11-30
- Size: 314 files

## Que es

Una CLI local-first (y una app de escritorio) de analitica de tokens y coste para **29 fuentes de
datos** de agentes de programacion: un solo binario convierte los metadatos de uso que ya tienes
en informes de terminal y en JSON/CSV.
Dos reglas del producto que lo definen: "el coste desconocido **nunca** se imprime como `$0`"
y "las estimaciones se etiquetan". No hay cuenta de ccstats.

## Stack

- Rust, publicado en crates.io (`ccstats`); CI con badge; README en ingles y chino.
- Fuentes de datos heterogeneas: JSONL de sesiones de Claude Code, de Codex, de Cursor, de Grok
  y mas, mas feeds de cuota y de estado.
- Precio de referencia obtenido de una fuente publica
  (`src/pricing/provider.rs`: `LITELLM_PRICING_URL`, `FETCH_TIMEOUT`,
  `FETCH_RETRIES`, `RETRY_BACKOFF_MS`, `fetch_litellm_raw()`).
- Servidor MCP propio de **solo lectura** sobre stdio (`src/mcp_cmd.rs`).
- Salida en JSON, CSV y tabla (`src/output/quota.rs`: `output_quota_json()`,
  `output_quota_csv()`, `print_quota_table()`).

## Arquitectura

- **Configuracion** (`src/config.rs`, `15 KB`): `Config`, `ConfigError`,
  `ConfigSortOrder`, `ConfigColorMode`, `ConfigCostMode`. El modo de coste es
  un enum, no un booleano.
- **Cuotas** (`src/quota_cmd.rs`): `LoadedQuota`, `load_quota()`,
  `handle_quota()`.
- **Contrato de maquina opt-in** (`src/session_details.rs`): "contrato de maquina opt-in. El
  JSON plano de sesion se deja deliberadamente sin cambios"; `report()` y el submodulo
  `scope`.
- **Lectura de uso** (`src/source/dsh_usage.rs`): `Usage`, `usage_entry()`,
  `MAX_TOKEN_COUNT`, mas el directorio `src/source/` con una fuente por agente.
- **MCP de solo lectura** (`src/mcp_cmd.rs`, `15 KB`): `handle()`,
  `SUPPORTED_PROTOCOL_VERSIONS`, y los codigos de error JSON-RPC correctos
  (`PARSE_ERROR`, `INVALID_REQUEST`, `METHOD_NOT_FOUND`,
  `INVALID_PARAMS`), mas `INSTRUCTIONS`.
- Tests por area: `tests/config_cli_integration.rs`, `tests/cli_codex_quota.rs`,
  `tests/cli_session_details.rs` (`20 KB`), `tests/cli_budget_currency_statusline.rs`
  (`23 KB`), `tests/statusline_pricing_cache_integration.rs`.

## Las tres mejores ideas

1. **El coste desconocido no se disfraza de cero; y toda estimacion se etiqueta.**
   Es la regla del producto, escrita en el README: "el coste desconocido nunca se imprime como
   `$0`. Las estimaciones se etiquetan". Es decir, hay tres estados distintos (conocido,
   estimado, desconocido) y el cero no es un sinonimo de "no lo se".
   Por que es buena: en un informe de gasto, un cero falso es la peor opcion posible: parece un
   hecho y oculta un fallo de medicion. Ademas, distinguir estimado de medido permite comparar
   fuentes sin mentir. Es exactamente la disciplina de "cada cifra lleva su procedencia" que
   pide el motor de auto-mejora de MegaDaemon ("la nota es un hecho medido, no una opinion").
   Donde esta: el modelo de coste y su presentacion (`src/output/`, `src/config.rs` con
   `ConfigCostMode`).

2. **Un contrato de maquina RICO y opt-in que no rompe el contrato simple.**
   `src/session_details.rs` lo declara: "contrato de maquina opt-in. El JSON plano de
   sesion se deja deliberadamente sin cambios". Es decir: la salida por defecto sigue siendo
   simple y estable, y hay una segunda forma, mas rica, que se pide explicitamente.
   Por que es buena: permite enriquecer la salida sin romper a nadie: los scripts que dependen
   del formato plano siguen funcionando, y las herramientas nuevas pueden pedir el detalle.
   Es la forma correcta de evolucionar un contrato de CLI o MCP.
   Donde esta: `src/session_details.rs` (`report()`, submodulo `scope`).

3. **Un servidor MCP de solo lectura, con los codigos de error JSON-RPC correctos.**
   `src/mcp_cmd.rs` es "un servidor MCP de solo lectura sobre stdio", con
   `SUPPORTED_PROTOCOL_VERSIONS`, `INSTRUCTIONS` y un catalogo explicito de errores
   (`PARSE_ERROR`, `INVALID_REQUEST`, `METHOD_NOT_FOUND`,
   `INVALID_PARAMS`).
   Por que es buena: separar el servidor de lectura del de escritura no es un capricho: es lo
   que permite exponer datos de gasto a un cliente sin darle capacidad de mutar nada. Y
   distinguir los cuatro codigos de error JSON-RPC (en vez de devolver "error" para todo)
   permite al cliente saber si reintentar, si corregir la peticion o si rendirse.
   Donde esta: `src/mcp_cmd.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/delegate.rs`.**
  La idea de que el coste desconocido no se imprima como cero encaja con
  `estimate_cost_usd()` y con `price_provenance()`/`pricing_ledger()`: el
  motor ya distingue el origen del precio, pero el valor de salida deberia distinguir tambien
  "no lo se". Concreto: que el tipo del coste sea un enum (conocido / estimado / desconocido) en
  lugar de un `f64`, y que el desconocido se pinte como tal en el cockpit y en la traza.
  Ganancia: un panel de gasto que nunca miente.
- **Punto de integracion secundario: `rust-core/src/mcp_server.rs` y
  `rust-core/src/mcp_ext.rs`.**
  La idea del servidor MCP de solo lectura con codigos de error correctos. Concreto: separar las
  herramientas de consulta (presupuesto, cuota, catalogo de capacidades, estado de tareas) de las
  de mutacion, de modo que se puedan exponer a clientes de solo lectura (por ejemplo un panel o
  un agente externo) sin conceder poder de escritura. Ganancia: una superficie de lectura
  publicable.
- **Tercero: `rust-core/src/agent_core.rs`.**
  La idea del contrato simple que no se rompe y el contrato rico opt-in encaja con
  `execute(kind, payload) -> {ok, summary, detail}`: el resumen plano se mantiene
  estable y el detalle se pide explicitamente. Concreto: separar `summary` (estable, corto)
  de `detail` (rico, versionable) y versionar este ultimo.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `src/mcp_cmd.rs` (`handle, SUPPORTED_PROTOCOL_VERSIONS`) -> `rust-core/src/mcp_server.rs`
- `src/session_details.rs` (`report`) -> `rust-core/src/agent_core.rs`
- `src/pricing/provider.rs` (`fetch_litellm_raw`) -> `rust-core/src/delegate.rs`
- `src/output/quota.rs` (`output_quota_json, output_quota_csv`) -> `rust-core/src/agent_digest.rs`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Madurez:** 14 estrellas, 1 issue abierta, creado el 2026-02-02: es de los mas antiguos de la
  tanda y con uso real. Depende de 29 formatos de terceros que cambian, lo que implica un
  mantenimiento continuo (y explica el numero de issues bajo: el autor lo mantiene bien).
- **Riesgo de dependencia externa:** el catalogo de precios se trae de una URL publica, lo que
  introduce un dato externo en el calculo. La idea de "estimaciones etiquetadas" es justamente
  la que neutraliza ese riesgo; conviene conservarla al trasplantar.
- **Limites del analisis:** se leyeron el README (9 KB) y la superficie publica de 22 ficheros
  Rust de 314. No se leyeron las implementaciones ni la parte de las 29 fuentes de datos. El
  comportamiento exacto es NO VERIFICADO.
