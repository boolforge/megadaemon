# Dryxio/reagent

- URL: https://github.com/Dryxio/reagent
- License: MIT | Language: Python | Stars: 2479 | Last push: 2026-09-09
- Size: 136 files (árbol HEAD)

## Que es
ReAgent es un agente de ingeniería inversa en Python que reconstruye y *valida* funciones C/C++ a partir de binarios compilados, usando Ghidra como backend de análisis y un LLM (Claude, Codex o cualquier endpoint compatible con OpenAI) como motor de reconstrucción.
No se limita a "descompilar y adivinar": exige que el código candidato se compile, se pruebe y se compare estructuralmente con el original antes de aceptarlo.
Va dirigido a quién invierte binarios sin código fuente (crackmes, malware, firmware, software propietario) y quiere un ciclo automático *reverser -> checker -> fix* acotado y auditable.
El repositorio incluye una batería de crackmes de dificultad creciente como banco de pruebas.

## Stack
- Python 3.10+ (`pyproject.toml`, empaquetado como `re_agent`).
- Ghidra como motor real de decompilación: se consume un *export* de esquema 1 generado fuera del proceso, no se maneja la API de Ghidra en caliente (`src/re_agent/backend/exports.py`).
- LLM por detrás de una interfaz `LLMProvider`, con soporte de CLI ya autenticado (Claude/Codex) además de API.
- `src/re_agent/agents/checker.py` usa plantillas Markdown externas (`PROMPTS_DIR / "checker_system.md"`, `checker_task.md`): el prompt es un fichero versionable, no una constante en el código.
- Git como dependencia de instalación (instalación desde el propio repo) y de versionado del proyecto.
- Instalación vía `uv sync`; CLI con subcomandos: `reverse`, `plan`, `evidence`, `status`, `doctor`.

## Arquitectura
Pipeline lineal con gates, cada etapa con su fichero:
1. **Configuración** — YAML + variables de entorno soportadas + flags de CLI; `src/re_agent/config/`.
2. **Selección de funciones** — modos `dependency-order`, `easiest-first`, `high-impact`; produce un *manifest* acotado de funciones (sin llamadas al modelo en `re-agent plan`).
3. **Contexto de fuente y binario** — `src/re_agent/agents/source_context.py` (`SourceContextBuilder`) junta cabecera de clase, métodos hermanos y código generado recientemente aceptado, con presupuesto de caracteres (`max_chars`, por defecto 12.000). El backend Ghidra aporta decompile, xrefs, structs, enums, vtables, globals, strings, P-code normalizado, CFG y ensamblado.
4. **Bucle reverser -> checker -> fix** — `src/re_agent/agents/loop.py`: `max_rounds`, `max_llm_calls` (80 por defecto), `max_investigations`, y un `candidate_gate` inyectable como `Callable[[ReversalResult], ReversalResult]`.
5. **Verificador estructural objetivo** — independiente del LLM, con tolerancias explicitas: `objective_call_count_tolerance`, `objective_control_flow_tolerance`.
6. **Overlay de candidato** — compilación, tests y runtime con arrays de argumentos (ejecución nativa en Windows y POSIX, sin shell en nativo).
7. **Gate de paridad** — emite GREEN | YELLOW | RED; el resultado se combina con la política RED/YELLOW configurada.
8. **Salida** — informes, logs por llamada, checkpoints por ronda, historial de sesión y un *knowledge graph*.

El punto clave es que el LLM es *una* de las cuatro condiciones de éxito, no la única: el checker LLM puede pasar y aun así la funcion se rechace.

