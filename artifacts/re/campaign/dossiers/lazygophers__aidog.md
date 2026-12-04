# lazygophers/aidog

- URL: https://github.com/lazygophers/aidog
- License: AGPL-3.0 | Language: Rust | Stars: 13 | Last push: 2026-12-03T17:33:41Z
- Size: 12178 files

## Que es
AiDog: gateway de escritorio (Tauri) que gestiona en local las credenciales y plataformas de IA y **enruta** las peticiones de Claude Code, Codex, pi u otros clientes compatibles al proveedor elegido. Añade agrupación de clientes, mapeo de modelos, middleware, registro de peticiones, estimación de coste y quotas, y una interfaz de gestión con MCP Servers y Skills.

## Stack
Monorepo Rust con Tauri v2: `src-tauri/crates/` es un workspace con crates separados (`aidog_adapter`, `aidog_core`, `aidog_db`, `aidog_kernel`, …). Frontend React/TS en `src/` con Tailwind (`design/tokens/tokens.json`). `yarn tauri dev` / `yarn tauri build`. Tests con cargo-nextest (`src-tauri/.config/nextest.toml`). Documentación en `docs/` (incluye ADRs en `docs/adr/`) y sitio propio. i18n multilingüe (9 READMEs) y un `.claude/` con skills, agentes y reglas.

## Arquitectura
- `src-tauri/crates/aidog_adapter/`: la capa de protocolo. `platform/trait_def.rs` (trait `PlatformAdapter`), `platform/registry.rs` (registro code → adapter), `platform/hooks.rs` (hooks de diferencia), `converter/` (conversión request/response/SSE), `protocols/` (variantes de protocolo), `dsml.rs`, `quota/`.
- `src-tauri/crates/aidog_core/src/gateway/`: el núcleo del gateway — `billing.rs`, `estimate/` (algo, anchors, backoff, calendar, model, rate_limit), `import_export/`, `codex.rs`, `claude_integration.rs`, `db/`, `http_client.rs`.
- `src-tauri/src/` (`app_setup.rs`, `commands.rs`, `ui_window.rs`, `popover_window.rs`, `startup.rs`, `update_relaunch.rs`, `deep_link.rs`): shell Tauri.
- `src-tauri/capabilities/`: permisos Tauri, incluido `mitm-ca.json` (autoridad CA para interceptación).
- `.claude/skills/` y `.claude/rules/`: el propio repo usa agentes (skills `aidog-issue-runner`, `aidog-add-platform`, `aidog-release`, `aidog-db-migration`) y reglas por área.
- `docs/adr/`: decisiones de arquitectura registradas (p. ej. `0012-gateway-executed-server-tools.md`).

## Las tres mejores ideas
1. **"Base de familia" como composición de trait + overrides de diferencia.** En `src-tauri/crates/aidog_adapter/src/platform/trait_def.rs`, `PlatformAdapter` define cuatro interfaces base (construir request, parsear respuesta, parsear frame SSE, clasificar error) **con implementación por defecto** que delega en las funciones libres de `converter/` y `platform/hooks.rs`; las diferencias por plataforma se implementan sobrescribiendo sólo lo que cambia (p. ej. la familia Kimi en `platform/registry.rs` cubre kimi/kimi_en/kimi_coding, y cada familia reimplementa los cuatro hooks). Por qué es buena: el 90% del comportamiento es genérico y sólo el 10% es específico; así, añadir un proveedor nuevo es escribir 20 líneas de override, no un fork del pipeline. DÓNDE: `platform/trait_def.rs` (trait), `platform/registry.rs` (familias y miembros), `platform/hooks.rs` (hooks).
2. **Test de puerta que obliga a registrar *todos* los plataformas del catálogo.** La cabecera de `platform/registry.rs` declara que la prueba de gate `every_registry_platform_has_adapter_registration` garantiza que todo code del registry (incluidos los que no tienen endpoints por defecto, como devin/newapi/passthrough) tenga su registro, y que el fallo se reporta agregando todos los faltantes de una vez; en runtime, `adapter_for` cae al adaptador genérico para los códigos no registrados. Por qué es buena: es un gate de completitud *estructural*, no un recordatorio; y el fallback genérico evita el fallo duro ante un protocolo no previsto. DÓNDE: `src-tauri/crates/aidog_adapter/src/platform/registry.rs` (gate `every_registry_platform_has_adapter_registration`).
3. **Protocolo escrito para el trabajo multi-agente: atribución de "falsos rojos" antes de tocar código.** `.claude/skills/aidog-issue-runner/references/gate-and-dispatch.md` define un orden de diagnóstico de gates rojos falsos (rebuild concurrente → build-script con artefactos obsoletos → variables `HTTP_PROXY` del entorno → aserciones de temporización → cambios de fixture de otra sesión → hunks fuera de alcance) y dos puntos ciegos de "falso verde" (el de comandos: clippy con `--all-targets -D warnings`, `cargo test --workspace`, `make lint` entero; el de crates: los subconjuntos de gate hay que completarlos por flujo de datos). Por qué es buena: en un repo con muchos agentes, la causa nº1 de tiempo perdido no es el bug sino atribuir mal un rojo. DÓNDE: `.claude/skills/aidog-issue-runner/references/gate-and-dispatch.md`, `.claude/rules/shared-worktree.md`, `.claude/rules/parallel-implement.md`.

