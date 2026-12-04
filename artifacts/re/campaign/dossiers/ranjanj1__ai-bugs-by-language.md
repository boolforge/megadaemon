# ranjanj1/ai-bugs-by-language

- URL: https://github.com/ranjani/ai-bugs-by-language
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03 (creado el mismo día)
- Size: 3137 files, 66 MB

## Que es
Un experimento reproducible: **las mismas 18 tareas de programación**, dadas a Claude Code (Claude Haiku 5.5, esfuerzo alto) en **seis lenguajes** (Python, TypeScript, Go, Rust, Java y C++). Cada programa se comprueba contra **tests ocultos**. La pregunta que responde: ¿con qué frecuencia la IA escribe un programa que compila, corre, termina y **imprime una respuesta incorrecta sin avisar**? Y una segunda: ¿ayuda a que la IA pueda ejecutar su propio código antes de entregar? El repo publica **todo**: el prompt, las 18 especificaciones, las dos soluciones de referencia por tarea, los tests ocultos, el runner y el scorer, cada programa y cada transcripción, las decisiones de auditoría y el análisis.

## Stack
Rust para el runner y el scorer (`tools/`), y el resto del repo es el corpus: `tasks/`, `pilot/`, `results/`, `analysis/`. `TASKS.sha256` (el hash del conjunto de tareas), `RULES.md`, `LICENSE`. 3.137 ficheros: el repo **es** el dataset.

## Arquitectura
- `tasks/` — las 18 tareas, con sus dos soluciones de referencia y sus tests ocultos.
- `TASKS.sha256` — el digest del conjunto: **las preguntas no pueden cambiarse después sin que se note**.
- `tools/` — el runner (ejecuta cada programa) y el scorer (compara contra los tests ocultos y clasifica el resultado).
- `results/` — los 216 programas y sus transcripciones de la primera vuelta completa.
- `analysis/` — el análisis con **intervalos de confianza al 95 %** (por ejemplo, Python 3 de 36 con rango 0 %–22 %).
- `RULES.md` — las reglas del experimento.
- `pilot/` — la fase piloto previa a la vuelta completa.

## Las tres mejores ideas
1. **Medir el "fallo silencioso", no el fallo visible.** La métrica central no es "¿compila?" sino "¿da una respuesta **incorrecta sin avisar**?". La idea: **el defecto más peligroso de un agente es el que no se detecta**, y por eso hay que construir una métrica específica para él. Dónde vive: el `scorer` en `tools/` y la tabla de resultados del README.
2. **Publicar el dataset completo para que cualquiera pueda verificar el resultado.** Prompt, especificaciones, soluciones de referencia, tests ocultos, runner, scorer, programas, transcripciones, decisiones de auditoría y análisis: todo en el repo. La idea: **un resultado experimental sin su corpus no es falsable**. Dónde vive: la estructura completa del repo.
3. **El hash del conjunto de tareas y las decisiones de auditoría.** `TASKS.sha256` y `analysis/`: las preguntas se fijan con un digest y las decisiones del auditor quedan publicadas. La idea: **fijar el experimentally con hash y registrar el juicio humano, aunque el juicio sea subjetivo**. Dónde vive: `TASKS.sha256` + `analysis/`.

## Qué podría tomar MegaDaemon
- **Una métrica de "fallo silencioso" para los gates.** `crates/gates/src/` mide si el código compila y si pasa los tests; lo que falta es medir **cuándo el sistema afirma algo y es falso** (una respuesta inventada, un plan que no se puede cumplir, una skill que promete lo que no hace). Un scorer de ese tipo, aplicado a las salidas del motor de auto-mejora, sería una puerta nueva y valiosa. Concreto: `crates/gates/src/` + `rust-core/src/agent_mejora.rs`.
- **Publicar el corpus del gate.** La idea: **el gate de PI y el gate de calidad deberían publicar sus casos, sus reglas y sus resultados**, para que cualquiera pueda comprobar que noPassan cosas. Concreto: `crates/gates/src/arnes.rs` + `docs/`.
- **Fijar las tareas con un hash.** Concreto: `crates/gates/src/arnes.rs` (`comparar_catalogos`) y `rust-core/src/state_dir.rs`.
- **Intervalos de confianza en vez de porcentajes secos.** Concreto: `rust-core/src/agent_mejora.rs` y `rust-core/src/telemetria.rs`: el daemon no debería afirmar "el 87 % de los casos funciona" sin el rango.


**Puerto directo:** `analysis/results.py` (`ci`, `diff_ci`, `share`) -> `crates/gates/src/medir.rs` (intervalo de confianza para los resultados del gate, en vez de un porcentaje seco).

**Puerto directo:** `analysis/results.py` (`_agg`, `cell`, `load`) -> `crates/gates/src/arnes.rs` (agregación de resultados por categoría sobre el corpus etiquetado).

**Puerto directo:** `analysis/audit.py` (decisiones de auditoría sobre los programas) -> `crates/gates/src/propietario.rs` (el juicio humano queda registrado y es parte del entregable).

**Puerto directo:** `TASKS.sha256` (digest del banco de tareas) -> `crates/gates/src/arnes.rs` (fijar el banco con hash para que las preguntas no cambien después).

**Ya está en código:** `rust-core/src/incertidumbre.rs` (commit `10fa21e`), 7 tests propios en verde (crate aislado); destino `crates/gates/src/medir.rs`. El gate mide con intervalo: bootstrap por tareas re-muestreadas, cuantiles 2,5 % y 97,5 %, y la diferencia entre dos grupos con las MISMAS tareas re-muestreadas.

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`). El `LICENSE` de la raíz es MIT; la API de GitHub devuelve NOASSERTION porque no detecta el SPDX.
- **Un solo modelo, una sola configuración y un solo día**: 216 programas con Claude Haiku 5.5 y esfuerzo alto. Los intervalos son anchos (0 %–33 %) y las conclusiones **no generalizan** a otros modelos, esfuerzo o tareas. Lerlo como evidencia puntual, no como verdad.
- **Riesgo deahí las tareas ocultas se filtren**: un dataset con tests ocultos público pierde su valor para futuras evaluaciones; el repo debe asumirlo.
- **Producto de un día, sin comunidad**: leerlo como un trabajo reciente y bien estructurado, no como referencia establecida.
