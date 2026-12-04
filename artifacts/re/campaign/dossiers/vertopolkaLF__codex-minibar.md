# vertopolkaLF/codex-minibar

- URL: https://github.com/vertopolkaLF/codex-minibar
- License: Apache-2.0 | Language: Rust | Stars: 55 | Last push: 2026-12-03
- Size: 883 files

## Que es

Un companero de bandeja (Windows y Linux) que lee las cuotas desde las sesiones de proveedor ya
autenticadas en local y las deja visibles en el area de notificacion, con ventana de cinco horas,
ventana semanal, creditos, cuenta atras de reinicio y ritmo de uso.
El popup y los ajustes se dibujan con GPUI (el framework de Zed). Cubre Codex, Claude, Cursor,
OpenCode Zen/Go, OpenRouter, Antigravity, Grok, Kiro, Command Code y Freebuff, cada uno
activable por separado y refrescable por separado.
El README lo declara independiente, sin afiliacion con OpenAI.

## Stack

- Rust 2024, UI con GPUI; aplicacion nativa (Windows 10/11 y Linux).
- SQLite para el almacen de limites y caches de uso (`src/store.rs`, `123 KB`,
  `SCHEMA_VERSION`, `HOURLY_RETENTION_HOURS`).
- GPUI para la bandeja, el popup y los widgets de taskbar.
- `src/providers.rs` declara un modulo por proveedor: `antigravity`, `claude`,
  `codex`, `commandcode`, `cursor`, `drivers`, `fake`, `freebuff`,
  `grok`, `instances`, `kiro`, `opencode`, `openrouter`,
  `registry`, `scheduler`, `status`, `support`, `workbuddy`, `worker`.
- `src/quota.rs` descompone el dominio: `banked_reset`, `limits`,
  `reset_detection`, `reset_feed`, `widget_data`.
- `src/settings/store.rs` (`25 KB`): "el escritor de ajustes en serie".
- Actualizaciones in situ, autoarranque, notificaciones e historial local.

## Arquitectura

- **Lectura incremental del uso** (`src/usage.rs`, `87 KB`): `TokenUsage`,
  `UsageStatistics`, `DailyTokenUsage`, `UsageCache`, `CachedSessionFile`,
  `load_cached_usage_statistics()`, `refresh_usage_statistics()`,
  `statistics_from_daily()`, `Rollup`, `RollupBuilder`, `FileDelta`,
  `scan_file_delta()`, `collect_codex_session_files()`, `codex_home()`,
  `FORK_COPY_MAX_GAP_MS`, `ClaudeUsageCache`, `claude_rollup()`, `ClaudeLine`,
  `parse_claude_line()`.
- **Orquestacion de proveedores** (`src/providers.rs`): `start_enabled_workers()`,
  `start_provider_worker()`, `limit_refresh_interval()`, `usage_refresh_interval()`,
  `automatic_activation()`, `schedules_for()`, `auto_activation_pauses_for()`.
- **Gestor de secretos por proveedor** (`src/providers/openrouter.rs`, `68 KB`):
  `OpenRouterClient`, `save_api_key()`, `save_management_key()`,
  `AccountSecretChange`, `AccountSecretRollback`, `apply_account_secret_changes()`,
  `api_key_hint()`, `management_key_hint()`, `SECRET_HINTS`, `verify_api_key()`,
  `verify_management_key()`, `DRIVER`.
- **Almacen SQLite** (`src/store.rs`): `ProviderStore`, `with_store()`,
  `shared()`, submodulos `codex_accounts` y `repricing`.
- **Ajustes** (`src/settings/store.rs`): `PENDING`, `LISTENER`,
  `UNANNOUNCED`, `WRITER`, `shutdown()`, `listen()`, `queue()`.

## Las tres mejores ideas

1. **Rollup incremental: se lee solo el delta de lo nuevo, no todo el historico.**
   `src/usage.rs` separa la carga cacheada (`load_cached_usage_statistics()`) del
   refresco (`refresh_usage_statistics()`), y el mecanismo intermedio es `FileDelta` con
   `scan_file_delta()` y el constructor `RollupBuilder`. El dato de partida son ficheros
   de sesion que solo crecen (`collect_codex_session_files()`, `codex_home()`,
   `CachedSessionFile`), con una tolerancia declarada para el caso de que el fichero se
   copie en vez de crecer (`FORK_COPY_MAX_GAP_MS`).
   Por que es buena: un historial de uso crece sin limite y reparsearlo entero en cada refresco
   (o en cada arranque) es la via rapida a un proceso que se come la CPU y la memoria. Con delta,
   el coste es proporcional a lo nuevo. Y el caso "el fichero se copio en vez de crecer" esta
   tratado con un numero, no con un supuesto.
   Donde esta: `src/usage.rs` (`FileDelta`, `scan_file_delta()`,
   `RollupBuilder`, `FORK_COPY_MAX_GAP_MS`, `UsageCache`).

