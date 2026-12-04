# roviix/nexus

- URL: https://github.com/roviix/nexus
- License: MIT | Language: Rust (+ TypeScript, Tauri v2) | Stars: 9 | Last push: 2026-12-02
- Size: 710 files (306 `.rs`, 115 `.ts`, 105 `.tsx`), 13 MB

## Que es
Pasarela local "local-first" que agrega suscripciones y API keys de ChatGPT, Claude, Cursor, Kiro, Gemini y Grok y las expone como APIs OpenAI (`/v1/chat/completions`, `/v1/responses`, `/v1/images/generations`) y Anthropic (`/v1/messages`), para que Claude Code, Cursor, Codex CLI, OpenCode, Grok CLI, Pi o DeepSeek Harness se conecten "sin pérdida". Además ofrece un *relay* de Cursor sin parchear el cliente ("zero-patch") y una red P2P descentralizada (`Nexus Mesh`) para prestar capacidad entre pares, con cifrado de extremo a extremo Noise_X. Cliente de escritorio (macOS/Windows) y daemon `nexusd` para Linux/Docker con panel web. El público es el desarrollador con muchas suscripciones que quiere una única puerta de entrada.

## Stack
Rust en workspace: `nexus-core`, `nexus-accounts`, `nexus-chatgpt`, `nexus-claude`, `nexus-antigravity`, `nexus-crsr` (Cursor), `nexus-connect` (el mesh P2P). Tauri v2 para el escritorio, front React/TS, panel `web-admin`. `Noise_X` para E2EE, claves por canal ("子密钥"). CI con releases por plataforma y documentación multi-idioma (incluye `llms.txt`).

## Arquitectura
- Un crate **por proveedor** (`nexus-chatgpt`, `nexus-claude`, `nexus-antigravity`, `nexus-crsr`) y uno de **cuentas** (`nexus-accounts`): laNormalización de cada suscripción vive aislada en su crate.
- `nexus-core/` — el núcleo común (7 ficheros).
- `nexus-connect/` — la capa de red entre pares (10 ficheros + ejemplos).
- `apps/desktop/` (Tauri + `ui-preview/`) y `web-admin/` — las superficies de control.
- `apps/` con builds macOS/Windows y `nexusd` sin cabeza para Linux/Docker.

## Las tres mejores ideas
1. **Un crate por proveedor de suscripción, con las cuentas en otro crate.** `nexus-chatgpt`, `nexus-claude`, `nexus-antigravity`, `nexus-crsr` encapsulan cada dialecto; `nexus-accounts` gestiona el ciclo de vida de las cuentas; `nexus-core` sólo lo común. La idea: **añadir un proveedor nuevo es un crate nuevo**, no un `if` en el centro. Dónde vive: raíz del workspace y `crates/nexus-*/`.
2. **Prestar capacidad entre pares con cifrado de extremo a extremo y sin servidor.** `nexus-connect/` implementa el mesh P2P con Noise_X: el tráfico de control y de credenciales va cifrado de nodo a nodo, y el pool se comporta como una bolsa de capacidadcq. La idea: **la capacidad ociosa de una flota es un recurso, y se puede compartir sin un intermediario de confianza**. Dónde vive: `crates/nexus-connect/`.
3. **Interoperar sin tocar el cliente ("zero-patch").** El relay de Cursor y los endpoints OpenAI/Anthropic evitan parchear la aplicación del usuario: se cambia la URL base y ya está. La idea: **la compatibilidad se consigue en la frontera, no dentro de la herramienta de terceros**. Dónde vive: `apps/desktop/src-tauri/` (configuración de endpoints) y `crates/nexus-core/`.

## Qué podría tomar MegaDaemon
- **El crate `nexus-antigravity` es un pariente directo del puente de Antigravity.** MegaDaemon ya tiene `rust-core/src/antigravity_gateway.rs`, `antigravity_endpoint.rs`, `antigravity_bridge.rs`, `antigravity_model.rs`, `antigravity_sessions.rs` y `antigravity_intercept.rs`. La estructura "un crate por backend, el núcleo común sólo con lo común" es la misma que `rust-core/src/agent_adapters.rs` + `llm_gateway.rs`, y podría formalizarse en un crate `crates/antigravity` si el backend creciera. Concreto: `rust-core/src/antigravity_*.rs` → posible `crates/antigravity`.
- **El mesh P2P con cifrado y sin servidor.** `rust-core/src/mesh.rs` y `peers.rs` ya existen; la idea de "bolsa de capacidad entre pares" con E2EE es la versión ambitious del enjambre de MegaDaemon. Concreto: `rust-core/src/mesh.rs` + `rust-core/src/service_identity.rs`.
- **Sub-claves por canal.** El README muestra "子密钥" (sub-claves) por canal: una clave de un canal distinto para cada uso (CLI, app, integración), lo que permite revocar un canal sin tocar los demás. MegaDaemon tiene `rust-core/src/api_key.rs`, `credenciales.rs` y `api_registry.rs`. Concreto: `rust-core/src/api_key.rs`.
- **`llms.txt` y documentación por idiomas.** MegaDaemon tiene `rust-core/src/i18n.rs` e `i18n/` en la raíz; el fichero `llms.txt` es un patrón barato para que un agente sepa qué es el proyecto. Concreto: `rust-core/src/i18n.rs` + `docs/`.


