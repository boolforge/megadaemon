# alexandru/crumbs

- URL: https://github.com/alexandru/crumbs
- License: AGPL-3.0 | Language: Rust | Stars: 2 | Last push: 2026-11-26T04:48:39Z
- Size: 513 files

## Que es
Crumbs: servidor MCP autoalojado para llevar un diario alimentario por conversación (calorías, nutrientes, peso, entrenamiento) con ChatGPT, Claude o Mistral Vibe. Se despliega con Docker Compose, importa los datasets de USDA FoodData Central y admite varios perfiles de usuario.

## Stack
Rust (~1,26 MB), SQLite/Docker, `compose.yaml` con `CRUMBS_OAUTH_ISSUER`, CLI `crumbs db` para importación y alta de usuarios, y un servidor MCP. La parte Unexpected del repo: `.agents/skills/rust-skills/` contiene un **catálogo enorme de reglas de Rust**, una por fichero, con un índice generado.

## Arquitectura
- `.agents/skills/rust-skills/rules/`: cientos de ficheros de una regla cada uno — `anti-unwrap-abuse.md`, `anti-lock-across-await.md`, `anti-expect-lazy.md`, `anti-panic-expected.md`, `anti-over-abstraction.md`, `anti-preempt-optimize.md`, `anti-stringly-typed.md`, `anti-type-erasure.md`, `anti-vec-for-slice.md`, `api-newtype-safety.md`, `api-typestate.md`, `api-sealed-trait.md`, `api-non-exhaustive.md`, `api-parse-dont-validate.md`, `async-cancel-safety.md`, `async-cancellation-token.md`, `async-bounded-channel.md`, `async-join-parallel.md`, `async-joinest-structured.md`, `async-no-lock-await.md`, `async-select-racing.md`, `async-spawn-blocking.md`, `async-tokio-fs.md`, `async-try-join.md`, `async-watch-latest.md`, `closure-disjoint-capture.md`, `coll-binaryheap.md`…
- `.agents/skills/rust-skills/checks/`: un crate Rust propio (`Cargo.toml` + `src/lib.rs`) más `check.sh`, `analyze.py`, `validate.py`, `gen.py`, `gen_index.py`.
- `.agents/skills/rust-skills/SKILL.md`, `AGENTS.md`, `CLAUDE.md`, `CONTRIBUTING.md`: el contrato de uso de la skill.
- El producto: servidor MCP + CLI `crumbs db` + import de USDA.

## Las tres mejores ideas
1. **Una regla por fichero, con índice generado.** `.agents/skills/rust-skills/rules/` mantiene cada patrón como un fichero independiente con nombre explícito (`anti-unwrap-abuse.md`, `async-lock-across-await.md`), y `checks/gen_index.py`/`gen_index.py` generan el índice. Por qué es buena idea: una regla por fichero es recuperable de forma unívoca ("anti-lock-across-await" es un nombre, no una página que hay que leer entera), se puede citar en un commit y se puede añadir sin tocar el resto. DÓNDE: `.agents/skills/rust-skills/rules/`, `checks/gen_index.py`.
2. **Los antipatrones se nombran como antipatrones, no como Citrix positivo.** Todas las reglas "anti-*" empiezan por el nombre del problema (`anti-over-abstraction`, `anti-stringly-typed`, `anti-type-erasure`, `anti-panic-expected`), y las "api-*" describen el patrón de API correcto (`api-newtype-safety`, `api-typestate`, `api-sealed-trait`, `api-parse-dont-validate`, `api-non-exhaustive`). Por qué es buena: una revisión de código busca *síntomas*; nombrar el síntoma hace que el hallazgo sea accionable y que la lista sirva de checklist de revisión. DÓNDE: `.agents/skills/rust-skills/rules/anti-*.md` y `api-*.md`.
3. **El checker es un programa, no una skill de prosa.** `.agents/skills/rust-skills/checks/` incluye un crate Rust (`src/lib.rs`) invocable desde `check.sh`, más `validate.py` y `analyze.py` para validar y analizar los propios ficheros de reglas. Por qué es buena: una regla que sólo se documenta y no se ejecuta se queda en papel; el checker programático convierte el catálogo en un gate ejecutable en CI. DÓNDE: `.agents/skills/rust-skills/checks/`.

## Qué podría tomar MegaDaemon
- **Catálogo de reglas de Rust como ficheros unitarios** en `rust-core/docs/rules/` o `crates/gates/`: el proyecto ya tiene crates de gates; una regla por fichero, con índice generado, permitiría que cada gate apunte a su regla, que un commit la cite y que un agente la lea sin ambigüedad.
- **Checkers ejecutables** para los gates de `crates/gates/src/`: convertir las reglas del proyecto (que hoy son texto) en comprobaciones que el CI corre — en la línea de `checks/src/lib.rs`.
- **`api-newtype-safety` / `api-typestate` / `api-parse-dont-validate`** son directamente aplicables al diseño de MegaDaemon: `rust-core/src/capability.rs` (newtype para capacidades), `provider_catalog.rs` (parse-don't-validate al leer config), .
- **Convención de nombres "síntoma"**: en los informes de gate (`devlog.rs`) y en el digest (`agent_digest.rs`), nombrar el hallazgo por su síntoma hace la lista accionable.

- **Puerto directo:** `.agents/skills/rust-skills/rules/anti-unwrap-abuse.md` (`regla anti-unwrap`) -> `rust-core/src/gates.rs`.
- **Puerto directo:** `.agents/skills/rust-skills/rules/api-typestate.md` (`regla api-typestate`) -> `rust-core/src/capability.rs`.
- **Puerto directo:** `.agents/skills/rust-skills/checks/gen.py` (`generador de checks`) -> `rust-core/src/gates.rs`.
- **Puerto directo:** `.agents/skills/rust-skills/checks/check.sh` (`ejecutor de checks`) -> `rust-core/src/gates.rs`.
- **Puerto directo:** `.agents/skills/rust-skills/checks/src/lib.rs` (`harness crate de compilacion de ejemplos`) -> `rust-core/src/gates.rs`.

## Riesgos

- **AGPL-3.0:** el fichero se copia pero el conjunto enlazado queda copyleft: hay que decirlo en la licencia del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **El valor de este repo es periférico al producto**: el producto (nutrición) no aporta a MegaDaemon; el catálogo de reglas sí, y hay que verificar su origen (¿es propio o copiado de otro proyecto de reglas de Rust?).
- **Volumen sin filtro**: cientos de reglas de una línea son ruido si no están priorizadas; en MegaDaemon habría que quedarte con las ~20 que apliquen de verdad y marcarlas como gate de bloqueante vs. aviso.
- **Producto con OAuth y datos personales**: no hay nada que aprender de ahí para el daemon.
