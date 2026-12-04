# mocki-toki/exetrouter

- URL: https://github.com/mocki-toki/exetrouter
- License: MIT | Language: Rust | Stars: 2 | Last push: 2026-12-02
- Size: 296 files, 3 MB

## Que es
Router privado autoalojado: tus **suscripciones de ChatGPT Plus o Pro**se convierten en un único endpoint compatible con OpenAI para amigos, herramientas y scripts. Login por OAuth, un **token de router por persona o servicio**, y un panel de terminal para ver el uso. Corre en local o en tu servidor. El dato interesante del README: "clients do not receive your ChatGPT credentials" — el cliente nunca ve las credenciales de ChatGPT, sólo un token del router.

## Stack
Rust en `src/` con `client/tui.rs` (el panel de terminal), `server/transport.rs` (WebSocket), `upstream.rs`, `platform/` (los proveedores y su catálogo), `reset/`, `usage.rs`, `chat.rs`, `affinity.rs`. `nix/` + `flake.nix`, `Dockerfile`, `deploy/`, `prompts/`, `skills/`, `tests/`, y documentos de proceso (`AGENTS.md`, `CLAUDE.md`, `SECURITY.md`, `CONTRIBUTING.md`, `CHANGELOG.md`).

## Arquitectura
- `src/affinity.rs` — la afinidad: `Kind`, `domain`, `validate_value`, `value_digest`, `proof_key`, `issue`, `seal`, `Reference`. Emite una **referencia sellada** con su digest y una clave de prueba.
- `src/platform/` — el catálogo de proveedores y el enrutado; `src/platform/routing_tests.rs` contiene los casos que **son la especificación** del enrutado.
- `src/reset/automatic.rs` — el reset: `Pending`, `digest`, `request_id`, `eligible`, `eligible_metadata`, `authorized`, `automatic_accounts`.
- `src/server/transport.rs` — el transporte WebSocket con deadlines: `ws_retirement_deadline`, `WsLiveness`, `WsInterruption`, `failure_side`.
- `src/usage.rs` — `UsageRow`, `UsageReport`, `UsageBucket`, `UsageEvent`, `begin_request`.
- `src/client/tui.rs` — el panel.

## Las tres mejores ideas
1. **La afinidad se prueba con una referencia sellada, no con una heurística.** `src/affinity.rs` (`issue`, `seal`, `proof_key`, `value_digest`, `Reference`, `validate_value`): la identidad del proyecto o de la cuenta viaja como un valor con digest y prueba. La idea: **la afinidad es una afirmación verificable, y por eso sobrevive a la rotación de claves**. Dónde vive: `src/affinity.rs`.
2. **Los nombres de los tests de enrutado son la especificación, y son legibles sin abrir el código.** `src/platform/routing_tests.rs`: `additive_route_reupgrade_retains_identity_health_secrets_and_never_uses_allowance_as_admission`, `every_eligible_native_subscription_must_be_exhausted_and_owned`, `platform_catalog_is_observed_source_ordered_and_fallback_is_only_for_all_codex_quota`, `project_identity_survives_key_rotation_and_rejects_old_credentials_or_cross_backend_receipts`. La idea: **un banco de tests con nombres en prosa es documentación ejecutable**. Dónde vive: `src/platform/routing_tests.rs`.
3. **El.reset automático es una operación con digest, request_id y elegibilidad comprobada.** `src/reset/automatic.rs` (`Pending`, `digest`, `request_id`, `eligible`, `authorized`): nada se reinicia sin comprobación de elegibilidad y autorización. La idea: **invalidate sólo cuando la prueba lo permite**. Dónde vive: `src/reset/automatic.rs`.

## Qué podría tomar MegaDaemon
- **Afinidad con referencia sellada en el motor de delegación.** `rust-core/src/delegate.rs` (`ProviderAccount`, `AccountStats`, `AccountLearning`) decide qué cuenta sirve una tarea; con una referencia sellada, la "identidad del proyecto" sobrevive a la rotación de claves y se puede auditar. Concreto: `rust-core/src/delegate.rs`.
- **Nombres de test en prosa como especificación ejecutable.** `crates/gates/src/arnes.rs` y los tests de `rust-core/tests/` ya enumeran reglas; escribirlas como frases largas con precondición y consecuencia es la misma disciplina. Concreto: `rust-core/tests/` + `crates/gates/src/arnes.rs`.
- **Un token de router por consumidor, sin exponer las credenciales.** `rust-core/src/api_key.rs` y `service_identity.rs`: los consumidores hablan con el daemon, nunca con el proveedor. Concreto: `rust-core/src/api_key.rs`.
- **Invalidez condicionada a elegibilidad + digest.** Concreto: `rust-core/src/state_dir.rs` + `cache_keepalive.rs`.


**Puerto directo:** `src/affinity.rs` (`proof_key`, `issue`, `seal`, `Reference`, `value_digest`) -> `rust-core/src/delegate.rs` (afinidad con referencia sellada que sobrevive a la rotación de claves).

**Puerto directo:** `src/reset/automatic.rs` (`Pending`, `digest`, `request_id`, `eligible`, `authorized`) -> `rust-core/src/state_dir.rs` (invalidación condicionada a elegibilidad y autorización).

**Puerto directo:** `src/platform/routing_tests.rs` (`additive_route_reupgrade_retains_identity_health_secrets_and_never_uses_allowance_as_admission`) -> `crates/gates/src/arnes.rs` (los nombres de los tests de enrutado son la especificación).

**Puerto directo:** `src/server/transport.rs` (`ws_retirement_deadline`, `WsLiveness`, `WsInterruption`, `failure_side`) -> `rust-core/src/service_bus.rs` (ciclo de vida del transporte con baja programada).

**Puerto directo:** `src/usage.rs` (`UsageRow`, `UsageBucket`, `UsageReport`, `begin_request`) -> `rust-core/src/gasto_datos.rs` (uso por cliente y por ventana).

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`).
- **Compartir credenciales de suscripción con terceros**: el producto ofrece deliberadamente acceso a la cuota de ChatGPT de otra persona. Eso viola los términos de OpenAI y expone la cuenta a abuso. **MegaDaemon no debe implementar nada parecido**; lo transferible es el token de router por consumidor y la afinidad sellada.
- **Producto de 2 estrellas y muy reciente**: nada garantiza estabilidad; el panel de terminal y el catálogo de plataformas son mucho trabajo para poco uso público.
- **Riesgo de seguridad del router**: con tokens por consumidor y OAuth, la gestión de secretos es el producto entero; en MegaDaemon, `secretos.rs` y `cert_vault.rs` son el listón.
- **Dependencias de endpoints internos de OpenAI**: el mismo problema que `planetaryescape/chatgpt-cli`.
