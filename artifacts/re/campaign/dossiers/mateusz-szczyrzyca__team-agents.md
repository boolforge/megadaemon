# mateusz-szczyrzyca/team-agents

- URL: https://github.com/mateusz-szczyrzyca/team-agents
- License: MIT | Language: Rust | Stars: 2 | Last push: 2026-12-03
- Size: 2459 files

## Que es

Un orquestador de agentes de IA headless para Linux: ejecuta Claude Code, Codex, Gemini y OpenCode en la machine del usuario, solo o en equipo, repartiendo el trabajo entre varios proveedores y revisando el resultado entre ellos. La idea central es la de un "taller de reparación": el usuario trae el problema y sus cuentas de pago; el taller decide qué técnico (modelo) hace qué pieza, se encarga del control de calidad y devuelve el trabajo terminado. El repo se mantiene a sí mismo con agentes (v2; la v1 era bash) y el bus entre agentes está en Go.

## Stack

- **Rust**: crates/agent-core/ (373 rs), crates/agent/src/ (444 rs, con daemon/ en 331), crates/agent-runtime/ (145 rs más 157 de tests), crates/agent-web/ (53 rs, dashboard).
- **Go**: agentbus/ (154 ficheros .go) — el bus de comunicación entre agentes.
- **SQL**: crates/agent-runtime/src/history/ con migraciones numeradas (008 a 033+, cada una nombrada por el evento que registra).
- **Config**: config/agents.example.toml, Cargo.toml, clippy.toml.
- **Integración semántica**: crates/agent-core/src/serena/ (9) — Serena para herramientas de código semánticas.
- **Reporting**: .agents/reports/ con informes por fecha y agente (Codex, Gemini).

## Arquitectura

- crates/agent-core/     el "cerebro": decidir, planificar, juzgar, delegar, revisar
-   decide/ (133)        qué cuenta se usa, asignación, tiers, hold/pause/slot, busy, asleep
-   state/ (101)         estado del equipo: findings, answers, disputes, opinions, gate
-   plan/ (4)            el plan y su juez
-   config/ (25)         sesión, review_count, ...
-   protocol/, task_list/, questions/, story/, prompt/, log/
-   delegation.rs        la petición de un worker contra el plan del requester
-   review_findings.rs   findings estructurados y respuestas de una pasada posterior
-   review_response/     opiniones (segundas opiniones)
- crates/agent/          el daemon y sus comandos
-   daemon/ (331)        bucle, estados, git, historia
-   commands/ (85)
- crates/agent-runtime/  ejecución: run/, history/ (SQL), git/, agentbus/, cli/, debug/
- crates/agent-web/      dashboard web
- agentbus/ (Go)         bus entre agentes

El ciclo: se decide (decide/) a qué cuenta (proveedor/modelo) asignar un trabajo según un *tier*; se delega (delegation.rs) contrastando la petición contra el plan; se ejecuta (agent-runtime/run/); se revisa (state/findings/) y se emite un veredicto; todo queda en el log de eventos SQL, que es la memoria del sistema.

## Las tres mejores ideas

### 1. La delegación se DECIDE contra el plan, no se acepta

**La idea.** Cuando un worker pide permiso para tomar un paso, la petición no se acepta por ser válida en abstracto: se contrasta contra el **plan del requester**. La función decide(plan, request) devuelve Accepted o Rejection según si la petición nombra un paso del plan y aporta las piezas que ese paso exige. Y hay una regla adicional dura: worker_may_take(step) — *un paso que ya ha sido comprobado por el revisor NO se puede volver a dar a un worker, traiga lo que traiga la petición*.

**Por qué es buena.** Convierte la delegación en un acto verificable contra un artefacto (el plan), no en una confianza. Impide el "trabajo duplicado" y el "trabajo fuera de plan", que son las dos formas típicas de que una flota de agentes se contamine entre sí.

**Dónde está.**
- crates/agent-core/src/delegation.rs — Request, Accepted, Rejection, Named, decide(), worker_may_take()
- crates/agent-core/src/delegation/tests.rs
- crates/agent-core/src/decide/assign/dispatch/ (con refusal_tests.rs)

