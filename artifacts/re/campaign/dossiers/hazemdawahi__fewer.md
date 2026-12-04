# hazemdawahi/fewer

- URL: https://github.com/hazemdawahi/fewer
- License: Apache-2.0 | Language: Rust | Stars: 47 | Last push: 2026-12-03T23:24:42Z
- Size: 428 files

## Que es
Fewer: una capa que se interpone en Claude Code para que consuma ~86% menos tokens sin cambiar las respuestas. La idea: leer por adelantado lo que vas a pedir, acortar las salidas largas y guardar todo literalmente en su memoria, de modo que Claude encuentre los detalles antiguos; y tras un `/clear`, la conversación nueva retoma donde lo dejaste. El propio proyecto está construido con Fewer.

## Stack
Rust (~4,9 MB) con un plugin de Claude Code declarado en `.claude-plugin/marketplace.json`. Banco de pruebas en Python (`bench/bench.py`) y un árbol enorme de resultados por ejecución (`bench/results/linux-1/results/T1-claude-1.json`, `T1-fewer-1.json`, …) con `facts.json` por máquina. Fixtures en HTML/JSON. Versión 1.2.14, Apache-2.0.

## Arquitectura
- `bench/`: el arnés de medición — `bench.py`, `README.md`, y resultados crudos por tarea × repetición × máquina.
- `bench/results/`: cada subdirectorio es una máquina (`linux-1`, `linux-2`, `windows-1`, `windows-2`) y cada resultado es un fichero JSON con los tokens y las respuestas.
- `bench/results/linux-1/facts.json`: las características de la máquina donde se ejecutó.
- `.claude-plugin/marketplace.json`: la distribución como plugin de Claude Code.

## Las tres mejores ideas
1. **Publicar los resultados crudos, no sólo el número final.** El repo versiona un fichero JSON por (tarea, condición, repetición, máquina): `bench/results/linux-1/results/T1-claude-1.json`, `T1-fewer-1.json`, `T1-claude-2.json`… y un `facts.json` por host. Por qué es buena: cualquiera puede recomputar la media y comprobar la varianza; un badge con "85% menos tokens" sin los datos de debajo no es verificable. DÓNDE: `bench/results/`, `bench/bench.py`.
2. **Protocolo de benchmark explícito: 9 tareas, 12 repeticiones por condición, en máquinas limpias de GitHub, y comprobación de que "every answer was right both ways".** El README: "9 tasks, run 12 times each with and without Fewer, on GitHub's clean Linux and Windows machines (Claude Code 2.1.332, Opus 5.5). Every answer was right both ways. Each round: 87–93% fewer tokens, and 84% less in dollars." Por qué es buena: la comparación sólo vale si la *corrección* se comprueba; "mismo resultado" es la condición de validez, y el diseño (mismas tareas, N repeticiones, dos SO, entorno limpio) hace comparables las rondas. DÓNDE: `bench/`, `README.md` (sección Benchmark).
3. **El sistema se construye con sí mismo (dogfooding) como criterio de aceptación.** "Fewer itself is built with Fewer on." Por qué es buena: una herramienta que promete ahorrar contexto sólo es creíble si su propio desarrollo la usa; es un criterio de aceptación explícito y barato de verificar. DÓNDE: `README.md`.

## Qué podría tomar MegaDaemon
- **Publicar el banco de pruebas del motor de auto-mejora**: si `rust-core/src/agent_mejora.rs` dice que una estrategia ahorra tokens, el repo debería traer el mismo tipo de evidencia cruda (JSON por tarea × condición × host), con `facts.json` de las máquinas. Es el equivalente de `bench/results/` para el motor de delegación y para el digest (`agent_digest.rs`).
- **Criterio de validez "misma respuesta"**: cualquier medición de prompt (como la ablación de `ootk-thoth-engine`) debe medir a la vez el ahorro y la equivalencia de la respuesta; si sólo se mide el ahorro, cualquier compresión tramposa "gana".
- **Continuidad de memoria tras un `/clear`**: MegaDaemon tiene `acp_sesion_store.rs`; el patrón "el estado del agente sobrevive al reset de contexto y la sesión nueva lo retoma" es exactamente lo que necesita el store de sesiones para que una conversación no pierda el contexto tras compactar.

- **Puerto directo:** `bench/bench.py` (`arnés de benchmark [9 tareas x 12 repeticiones]`) -> `rust-core/src/telemetria.rs`.
- **Puerto directo:** `bench/results/linux-1/results/T1-fewer-1.json` (`resultado crudo por tarea y repetición`) -> `rust-core/src/agent_mejora.rs`.
- **Puerto directo:** `bench/results/linux-1/facts.json` (`características de la máquina`) -> `rust-core/src/telemetria.rs`.
- **Puerto directo:** `.claude-plugin/marketplace.json` (`distribución como plugin`) -> `rust-core/src/skills.rs`.

## Riesgos

- **Apache-2.0:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Mide sobre Claude Code, no sobre MegaDaemon**: las cifras (86%) son de otro cliente y otro modelo; lo transferible es el *método* de medición, no el número.
- **Interposición en otro producto**: el enfoque (inyectar en Claude Code) depende de APIs internas de ese cliente; MegaDaemon ya tiene su propio ACP, así que la applicability es conceptual.
- **428 ficheros, la mayoría resultados de benchmark**: cuidado con el coste de repo; los resultados se pueden regenerar, no versionar (en MegaDaemon, guardarlos en artefactos, no en git).