## Las tres mejores ideas
1. **Condiciones de éxito independientes y conservadoras.** Una reconstrucción solo se acepta si se cumplen cuatro condiciones separadas: (a) el checker LLM devuelve PASS, (b) el verificador estructural objetivo no encuentra un desajuste fuerte, (c) la validación del candidato satisface la política de aceptación configurada, y (d) la paridad no esta bloqueada por la política RED/YELLOW. *Por que es buena:* elimina la debilidad clasica del RE con LLM -- el modelo se auto-valida y se declara correcto; al ser la verificación estructural y la compilación independientes del modelo, el sistema es capaz de *rechazar* su propio output. *Donde esta:* `src/re_agent/agents/loop.py` (parámetros `objective_verifier_enabled`, `objective_call_count_tolerance`, `objective_control_flow_tolerance`, `candidate_gate`) y la política de paridad documentada en el README.
2. **Bucle de roles separados con presupuesto explícito y checkpoints.** El *reverser* propone, el *checker* (posiblemente con otro LLM: `checker_llm` puede ser distinto de `reverser_llm`) juzga, y el bucle de *fix* itera con límites duros (`max_rounds`, `max_llm_calls=80`, `max_investigations`) guardando checkpoint por ronda y log por llamada. *Por que es buena:* convierte un problema no determinista y potencialmente infinito en un proceso acotado, auditable y reanudable, y separa el sesgo del generador del sesgo del evaluador. *Donde esta:* `src/re_agent/agents/reverser.py` (`ReverserAgent`), `src/re_agent/agents/checker.py` (`CheckerAgent.check`), `src/re_agent/agents/loop.py`.
3. **Manifiestos y paquetes de evidencia sin modelo.** `re-agent plan` produce manifiestos acotados de funciones *sin gastar ninguna llamada al modelo*; `re-agent reverse --manifest` reconstruye un conjunto seleccionado con orden de dependencias y validación acumulativa en una copia aislada del proyecto; `re-agent evidence --manifest` exporta la evidencia almacenada en paquetes JSON enlazados e indices TSV; `re-agent status --manifest` informa cobertura, resultados obsoletos y comprobaciones individuales. *Por que es buena:* separa la *planificacion* (determinista, gratis, auditable) del *modelado* (caro, no determinista), y da una nocion de "cobertura" y de "evidencia que falta" en lugar de un único veredicto opaco. *Donde esta:* `src/re_agent/backend/exports.py` (contrato `AnalysisArtifact` / `EvidenceGap`), `src/re_agent/agents/source_context.py` (`SourceContextBuilder.build`) y los subcomandos CLI del paquete.

## Qué podría tomar MegaDaemon
- **`rust-core/src/re_engine.rs` + `rust-core/src/re_fusion.rs` + `rust-core/src/re_ir.rs`**: MegaDaemon ya tiene un motor de RE con IR propio. La idea a importar es el **gate de paridad de tres estados (GREEN/YELLOW/RED)** como resultado explícito de cualquier reconstrucción en lugar de un booleano "verificado". Con un estado intermedio YELLOW, el motor puede dejar pasar candidatos "razonablemente equivalentes" marcandolos para revisión posterior, en lugar de tener que elegir entre pasar todo o bloquear.
- **`rust-core/src/agent_motor.rs` / `rust-core/src/agent_loop.rs`**: adoptar la separacion *proponente/verificador con dos roles y presupuestos explicitos* (`max_rounds`, `max_llm_calls`, `max_investigations`). Es el mismo patrón que usan `gates.rs` pero aplicado al bucle de herramientas: hoy el gate decide *una vez*; allí el verificador puede tener presupuesto de *investigacion* propio para reintentar con más contexto antes de rendirse.
- **`rust-core/src/board.rs` / `rust-core/src/board_schema.rs`**: el *knowledge graph* y los checkpoints por ronda son material de primera clase para el board: cada funcion investigada queda como una fila con estado (PASS/FALLO/INCOMPLETO/RED), cobertura y huecos de evidencia explicitos (`EvidenceGap`).
- **`rust-core/src/skills.rs`**: el prompt como fichero versionable (`checker_system.md`) sugiere externalizar los prompts de los roles de RE en `skills/` para que el motor de auto-mejora (`agent_mejora.rs`) pueda versionarlos y medirlos.
- **`rust-core/src/quota_guard.rs`**: `max_llm_calls=80` por objetivo es exactamente el tipo de tope que el guard de cuota necesita para serializar: "una funcion = como maximo N llamadas", medible y comparable entre invocaciones.

**Puerto directo:**

- `src/re_agent/agents/loop.py` (`run_fix_loop`) -> `rust-core/src/re_engine.rs`.
- `src/re_agent/agents/reverser.py` (`ReverserAgent`) -> `rust-core/src/agent_motor.rs`.
- `src/re_agent/backend/exports.py` (`AnalysisArtifact`) -> `rust-core/src/board.rs`.

## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Dependencia fuerte de Ghidra**: la mitad del valor (verificador estructural, P-code, CFG) no es portable a otro backend sin reescribirlo; MegaDaemon ya tiene su propio `re_ir.rs`, así que la idea es el *modelo de condiciones de éxito*, no el backend.
- **El verificador estructural objetivo es el componente más caro y menos obvio**: usa tolerancias (call count, control flow) que son heurísticas. Copiar "la idea" sin recalibrarlas en el IR de MegaDaemon produciria falsos verdes.
- **Coste de LLM**: el bucle puede gastar 80 llamadas por funcion; sin el guard de cuota (`quota_guard.rs`) esto es un vector de gasto no acotado.
- **Falsos positivos de paridad**: un GREEN declarado no es prueba de equivalencia semantica -- el propio README lo admite ("conservative verification, not a proof of semantic equivalence"). No debe presentarse como verificación formal.
