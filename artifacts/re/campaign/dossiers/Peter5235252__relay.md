# Peter5235252/relay

- URL: https://github.com/Peter5235252/relay
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 176 files

## Que es

Un cliente de trabajo y chat agéntico escrito en Rust "memory-safe", con interfaz de escritorio
(GPUI) y de terminal, que unifica Gemini, Claude, GPT, Ollama y cualquier endpoint compatible
con OpenAI detras de una sola interfaz.
Todas las conversaciones son agénticas: los modos Plan y Build no son una casilla de "chat" o
"trabajo", sino la **politica de aprobacion de herramientas** (en Plan, solo herramientas de
lectura).
Guarda el historial en una base de datos cifrada con SQLCipher, con busqueda de texto completo
local, y sella las claves de API con ChaCha20-Poly1305 antes de meterlas en el keyring del
sistema operativo.

## Stack

- Workspace Cargo con crates: `relay-core`, `relay-store`, `relay-engine`,
  `relay-ui`, `relay-cli`.
- GPUI (Zed) para el escritorio; CLI con `clap` (derive).
- SQLCipher para el historial cifrado, con indice de texto completo local; migraciones
  versionadas (`SCHEMA_V1`, `SCHEMA_V2`, `SCHEMA_V6`).
- HKDF-SHA256 para derivar claves, ChaCha20-Poly1305 para sellar, keyring del SO.
- Cliente MCP propio sobre stdio (`crates/relay-engine/src/mcp.rs`).
- Binarios precompilados para Linux, macOS (universal) y Windows en GitHub Releases:
  `relay-cli`, `relay-clear`, `relay-daemon-client`.

## Arquitectura

- **Motor de peticion** (`crates/relay-engine/src/agent.rs`): `resolve_model()`,
  `is_known_model()`, `effective_reasoning()`, `tools_for()`,
  `provider_endpoint()`, `context_window()`, `compaction_limits()`,
  `HostInfo`, `prompt_context()`, `system_prompt_text()`, `subagent_tools()`,
  `delegate_prompt_context()`, `delegate_system_prompt()`, `prepare_request_in()`,
  `PreparedRequest`, `prepare_request_compacting()`. El comentario del modulo lo
  resume: "montaje de peticiones compartido por la app de escritorio, la CLI y el demonio".
- **Almacen** (`crates/relay-store/src/store.rs`, `79 KB`): `Store`,
  `StoreStats`, `AppendOutcome`, `LatestConversation`, `NewMemory`,
  `MemoryPatch`, `MemoryFilter`, `default_data_dir()`,
  `default_database_path()`, `PRESETS_FINGERPRINT_KEY`.
- **MCP** (`crates/relay-engine/src/mcp.rs`): "cliente MCP minimo sobre stdio";
  `McpTool`, `McpServer`, `McpRegistry`, `init_global()`,
  `init_global_background()`, `global_tools()`, `global_call()`, con
  `REQUEST_TIMEOUT`.
- **Aprobaciones** (`crates/relay-cli/src/approvals.rs`): "aprobaciones de herramientas
  siempre permitidas durante esta sesion, en memoria"; `Scope`, `scope_for()`,
  `Answer`, `parse_answer()`, `SessionAllowances`.
- **Ajustes** (`crates/relay-cli/src/settings_state.rs`): "ajustes guardados frente a
  ajustes efectivos"; `Change`, `Overrides`, `SettingsState`.
- **Cache de imagenes** (`crates/relay-ui/src/image_cache.rs`): "una cache LRU acotada en
  bytes para imagenes decodificadas del transcript"; `IMAGE_CACHE_BYTES`, `BoundedCache`.

## Las tres mejores ideas

1. **Una master key yDerivacion con HKDF: nunca la misma clave para dos cosas.**
   El README lo describe con precision: al primer arranque se genera una master key aleatoria de
   256 bits, se guarda en el keyring del sistema operativo, y de ella se **derivan** con
   HKDF-SHA256 claves separadas para la base de datos y para sellar las claves de API. La clave
  API se sella con ChaCha20-Poly1305 y nunca se guarda en la base de datos; ademas hay
  migracion automatica de bases de datos y entradas de keyring en texto plano.
   Por que es buena: separa el "poder descifrar el historial" del "poder usar la API". Un
   atacante con una de las dos no obtiene la otra, y la revocacion de una credencial de API no
   obliga a re-cifrar el historial. El HKDF con dominios separados es la forma estandar de
   hacerlo, y el envio de claves de API a un almacen de secretos en vez de a la base de datos
   elimina una clase entera de filtracion accidental.
   Donde esta: `crates/relay-store/src/store.rs` (esquema y migraciones),
   `crates/relay-core/src/usage.rs` (no; aqui vive el calculo de coste) y el modulo de
   seguridad del crate `relay-core` (la derivacion y el sellado).

2. **"Guardado" frente a "efectivo": el estado real y el estado persistente son dos cosas
   distintas, y el usuario puede ver la diferencia.**
   `crates/relay-cli/src/settings_state.rs` se titula "Saved versus effective settings" y
   define `Change` (la diferencia), `Overrides` (lo que se ha anulado) y
   `SettingsState`.
   Por que es buena: en un sistema donde los valores por defecto vienen del sistema, del
   proveedor, del modelo y del entorno, el "valor que se aplica" casi nunca es el "valor
   guardado". Sin esa distincion, ni el usuario ni el agente saben por que un numero es el que
   es. Es el mismo problema que ya tiene MegaDaemon en `power_policy.rs` (que deriva
   `max_turns` y `allow_heavy` del estado real) y en
   `rust-core/src/capability.rs` (catalogo vivo): la idea es exposing **de donde sale
   cada valor efectivo**.
   Donde esta: `crates/relay-cli/src/settings_state.rs`.