### 2. Findings de revisión estructurados, con el veredicto validado contra los problemas abiertos

**La idea.** El resultado de una revisión no es texto libre: es una lista de *findings* con severidad (Severity, con blocks() para decir si bloquea). Una pasada posterior **responde** a esos findings (Answer). Al parsear, el veredicto se **comprueba contra todos los problemas abiertos**: parse_report() lee los findings y las respuestas de verificación y valida el veredicto; parse_verification() admite explicaciones pendientes. Hay además un parser cuidadoso de vallas de código (Fence, fence_marker) para no interpretar como finding una línea dentro de un bloque cercado.

**Por qué es buena.** Convierte "el revisor dijo que estaba bien" en un dato con invariantes comprobables. Y permite el flujo de **segundas opiniones** (state/findings/opinions/, review_response/opinion.rs): cuando un finding se disputa, otro modelo emite su opinión y el sistema conserva ambos.

**Dónde está.**
- crates/agent-core/src/review_findings.rs — Severity, Finding, Answer, Report, AnswerMistake, AnswerDiagnostic, ReportError, ReportProblem, parse_report(), parse_verification(), Fence
- crates/agent-core/src/state/findings/ (answers.rs, disputes.rs, opinions.rs, shared.rs)
- crates/agent-core/src/review_response/opinion.rs
- Migraciones: crates/agent-runtime/src/history/008-finding-decisions.sql, 009-second-opinions.sql, 010-opinion-ends.sql

### 3. El plan tiene pasos que se juzgan, y el juez es un objeto de primera clase

**La idea.** No todo paso del plan se ejecuta: hay pasos que pasan por un *check* (un juez, con su propio tiempo límite: check_run) y hay comandos que se rechazan por prefijo (refuse_command). steps_to_judge devuelve el subconjunto de pasos que hay que juzgar y steps_to_run el subconjunto que puede ejecutarse. El estado del juicio (JudgementState) es explícito y versionado en SQL (017-step-judgements.sql).

**Por qué es buena.** Separa "plan" de "ejecución" de "juicio" en tres artefactos distintos, con un gate entre medias. Es la misma arquitectura de *gate* que MegaDaemon ya tiene en crates/gates/, pero aplicada al **contenido del plan** y no al código.

**Dónde está.**
- crates/agent-core/src/plan/judge.rs — JudgementState, steps_to_judge(), steps_to_judge_with(), check_run(), steps_to_run(), refuse_command()
- crates/agent-core/src/decide/checks/ (commits.rs, markers.rs)
- crates/agent-runtime/src/history/017-step-judgements.sql

## Qué podría tomar MegaDaemon

**Punto de integración principal: rust-core/src/delegate.rs + rust-core/src/tool_policy.rs + rust-core/src/agent_mejora.rs.**

1. **La delegación de MegaDaemon, contrastada contra un plan.** delegate.rs ya tiene cola, enrutado determinista, EWMA de calidad por cuenta y plantillas de prompt. El patrón de team-agents añade la pieza que falta: **cada tarea delegada lleva un plan**, y el motor comprueba que la tarea delegada corresponde a un paso del plan y que aporta lo que el paso exige. Concretamente, submit en delegate.rs podría exigir un plan_ref más un step_id, y el enrutado rechazaría (no ejecutaría) una tarea sin anclaje. Esto convierte el "enjambre oportunista" en algo auditable.
2. **Findings de revisión estructurados para el motor de auto-mejora.** agent_mejora.rs agrupa fallos por kind y busca el error que se repite. Con el modelo de findings (severidad, respuesta, veredicto validado contra los problemas abiertos), la mejora deja de ser "un texto propuesto" y pasa a ser "un finding con severidad, con su respuesta y con la condición que lo cierra". Encaja con el journal de auditoría SQLite que ya existe en tool_policy.rs.
3. **El "tier" de cuenta como concepto explícito.** decide/assign/tier.rs clasifica cuentas por capacidad (más inteligente para planificar y revisar, menos inteligente para lo mecánico). MegaDaemon ya tiene esa intuición en delegate.rs (prefiere cuentas gratuitas, reserva las de pago como último recurso) pero no la explicita. Convertirlo en un tier declarado por cuenta es barato y hace el enrutado explicable desde la Web UI.