**Puerto directo:** `crates/nexus-gateway/src/provider/wire.rs` (`dialect_of`, `translate`, `sanitize_anthropic_thinking_blocks`, `is_passthrough`) -> `rust-core/src/llm_gateway.rs` (traducción de dialectos con sanitizado de bloques de razonamiento).

**Puerto directo:** `crates/nexus-accounts/src/usage.rs` (`AccountUsage`, `UsageWindow`, `PlanRegime`, `plan_regime`) -> `rust-core/src/quota_guard.rs` (cuota por cuenta y por ventana, con el régimen del plan).

**Puerto directo:** `crates/nexus-antigravity/src/protocol.rs` (`sanitize_foreign_system_prompt`, `should_try_next_endpoint`, `detect_system_proxy`, `is_sandbox_geo_block`) -> `rust-core/src/antigravity_endpoint.rs` (reintento de endpoint y detección de bloqueo geográfico).

**Puerto directo:** `crates/nexus-gateway/src/server.rs` (`ResponseTurnCache`, `scoped_model`, `channel_multiplier_bps`) -> `rust-core/src/cache_keepalive.rs` (caché de respuestas por turno y modelo acotado por canal).

**Puerto directo:** `crates/nexus-mesh/src/lib.rs` (`apply_limits`, `resolve_peer_by_prefix`, `clean_name`) -> `rust-core/src/mesh.rs` (límites por par y resolución de homónimos en la malla).

**Ya está en código:** `rust-core/src/regimen_cuenta.rs` (commit `ed5cc41`), 7 tests propios en verde (crate aislado); destino `rust-core/src/quota_guard.rs`. Regimen de cuota: una cuenta con ciclo corto y un solo cubo no se mide como una mensual con dos cubos; el regimen se deduce del plan, de los cubos y de la duracion del ciclo.

**Ya está en código:** `rust-core/src/dialecto_proveedor.rs` (commit `ed5cc41`), 8 tests propios en verde (crate aislado); destino `rust-core/src/llm_gateway.rs`. Dialecto de proveedor: si la peticion ya habla el dialecto del destino, se reenvia sin traducir; y los bloques `thinking` con la firma de otro proveedor se limpian (si no queda nada mas, el pensamiento pasa a texto plano).

**Ya está en código:** `rust-core/src/dialecto_proveedor.rs` (commit `ed5cc41`), 8 tests propios en verde (crate aislado); destino `rust-core/src/llm_gateway.rs`. dialecto de proveedor: passthrough sin traducir y limpieza de bloques thinking con firma invalida

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`).
- **Riesgo legal y de ToS (el más importante)**: prestar y tomar prestadas cuentas de suscripción (el "号池") viola los términos de Anthropic, OpenAI y Google en la mayoría de los casos, y expone credenciales de terceros. **MegaDaemon no debe construir esto**: el repo se documenta como análisis y sólo se toman las ideas estructurales (crate por proveedor, sub-claves, interoperar en la frontera).
- **Riesgo de seguridad muy alto**: un pool P2P de credenciales cifrados es un objetivo atractivo (ataques de reenvío, mezcla de cuentas, metadatos). MegaDaemon tiene `secretos.rs`, `cert_vault.rs` y `signing.rs`; cualquier versión de esta idea dentro del proyecto tendría que pasar por `crates/gates/src/propietario.rs` y por una revisión de seguridad explícita.
- **Madurez**: 9 estrellas, sin tags visibles de estabilidad; los README alternan chino e inglés y el producto está en movimiento. Las ideas de arquitectura (separación por proveedor, sub-claves) son sólidas; el resto es ruido.
- **Multi-plataforma**: mantener tres sistemas (escritorio, `nexusd`, web-admin) multiplica el trabajo; en MegaDaemon, que ya tiene host + móvil + web, esa duplicación sería fatal.
