# Jacksunwei/agy-companion

- URL: https://github.com/Jacksunwei/agy-companion
- License: Apache-2.0 | Language: Rust | Stars: 6 | Last push: 2026-12-03
- Size: 254 files

## Que es

Un proxy local en Rust que engancha las suscripciones que ya pagas (ChatGPT/OpenAI Codex,
Ollama Cloud, clave de Gemini API) al **selector de modelos nativo de Antigravity**, para que
aparezcan junto a los modelos propios con contexto, cache de prompt y coste en vivo.
Para el usuario: un unico ejecutable estatico, sin Node ni Python ni Electron, que habla por
loopback con Antigravity y anade un panel Monitor | Usage | Settings.
El problema que ataca: pagas ChatGPT y no puedes usar sus modelos desde el IDE que ya usas.

## Stack

- Rust 2024 con `forbid(unsafe_code)`, un solo binario estatico; targets macOS (arm64/x64),
  Linux (x64/arm64) y Windows (x64).
- Workspace Cargo con 5 crates: `companion-core` (config, redaccion, cuota, uso, integracion),
  `companion-providers` (adaptadores Codex/Gemini/Ollama), `companion-proxy` (el proxy),
  `companion-cli` (instalador, daemon, doctor) y `companion-ui` (panel web embebido).
- UI compilada dentro del binario (`crates/companion-ui/src/ui_resource.rs`) y servida por
  `companion-ui/src/server.rs`; herramientas en `companion-ui/src/tools.rs`.
- Distribucion: instaladores npm (`packages/npm/agy-companion`) y PyPI, mas binarios en
  GitHub Releases (`.github/workflows/release.yml`, `.github/release.yml`).
- Tests: e2e en Python sobre CDP (`e2e/`, `e2e/harness.py`, `e2e/mock_gemini.py`,
  `e2e/mock_ls.py`) e integracion de CLI en Rust (`crates/companion-cli/tests/cli_integration/`).
- Documentacion de diseno en `docs/design/` (`release-pipeline.md`, `dock-launcher-and-install.md`).
- Plugins Antigravity en `plugin/`.

## Arquitectura

El proxy (`crates/companion-proxy/src/lib.rs`) expone el protocolo Gemini y reparte:

- `routes/gemini.rs`: trafico Gemini **byte a byte**, sin tocar, para que la cache implicita
  de prompt del proveedor siga funcionando y los descuentos por cache sigan aplicando.
- `routes/cloudcode.rs` y el submodulo `cloudcode/` (`catalog.rs`, `client.rs`,
  `metadata.rs`, `routing.rs`, `slots.rs`): el canal de Antigravity.
- `routes/tee.rs`: la derivacion en "T" del trafico: el cuerpo pasa intacto y **en paralelo**
  se copia a un canal lateral para medirlo. Es lo que permite decir "byte a byte" y a la vez
  tener contadores de tokens.
- `routes/thought_sig.rs`: las "thought signatures" del razonamiento de Gemini, que son opacas
  y hay que reemitir tal cual al backend traducido.
- `routes/internal.rs`, `routes/middleware.rs`, `routes/mod.rs`.
- Estado por peticion en `session.rs` (`RequestSessionContext`, `sanitize_conversation_id`,
  `extract_request_session_context`); streaming en `sse.rs`; metricas en `stats.rs` y
  `activity.rs`; recarga en caliente de la configuracion en `hot_reload.rs`.

Traduccion por proveedor en `crates/companion-providers/src/~/BT~:
- `codex/translate.rs` (`translate_gemini_to_codex_request`, `translate_gemini_to_codex_request_with_cache_key`,
  `CodexSseTranslator`, `UnaryGeminiAggregator`, `CallIdCorrelator`, `normalize_gemini_schema`,
  `extract_tool_config`, `extract_safe_codex_error_fields`, `sanitize_codex_error_json`).
- `ollama/translate.rs` (`OllamaNdjsonTranslator`, `translate_gemini_to_ollama_request`,
  `sanitize_ollama_error_json`), `ollama/quota.rs`, `ollama/provider.rs`.
- `gemini/url.rs`, `probe_client.rs`, `ls_client.rs`.

Nucleo en `crates/companion-core/src/~/BT~:
- `config.rs` (`Config`, `ProxyConfig`, `CloudCodeConfig`, `GeminiConfig`,
  `CodexConfig`, `OllamaConfig`, `ProvidersConfig`) **con una familia de parches**:
  `ApiKeyPatch`, `ProxyConfigPatch`, `CloudCodeConfigPatch`, `GeminiConfigPatch`,
  `CodexConfigPatch`, `OllamaConfigPatch`, `ProvidersConfigPatch`, `ConfigPatch`.
