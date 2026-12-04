# dhkts1/tcr

- URL: https://github.com/dhkts1/tcr
- License: PolyForm Noncommercial (NOASSERTION en la API) | Language: Rust (+ Swift para la app macOS) | Stars: 25 | Last push: 2026-11-27
- Size: 1038 files (516 `.rs`, 309 `.swift`, 79 `.sh`, 18 `.py`), 31 MB

## Que es
"Team Capacity Router": un proxy local que reparte las peticiones de Claude Code y del `codex` CLI entre **varias cuentas de suscripción**, decidiendo por lo que queda de cuota en cada ventana, manteniendo cada conversación **anclada a la cuenta cuya caché de prompt está caliente** y enseñando en una app de barra de menú (TcrBar) el uso y lo que el tráfico de Claude habría costado. Añade una malla de pares (peer mesh) con Noise para compartir capacidad entre máquinas. El público es el equipo que ha bought varias cuentas y quiere gastarlas sin desperdiciar ni caducar.

## Stack
Rust para el proxy y los crates (`tcr-fan`, `tcr-fan-helper`, `tcr-fdpass`, `tcr-peer-wire`, `tcr-smc`, `tcr-status-wire`) y **Swift** para la app macOS (`apps/macos/`, con `design-tokens/` y 19 scripts de build). `apps/macos/LaunchDaemons/` para el servicio en arranque. `.githooks/` con librerías propias. Dependencias externas mínimas: el proxy habla HTTP con TLS del sistema. Documentación extensa (`docs/`) y sitio propio.

## Arquitectura
- `src/proxy/` — el núcleo: `mod.rs` (`SessionKey`, `InterceptedHost`, `ladder`, `classify_transient_429`, `is_request_scoped_429`, `max_attempts_for`, `jittered_quota_hold`, `TransportFailureReason`), `server/mod.rs` (`ServerHandle`, `drain_connections`, `shutdown_ledger_within`, `flush_cache_finally`, `StandDown`, `ServeOutcome`), `mitm`, `routing`.
- `src/manager/` — el estado de las cuentas: `freshness/refresh.rs` (`ensure_fresh`, `refresh_plan`, `cooldown_deadline`, `TokenRefresher`, `persist_codex_sync_state`), `sessions/bound_tokens.rs` (`BoundTokenMap`, `ShardedBoundTokens`, `shard_of`, `rebind`, `prune`).
- `src/base/config/` — la configuración y las credenciales: `tokens.rs` (`merge_tokens`, `plan_merge`, `MergeReport`, `SkippedEntry`, `SkipReason`, `warn_unpersisted`) y `load.rs` (`migrate_duplicate_names`, `plan_renames`, `unusable_account`, `skip` de cuentas inservibles).
- `src/peer/` — la malla: `noise.rs` (`Handshake`, `pin_check`, `six_digit_code`, `pairing_code`, `nonce_commitment`, `PinRefusal`), `discovery.rs` (beacons mDNS-like con `current_stamp_minute`), `state.rs` (`LeaseRow`, `PathTraffic`, `TailnetRoute`), `tunnel/egress.rs` (`PinnedEgress`, `retry_through_peer`, `CarryMiss`).

## Las tres mejores ideas
1. **Enrutar por la cuota que caduca antes, no por el turno.** El router lee las ventanas de cinco horas, semanal y semanal-por-modelo de cada cuenta y gasta primero la cuota que **se reinicia antes**, para que no expire sin usar. La idea: **laScheduling de capacidad se optimiza sobre el reloj de reinicio**, no sobre el reparto uniforme. Dónde vive: `src/proxy/mod.rs` (`ladder`, `jittered_quota_hold`) y `src/manager/freshness/refresh.rs` (`refresh_plan`, `cooldown_deadline`).
2. **Anclar la conversación a la cuenta con la caché caliente, y medirlo.** Una conversación que cambia de cuenta empieza fría y su siguiente petición paga "al menos 12,5 veces más" por la parte cacheada del prompt; por eso cada sesión queda fijada a una cuenta y allí se queda. El autor publica su métrica: **97,6 % de los tokens de prompt leídos de caché** en 30 días de tráfico. La idea: la afinidad por caché es una decisión de diseño **medida**, no una intuición. Dónde vive: `src/proxy/mod.rs` (`SessionKey`) y `src/manager/sessions/bound_tokens.rs` (`BoundTokenMap`, `rebind`).
3. **Verificar la identidad del par con un código de seis dígitos.** `src/peer/noise.rs` implementa el handshake Noise con `pin_check`, `six_digit_code`, `pairing_code`, `nonce_commitment` y `fold_to_six_digits`, y un `PinRefusal` cuando la comprobación no cuadra. La idea: **la verificación de identidad entre máquinas se resuelve con algo que una persona puede comparar**, como en una app de mensajería. Dónde vive: `src/peer/noise.rs`.

