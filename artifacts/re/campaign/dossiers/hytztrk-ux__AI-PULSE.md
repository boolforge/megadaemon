# hytztrk-ux/AI-PULSE

- URL: https://github.com/hytztrk-ux/AI-PULSE
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 79 files

## Que es

Un widget de escritorio para Windows que muestra en un solo sitio los limites de las
suscripciones de IA (ChatGPT, Claude, Gemini, Cursor), las cuotas rodantes, los saldos de API y
lo que consumen las CLI.
La idea que lo define: **cada numero lleva una etiqueta que dice de donde salio** (Verified,
Estimated, Manual, Unavailable, Disconnected). La app no inventa valores, no raspa cookies del
navegador y no esquiva CAPTCHA niSecond Factor.
Para quien tiene seis proveedores abierto en seis pestanas, es un panel unico con la verdad
de cada cifra y su fiabilidad.

## Stack

- Tauri 2.x: backend Rust (`src-tauri/src/`) + frontend Vue 3 + TypeScript.
- Rust 1.100 en el badge del README; Tauri maneja la ventana, la bandeja y el IPC.
- Modulos del backend (`src-tauri/src/lib.rs`): `commands`, `core`, `db`,
  `discovery`, `notifications`, `providers`, `quota`, `security`,
  `settings`, `sync`, `tray`, `updater`, `widget`.
- Credenciales en el **Windows Credential Manager** con DPAPI: `src-tauri/src/security/credentials.rs`
  (`CredentialStore`, `dpapi_protect()`, `dpapi_unprotect()`, `SERVICE_NAME`).
- Borrado de claves de la memoria con `zeroize` tras usarlas; los logs pasan por
  `src-tauri/src/core/logging.rs` (`init_logging()`, `redact_secrets()`).
- Persistencia en SQLite: `src-tauri/src/db/repository.rs` (`40 KB`) con el modelo en
  `src-tauri/src/db/models.rs`.
- Tests declarados en el README: 19/19 en verde.

## Arquitectura

- **Capa de proveedores** (`src-tauri/src/providers/`). Es la parte interesante:
  `adapters_mvp.rs` (`61 KB`) y `adapters_extended.rs` (`45 KB`) contienen
  unauna larga lista de adaptadores, y **cada uno separa el parseo del transporte**:
  `parse_openai_costs_json()`, `parse_openai_usage_json()`, `parse_anthropic_cost_json()`,
  `parse_claude_statusline_json()`, `parse_claude_jsonl_windowed()`,
  `parse_claude_jsonl_usage()`, `parse_codex_jsonl_lines()`, `parse_gemini_session_json()`,
  `parse_zhipu_quota_json()`, `parse_gcp_monitoring_json()`, `parse_deepseek_balance_json()`,
  `parse_openrouter_key_json()`, `parse_openrouter_credits_json()`,
  `parse_kimi_balance_json()`, `parse_github_copilot_json()`,
  `parse_cursor_spend_json()`, `parse_windsurf_credits_json()`,
  `parse_xai_billing_json()`, `parse_mistral_usage_json()`,
  `parse_perplexity_usage_json()`. Cada parseo es una **funcion pura** con su propio
  `mod tests`, y el adaptador correspondiente (`DeepSeekAdapter`, `OpenRouterAdapter`,
  `KimiMoonshotAdapter`, `QwenDashScopeAdapter`, `GitHubCopilotAdapter`,
  `CursorAdapter`, `WindsurfAdapter`, `XaiGrokAdapter`, `MistralAiAdapter`,
  `PerplexityAdapter`, `OpenAiChatGptAdapter`, `OpenAiCodexAdapter`,
  `AnthropicClaudeAdapter`, `ClaudeCodeAdapter`, `GoogleGeminiAdapter`,
  `GoogleAiStudioAdapter`, `GoogleAntigravityAdapter`, `ZhipuGlmAdapter`) aporta
  la parte de red. `providers/registry.rs` los indexa (`ProviderRegistry`).
  Nota: hay un adaptador **Antigravity**, que es justo el vecindario de MegaDaemon.
- **Estado y persistencia**: `src-tauri/src/db/models.rs` define `AccountGroup`,
  `Account`, `Subscription`, `QuotaBucket`, `UsageSnapshot`,
  `ApiSpendRecord`, `NotificationRule`, `NotificationHistoryItem`,
  `SyncStateRecord`, mas los tipos de entrada (`CreateAccountInput`,
  `UpdateAccountInput`, `UpsertSubscriptionInput`, `UpsertQuotaInput`,
  `RecordApiSpendInput`).
- **Superficie Tauri**: `src-tauri/src/commands/mod.rs` (`BootstrapState`,
  `ProcessMemoryStats`, `get_bootstrap_state()`, `list_providers()`,
  `list_accounts()`, `create_account()`, `update_account()`, `delete_account()`).
- Nucleo comun: `src-tauri/src/core/state.rs` (`AppState`),
  `src-tauri/src/core/error.rs` (`AppError`), `core/logging.rs`.

## Las tres mejores ideas

1. **Toda cifra lleva su PROCEDENCIA, y hay una categoria explicita para "no lo se".**
   El README lo pone como regla del producto: cada numero se muestra como Verified, Estimated,
   Manual, Unavailable o Disconnected, y la app "no inventa valores". La procedencia no es un
   comentario: es parte de la salida.
   Por que es buena: en un panel de cuotas, la diferencia entre "el 42% es real" y "el 42% es una
   estimacion de un fichero de log" es la diferencia entre una decision y una suposicion. Y el
   hecho de tener una categoria para "no disponible" y otra para "desconectado" impide la
   degradacion silenciosa: si el proveedor no responde, la UI dice "desconectado" en vez de
   mostrar el ultimo valor como si fuera actual.
   Donde esta: el modelo de datos de `src-tauri/src/db/models.rs` (`QuotaBucket`,
   `UsageSnapshot`, `ApiSpendRecord`) y el contrato de los adaptadores en
   `src-tauri/src/providers/adapters_mvp.rs` y `adapters_extended.rs`.