3. **La aprobacion de herramientas tiene ALCANCE, y "permitir siempre" vive solo en memoria.**
   `crates/relay-cli/src/approvals.rs` define `Scope` con `scope_for()`,
   `Answer` con `parse_answer()` y `SessionAllowances`, que el propio modulo
   describe como "aprobaciones de herramientas siempre permitidas durante esta sesion, en
   memoria".
   Por que es buena: combina las tres dimensiones que suelen mezclarse: **que** se aprueba
   (herramienta), **cuando** (esta sesion, no para siempre) y **donde vive** (memoria, no disco:
   al cerrar la sesion, el permiso desaparece). El parser de la respuesta humana
   (`parse_answer()`) es un punto unico donde se decide que significa "si", lo que evita
   que cada sitio interprete la respuesta a su manera.
   Donde esta: `crates/relay-cli/src/approvals.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/api_key.rs` y `rust-core/src/cert_vault.rs`.**
  La derivacion con HKDF es exactamente lo que le falta al almacen de secretos de MegaDaemon:
  hoy hay claves y certificados, pero no una jerarquia de derivacion con dominios separados.
  Concreto: una master key en el almacen cifrado del proyecto, y HKDF-SHA256 con una etiqueta
  distinta por dominio (clave de sesion del cockpit, clave de cifrado de backups, clave de
  sellado de credenciales de proveedor), de modo que un material compromise no abre los demas.
  Ganancia: separacion de privilegios real y revocable.
- **Punto de integracion secundario: `rust-core/src/tool_policy.rs` + `rust-core/src/agent_core.rs`.**
  El patron de aprobaciones con alcance encaja con la politica de herramientas: el agente pide
  permiso, el humano responde con un alcance (esta llamada, esta sesion, este perfil), y el
  permiso se guarda **en memoria** con caducidad. Concreto: un tipo `ToolApproval` con
  `Scope` (llamada / sesion / perfil) y un almacen en memoria, mas un unico parser de la
  respuesta humana. Ganancia: menos friccion para el usuario sin abrir un agujero permanente.
- **Tercero: `rust-core/src/power_policy.rs` y `rust-core/src/capability.rs`.**
  La distincion "guardado vs efectivo" permitiria que el cockpit muestre, junto a cada valor
  derivado (por ejemplo `allow_heavy` o `max_turns`), **de donde sale** y cual es el
  valor por defecto frente al aplicado. Como el modulo ya declara "el motivo numerico", anadir
  la categoria de procedencia (medido / derivado / por defecto) cierra el circulo con la regla de
  "cada cifra lleva su procedencia" que aparece en otros repos de esta tanda.
- **Tambien: `crates/relay-ui/src/image_cache.rs` (`BoundedCache`,
  `IMAGE_CACHE_BYTES`).** Una cache LRU **acotada en bytes**, no en numero de entradas, es
  la unica que funciona cuando los objetos tienen tamaños muy distintos. En MegaDaemon (Android,
  memoria escasa) aplica a adjuntos, capturas y resultados de APK. Y `crates/relay-engine/src/mcp.rs`
  (cliente MCP con `REQUEST_TIMEOUT` y registro global) es util como referencia para
  `rust-core/src/mcp_server.rs`.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `crates/relay-engine/src/agent.rs` (`prepare_request_compacting, compaction_limits`) -> `rust-core/src/llm_gateway.rs`
- `crates/relay-cli/src/approvals.rs` (`Scope, SessionAllowances, parse_answer`) -> `rust-core/src/tool_policy.rs`
- `crates/relay-cli/src/settings_state.rs` (`SettingsState, Change, Overrides`) -> `rust-core/src/power_policy.rs`
- `crates/relay-ui/src/image_cache.rs` (`BoundedCache, IMAGE_CACHE_BYTES`) -> `rust-core/src/util_text.rs`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Portabilidad del codigo:** puerto directo a `rust-core/src/llm_gateway.rs`, `rust-core/src/tool_policy.rs`, `rust-core/src/power_policy.rs`, `rust-core/src/util_text.rs`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Riesgo de seguridad propio:** el fallback `RELAY_MASTER_KEY` por variable de entorno
  es comodo y tambien es un riesgo: las variables de entorno se heredan, aparecen en /proc y
  viajan a los subprocesos. En MegaDaemon, donde el daemon corre como root en un movil
  compartido, la clave debe vivir en el almacen cifrado y no en el entorno; si hace falta un
  fallback, tiene que ser un fichero 0600.
- **Madurez:** 0 estrellas, creado el 2026-11-14, sin issues abiertas. Proyecto muy reciente,
  sin usuarios: las ideas son hipotesis razonables, no patron probado.
- **Limites del analisis:** se leyeron el README, el arbol completo y la superficie publica de 22
  ficheros Rust de 176. No se leyeron las implementaciones de `relay-store/src/store.rs`
  (`79 KB`) ni de `relay-engine/src/agent.rs` (`19 KB`), ni los tests de
  `crates/relay-store/tests/store.rs`. La derivacion de claves se conoce por el README;
  **el codigo concreto de HKDF y sellado es NO VERIFICADO**.
