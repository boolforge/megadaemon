# ayushjainr/pikamux

- URL: https://github.com/ayushjainr/pikamux
- License: MIT | Language: Rust | Stars: 3 | Last push: 2026-12-03
- Size: 354 files

## Que es

Pika (pikamux) es un **tablero unico para varios agentes de programacion**: Codex, Claude Code,
OpenCode y Muse Code. Junta sus conversaciones en una UI de terminal, distingue lo que te pide
atencion de lo que esta en curso y lo que ya termino, permite volver a una conversacion por
nombre en su interfaz original, y deja que un agente **consulte la experiencia de otro proyecto**
en una conversacion lateral **sin alterar el contexto principal** de ninguno de los dos.
Funciona sobre tmux; hay cliente de Windows para abrir agentes que corren en un host Mac o Linux.

## Stack

- Rust; instaladores `install.sh` y `install.ps1` que **preguntan antes** de tocar la
  shell o la configuracion de los agentes y **hacen copia de seguridad** de lo existente.
- Depende de tmux y de al menos una CLI de agente ya instalada y autenticada.
- SQLite para el estado y la contabilidad de uso (con `deadline` y `busy_timeout`
  declarados).
- TUI de terminal; cliente Windows que se conecta a los hosts remotos.

## Arquitectura

- **Adaptador del asistente principal** (`src/assistant_provider.rs`, `34 KB`):
  "un adaptador estrecho del app-server de Codex, con el transporte inyectado, para el
  asistente principal"; `trait RpcTransport`, `ProviderConfig`, `SandboxPolicy`,
  `ProviderError`, `Usage`, `ServerEvent`, `CompactionEvent`,
  `AssistantState`, `TurnResult`, `MainAssistant`, `MAX_PROMPT_BYTES`,
  `MAX_RESPONSE_BYTES`, `ASSISTANT_PERMISSION_PROFILE`, `DEFAULT_MODEL`,
  `DEFAULT_EFFORT`.
- **Trabajador desechable de consulta** (`src/assistant_investigation_provider.rs`):
  "adaptador de trabajador de Codex en produccion, desechable. La construccion es explicita";
  `CodexWorkerFactory`, `CodexWorker`, con sus `cancellation_tests`.
- **Descubrimiento de proveedores** (`src/providers.rs`, `104 KB`): `Providers`,
  `ProviderSourceState`, y un batallón de topes: `MAX_PROVIDER_METADATA_BYTES`,
  `MAX_CODEX_INDEX_RECORDS`, `MAX_CODEX_RECONCILE_NAMED`,
  `MAX_CLAUDE_DISCOVERY_FILES`, `MAX_CLAUDE_TRANSCRIPT_FILES`,
  `MAX_CLAUDE_TRANSCRIPT_ENTRIES`, `MAX_CLAUDE_PROJECT_ENTRIES`,
  `MAX_CLAUDE_TITLE_TOTAL_BYTES`, `MAX_CLAUDE_TITLE_CURSOR_HOMES`,
  `PROVIDER_SQLITE_DEADLINE`, `PROVIDER_SQLITE_BUSY_TIMEOUT`, y los cursores
  `CLAUDE_TITLE_CURSORS` / `CLAUDE_ADMISSION_CURSORS`.
- **Contabilidad** (`src/usage.rs`, `32 KB`): "contabilidad de proveedor extraida
  solo de metadatos estructurados y duraderos"; `PRICING_AS_OF`, `CostBasis`,
  `UsageMetrics`, `UsageReport`, `UsageRefreshCursor`, `refresh_one_due()`,
  `refresh_one_due_bounded()`, `usage_for_session()`, `MAX_USAGE_SCAN_PER_TICK`.
- **Cuota** (`src/claude_quota.rs`): "el feed documentado de status-line de Claude; persistir
  solo la cuota, nunca el payload de entrada"; `configure()`, `capture()`, `read()`,
  `run()`, `DISPLAY_MAX_AGE_SECONDS`.
