# anyang1991/monitor_plus

- URL: https://github.com/anyang1991/monitor_plus
- License: MIT | Language: Rust | Stars: 2 | Last push: 2026-12-02
- Size: 68 files

## Que es

Una ventana flotante de escritorio que junta dos cosas que suelen estar separadas: las cuotas
de las suscripciones de IA (GLM Coding Plan y GPT Codex, con barras de 5 horas y semanales,
avisos por color al 70% y 90%, y cuenta atras de reinicio) y el estado de carga de varios
servidores remotos (CPU, memoria, y por cada GPU su utilizacion, memoria de video y
temperatura).
Tauri 2 + Vue 3 + Rust. Del lado servidor, despliegue sin dependencias: un script de Python y
una unidad systemd, con token de acceso opcional.

## Stack

- Tauri 2.x (backend Rust en `src-tauri/src/`) + Vue 3 + TypeScript.
- Modulos del backend: `config`, `glm`, `gpt`, `reset_cards`,
  `reset_observation`, `servers`, `tibo`, `updater`.
- SQLCipher no: aqui SQLite simple para configuracion y snapshots
  (`src-tauri/src/config.rs`: `AppConfig`, `GlmConfig`, `GptConfig`,
  `ServerConfig`, `MonitorSnapshots`, `AppState`, `config_path()`,
  `load()`, `save()`).
- Actualizador propio (`src-tauri/src/updater.rs`: `DEFAULT_MANIFEST_URL`,
  `UpdateCheck`, `version_gt()`, `check()`, `download_and_install()`).
- Agents de servidor: `src-tauri/src/servers.rs` (`GpuInfo`, `AgentMetrics`,
  `ServerUpdate`, `fetch_metrics()`).

## Arquitectura

- **GLM** (`src-tauri/src/glm.rs`, `23 KB`): `QUOTA_PATH`, `RESET_CARDS_PATH`,
  `CRED_FILE`, `ENC_PREFIX`, `LimitEntry`, `QuotaSnapshot`,
  `decrypt_credential()`, `resolve_api_key()`, `fetch_quota()`, `poll_once()`.
- **Codex** (`src-tauri/src/gpt.rs`, `22 KB`): `USAGE_URL`, `RESET_CARDS_URL`,
  `CODEX_AUTH_FILE`, `PROXY_URL`, `PROXY_PORT`, `PROBE_TIMEOUT`,
  `PROBE_CACHE`, `pick_client()`, `WindowUsage`, `GptSnapshot`,
  `parse_auth_json()`, `resolve_token()`, `fetch_usage()`,
  `read_auto_credentials()`, `poll_once()`.
- **Tarjetas de reinicio** (`src-tauri/src/reset_cards.rs`): `ResetCardsSnapshot`,
  `ResetCard`, `parse_expiry_ms()`.
- **Observacion del reinicio** (`src-tauri/src/reset_observation.rs`, `27 KB`):
  `ResetObservation`, `RESET_MARGIN_MS`, `MAX_SAMPLE_GAP_MS`,
  `EVIDENCE_LIFETIME_MS`.
- **Anuncios del proveedor** (`src-tauri/src/tibo.rs`, `29 KB`): `FEED_URL`,
  `FORECAST_URL`, `DAY_MS`, `AnnouncementKind`, `AnnouncementConfirmation`,
  `ObservedAnnouncement`, `TiboSnapshot`, `reconcile()`, `poll_once()`.

## Las tres mejores ideas

1. **Una prediccion es una OBSERVACION con margen, con hueco maximo entre muestras y con vida
   de la evidencia.**
   `src-tauri/src/reset_observation.rs` no guarda "el reinicio es a las 18:00": guarda una
   `ResetObservation` con `RESET_MARGIN_MS` (el margen de error admisible),
   `MAX_SAMPLE_GAP_MS` (el hueco maximo entre dos muestras sin recalibrar) y
   `EVIDENCE_LIFETIME_MS` (cuanto vive la evidencia antes de dejar de ser creible).
   Por que es buena: es la forma correcta de representar "algo que todavia no ha pasado". Un
   numero sin margen se presenta como un hecho; un numero con margen es una estimacion
   declarada. Y el tiempo de vida de la evidencia evita el fallo clasico de los tableros: una
   lectura vieja que se sigue pintando con la misma confianza que la de hace un minuto.
   Donde esta: `src-tauri/src/reset_observation.rs`.

2. **Reconciliar el anuncio del proveedor con lo que se ha medido localmente.**
   `src-tauri/src/tibo.rs` separa `ObservedAnnouncement` (lo que se ha visto),
   `AnnouncementKind` y `AnnouncementConfirmation` (el grado de confirmacion), y el
   metodo `reconcile()` pone ambas cosas en el mismo sitio: el feed oficial
   (`FEED_URL`) y la prediccion (`FORECAST_URL`) con la observacion local.
   Por que es buena: distingue explicitamente "lo que ha dicho el proveedor" de "lo que he
   medido yo". Un dashboard que mezcla las dos fuentes es imposible de depurar cuando
   discrepan, porque no se sabe a quien preguntar. Con la reconciliacion como funcion pura, la
   discrepancia es un dato, no un fallo.
   Donde esta: `src-tauri/src/tibo.rs`.

