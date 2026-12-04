# facebookresearch/Pearl

- URL: https://github.com/facebookresearch/Pearl
- License: MIT | Language: Python (Jupyter Notebook) | Stars: 3040 | Last push: 2026-11-17
- Size: 228 files (blobs del árbol), 57 MB

## Que es
Biblioteca de *reinforcement learning* publicada por el equipo de Applied RL de Meta. Sirve para construir agentes que optimizan recompensa **acumulada a largo plazo** y que aguantan entornos con observabilidad parcial, feedback disperso y alta estocasticidad (bandits contextuales, Dec-POMDP, POMDP, sistemas multi-agente). El público es doble: investigadores que quieren una base limpia y equipos que meten el agente en producción. No es un framework de "chatear con un LLM": es una librería de aprendizaje por refuerzo con componentes componibles, tipo PyTorch.

## Stack
Python 3 sobre PyTorch (`pip install -e .`, `pyproject.toml`). 203 ficheros `.py`, 7 notebooks, 6 `.md`. Tests con pytest y cobertura en codecov; CI en `.github/workflows/`. Los entornos de ejemplo vienen de Gym (`pearl/utils/instantiations/environments/gym_environment.py`). Los componentes son `nn.Module` de PyTorch, y por eso heredan `state_dict()` / `load_state_dict()` sin código extra. No hay servidor, ni CLI, ni base de datos: es una librería que se importa.

## Arquitectura
El núcleo es `pearl/pearl_agent.py` (`PearlAgent`), que ensambla piezas intercambiables y expone un contrato de cuatro verbos: `reset(observation, action_space)` → `act(exploit=False)` → `observe(action_result)` → `learn()`. Cada habilidad del agente vive en su propia carpeta bajo `pearl/`:
- `pearl/policy_learners/` — dos **buckets** de problema: `contextual_bandits/` (decisión de un golpe) y `sequential_decision_making/` (secuencia con herramientas), más `exploration_modules/`.
- `pearl/neural_networks/` — redes por bucket (`contextual_bandit/`, `sequential_decision_making/`), con variantes como `TwoTowerQValueNetwork`, `DuelingQValueNetwork` o `QuantileQValueNetwork`.
- `pearl/replay_buffers/` — memoria de experiencia por tipo de problema.
- `pearl/action_representation_modules/`, `pearl/history_summarization_modules/`, `pearl/safety_modules/` — codificación de acciones, resumen de historia y guardas de seguridad.
- `pearl/user_envs/envs/` y `pearl/user_envs/wrappers/` — los entornos y sus envoltorios.
- `pearl/api/` — la superficie pública estable; `pearl/utils/` — instanciación, utilidades funcionales y scripts de benchmark.

## Las tres mejores ideas
1. **Todo componente es serializable y comparable.** Cada pieza (agente, learner, módulo de exploración) produce un `state_dict` y sabe restaurarlo; además expone un `compare(otro)` que devuelve **una lista de diferencias en texto**. La idea es que "dos agentes equivalentes" sea una aserción ejecutable, no una intuición. Dónde vive: `pearl/pearl_agent.py` (`PearlAgent.compare`), `pearl/policy_learners/sequential_decision_making/actor_critic_base.py` (`get_extra_state` / `set_extra_state`).
2. **Contrato de cuatro verbos (`reset/act/observe/learn`) como interfaz universal.** El mismo objeto agente vale para un bandit y para una secuencia con herramientas porque el bucle es siempre el mismo; la diferencia está en qué `PolicyLearner` y qué `ReplayBuffer` se enchufan. Dónde vive: `pearl/api/` y `pearl/pearl_agent.py`.
3. **El contexto de una decisión se puede resumir antes de darla al modelo.** `history_summarization_modules/` existe como pieza de primera clase: el agente no arrastra el historial crudo, lo destila. Es la misma tensión que tiene cualquier agente agéntico con ventana de contexto, resuelta como componente intercambiable en vez de como parche. Dónde vive: `pearl/history_summarization_modules/`, enganchado al learner vía `set_history_summarization_module`.

## Qué podría tomar MegaDaemon
- **Estado serializable + verificación por comparación para el motor de auto-mejora.** Hoy `rust-core/src/agent_mejora.rs` expone `analizar()`, `aprender()`, `ultima_nota()` e `indice()`, y persiste notas en disco. La idea de Pearl sugiere: que `Aprendizaje` tenga un volcado versionado (`state_dir.rs`) y un `comparar()` que enumere diferencias entre dos motores, de modo que "restauré y recuperé el mismo estado" sea verificable por el gate y no por confianza. Concreto: `rust-core/src/agent_mejora.rs` + `rust-core/src/state_dir.rs`.
- **Los dos buckets del motor de delegación.** `rust-core/src/delegate.rs` ya tiene `DelegationTask`, `PlanStep` y `AccountStats`; `rust-core/src/agent_adapters.rs` tiene `task_type_of(name) -> TaskType`. Pearl propone separar explícitamente *tareas de un golpe* (clasificar, resumir, triar tickets) de *tareas con secuencia y herramientas`, con estrategia distinta para cada bucket. Concreto: `rust-core/src/delegate.rs`.
- **Comparar catálogos, no ficheros.** `crates/gates/src/arnes.rs` ya tiene `comparar_catalogos`; el `compare()` de Pearl generaliza el patrón: dos plantillas de skill, dos configuraciones de provider o dos versiones del plan de auto-mejora deberían poder compararse y devolver diferencias nombradas. Concreto: `crates/gates/src/arnes.rs` y `crates/gates/src/propietario.rs`.


**Puerto directo:** `pearl/policy_learners/sequential_decision_making/actor_critic_base.py` (`compare`) -> `rust-core/src/agent_mejora.rs` (comparar dos motores y devolver la lista de diferencias).

**Puerto directo:** `pearl/policy_learners/sequential_decision_making/actor_critic_base.py` (`get_extra_state`, `set_extra_state`) -> `rust-core/src/state_dir.rs` (estado extra fuera de los parámetros, en el volcado del motor).

**Puerto directo:** `pearl/policy_learners/contextual_bandits/neural_linear_bandit.py` (`set_history_summarization_module`) -> `rust-core/src/contexto.rs` (el resumen de historial como componente enchufable).

**Puerto directo:** `pearl/replay_buffers/tensor_based_replay_buffer.py` (`TensorBasedReplayBuffer`, `push`) -> `rust-core/src/agent_digest.rs` (memoria de experiencia con su propio volcado).

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`). No añade condiciones al trabajo.
- **Riesgo conceptual grave**: Pearl optimiza una recompensa numérica. El motor de auto-mejora de MegaDaemon trabaja con señales cualitativas (errores, logs, texto). Forzar el bucle `learn()` sobre señales cualitativas puede producir "aprendizaje" ruido o, peor, optimizar la métrica equivocada.
- **Coste de corpus**: 228 ficheros y 57 MB (incluye pesos `.pt`). El repo de MegaDaemon no debe alojar el corpus; sólo la idea, como este dosier.
- **Edad y foco**: la biblioteca se presentó en 2023-2024 y su último push es de 2026-11-17; el diseño sigue vivo, pero el ecosistema alrededor (wrappers de Gym, benchmarks) ya no es donde está la innovación.
