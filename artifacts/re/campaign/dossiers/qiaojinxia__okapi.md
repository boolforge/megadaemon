# qiaojinxia/okapi

- URL: https://github.com/qiaojinxia/okapi
- License: AGPL-3.0 | Language: Rust | Stars: 2 | Last push: 2026-11-28T13:34:34Z
- Size: 2224 files

## Que es
Okapi: gateway de API de IA autoalojado en Rust. Un único endpoint compatible con OpenAI, Anthropic (/v1/messages), Gemini y Responses delante de muchos proveedores (OpenAI, Anthropic, Gemini, Azure, Bedrock, Vertex), con scheduling orquestable, **verificación de que el upstream es realmente el modelo que dice**, y una facturación que se puede explicar centavo a centavo. Incluye consola de administración y portal de usuario.

## Stack
Rust (~10 MB) con binario único, PostgreSQL (y ClickHouse opcional para el archivo de conversaciones), Lua, Dockerfiles. `.sqlx/` con las consultas compiladas offline (cada query verificada y versionada). Frontend TypeScript/CSS. Skills en `.cursor/skills/` (`add-provider`, `billing-safety-review`, `i18n-audit`). CI con badge.

## Arquitectura
- Entrada multi-protocolo: OpenAI, Anthropic `/v1/messages`, Gemini y Responses; normalización de `reasoning_effort`/`thinking`/`reasoning:{…}` a una instrucción interna y expansión al dialecto del canal, conservando los puntos de `cache_control` al cruzar protocolos.
- Pool de canales con **documento de política versionado** por pool (multi-salto de degradación, reglas condicionales, canary, guardarraíles, degradación por calidad), con **Dry-Run** antes de guardar para comparar la ruta nueva con la anterior sin afectar al tráfico.
- Verificación de upstream en tres capas: protocolo y capacidades, huella del tokenizador y huella de comportamiento, para detectar modelos "suplantados" (modelos reetiquetados o sustituidos).
- Facturación: cada partida se puede abrir como una ecuación (precio × cantidad × multiplicador × divisa), con revisión de seguridad de la facturación como skill.
- Auditoría: IP de origen, User-Agent, Trace ID y credencial de operación; comparación campo a campo antes/después y **snapshot antes de borrar**.
- Sesión pegajosa en tres capas, failover antes del primer byte, cooldown por modelo y backoff ante 529, degradación automática de claves de baja calidad.

## Las tres mejores ideas
1. **Política de routing versionada y comparable antes de aplicarla.** Cada pool tiene un documento de política versionado (degradación multi-salto, reglas condicionales, canary, guardarraíles, degradación por calidad) y, antes de guardarlo, un **Dry-Run** que muestra la nueva orden de candidatos y la compara con la anterior sin tocar el tráfico. Por qué es buena idea: cambiar el enrutado en producción es la operación más arriesgada de un gateway; poder ver el diff de la decisión antes de aplicarlo es lo que la hace segura. DÓNDE: `crates/` (pool de canales y centro de políticas), documentado en el README (`«orquestable»`).
2. **Verificar que el proveedor es el modelo que dice, en tres capas.** «verificación de modelo»: (a) protocolo y capacidades, (b) huella del tokenizador, (c) huella de comportamiento; sirve para detectar modelos reetiquetados o sustituidos. Por qué es buena idea: en un mercado de relays hay proveedores que venden un modelo distinto al anunciado; la verificación por comportamiento y tokenización es barata comparada con el coste de descubrirlo por sus consecuencias. DÓNDE: la sección «el el upstream puede verificarse» del README y el módulo de verificación de canales.
3. **Auditoría con diff campo a campo y snapshot previo al borrado.** El log de auditoría registra IP de origen, User-Agent, Trace ID y la credencial usada; los cambios se comparan campo a campo antes/después; **antes de borrar se deja un snapshot**; las denegaciones por falta de permisos y las acciones automáticas del panel también dejan rastro; y es paginable y exportable a CSV/JSON. Por qué es buena idea: es la diferencia entre "registré que algo pasó" y "puedo demostrar qué cambió y por qué", que es exactamente lo que pide la directiva de unsafe/calidad de MegaDaemon. DÓNDE: `«mejora de la auditoría»` en el README.

## Qué podría tomar MegaDaemon
- **Política de routing versionada con dry-run** para `rust-core/src/llm_gateway.rs`, `antigravity_gateway.rs` y `quota_guard.rs`: el daemon debería poder mostrar "con la política nueva, este tráfico iría a estos upstreams en este orden" sin aplicarla. Es la forma de hacer auditable el cambio de enrutado en el móvil.
- **Sesión pegajosa en tres capas** para `rust-core/src/acp_sesion_store.rs` y `antigravity_sessions.rs`: la sesión debe ir al mismo upstream (mismo canal, misma región, mismo modelo) salvo que haya que migrarla; es lo que hace que los caches del proveedor sirvan de algo.
- **Auditoría con diff campo a campo y snapshot antes de borrar** en `rust-core/src/logs.rs` / `telemetria.rs` / `gates.rs`: cada cambio de configuración o de credencial deja el antes y el después, y todo borrado deja un snapshot verificable.
- **Facturación explicable como ecuación** para `quota_guard.rs` y los informes de coste: cada línea de gasto debe poder abrirse como "precio × cantidad × multiplicador × divisa", con una skill de revisión de seguridad de la facturación (`.cursor/skills/billing-safety-review`) como control.
- **`.sqlx/` con las consultas verificadas offline** (`.sqlx/query-<hash>.json`): cada query SQL tiene su fichero de verificación; es una forma de versionar el acceso a base de datos que también sirve para el store de sesiones.

- **Puerto directo:** `crates/okapi-gateway/src/chat/routing.rs` (`eligible_candidates / recovery_secs / forecast_shape`) -> `rust-core/src/provider_retry.rs`.
- **Puerto directo:** `crates/okapi-gateway/src/routing_prefs.rs` (`RoutingPrefs / MaxPrice / parse`) -> `rust-core/src/provider_catalog.rs`.
- **Puerto directo:** `crates/okapi-console/src/activity.rs` (`ActivityQuery / my_activity`) -> `rust-core/src/logs.rs`.
- **Puerto directo:** `crates/okapi-api/src/token_usage/envelope.rs` (`envelope / usage_from_chat`) -> `rust-core/src/gasto_datos.rs`.

## Riesgos

- **AGPL-3.0:** el fichero se copia pero el conjunto enlazado queda copyleft: hay que decirlo en la licencia del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Producto comercial de relay con pagos y cupones**: gran parte del repo (consola, portal, pagos, planes) no aplica a un daemon personal; el valor está en routing, verificación y auditoría.
- **2224 ficheros** y ~10 MB de Rust: hay que entrar por los módulos de routing/auditoría, no por el catálogo de providers.
- **Postgres + ClickHouse + Lua**: stack pesado para un daemon en un móvil; las ideas se trasladan, la arquitectura no.