- `redaction.rs`: vistas redactadas de la configuracion.
- `update_policy.rs`: planificador de actualizaciones con reloj inyectable.
- `codex_quota/store.rs` y `ollama_quota/store.rs`: cuotas en SQLite (`rusqlite`).
- `usage/sqlite.rs`, `usage/query.rs`, `usage/session.rs`, `usage/agy_projects.rs`.
- `integration/` (`enable.rs`, `disable.rs`, `markers.rs`, `strip.rs`,
  `lock.rs`, `lifecycle.rs`, `templates.rs`, `auto_enable.rs`): instalar y
  desinstalar tocando ficheros ajenos de forma **marcada y reversible**.

CLI en `crates/companion-cli/src/~/BT~: `cli.rs` (`Cli`, `Commands`),
`daemon.rs` (`ProxyPidGuard`, `PortStartupLockGuard`, `RotatingFileWriter`,
`spawn_detached_proxy_daemon`, `wait_for_daemon_healthy`), `doctor.rs` (`run_doctor`,
`format_doctor_json`, `format_doctor_human`, `DoctorCheck`), `serve.rs`,
`install/` (`bundle.rs`, `proxy.rs`, `safety.rs`, `uninstall.rs`, `windows.rs`).

## Las tres mejores ideas

1. **La configuracion se modifica por PARCHE, nunca por reescritura completa.**
   En `crates/companion-core/src/config.rs` conviven el tipo de estado (`Config`,
   `ProxyConfig`, `GeminiConfig`, ...) y la familia de parches (`ConfigPatch`,
   `ApiKeyPatch`, `ProxyConfigPatch`, `OllamaConfigPatch`, etc.).
   Por que es buena: el panel de la UI, el instalador, el comando `doctor` y el proxy leen y
   escriben la misma configuracion **a la vez**. Con reescritura completa, dos escritores se pisan
   y el segundo borra lo que el primero cambio; con parche, cada escritura toca solo su campo y
   el resto sobrevive. Ademas el parche es la forma natural de exponerlo por MCP/HTTP sin filtrar
   campos.
   Donde esta: `crates/companion-core/src/config.rs` (definiciones de `*Patch`) y
   `crates/companion-core/src/hot_reload.rs` (recarga en caliente).

2. **El planificador de actualizaciones es una maquina de estados con RELOJ INYECTABLE, y sabe
   que el reloj puede saltarse.**
   `crates/companion-core/src/update_policy.rs` declara `trait Clock` con dos
   implementaciones (`SystemClock` y `FakeClock`) y `UpdateScheduler`, que decide
   `SchedulerAction` segun `ClockObservation`. Los umbrales estan a la vista:
   `DEFAULT_S0IX_DUAL_JUMP_THRESHOLD`, `DEFAULT_BACKWARD_NTP_JUMP_THRESHOLD`,
   `DEFAULT_UNIX_WAKE_DRIFT_THRESHOLD`, `DEFAULT_WAKE_EPISODE_COOLDOWN`,
   `DEFAULT_TRANSIENT_RETRY_LADDER`, `DEFAULT_UPSTREAM_BACKOFF_LADDER`,
   `DEFAULT_RATE_LIMIT_MIN/MAX/FALLBACK`, `DEFAULT_CHECK_TTL` con su jitter.
   Ademas `conditional_etag_for_channel()` (no repetir descarga si no cambio),
   `parse_rate_limit_delay()` (respetar el `Retry-After`), `sanitize_check_error()` y
   `merge_update_state()`.
   Por que es buena: es la respuesta al fallo clasico de los actualizadores en moviles: el equipo
   **se duerme**, el reloj salta, NTP corrige hacia atras, y el actualizador dispara una avalancha
   de comprobaciones o se queda dormido horas. Aqui el reloj es una dependencia explicita (y
   por eso el modulo entero es testeable sin esperar), y los saltos se detectan y clasifican.
   Donde esta: `crates/companion-core/src/update_policy.rs`.

3. **La redaccion no es "una funcion que tapa campos": es un TIPO DISTINTO que no puede contener
   un secreto.**
   `crates/companion-core/src/redaction.rs` define `RedactedConfig`,
   `RedactedGeminiConfig`, `RedactedCodexConfig`, `RedactedOllamaConfig`,
   `RedactedProvidersConfig`, mas `mask_api_key()`, `api_key_hint()` (pista util:
   ultimos caracteres) y `mask_account_id()`.
   Por que es buena: es imposible que un secreto se serialice por accidente, porque el tipo que
   se serializa **no tiene donde meter la clave**. No es una disciplina, es una imposibilidad
   tipada. Ademas `api_key_hint()` conserva la informacion que el usuario necesita ("esta
   es la clave terminada en 7f3a") sin filtrar el secreto.
   Donde esta: `crates/companion-core/src/redaction.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/self_update.rs` + `rust-core/src/task_scheduler.rs`.**
  El planificador con `trait Clock` inyectable es exactamente lo que le falta a un daemon
  Android: el S21 Ultra se duerme, la hora se desincroniza y el planificador se dispara en
  rafagas o se queda congelado. Adoptar la idea: un reloj inyectable (para tests deterministas),
  una clasificacion de "el reloj salto / la maquina se duermio / hubo un rate limit" y una politica
  de backoff con ladder. Ganancia: actualizaciones fiables en el movil y una cola de tareas que
  no se desborda al despertar.
- **Punto de integracion secundario: `rust-core/src/api_key.rs` y `rust-core/src/cert_vault.rs`.**
  La idea del "tipo redactado" encaja con el almacen de secretos: crear
  `RedactedApiKeyConfig` / `RedactedProviderConfig` y hacer que toda respuesta del
  cockpit (`rust-core/src/cockpit_server.rs`) y de MCP (`rust-core/src/mcp_ext.rs`) se
  construya desde el tipo redactado. Ganancia: una clave no puede filtrarse ni por un descuido ni
  por un `serde_json::to_string` de un struct de config.
- **Tercero: el patron de parche para el estado de configuracion de MegaDaemon.** La
  configuracion de MegaDaemon la tocan varios agentes (los de providers, battery, alerts) y la
  UI. Hoy, si cada uno reescribe el fichero entero, se pisan. Con la familia de parches
  (`ApiKeyPatch`, `ProxyConfigPatch`, ...) cada agente escribe su campo y nada mas.
  Ganancia: eliminacion de una clase de Lost Updates.
- **Tambien: `crates/companion-core/src/usage/session.rs` (`query_session_usage`,
  `SESSION_TREE_CTE`, `MAX_ANCESTOR_HOPS`) calcula el uso **por conversacion** con un
  arbol de padre/hijo. MegaDaemon tiene `delegate.rs` con `AccountStats` global; el
  equivalente por sesion y por arbol de subagentes es un salto de calidad en el reparto de carga.
  Y `routes/tee.rs` es la tecnica exacta para `rust-core/src/llm_gateway.rs`:
  medir sin romper el passthrough byte a byte.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `crates/companion-core/src/config.rs` (`ApiKeyPatch, ProxyConfigPatch, ConfigPatch`) -> `rust-core/src/api_key.rs`
- `crates/companion-core/src/update_policy.rs` (`SystemClock, FakeClock, UpdateScheduler`) -> `rust-core/src/self_update.rs`
- `crates/companion-core/src/redaction.rs` (`RedactedConfig, mask_api_key, api_key_hint`) -> `rust-core/src/api_key.rs`
- `crates/companion-proxy/src/routes/tee.rs` (`DEFAULT_MAX_JSON_TEE_BYTES, UsageOrigin, provider`) -> `rust-core/src/llm_gateway.rs`


**Puerto aplicado (tanda 5, ola 2):** la idea ya vive en el daemon: modulo nuevo `rust-core/src/clave_enmascarada.rs` (no se edita a bruto `rust-core/src/api_key.rs`, que es compartido), con 5 tests en el crate aislado (al mutar el codigo cae el test) y el `pub mod` en el commit 1903c25.

**Puerto aplicado (tanda 5, ola 3):** la idea ya vive en el daemon: modulo nuevo `rust-core/src/reloj_inyectable.rs` (no se edita a bruto `rust-core/src/self_update.rs`, que es compartido), con 7 tests en el crate aislado (al mutar el codigo cae el test) y el `pub mod` en el commit a7e3efe.

## Riesgos

- **Licencia Apache-2.0** (fichero `LICENSE` de la raiz, leido; cabecera "Apache License Version 2.0"). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` con atribucion y aviso de cambios (NOTICE) en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Portabilidad del codigo:** puerto directo a `rust-core/src/api_key.rs`, `rust-core/src/self_update.rs`, `rust-core/src/llm_gateway.rs`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Riesgo de terminos de servicio:** el producto enruta una **suscripcion de consumo** (ChatGPT)
  a traves de un proxy propio. Eso es exactamente la zona gris de los ToS de OpenAI y Anthropic.
  Ademas se manejan tokens OAuth de cuenta de usuario. MegaDaemon debe tomar la **idea
  tecnica** (proxy loopback, parches, reloj inyectable, tipos redactados) y no el producto.
- **Riesgo de seguridad propio:** un proxy loopback con credenciales de usuario es un objetivo
  de alto valor. El repo lo toma en serio (`crates/companion-core/src/fs_safe.rs`,
  `integration/safety.rs`, `crates/companion-cli/src/install/safety.rs`,
  `reject_non_regular_target`, `PortStartupLockGuard`), pero cualquier adaptacion
  en MegaDaemon debe respetar la politica fail-closed del cockpit (token 0600 en
  `<state_dir>/cockpit_token`, cabecera `X-Seere-Auth-Token`).
- **Madurez:** 6 estrellas, `push` del mismo dia de la campana, pero 254 ficheros y 5 crates
  con e2e en Python y tests de integracion de CLI: hay trabajo real. Aun asi, es muy reciente.
- **Limites del analisis:** se leyeron el README y la superficie publica de 22 ficheros Rust
  (de 254). No se leyeron los `crates/companion-proxy/src/routes/` completos, ni la
  implementacion de `update_policy.rs` (`92 KB`) mas alla de sus firmas, ni los tests.
  El comportamiento de "byte a byte" y de "nunca reintentar" procede de los README y de los
  comentarios de los modulos.