## Qué podría tomar MegaDaemon
- **Regla "gasta lo que antes caduca" en el motor de delegación.** `rust-core/src/delegate.rs` tiene `ProviderAccount`, `AccountStats`, `AccountLearning` y `Adjustment`; `rust-core/src/quota_guard.rs` tiene `Ventana` y `Nivel`. Adoptar la política "elegir la cuenta cuya cuota se reinicia antes" (con el jitter para no golpear a la vez) es un cambio pequeño y de alto rendimiento. Concreto: `rust-core/src/delegate.rs`.
- **Afinidad por caché con métrica publicada.** La misma idea, aplicada al prefijo de prompt en lugar de a la conversación entera. MegaDaemon podría medir "tokens de prompt leídos de caché" y usarlo como señal en el `Adjustment`. Concreto: `rust-core/src/delegate.rs` + `rust-core/src/gasto_datos.rs`.
- **Clasificar el 429 antes de reintentar.** `classify_transient_429`, `is_request_scoped_429`, `max_attempts_for`: un 429 de cuota (ventana) y un 429 de petición (un solo modelo) exigen estrategias distintas. MegaDaemon tiene `rust-core/src/provider_retry.rs` y `quota_guard.rs`. Concreto: `rust-core/src/provider_retry.rs`.
- **Verificación de par con código corto.** `rust-core/src/mesh.rs` y `service_identity.rs`: el handshake del enjambre podría usar el mismo patrón (código de seis dígitos + comprobación de pin) en lugar de una PKI ciega. Concreto: `rust-core/src/mesh.rs`.
- **Fusión de credenciales con informe explícito.** `src/base/config/tokens.rs` (`plan_merge`, `MergeReport`, `SkippedEntry`, `SkipReason`, `warn_unpersisted`) fusiona tokens y **reporta qué se saltó y por qué**. MegaDaemon tiene `rust-core/src/credenciales.rs` y `api_key.rs`. Concreto: `rust-core/src/credenciales.rs`.


**Puerto directo:** `src/proxy/mod.rs` (`SessionKey`, `is_request_scoped_429`, `max_attempts_for`, `jittered_quota_hold`) -> `rust-core/src/delegate.rs` (anclar la conversación a una cuenta y clasificar el 429 antes de reintentar).

**Puerto directo:** `src/manager/freshness/refresh.rs` (`refresh_plan`, `cooldown_deadline`, `ensure_fresh`, `TokenRefresher`) -> `rust-core/src/quota_guard.rs` (gastar primero la cuota que caduca antes).

**Puerto directo:** `src/manager/sessions/bound_tokens.rs` (`BoundTokenMap`, `ShardedBoundTokens`, `rebind`, `prune`) -> `rust-core/src/subagentes.rs` (tokens de sesión por conversación, con reenganche y poda).

**Puerto directo:** `src/peer/noise.rs` (`pin_check`, `six_digit_code`, `pairing_code`, `PinRefusal`) -> `rust-core/src/mesh.rs` (verificar la identidad del par con un código de seis dígitos).

**Puerto directo:** `src/base/config/tokens.rs` (`merge_tokens`, `plan_merge`, `MergeReport`, `SkippedEntry`) -> `rust-core/src/credenciales.rs` (fusión de credenciales con informe de lo saltado y el porqué).

**Ya está en código:** `rust-core/src/cuota_reintento.rs` (commit `ed5cc41`), 6 tests propios en verde (crate aislado); destino `rust-core/src/delegate.rs`. Reintento de cuota: un 429 sin guia en una llamada CON `beta=true` es de la cuenta (se rota); sin esa marca es de la peticion (no arregla rotar). La retencion lleva jitter para que las cuentas no caigan a la vez.

**Ya está en código:** `rust-core/src/cuota_reintento.rs` (commit `ed5cc41`), 6 tests propios en verde (crate aislado); destino `rust-core/src/delegate.rs`. 429 de peticion frente a 429 de cuenta, intentos y retencion con jitter

## Riesgos
- **Licencia PolyForm Noncommercial** en el fichero `LICENSE` (NOASSERTION en la API): uso con condiciones, hay que leer el fichero antes de portar; no es un puerto directo sin más. Impone uso no comercial, que es condición del despliegue.
- **Riesgo de credenciales y de cuentas compartidas**: el proxy distribuye el tráfico de varias cuentas de suscripción; combinado con la malla de pares, las credenciales viajan. La idea de la malla entre pares, en manos de MegaDaemon, tocaría `secretos.rs` y `cert_vault.rs` y tendría que pasar el gate de PI.
- **Comportamiento no estándar**: mantener cada conversación anclada a una cuenta puede chocar con las reglas de los proveedores (que pueden ver tráfico entre cuentas). Es un riesgo de cuenta, no de código.
- **Dependencia de Swift y macOS**: la mitad del repo es la app de barra de menú; el núcleo Rust es portable, la app no.
- **Madurez**: 25 estrellas, push de hace días, `docs/` con mucho detalle pero sin issue tracker público equivalente. Verificar la lógica de ventanas de cuota contra la documentación oficial del proveedor antes de copiar ninguna idea de negocio.
