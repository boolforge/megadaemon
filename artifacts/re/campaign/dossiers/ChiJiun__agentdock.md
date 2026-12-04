# ChiJiun/agentdock

- URL: https://github.com/ChiJiun/agentdock
- License: unknown | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 340 files

## Que es
Un *workbench* de agentes de código, agnóstico de agente, en Rust, inspirado en los patrones de usabilidad de Claude Code Desktop. Un único entorno de escritorio para múltiples agentes, worktrees de git aislados, aprobaciones de herramientas controladas, workflows de review/CI verificables y, en el futuro, ejecución remota resiliente. **Estado: implementación temprana** — la UI React/Vite es un prototipo en memoria; aún no hay runtime ACP ni binario de escritorio Rust/Tauri integrado.

## Stack
Tauri 2 + React/TypeScript + Vite planeados; Rust + Tokio para la orquestación y el cliente ACP; SQLite para proyectos, tareas, sesiones, eventos y aprobaciones; Git CLI/worktrees y GitHub CLI/API; SSH + worker Rust persistente. Hoy: sólo el frontend de prototipo (TypeScript/React) más documentos de arquitectura.

## Arquitectura (según `docs/architecture.md`, estado "Proposed")
- UI (Tauri 2 + React) → CORE (Rust: Tasks, Sessions, Events) → ACP (client/adaptador + registro de capacidades) → RUNTIME (Claude Code / Codex / Octomind); CORE → WF (máquina de estados de workflow y ejecutor durable) → GIT y REMOTE (worker Rust por SSH); CORE → POL (policy/approval gate); CORE → DB (SQLite).
- Regla clave: **la UI no lanza comandos de shell arbitrarios**; llama a comandos Rust tipados. Toda ejecución de herramienta, aprobación, ámbito de tarea y transición de sesión pasa por el límite del backend.
- `docs/architecture/language-policy.md` — la "Language Policy / Context Composition Layer" resuelto en scopes Global → Project → Session → Task, con *snapshot* de la versión de política.
- `docs/decisions/0001-independent-workbench.md`, `docs/decisions/0002-source-reuse.md` (decisión de **reimplementar**, no vendorizar) y `docs/roadmap.md` con gates de release.
- `prototypes/language-policy/` — prototipo de referencia en TS de la resolución de política.

## Las tres mejores ideas
1. **Política de lenguaje como capa de resolución por scopes con snapshot de versión** (`docs/architecture/language-policy.md`, `prototypes/language-policy/`). Las preferencias `zh-TW`/`en-US` se resuelven Global → Project → Session → Task, se *snapshot*ea la versión de la política, y el host Rust compone overlays de lenguaje acotados; el frontend sólo renderiza. *Por qué es buena*: una resolución de preferencias con scopes es un problema real de todo producto multiusuario/multi-proyecto, y el "snapshot de versión" hace que una sesión sea reproducible aunque la política cambie después. *Dónde*: `docs/architecture/language-policy.md`, el prototipo en `prototypes/language-policy/`.
2. **"Safety as code": permisos, topes de presupuesto y reglas de aprobación los aplica el host, no el prompt** (principio 4 del README; componente `POL` en `docs/architecture.md`). *Por qué es buena*: es la misma tesis que sostiene el gate de propiedad intelectual de MegaDaemon: la garantía no puede depender de que el modelo "recuerde" obeyingla. *Dónde*: el componente `POL` del diagrama de `docs/architecture.md`.
3. **Puertas de release explícitas y ADR como Culture del proyecto** (`docs/roadmap.md`, `docs/decisions/0001`, `docs/decisions/0002`). Cada feature grande tiene una issue y un ADR; el ADR-0002 declara formalmente la decisión de **reimplementar** en vez de vendorizar código ajeno. *Por qué es buena*: es exactamente la regla de este proyecto (documentar, no copiar) convertida en un artefacto de proceso del repo. *Dónde*: `docs/decisions/0002-source-reuse.md`, `docs/roadmap.md`.

## Qué podría tomar MegaDaemon
- **Política de lenguaje / composición de contexto por scopes**: si la Web UI de MegaDaemon va a tener varios proyectos, sesiones y tareas, un resolvedor de preferencias por scope con snapshot de versión evita que la política cambie a mitad de una sesión. Punto de integración: la capa de composición de contexto de `rust-core/src/` (la que hoy decide qué system prompt y qué herramientas se inyectan).
- **ADR como formato de decisión**: los cambios que toquen el gate o el motor de auto-mejora de MegaDaemon deberían dejar un ADR con la alternativa descartada. Punto de integración: el directorio de docs del repo, sección de arquitectura.
- **Snapshot de la política de permisos por sesión**: si las reglas del gate cambian, cada sesión debe seguir viendo las reglas con las que arrancó, igual que un proceso. Punto de integración: el módulo de gates de `rust-core/src/`.

## Riesgos
- **Licencia unknown**: la API reporta `spdx_id: null`. **No copiar código**; sólo ideas. (Además el repo declara explícitamente que no vendoriza fuente ajena.)
- **Prototipo sin backend**: el repo es en su mayoría UI mock y documentos. Nada de lo que hay es reutilizable tal cual; el valor es conceptual.
- **Solapamiento con ACP**: el propio README apunta a `hotic/acpira` y a un fork propio. El ecosistema ACP está en movimiento; atar la arquitectura a un ACP inestable es un riesgo para MegaDaemon.
- **Nombre sin validar**: el README admite que "AgentDock" es un nombre de trabajo sin comprobar marcas. No usarlo tal cual.