2. **Un unico escritor de ajustes, con cola y oyentes: las escrituras se serializan y se avisa.**
   `src/settings/store.rs` se describe a si mismo como "el escritor de ajustes en serie" y
   tiene `WRITER` (el escritor), `PENDING` (lo pendiente), `UNANNOUNCED` (lo
   escrito y aun no comunicado) y `LISTENER` (los oyentes), con `queue()`, `listen()`
   y `shutdown()`.
   Por que es buena: en una app con varios(producto) pasando por la UI, la CLI y un worker de
   refresco, la configuracion se escribe desde varios sitios. Con un escritor unico y una cola,
   no hay perdida de actualizaciones ni estados intermedios visibles, y el patron de "notificar
   cuando el valor ya esta en disco" (en vez de "notificar cuando se pide") evita que la UI
   enseñe un valor que todavia no se ha escrito.
   Donde esta: `src/settings/store.rs`.

3. **Cambiar un secreto es una transaccion con rollback, y se puede deshacer.**
   `src/providers/openrouter.rs` modela el cambio de credenciales como
   `AccountSecretChange` + `AccountSecretRollback`, aplicados por
   `apply_account_secret_changes()`, con verificacion previa (`verify_api_key()`,
   `verify_management_key()`) y una **pista** no secreta (`api_key_hint()`,
   `management_key_hint()`, `SECRET_HINTS`).
   Por que es buena: cambiar la credencial de un proveedor es una operacion de varios pasos
   (validar, escribir la nueva, retirar la vieja, avisar a los consumidores). Si algo falla a
   mitad, el sistema queda con dos credenciales o con ninguna. Con el patron de cambio + rollback
   el estado es consistente o se deshace. Y la pista (`SECRET_HINTS`) permite al usuario
   confirmar "es esta" sin exponer el secreto.
   Donde esta: `src/providers/openrouter.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/agent_mejora.rs` + `rust-core/src/task_scheduler.rs`.**
  El motor de auto-mejora **relee** el journal del planificador y la cola en cada analisis
  (`analizar()`). Con la idea del rollup incremental, ese analisis podria trabajar sobre un
  delta (lo nuevo desde la ultima vez) y un acumulador persistido, en vez de releer todo. En un
  movil con la cola creciendo durante dias, la diferencia es notable. Concreto: un
  `FileDelta`-equivalente para el journal NDJSON (`journal()` en `task_scheduler.rs`)
  mas un `RollupBuilder` que mantenga el agregado.
- **Punto de integracion secundario: `rust-core/src/api_key.rs` y `rust-core/src/cert_vault.rs`.**
  El patron "cambio de secreto transaccionable con rollback" encaja con la boveda: anadir,
  reemplazar y retirar una clave son hoy tres operaciones sueltas; con un
  `SecretChange`/`SecretRollback` se puede garantizar que la boveda nunca queda en
  un estado intermedio. Y la idea de la **pista** (`api_key_hint()`) es la que ya usa el
  proyecto para no filtrar secretos en la UI del cockpit.
- **Tercero: `rust-core/src/settings.rs` / estado global.** La idea del escritor unico con
  cola y oyentes encaja con el patron de parche de configuracion que ya se ha visto en otros
  repos de esta tanda: en lugar de "cada agente abre, lee, modifica y escribe el fichero",
  "el estado se modifica por parches y un escritor unico los aplica en orden".
  Ganancia: se eliminan lasLost Updates y los estados intermedios.
- **Tambien: el modulo `fake` dentro de `src/providers.rs`.** Un driver de proveedor
  **falso** permite probar la UI y los workers sin red ni credenciales. MegaDaemon, que tiene
  `providers.rs` con cascada de failover, podria tener un proveedor de pruebas que simule
  429, 401 y timeout, para poder testear el failover de verdad.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `src/usage.rs` (`FileDelta, scan_file_delta, RollupBuilder`) -> `rust-core/src/agent_digest.rs`
- `src/settings/store.rs` (`queue, listen, PENDING`) -> `rust-core/src/task_scheduler.rs`
- `src/providers/openrouter.rs` (`AccountSecretChange, AccountSecretRollback, apply_account_secret_changes`) -> `rust-core/src/api_key.rs`

## Riesgos

- **Licencia Apache-2.0** (fichero `LICENSE` de la raiz, leido; cabecera "Apache License Version 2.0"). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` con atribucion y aviso de cambios (NOTICE) en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Portabilidad del codigo:** puerto directo a `rust-core/src/agent_digest.rs`, `rust-core/src/task_scheduler.rs`, `rust-core/src/api_key.rs`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Madurez:** 55 estrellas, 9 issues abiertas, `push` del 2026-12-03, creado el 2026-07-10:
  es el proyecto mas battle-tested de esta tanda por edad de usuarios, aunque sigue siendo joven.
  `src/store.rs` con `123 KB` y `src/usage.rs` con `87 KB` son modulos
  muy grandes: hay una tendency clara al modulo gigante, que conviene no copiar.
- **Riesgo de privacidad:** la app lee datos de sesiones de otros programas del usuario.
  En MegaDaemon el equivalente seria leer ficheros de sesion de Antigravity: hay que hacerlo con
  lectura minima y sin volcar contenido a logs.
- **Limites del analisis:** se leyeron el README y la superficie publica de 22 ficheros Rust de
  883. No se leyeron las implementaciones de `src/usage.rs`, `src/store.rs` ni
  `src/settings/store.rs`. El comportamiento exacto del delta y del escritor unico es
  NO VERIFICADO en detalle.