## Qué podría tomar MegaDaemon
- **Reescribir `rust-core/src/provider_catalog.rs` + `llm_gateway.rs` con el patrón base-de-familia**: hoy el catálogo de proveedores y el gateway no comparten un contrato de adaptador único. Un trait `ProviderAdapter` con cuatro métodos base (construir request, parsear respuesta, parsear SSE, clasificar error) y overrides por familia (Anthropic, OpenAI, Gemini, `antigravity_endpoint.rs`) replicaría la estructura de `aidog_adapter`, reutilizando el equivalente de `converter/` para la parte genérica.
- **Gate de completitud del catálogo**: MegaDaemon tiene `rust-core/src/gates.rs`; podría añadir un gate que verifique que *todo* code de `provider_catalog.rs` y de `model_catalog.rs` tiene su adaptador registrado, con reporte agregado de los que faltan y fallback genérico en runtime.
- **Protocolo de "falso rojo / falso verde" para la flota de agentes**: en `rust-core/src/agent_motor.rs` y en las reglas de trabajo del repo, adoptar la tabla de diagnóstico del `gate-and-dispatch.md` (orden de causas, comandos de gate completos, `env -u HTTP_PROXY`) como checklist obligatorio antes de tocar código. Es la misma clase de problema ya registrada en la directiva de unsafe/calidad de MegaDaemon.
- **Separar el "estimator de coste" de la "facturación real"**: `aidog_core/src/gateway/estimate/` (algo, anchors, backoff, calendar, rate_limit) es un módulo de estimación con su propia base de datos, separado de `billing.rs`; en MegaDaemon el equivalente sería `rust-core/src/quota_guard.rs` + `telemetria.rs`.

- **Puerto directo:** `src-tauri/crates/aidog_adapter/src/platform/trait_def.rs` (`PlatformAdapter`) -> `rust-core/src/provider_catalog.rs`.
- **Puerto directo:** `src-tauri/crates/aidog_adapter/src/platform/registry.rs` (`adapter_for`) -> `rust-core/src/provider_catalog.rs`.
- **Puerto directo:** `src-tauri/crates/aidog_adapter/src/platform/registry.rs` (`every_registry_platform_has_adapter_registration`) -> `rust-core/src/gates.rs`.
- **Puerto directo:** `src-tauri/crates/aidog_adapter/src/converter/mod.rs` (`convert_request / convert_response / parse_sse`) -> `rust-core/src/llm_gateway.rs`.

## Riesgos

- **AGPL-3.0:** el fichero se copia pero el conjunto enlazado queda copyleft: hay que decirlo en la licencia del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Repo enorme y activo** (12178 ficheros, ~10 MB de Rust): la arquitectura es buena pero el coste de estudiarla a fondo es alto; el valor está en el patrón del adaptador, no en el resto.
- **Chinese-first**: documentación, i18n y mensajes en chino simplificado; traducir las ideas al resto es trabajo extra.
- **Funcionalidades de alto riesgo** (MITM con CA propia en `capabilities/mitm-ca.json`, headless kernel con interfaz de administración): no son ideas para MegaDaemon, son superficie de ataque.