- **Configuracion** (`src/config.rs`) y **contratos de prueba**
  (`tests/usage_contract.rs`, `tests/provider_discovery_contract.rs` de 43 KB,
  `tests/assistant_provider_probe.rs`, "sondas de compatibilidad opcionales, sin login ni
  turno de modelo").

## Las tres mejores ideas

1. **La consulta lateral usa un TRABAJADOR DESECHABLE, construido de forma explicita, y el
   contexto principal no se toca.**
   `src/assistant_investigation_provider.rs` es un "adaptador de trabajador de Codex en
   produccion, desechable": `CodexWorkerFactory` lo construye, `CodexWorker` lo usa y
   se descarta. La idea es que cuando el agente A necesita la experiencia del agente B, no le
   inyecta el historial de B en su propio contexto (lo que lo contaminaria y encasquetaria
   tokens): abre una conversacion aparte, con un trabajador desechable, y se queda con la
   **respuesta**, no con la sesion.
   Por que es buena: mantiene la frontera de contexto limpia, y como el trabajador es desechable,
   un fallo o una contaminacion no se propaga. Es la diferencia entre "delegar" y "contaminar".
   La construccion explicita (`CodexWorkerFactory`) ademas hace que el recurso (un proceso,
   una sesion, unos tokens) se vea en el punto de creacion.
   Donde esta: `src/assistant_investigation_provider.rs` (`CodexWorkerFactory`,
   `CodexWorker`, `cancellation_tests`) y el contrato de transporte en
   `src/assistant_provider.rs` (`trait RpcTransport`).

2. **La contabilidad sale solo de metadatos estructurados y duraderos, con la BASE DE CALCULO
   declarada.**
   `src/usage.rs` se describe como "contabilidad de proveedor extraida solo de metadatos
   estructurados y duraderos" y define `CostBasis` (la base de calculo) y
   `PRICING_AS_OF` (la fecha del catalogo de precios). El refresco es incremental y
   acotado: `refresh_one_due_bounded()` y `MAX_USAGE_SCAN_PER_TICK`, con
   `UsageRefreshCursor` para no recorrerlo todo.
   Por que es buena: hace que el gasto sea **reproducible**: cualquier cifra se puede volver a
   calcular y saber con que precios y desde cuando. Y separar "el precio" de "la fecha del
   precio" evita el error clasico de reetiquetar el gasto pasado con el precio de hoy.
   Donde esta: `src/usage.rs` (`CostBasis`, `PRICING_AS_OF`,
   `refresh_one_due_bounded()`, `MAX_USAGE_SCAN_PER_TICK`, `UsageRefreshCursor`).

3. **Persistir solo el dato que interesa, NUNCA el payload de entrada, y marcar la edad del dato.**
   `src/claude_quota.rs` lo dice literalmente: "persistir solo la cuota, nunca el payload de
   entrada", con `DISPLAY_MAX_AGE_SECONDS` para que un dato viejo se muestre como viejo.
   Por que es buena: el payload de entrada es lo unico del sistema que puede contener secretos
   del usuario (prompts, codigo, tokens). No persistirlo reduce el radio de una filtracion a
   cero en ese componente, y la edad maxima convertida en un limite declarado evita que un dato
   caducado se presente como actual.
   Donde esta: `src/claude_quota.rs` (`CACHE`, `MAX_INPUT`,
   `DISPLAY_MAX_AGE_SECONDS`, `configure()`, `capture()`) y la disciplina de
   topes de `src/providers.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/delegate.rs`.**
  La idea del trabajador desechable es exactamente lo que le falta a
  `DelegateEngine`: hoy una tarea delegada se resuelve en el mismo contexto que la
  llamante. Concreto: al delegar una subtarea que requiere exploracion (leer ficheros, buscar),
  el motor podria abrir un "trabajador" aislado con su propio presupuesto y su propio contexto,
  devolver solo el resultado y descartar el trabajador. Ganancia: el contexto principal no se
  degrada con el trabajo exploratorio, y el coste de la subtarea queda acotado y atribuible.
- **Punto de integracion secundario: `rust-core/src/agent_digest.rs` y `rust-core/src/agent_mejora.rs`.**
  La contabilidad con `CostBasis` y `PRICING_AS_OF` ya existe en
  `delegate.rs` como `PriceProvenance`, `pricing_ledger()` y
  `pricing_stale()`. Lo que se puede sumar es el refresco acotado y el cursor
  (`UsageRefreshCursor`, `refresh_one_due_bounded()`): que la contabilidad se
  actualice por lo que se ha encontrado en lugar de recalcularse entera. Y el refresco acotado evita el problema
  clasico de un daemon en un movil: despertar y recorrer todo el historico.
- **Tercero: `rust-core/src/cockpit_server.rs` y `rust-core/src/mcp_server.rs`.**
  La regla "persistir solo el dato que interesa, nunca el payload" es un principio de diseno que
  MegaDaemon deberia declarar para el cockpit: lo que se guarda de una sesion es el resultado y
  la traza, no el prompt del usuario ni la salida cruda del modelo. Y la edad maxima
  (`DISPLAY_MAX_AGE_SECONDS`) encaja con lo que ya se hace en
  `antigravity_sessions.rs` y en el digest del agente.
- **Tambien: el transporte inyectado** (`trait RpcTransport` en
  `src/assistant_provider.rs`) mas la sonda de compatibilidad sin login ni turno
  (`tests/assistant_provider_probe.rs`): una comprobacion de compatibilidad que se puede
  ejecutar en CI sin gastarse nada. Aplica a `rust-core/src/antigravity_gateway.rs`: un
  "probe" que dice si el endpoint esta vivo y que capacidades tiene, sin hacer un turno.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `src/assistant_investigation_provider.rs` (`CodexWorkerFactory, CodexWorker`) -> `rust-core/src/delegate.rs`
- `src/usage.rs` (`CostBasis, PRICING_AS_OF, refresh_one_due_bounded`) -> `rust-core/src/delegate.rs`
- `src/claude_quota.rs` (`DISPLAY_MAX_AGE_SECONDS, capture`) -> `rust-core/src/agent_digest.rs`
- `src/assistant_provider.rs` (`SandboxPolicy`) -> `rust-core/src/llm_gateway.rs`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Portabilidad del codigo:** puerto directo a `rust-core/src/delegate.rs`, `rust-core/src/agent_digest.rs`, `rust-core/src/llm_gateway.rs`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Madurez:** 3 estrellas, 0 issues abiertas, creado el 2026-09-07 pero con el push del
  2026-12-03. Proyecto joven con poco uso: las ideas son plausibles, no probadas.
- **Riesgo de volumen de codigo:** `src/providers.rs` son 104 KB con mas de treinta
  constantes de limite. La disciplina de topes es buena; el fichero gigante es un antipatron
  que no hay que heredar. MegaDaemon ya tiene `rust-core/src` con 265 modulos, y el riesgo
  de fragmentacion es real: conviene fijarse limites por modulo.
- **Limites del analisis:** se leyeron el README y la superficie publica de 22 ficheros Rust de
  354. No se leyeron las implementaciones de `src/providers.rs`, `src/usage.rs` ni
  `src/assistant_provider.rs`, ni los tests de contrato. El comportamiento exacto es
  NO VERIFICADO.
