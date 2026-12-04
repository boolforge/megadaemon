# mooshee/chatgpt-search-query-mining

- URL: https://github.com/mooshee/chatgpt-search-query-mining
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-25
- Size: 11 files

## Que es

Una skill de agente (para Codex y otros hosts que consumen Agent Skills) que convierte las **consultas de busqueda en segundo plano que ChatGPT hace** al desglosar una pregunta, en un plan de contenido respaldado por fuentes. El payload instalable (skills/chatgpt-query-research/) incluye **el parser**, no solo el fichero de instruccion, de modo que la skill funciona sin depender del modelo para el trabajo mecanico. El repo entero son 11 ficheros: un binario (bin/query-miner), un main.rs y la skill.

## Stack

- **Rust** minimo (src/main.rs) con un binario query-miner que acepta JSON, JSON Lines y datos SSE.
- **Agent Skill** en skills/chatgpt-query-research/ con SKILL.md, LICENSE y agents/openai.yaml (que declara el modelo a usar).
- **Instalacion** con el CLI abierto skills: npx skills add mooshee/chatgpt-search-query-mining --skill chatgpt-query-research -g.

## Arquitectura

- skills/chatgpt-query-research/SKILL.md   la instruccion (que es lo que lee el agente)
- skills/chatgpt-query-research/agents/openai.yaml
- src/main.rs + bin/query-miner           el parser: extrae consultas, quita duplicados,
-                                       agrupa por intencion del lector, y genera el plan
- README.md, LICENSE

## Las tres mejores ideas

### 1. El parser viaja CON la skill: la parte mecanica no depende del modelo

**La idea.** El payload instalable incluye el programa que hace el trabajo determinista (extraer las consultas, quitar duplicados, agrupar por intencion del lector) y no solo el fichero de instruccion. El README lo dice: "The installable payload lives in skills/chatgpt-query-research/, so the CLI includes the parser rather than only the instruction file."

**Por que es buena.** Es la division correcta entre lo que un LLM hace bien (interpretar, agrupar, redactar) y lo que hace mejor un programa (parsear, deduplicar, formatear). Reduce el coste, reduce la variabilidad y hace que el resultado sea **reproducible**. Y el parser se puede probar con su propia suite.

**Donde esta.**
- skills/chatgpt-query-research/ (el payload completo)
- src/main.rs y bin/query-miner (el parser)
- El uso documentado: bin/query-miner response.txt --format markdown

### 2. Un parser que acepta los TRES envoltorios del mismo dato

**La idea.** La misma respuesta llega como JSON, como JSON Lines o como SSE, segun como se copio. El parser acepta los tres formatos.

**Por que es buena.** Los datos que se copian de una aplicacion cambian de forma sin avisar. Un parser que acepta solo uno se rompe el dia que cambia; uno que acepta los tres es robusto a la forma. Ademas permite trabajar con la respuesta cruda sin tener que transformarla antes.

**Donde esta.**
- src/main.rs (la deteccion del formato de entrada)
- El README: "the included parser accepts JSON, JSON Lines, and SSE response data"

### 3. Declarar explicitamente lo que el dato NO es, y la regla de no compartir material sensible

**La idea.** El README dice: "The query list shows how ChatGPT broke down one question. **It does not show search volume, ranking difficulty, or market demand**, so use it to find content angles and then check them against current search results and primary sources." Y despues: "Only copy response data from a ChatGPT session you may inspect. **Never share cookies, authorization values, request headers, or a full HAR** with a content service." Y una tercera regla de flujo: "If you use a separate writing or publishing workflow, give it the approved query clusters and briefs **rather than the raw ChatGPT response**."

**Por que es buena.** Son tres honestidades concretas: el limite del dato, el limite de la seguridad, y el principio de **minimizar lo que se pasa entre etapas** ( pasar los resultados aprobados, no el original). La tercera es la mas valiosa: es la regla de "minimizar datos entre componentes" que aplica directamente a un daemon que pasa contextos entre agentes.

**Donde esta.**
- La seccion de uso del README (las tres advertencias)
- La estructura de la skill: el agente recibe el brief, no la respuesta cruda

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/skills.rs + rust-core/src/agent_mejora.rs + rust-core/src/tool_policy.rs.**

1. **Las skills llevan el codigo, no solo la instruccion.** El repositorio de skills de MegaDaemon (skills.rs) puede adoptar el patron: **una skill es un directorio con un SKILL.md y un programa ejecutable**, y el agente llama al programa para la parte determinista. La ventaja concreta: el motor de auto-mejora (agent_mejora.rs) podria ofrecer una skill que **extraiga del journal los fallos por kind y sus errores repetidos** (una tarea puramente determinista) y dejase al LLM solo el analisis y la propuesta. Eso reduce el gasto y hace el dato reproducible.
2. **La regla de pasar los resultados aprobados, no el original, entre etapas.** En MegaDaemon, el motor de delegacion (delegate.rs) pasa tareas a otras cuentas y el motor de auto-mejora escribe notas a disco. La regla de mooshee sugiere: **lo que pasa de un agente a otro es el resumen curado, no el rastro crudo**. Eso tiene un efecto secundario valioso: el rastro crudo (con datos del dispositivo, credenciales, capturas) no sale del ambito donde se genero, lo que reduce la superficie de fuga (crates/redact, secretos.rs).
3. **Declarar en el propio output lo que el dato NO es.** El motor de auto-mejora ya dice "si no hay fallos, la nota lo dice (no failed tasks)". Adoptar el patron entero: **cada informe lleva su limite declarado**. Por ejemplo, el informe de gasto (price_table.rs, quota_guard.rs) deberia decir "esto no incluye el gasto de las tareas que noweed seMidieron por falta de la fuente". Es la honestidad del modulo agent_motor.rs aplicada a los informes.

**Extra reutilizable:** el agente de un repo puede declarar que modelo usar en agents/openai.yaml. Para delegate.rs, que enrutaria por tier de cuenta, esa es la forma de **declarar el modelo por rol de agente**, de modo que el enrutado sea explicable.

**Puerto directo:**

- `src/main.rs` (`query-miner`) -> `rust-core/src/agent_mejora.rs`.
- `skills/chatgpt-query-research/SKILL.md` (`chatgpt-query-research`) -> `rust-core/src/skills.rs`.
- `skills/chatgpt-query-research/agents/openai.yaml` (`display_name`) -> `rust-core/src/delegate.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **0 stars, sin topics, 11 ficheros**: la envergadura es minima. El valor esta en el diseno (parser incluido, tres formatos, honestidad del limite), no en la cantidad de codigo.
- **El valor depende de la premisa**: la idea presupone que se puede copiar la respuesta de ChatGPT, lo cual depende de la sesion y de sus terminos. El propio repo lo acota ("a ChatGPT session you may inspect"), pero el uso real esta en una zona gris.
- **El dato es de un tercero y no es muy bueno**: la propia skill dice que la lista de consultas no dice volumen de busqueda ni dificultad. Es una idea de contenido, no un metodo de SEO.
- **Riesgo de sobreinterpretar**: la skill es "extraer consultas y agruparlas". Para MegaDaemon, la analogia util (curacion de datos entre etapas) es de arquitectura; el caso de uso concreto no aplica.