**Extra reutilizable:** el patrón de *historia como migraciones SQL numeradas y nombradas por evento* (008 a 033) es una forma muy legible de evolucionar un esquema de eventos, y encaja con el historial de MegaDaemon en board.rs y job_queue.rs.

**Puerto directo:**

- `crates/agent-core/src/delegation.rs` (`decide`) -> `rust-core/src/delegate.rs`.
- `crates/agent-core/src/review_findings.rs` (`parse_report`) -> `rust-core/src/agent_mejora.rs`.
- `crates/agent-core/src/plan/judge.rs` (`steps_to_judge`) -> `rust-core/src/juzgo_pasos.rs`.
- `crates/agent-core/src/decide/assign/tier.rs` (`tier`) -> `rust-core/src/delegate.rs`.

**Puerto aplicado (2026-12-04).** El juez de pasos ya esta trasplantado y testeado dentro de MegaDaemon: `rust-core/src/juzgo_pasos.rs` (modulo nuevo, declarado en `rust-core/src/lib.rs`), commit `65539fe`, 15/15 tests en verde en crate aislado. Se conserva la logica del upstream (los tres veredictos, que pasos hay que juzgar y el rechazo de comandos por palabras completas) y se sustituyen sus tipos `Plan`/`Step`/`ItemId` por un trait `Paso` propio, para que lo alimente cualquier plan del daemon (delegacion, tareas, skills). El crate real `rust-core` lo compila el root: en este nodo (2 CPU, 3 GB sin swap) compilarlo tumba el nodo por OOM.

**Segundo puerto aplicado (2026-12-04).** El modelo de hallazgos de revision tambien esta dentro: `rust-core/src/hallazgos_revision.rs` (modulo nuevo, declarado en `rust-core/src/lib.rs`), 9 tests en verde en crate aislado. Se toma del upstream el nucleo de decision: la escala de importancia (`BLOCKER` / `MAJOR` / `MINOR`), la regla de que **solo los hallazgos menores permiten aprobar** (un veredicto de aprobacion con un bloqueante o un mayor abiertos es una contradiccion y se detecta como tal) y la proteccion de la explicacion aceptada, que sigue sin bloquear **hasta que su fichero cambie**. Eso es lo que necesita `agent_mejora.rs` para no fiarse del veredicto del modelo y para saber cuando una aprobacion vieja deja de valer. No se porta el lexer del protocolo de texto (`parse_report`): es un parser del formato concreto de aquel repo, y aqui los hallazgos llegan ya estructurados.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Estado del proyecto**: el README avisa de que "changes every day and has not reached version 1.0.0; los comandos, la configuración y los ficheros que guarda pueden cambiar". El diseño es bueno, pero **las APIs no son estables**: no sirve como referencia de API, sólo de patrón.
- **Seguridad declarada como pendiente**: el roadmap incluye "better security hardening (landlock, dockerize)" y el dashboard "no soporta ninguna autorización todavía; se supone que funciona dentro de una red tailscale". Es un diseño con frontera de confianza explícita pero sin implementarla todavía. MegaDaemon tiene una situación similar (el móvil, relay, tunnel) y no debe tomar esto sin endurecer.
- **Sin stars, sin topics, mantenido por una persona**: la validez empírica de los patrones (tiers, juzgar pasos) viene del auto-reporte del propio repo y de los informes en .agents/reports/.
- **Complejidad de adopción**: el modelo "agente decide, agente juzga, agente revisa, agente opina" multiplica la superficie de prompts. MegaDaemon ya tiene meta_agent.rs y subagentes.rs; el riesgo real es duplicar ese rol tres veces.