3. **La ausencia de credenciales produce un DIAGNOSTICO, no un error generico.**
   `src-tauri/src/gpt.rs` tiene `read_auto_credentials()`, `parse_auth_json()`,
   `resolve_token()`, `PROBE_CACHE` y `PROBE_TIMEOUT`, y el README explica que
   cuando la deteccion falla el mensaje distingue los casos: Codex no instalado, instalado pero
   sin sesion iniciada, o en modo API key (que no tiene cuota de suscripcion). Tambien explica
   como recuperar un token caducado.
   Por que es buena: la diferencia entre "no encuentro la clave" y "la clave que encuentro no
   sirve para esto" es justo la diferencia entre un mensaje inutil y un mensaje accionable.
   Y el sondeo con cache y timeout evita que la deteccion bloquee la interfaz.
   Donde esta: `src-tauri/src/gpt.rs` y `src-tauri/src/glm.rs`
   (`decrypt_credential()`, `resolve_api_key()`).

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/api_key.rs`.**
  La idea del diagnostico accionable encaja con el almacen de secretos: cuando falta una
  credencial, el error debe decir cual de las causas es (no existe / existe pero caducada /
  existe pero es de otro tipo / el proveedor no aplica). Concreto: un enum de motivos en el
  almacen, con el remedio en el mensaje, como el README hace con Codex. Ganancia: el usuario
  (y el agente) deja de tener que adivinar.
- **Punto de integracion secundario: `rust-core/src/power_policy.rs` y `rust-core/src/accelerator_policy.rs`.**
  La idea de la observacion con margen y vida de la evidencia se aplica a las predicciones
  energeticas y de aceleracion: el modulo ya deriva `max_turns`, `prefer_local`,
  `allow_heavy` con un motivo numerico. Concreto: anadir a esa politica un
  `EVIDENCE_LIFETIME_MS`-equivalente (las mediciones de bateria y temperatura caducan) y
  un margen declarado, de modo que el agente sepa cuando su politica energetica se baso en datos
  viejos. Ganancia: deja de decidir con observaciones rancias.
- **Tercero: `rust-core/src/agent_core.rs` / `rust-core/src/capability.rs`.**
  La reconciliacion entre "lo que dice el proveedor" y "lo que se ha medido" es la misma
  disciplina que pide el catalogo de capacidades: lo declarado por el modulo (que dice saber
  hacer) frente a lo verificado (su auto-test en verde). Concreto: que `capability.rs`
  distinga `declared` de `verified`, como hace este repo con `AnnouncementKind` y
  `AnnouncementConfirmation`.
- **Tambien: el descubrimiento de credenciales con cache y timeout**
  (`PROBE_CACHE`, `PROBE_TIMEOUT`, `pick_client()`) es un patron util para
  cualquier deteccion en el arranque del daemon, que en Android puede ser lenta.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `src-tauri/src/reset_observation.rs` (`ResetObservation, EVIDENCE_LIFETIME_MS, MAX_SAMPLE_GAP_MS`) -> `rust-core/src/power_policy.rs`
- `src-tauri/src/tibo.rs` (`reconcile, AnnouncementConfirmation`) -> `rust-core/src/capability.rs`
- `src-tauri/src/gpt.rs` (`read_auto_credentials, parse_auth_json, PROBE_CACHE`) -> `rust-core/src/api_key.rs`
- `src-tauri/src/servers.rs` (`AgentMetrics, fetch_metrics`) -> `rust-core/src/accelerator_policy.rs`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Portabilidad del codigo:** puerto directo a `rust-core/src/power_policy.rs`, `rust-core/src/capability.rs`, `rust-core/src/api_key.rs`, `rust-core/src/accelerator_policy.rs`. La adaptacion se limita a la firma publica del proyecto (serde_json::Value), al estilo (comentarios en espanol, identificadores en ingles) y a no anadir dependencias que ya existan.
- **Riesgo de credenciales de terceros:** el repo lee `~/.codex/auth.json` y descifra
  credenciales de GLM (`ENC_PREFIX`, `decrypt_credential()`). MegaDaemon tiene sus
  propias reglas: credenciales en el almacen cifrado, nunca en logs, nunca en el repo. Cualquier
  idea que toque credenciales debe pasar por esa regla.
- **Madurez:** 2 estrellas, 0 issues, creado el 2026-11-01. Proyecto joven. Ademas el dominio es
  doble (cuotas de IA + monitor de servidores), lo que hace que la parte reutilizable sea
  pequeña.
- **Limites del analisis:** se leyeron el README (4.9 KB) y la superficie publica de 11 ficheros
  Rust de 68 (el repo tiene mas, pero solo 11 tienen codigo Rust detectable en el muestreo).
  No se leyeron las implementaciones. El comportamiento exacto de `reconcile()` y de
  `ResetObservation` es NO VERIFICADO.
