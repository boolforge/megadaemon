# getployz/ployz

- URL: https://github.com/getployz/ployz
- License: Apache-2.0 (core/) + AGPL-3.0-only (dashboard/) | Language: Rust | Stars: 11 | Last push: 2026-12-03T23:59:12Z
- Size: 3918 files

## Que es
Ployz: plataforma "agent-first" para servidores Linux propios. Convierte un servidor alquilado en una plataforma donde un agente de código puede desplegar aplicaciones, crear bases de datos, provisionar entornos de preview, leer logs y métricas, escalar servicios y hacer rollback. El agente usa el CLI; una app sin terminal puede speak por MCP remoto (`https://ployz.dev/mcp`).

## Stack
Monorepo: `core/` en Rust (~28 MB, con `.goreleaser.yaml`, `.config/nextest.toml`, `CODING_STANDARDS.md`, `CONTEXT.md`), dashboard en TypeScript, `docs/` con documentación por feature, `.agents/` con skills y un mapa de features, `.claude/` con decenas de skills de verificación. Postgres (PLpgSQL). CI/CD con Dockerfiles.

## Arquitectura
- `.agents/feature-map/`: un documento por dominio — `account.md`, `builds.md`, `deploy.md`, `environments.md`, `install.md`, `networking.md`, `observe.md`, `servers.md`, `services.md`, `slices.md`, `volumes.md`.
- `.claude/skills/`: **una skill de verificación por feature** — `verify-acme-issuance.md`, `verify-approval-binding.md`, `verify-bridge-notes.md`, `verify-build-handoff.md`, `verify-caddy-load.md`, `verify-copy-order.md`, `verify-drain-copy.md`, `verify-join-consumption.md`, `verify-machine-order.md`, `verify-member-removal.md`, `verify-pool-ownership.md`, `verify-region-placement.md`, `verify-removal-marks.md`, `verify-retired-fence.md`, `verify-route-watch.md`, `verify-runner-standing.md`, `verify-runtime-rows.md`, `verify-service-floor.md`, `verify-sign-in-store.md`, `verify-upgrade-attempt.md`, `verify-volume-delete.md`, `verify-volume-marks.md`, `verify-volume-runs.md`.
- `.agents/skills/`: skills transversales — `domain-modeling/` (con `CONTEXT-FORMAT.md`), `writing-for-agents/` (con `SKILL-MECHANICS.md`), `soak/`, `verify-dashboard/`, `verify-server/`, `wizard/`, `i-have-adhd/`, `wait-what/`.
- `core/CODING_STANDARDS.md` y `core/CONTEXT.md`: los contratos del núcleo.
- Onboarding del agente: una única URL, `https://ployz.dev/agents.md` ("Pega esto en tu agente de código").

## Las tres mejores ideas
1. **Un mapa de features por dominio, mantenido como documento vivo.** `.agents/feature-map/` tiene un fichero por dominio (cuenta, builds, deploy, entornos, red, observabilidad, servidores, servicios, slices, volúmenes) que describe qué hace esa parte. Por qué es buena: es el mapa que un agente lee antes de tocar el sistema, y evita que cada agente redescubra la arquitectura; además es la entrada natural del gate de propiedad intelectual (la idea está documentada con su fichero). DÓNDE: `.agents/feature-map/*.md`.
2. **Una skill de verificación por feature, con nombre de evento verificable.** Cada `.claude/skills/verify-<evento>/SKILL.md` comprueba un aspecto concreto y nombrado (`verify-volume-delete`, `verify-approval-binding`, `verify-machine-order`). Por qué es buena: "verify-X" es un contrato que se puede invocar, repetir y automatizar; y la granularidad (una skill por evento, no una mega-skill) hace que el fallo se localice. DÓNDE: `.claude/skills/`.
3. **El onboarding del agente es un único documento en una URL, con contenido pensado para modelos.** `https://ployz.dev/agents.md` + `.agents/skills/writing-for-agents/SKILL.md` y `SKILL-MECHANICS.md` (que explica *cómo* se escribe para agentes). Por qué es buena: una superficie de onboarding única, legible por un LLM, sustituye a la documentación humana dispersa; y el repo añade `.agents/skills/domain-modeling/CONTEXT-FORMAT.md` para el formato del contexto. DÓNDE: `.agents/skills/writing-for-agents/`, `.agents/skills/domain-modeling/`, `core/CONTEXT.md`.

