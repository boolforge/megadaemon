# ilmal/agents

- URL: https://github.com/ilmal/agents
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03T22:37:51Z
- Size: 49 files

## Que es
Agentes Claude en pods de Kubernetes desechables que no pueden alcanzar nada más allá de su trabajo: cada agente corre con sólo lo que su plantilla concede. Cada spawn y cada llamada de tool se comprueba **dos veces** antes de ejecutarse. La regla del proyecto está escrita como lema: "un agente comprometido puede alcanzar exactamente lo que se le concedió al ser creado, y nada más. **El modelo no es una frontera de seguridad.**"

## Stack
Rust 2024 con tres crates: `crates/core/` (audit, guard, ids, model, policy, render), `crates/control/` (api, config, gateway, guard_client, orchestrator, spawner, store + migraciones SQL 0001-0003) y `crates/runner/`. Kubernetes 1.32, Postgres 16. Un sitio estático en `crates/site/` (dashboard). Dockerfiles. Tests: `crates/control/tests/flow.rs`, `gateway.rs`, `examples.rs`.

## Arquitectura
- Plano de control (confiable, no ejecuta código de agente): `crates/control/src/` — `api.rs`, `gateway.rs` (pasarela de tools), `orchestrator.rs`, `spawner.rs`, `store.rs`, `guard_client.rs`, `config.rs`.
- Plano de ejecución (no confiable, desechable): el pod del agente.
- Dos capas de política: L1 determinista en Rust (`crates/core/src/policy.rs`) y L2 = un juez con modelo aparte (`crates/core/src/guard.rs`).
- `crates/core/src/audit.rs`: el registro de auditoría encadenado por hash.
- Plantillas de agente en YAML (`examples/templates/`: `catalog-analyst.yaml`, `docs-summarizer.yaml`, `refund-reconciler.yaml`, `repo-fix.yaml`) y roles (`examples/control.yaml`, `examples/gateway.yaml`).

## Las tres mejores ideas
1. **Política en dos capas: L1 determinista y L2 juez, y el modelo no decide la frontera.** `crates/core/src/policy.rs` documenta L1 como "Layer 1: deterministic checks on a spawn request", con `MAX_PAYLOAD_BYTES = 64 * 1024`, `TemplateAllow` (`Any` o `Only(BTreeSet<TemplateId>)`) y `CallerPolicy` con `max_spawns_per_hour`, `max_running` y `callback_hosts`; L2 (`crates/core/src/guard.rs`) es un juez con modelo **separado**. Por qué es buena: la parte determinista decide el límite duro y la parte probabilística sólo puede endurecer, nunca relajar; es la traducción directa de "el modelo no es una frontera de seguridad". DÓNDE: `crates/core/src/policy.rs`, `crates/core/src/guard.rs`.
2. **Auditoría append-only encadenada por hash, con serialización canónica.** En `crates/core/src/audit.rs`: cada `Entry` lleva `seq`, `at`, `source`, `agent`, `event`, `detail`, `prev` y `hash`; el hash es SHA-256 de una struct `Hashed<'a>` con los campos **en orden fijo**, y el comentario explica por qué es canónico: "serde_json escribe las claves de objeto ordenadas (sin el feature `preserve_order`)". El `GENESIS` es la cadena de ceros. Por qué es buena: cualquier edición, borrado o reordenación rompe la verificación desde ese punto, y la canonicalidad evita ambigüedad de serialización. DÓNDE: `crates/core/src/audit.rs`.
3. **Todas las comprobaciones se ejecutan siempre, para registrar todos los motivos y no sólo el primero.** El doc de `policy.rs`: "All checks always run, so the audit log records every reason a request failed, not just the first." Además, `policy.rs` es **puro**: todo lo que necesita (plantilla, política del llamante, contadores de uso, capacidades del clúster) se pasa por parámetro, "so every rule is unit-tested without a cluster or database". Por qué es buena: un gate que se corta en el primer error hidea el resto de los problemas; y la pureza hace la política testeable como una función. DÓNDE: `crates/core/src/policy.rs`.

## Qué podría tomar MegaDaemon
- **Modelo de dos capas para `rust-core/src/gates.rs`**: L1 determinista y puro (tipos, límites, rangos, listas — testeable sin daemon), L2 opcional con un juez. Hoy los gates de MegaDaemon son deterministas; añadir el juez como capa que sólo endurece sería el salto natural, y el diseño del juez "separado" (otro modelo, idealmente más pequeño) evita que el mismo modelo que pide la acción la autorice.
- **Hash chain de auditoría en `rust-core/src/logs.rs` / `telemetria.rs`**: cada evento de gate (spawn, tool.deny, agent.kill) encadenado con el hash del anterior; el verificador detecta ediciones. Es exactamente lo que la directiva de unsafe/calidad de MegaDaemon pide poder demostrar.
- **"Todos los checks se ejecutan y se registran todos los motivos"**: los gates de MegaDaemon deberían devolver la lista completa de razones, no la primera; encaja con un informe de gate accionable en la Web UI.
- **Plantillas de agente como permisos**: `examples/templates/*.yaml` con capacidades declaradas por rol (analista de catálogo, resumidor de docs, conciliador de reembolsos, reparador de repos) es un modelo de "permisos por rol" aplicable a `rust-core/src/capability.rs` / `capacidades.rs` y a los perfiles de `delegate.rs`.

- **Puerto directo:** `crates/core/src/policy.rs` (`TemplateAllow / CallerPolicy / MAX_PAYLOAD_BYTES`) -> `rust-core/src/gates.rs`.
- **Puerto directo:** `crates/core/src/audit.rs` (`Entry / next / digest / GENESIS`) -> `rust-core/src/logs.rs`.
- **Puerto directo:** `crates/core/src/guard.rs` (`L2: juez con modelo separado`) -> `rust-core/src/gates.rs`.
- **Puerto directo:** `crates/control/src/gateway.rs` (`pasarela de tools`) -> `rust-core/src/mcp_control.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Estado "early"** (el propio README lo marca) y 0 estrellas: el diseño es lo valioso, no la madurez.
- **Requiere Kubernetes + Postgres**: no es portable a un daemon en un móvil; sólo la arquitectura de dos capas y la auditoría se trasladan.
- **El L2 (juez con modelo) introduce coste y no determinismo**: en MegaDaemon eso debe quedar limitado a casos concretos y auditado con la misma cadena de hash, o deja de ser una frontera.