2. **Adaptadores con el parseo separado del transporte: funciones puras, testeables sin red.**
   El patron se repite sin exception: `parse_<x>_json()` es una funcion pura con su
   `mod tests`, y el Adapter es la capa que habla con el proveedor. El registro
   (`ProviderRegistry` en `providers/registry.rs`) los conoce a todos, asi que anadir
   un proveedor es anadir un modulo mas, sin tocar el nucleo.
   Por que es buena: hace que el 90% de la logica del producto sea testeable sin red ni
   credenciales (requisito imprescindible cuando las cuotas de pago se mueven cada hora), y que
   anadir el proveedor numero quince no sea un cambio invasivo. Es la forma mas limpia de cumplir
   "maximiza la reutilizacion de codigo".
   Donde esta: `src-tauri/src/providers/adapters_mvp.rs`, `adapters_extended.rs`,
   `src-tauri/src/providers/registry.rs`.

3. **Unidades que no se pueden sumar, no se suman.**
   El README lo dice del quotas de suscripcion y los saldos de API: "usan unidades distintas, asi
   que la app nunca los agrega en un unico porcentaje". La misma logica se aplica a la
   credenciales: DPAPI + `zeroize` tras el uso y `redact_secrets()` en el log.
   Por que es buena: es la defensa contra el numero agregado enganoso. Un panel que muestra "72%"
   uniendo minutos de suscripcion y dolares de API es un panel que miente con la mayor
   credibilidad posible. La regla de no agregar lo que no se puede agregar es un tipo de
   proteccion del dato, no una decision de interfaz.
   Donde esta: la capa de presentacion de la UI y el contrato de los adaptadores; la parte de
   credenciales en `src-tauri/src/security/credentials.rs` y
   `src-tauri/src/core/logging.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/agent_mejora.rs` y `rust-core/src/agent_digest.rs`.**
  La regla de la procedencia encaja de forma directa con la nota de aprendizaje: hoy el modulo
  escribe un markdown con lo que se ejecuto y lo que fallo. Con la idea de AI-PULSE, cada cifra
  de la nota llevaria su etiqueta (medido / estimado / no disponible), y sobre todo: **no se
  presentaria un valor viejo como si fuera actual** (el caso "desconectado" contra el
  "ultimo valor conocido"). Ganancia: la nota deja de poder mentir por omision.
- **Punto de integracion secundario: `rust-core/src/providers.rs` / `provider_catalog.rs`.**
  El patron "un modulo por proveedor con el parseo puro separado" es la forma de hacer que el
  catalogo de proveedores de MegaDaemon sea extensible sin tocar el nucleo, y hace que la
  mayor parte de la logica de proveedores se pueda testear sin red. Concreto: para cada
  proveedor, un `parse_<x>()` puro con su test, y un adaptador que aporta la red.
- **Tercero: `rust-core/src/agent_core.rs` y `rust-core/src/delegate.rs`.** La regla de
  no sumar unidades heterogeneas aplica a las cuentas: el motor de delegacion ya distingue
  cuentas por tier (`is_free_model()`, `tier_is_free()`) y estima coste
  (`estimate_cost_usd()`). Anadir la etiqueta de procedencia a cada estimacion (de donde
  sale el precio: catalogo con `price_provenance()` o estimacion) haria la cuenta
  explicable, que es justo lo que ya hace `pricing_ledger()`.
- **Tambien: `rust-core/src/api_key.rs`.** La disciplina de credenciales (almacen del SO,
  borrado de memoria tras el uso, redaccion en logs) es el modelo a seguir; en Android el
  equivalente es el almacen cifrado del proyecto mas la boveda de secretos.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `src-tauri/src/providers/adapters_mvp.rs` (`parse_codex_jsonl_lines, parse_claude_jsonl_usage`) -> `rust-core/src/agent_digest.rs`
- `src-tauri/src/security/credentials.rs` (`CredentialStore, dpapi_protect`) -> `rust-core/src/api_key.rs`
- `src-tauri/src/core/logging.rs` (`redact_secrets`) -> `crates/redact/src/lib.rs`
- `src-tauri/src/db/models.rs` (`QuotaBucket, UsageSnapshot`) -> `rust-core/src/agent_mejora.rs`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Portabilidad del codigo:** puerto directo a `rust-core/src/agent_digest.rs`, `rust-core/src/api_key.rs`, `crates/redact/src/lib.rs`, `rust-core/src/agent_mejora.rs`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Dependencia de proveedor:** cada adaptador depende de la forma de la respuesta de un tercero
  que puede cambiar sin avisar. Riesgo real de rotura silenciosa: por eso el repo distingue
  "Estimated" de "Verified" y por eso los adaptadores son funciones puras que fallan de forma
  visible. Al trasplantarlo hay que conservar esa distincion.
- **Madurez:** 0 estrellas, creado el 2026-11-27, `push` del 2026-12-03. El badge "19/19
  tests" es del README, no verificado aqui.
- **Limites del analisis:** se leyeron el README y la superficie publica de 22 ficheros Rust de 79.
  No se leyeron las implementaciones de los adaptadores (`61 KB` y `45 KB`) ni el
  repositorio SQLite (`40 KB`), ni el frontend Vue. Los nombres y el contrato de los
  adaptadores son verificados; su comportamiento exacto, NO VERIFICADO.
