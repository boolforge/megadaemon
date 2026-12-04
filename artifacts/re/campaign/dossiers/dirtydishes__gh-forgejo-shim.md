# dirtydishes/gh-forgejo-shim

- URL: https://github.com/dirtydishes/gh-forgejo-shim
- License: MIT | Language: Rust | Stars: 9 | Last push: 2026-12-03
- Size: 823 files (129 `.rs`, 210 `.json`, 108 `.graphql`, 61 `.stdout/`.stderr/`.exit` de capturas), 5,5 MB

## Que es
Un *shim* que hace que las herramientas de IA que hablan con la API de GitHub (ChatGPT desktop con Codex, Claude, ChatGPT) funcionen contra un servidor **Forgejo**: el shim intercepta las llamadas del `gh` (el CLI de GitHub) y las responde con datos de tu Forgejo, dejando intactos tus repos de GitHub. Así aparecen en el panel lateral los iconos de estado de PR, los comentarios de revisión, los checks de CI y el botón de merge. El público es quien usa Forgejo y quiere trabajar con agentes dentro de repos autoalojados.

## Stack
Rust en tres crates: `gh-forgejo-shim` (el binario y el enrutado), `fga-server` (el servidor que habla con Forgejo) y `fga-core` (modelo, caché, tipos). `gh` se invoca como proceso externo y se captura. Dependencias del contrato de la API GraphQL de Forgejo (`.graphql`, 108 ficheros). Banco de pruebas propio: `contract/cases/` (83 casos), `fixtures/clients/` (9 clientes reales) y `docs/audits/`. El README se declara **beta** y publica los "known gaps".

## Arquitectura
- `crates/gh-forgejo-shim/src/routing.rs` — el enrutado: `RouteKind`, `RouteDecision`, `decide_route`, `decide_invocation_route`, `forgejo_in_reach`, `route_by_target`, `uses_repo_placeholder`, `runs_on_its_own`, `delegate`, `refuse`. Decide si una invocación concreta va a Forgejo o al `gh` real, **por invocación y no por host**.
- `crates/gh-forgejo-shim/src/normalize.rs` — la traducción de modelo: `normalize_pull`, `with_status_check_rollup`, `filter_supported_fields`, `apply_simple_jq`, `render_json_or_jq`. Convierte la respuesta de Forgejo al superconjunto que GitHub devuelve y soporta el subconjunto de `--jq` que los clientes usan.
- `crates/gh-forgejo-shim/src/read_only.rs` / `forgejo.rs` — el cliente: `ForgejoApi`, `ForgejoClient`, `RepoRef`, `create_pull`, `list_commit_statuses`, `get_branch_protection`, `get_pull_diff`.
- `crates/gh-forgejo-shim/src/trace.rs` — la traza con redacción: `redact_argv`, `redact_text`, `redact_url_credentials`, `redact_sensitive_key_values`, `is_sensitive_key`.
- `crates/gh-forgejo-shim/src/doctor.rs` — el diagnóstico: `Check`, `run_checks`, `token_scopes_check`, `routes_to_forgejo`, `in_gh_hosts_yml`.
- `crates/gh-forgejo-shim/src/bootstrap.rs` — la instalación con **plan** (`RepoPlan`, `plan_repo`, `allowlist_clause`, `dry_run_shim_check`).
- `crates/fga-core/src/map/` — el mapeo de estados de PR y revisiones.

## Las tres mejores ideas
1. **Cada regla de mapeo es una TABLA con nombre, y las tablas son el banco de pruebas.** `crates/fga-core/src/map/tests.rs` nombra sus casos como `pull_state_draft_and_mergeability_table`, `review_decision_counts_only_official_reviews_like_forgejo`, `unknown_mergeability_precedes_draft_and_protection_rules`, `latest_context_uses_updated_at_then_id_even_if_unsorted`. La idea: **el nombre del test es la especificación**, y cuando una regla cambia se ve exactamente qué regla cambió. Dónde vive: `crates/fga-core/src/map/tests.rs`.
2. **Enrutar por invocación, no por host.** `routing.rs` decide con `decide_invocation_route` si esa llamada concreta va a Forgejo o al `gh` real, usando `uses_repo_placeholder`, `runs_on_its_own` y `forgejo_in_reach`. La idea: en un mundo con varios hosts, la decisión se toma por *intención de la llamada*, no por una variable global. Dónde vive: `crates/gh-forgejo-shim/src/routing.rs`.
3. **Instalación con plan y comprobación en seco.** `bootstrap.rs` (`RepoPlan`, `plan_repo`, `dry_run_shim_check`, `planned_path_check`, `real_gh_check`) **primero dice qué va a tocar** y luego lo hace; el README promete además un *rollback* que "sólo elimina los ficheros del shim". La idea: toda mutación del entorno de otra herramienta pasa por un plan revisable. Dónde vive: `crates/gh-forgejo-shim/src/bootstrap.rs`.