## Qué podría tomar MegaDaemon
- **Mapa de features por dominio** para el núcleo de MegaDaemon: un `rust-core/docs/feature-map/` con un fichero por dominio (gates, delegación, memoria, proveedores, backup, móvil, GUI) sería el índice que un agente lee antes de tocar el daemon, y el insumo natural del índice automático de dosiers de esta campaña.
- **Skills de verificación por evento** para `rust-core/src/skills.rs`: en vez de una skill giant "verifica el daemon", skills `verify-gate-chain`, `verify-delegation-budget`, `verify-session-migration`, `verify-secret-scoping`, etc. Encaja con la disciplina de "no toques código hasta atribuir el rojo" ya vista en aidog.
- **`CONTEXT-FORMAT.md`**: un formato canónico para el contexto que se inyecta al agente (en MegaDaemon, el prompt del daemon y el digest de `agent_digest.rs`) — con reglas explícitas de formato, el LLM lo parsea mejor y el daemon puede validarlo.
- **Onboarding en una URL** para la Web UI del móvil: una página `/agents.md` con lo mínimo que un agente necesita para_no_hacer nada destructivo.

- **Puerto directo:** `core/crates/ployz-agent-tools/src/docs/split.rs` (`split / resolve_links / Section`) -> `rust-core/src/skills.rs`.
- **Puerto directo:** `core/crates/ployz-agent-tools/src/docs.rs` (`Docs::search / Lookup`) -> `rust-core/src/skills.rs`.
- **Puerto directo:** `.claude/skills/verify-volume-delete/SKILL.md` (`skill de verificación por evento`) -> `rust-core/src/skills.rs`.
- **Puerto directo:** `core/CONTEXT.md` (`contrato de contexto del nucleo`) -> `rust-core/src/contexto.rs`.

## Riesgos

- **Apache-2.0 (core/) + AGPL-3.0-only (dashboard/), licencia por directorio:** PUERTO DIRECTO con atribución para lo que vive en core/; lo que venga de dashboard/ deja el conjunto enlazado copyleft y hay que decirlo en la licencia del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Scope enorme** (3918 ficheros, 149 MB): es un producto comercial completo (PaaS). Lo transferible es el *esqueleto documental*, no el producto.
- **Skills de verificación como puertas**: veinte skills de verificación son veinte partes de la suite; en MegaDaemon el equivalente serían tests reales, no skills — el riesgo es que la verificación se quede en prosa.
- **La calidad de las skills no es verificable desde aquí**: no se ha leído su contenido; se documenta la estructura, no su eficacia.

## Puertos ya en codigo (tanda 6)

**Puerto aplicado**: SI. Estas ideas ya estan DENTRO de rust-core, adaptadas
y con su test (el bloque de Puerto directo de arriba es el mapa; aqui esta
el codigo):

| modulo trasplantado | simbolos | test | upstream | commit |
|---|---|---|---|---|
| `rust-core/src/secciones_doc.rs` | `Seccion / divide / ancla / texto_plano / resuelve_enlaces` | `trocea_en_encabezados_con_anclas_de_github / los_bloques_de_codigo_no_se_trocean` | getployz/ployz: core/crates/ployz-agent-tools/src/docs/split.rs | `8784311` |

Validacion: crate AISLADO (`#[path]` al fichero real) con `cargo test --offline --lib`.
Nunca `cargo` contra `rust-core` (tumba el nodo por OOM).