## Qué podría tomar MegaDaemon
- **Tablas con nombre como especificación ejecutable.** MegaDaemon tiene gates con catálogo (`crates/gates/src/arnes.rs`, `parsear_catalogo`, `comparar_catalogos`) y una directiva de *unsafe* medida. Adoptar el patrón de "cada regla es una tabla con nombre, y los tests son las tablas" haría auditable el catálogo de reglas. Concreto: `crates/gates/src/arnes.rs` + `crates/gates/src/propietario.rs`.
- **Redacción de trazas que reconoce formas de secreto.** `trace.rs` (`redact_sensitive_key_values`, `redact_url_credentials`, `is_sensitive_key`) más la advertencia honesta del README ("la redacción oculta la mayoría de las credenciales, no todas las formas"). MegaDaemon tiene `rust-core/src/redact_forma.rs` y `crates/redact/`: el mismoReads. Concreto: `rust-core/src/redact_forma.rs` + `rust-core/src/logs.rs`.
- **Un doctor con checks nombrados y estado.** `doctor.rs` (`Check`, `CheckStatus`, `run_checks`, `has_failures`, `token_scopes_check`) es exactamente el modelo de `rust-core/src/doctor.rs` y `diagnostico.rs`. Concreto: `rust-core/src/doctor.rs`.
- **Enrutar por intención de la llamada.** MegaDaemon enruta por proveedor y por tarea (`rust-core/src/delegate.rs`, `agent_adapters.rs`, `api_registry.rs`); decidir por llamada concreta, no por variable global, evita el error de "cambié la variable y ahora todo va al mismo sitio". Concreto: `rust-core/src/agent_adapters.rs`.
- **Plan antes de mutar el entorno del usuario.** `bootstrap.rs` (`RepoPlan`, `dry_run_shim_check`) encaja con lo que MegaDaemon hace al tocar ficheros de otros agentes (`rust-core/src/hooks_bridge.rs`, `skills.rs`). Concreto: `rust-core/src/hooks_bridge.rs`.


**Puerto directo:** `crates/gh-forgejo-shim/src/routing.rs` (`decide_route`, `decide_invocation_route`, `RouteDecision`, `route_by_target`) -> `rust-core/src/agent_adapters.rs` (enrutar por la intención de la llamada, no por una variable global).

**Puerto directo:** `crates/gh-forgejo-shim/src/normalize.rs` (`normalize_pull`, `with_status_check_rollup`, `apply_simple_jq`, `render_json_or_jq`) -> `rust-core/src/llm_gateway.rs` (traducir el modelo del proveedor al que el cliente espera).

**Puerto directo:** `crates/gh-forgejo-shim/src/trace.rs` (`redact_argv`, `redact_sensitive_key_values`, `redact_url_credentials`) -> `rust-core/src/redact_forma.rs` (redacción de trazas que reconoce la forma de cada secreto).

**Puerto directo:** `crates/gh-forgejo-shim/src/bootstrap.rs` (`RepoPlan`, `plan_repo`, `dry_run_shim_check`) -> `rust-core/src/hooks_bridge.rs` (instalación con plan previo y comprobación en seco).

**Puerto directo:** `crates/fga-core/src/map/tests.rs` (`pull_state_draft_and_mergeability_table`, `review_decision_counts_only_official_reviews_like_forgejo`) -> `crates/gates/src/arnes.rs` (cada regla es una tabla con nombre y las tablas son el banco de pruebas).

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`).
- **Estado beta y cobertura parcial**: el propio README publica los "known gaps" y pide adjuntar la traza de `gfj doctor`. La Lesson principal: **declarar lo que no funciona** y dar un comando de diagnóstico; es exactamente lo que exige la directriz de honestidad del gateway de MegaDaemon.
- **Seguridad de la traza**: el README avisa de que la redacción "oculta la mayoría de las credenciales, no todas las formas". Adjuntar trazas a issues es un riesgo real de fuga; en MegaDaemon, `rust-core/src/logs.rs` y `telemetria.rs` deben tener el mismo cuidado.
- **Interfaz con `gh` por proceso externo**: frágil (depende de cómo `gh` imprima y de sus variables), y con 210 `.json` de capturas y 108 `.graphql`, el banco de pruebas es grande y hay que mantenerlo.
- **Riesgo de propriété intelectual del contrato**: el shim reproduce el *contrato* de la API pública de GitHub y el de Forgejo; reproducir un contrato con fines de interoperabilidad es legítimo, pero el gate de PI de MegaDaemon (`crates/gates/src/propietario.rs`) debe revisarlo antes de que alguien copie la idea a ciegas.
