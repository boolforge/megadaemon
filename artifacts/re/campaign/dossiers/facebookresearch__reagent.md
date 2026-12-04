# facebookresearch/reagent

- URL: https://github.com/facebookresearch/reagent
- License: BSD-3-Clause | Language: Python | Stars: 3726 | Last push: 2026-11-17
- Size: 732 files

## Que es
Plataforma end-to-end de reinforcement learning aplicado que Meta usó internamente para sistemas de recomendación y decisión a gran escala. Empaqueta los algoritmos (DQN, PPO, SAC, CRR, Seq2Slate, bandits) con un flujo completo: preprocesado de datos, entrenamiento distribuido, evaluación contrafactual de políticas y servir optimizado. Ahora está **archivada y sin mantenimiento** (el propio README remite a Pearl como sucesor), pero su arquitectura sigue siendo material de referencia clásico.

## Stack
Python + PyTorch (modelado y entrenamiento), TorchScript (serving), Scala/Spark (preprocesado en `preprocessing/src/main/scala`), CircleCI, docs en Sphinx (`docs/conf.py`). Registro de clases por metaclase (`reagent/core/registry_meta.py`), dataclasses tipados como contrato (`reagent/core/dataclasses.py`), TensorBoard para métricas (`reagent/core/oss_tensorboard_logger.py`).

## Arquitectura
- `reagent/core/` — núcleo: `registry_meta.py` (metaclase que rellena automáticamente las clases unión y congela el registro), `dataclasses.py` (contratos de datos), `parameters.py` / `parameters_seq2slate.py` (hiperparámetros), `observers.py` + `tracker.py` + `running_stats.py` (métricas).
- `reagent/data/` — `data_fetcher.py`, `oss_data_fetcher.py`, `manual_data_module.py`, `reagent_data_module.py` (abstracción de dataset estilo PyTorch).
- `reagent/models/` — las redes por algoritmo (DQN, actor-critic, seq2slate).
- `reagent/gym/` — el bucle de RL: `agents/agent.py` (contrato de agente), `envs/` (entornos y `dynamics/`), `datasets/replay_buffer_dataset.py`.
- `reagent/evaluation/` — contrafactual: `doubly_robust_estimator.py`, `sequential_doubly_robust_estimator.py`, `weighted_sequential_doubly_robust_estimator.py`, `feature_importance/`, `world_model_evaluator.py`.
- `preprocessing/src/main/scala/com/facebook/spark/rl/` — pipeline Spark para的特征 de secuencia.

## Las tres mejores ideas
1. **Registro de clases que se autocompleta y se congela** (`reagent/core/registry_meta.py`, metaclase `RegistryMeta`). Al declarar una subclase de una clase unión, la metaclas rellena la unión automáticamente; una vez rellena, congela el registro para que no se acepten miembros nuevos. Es una forma barata de obtener "tipos cerrados" en Python dinámicamente y detecta en tiempo de import si alguien intenta añadir un caso no previsto. *Por qué es buena*: evita la clase de bug más común al añadir algoritmos a un motor de plugins. *Dónde*: `RegistryMeta.__init__`, `fill_union()`.
2. **Estimación contrafactual doubly-robust** (`reagent/evaluation/doubly_robust_estimator.py` y la variante secuencial). Permite estimar el valor de una política que nunca se desplegó combinando el estimador de propensities con un modelo de recompensa. *Por qué es buena*: es la única forma honesta de evaluar un agente antes de enviarlo a producción sin un simulador. *Dónde*: `reagent/evaluation/doubly_robust_estimator.py` y `weighted_sequential_doubly_robust_estimator.py`.
3. **Observers para instrumentación sin acoplar** (`reagent/core/observers.py` + `tracker.py`). El bucle del agente emite eventos y los observers se suscriben; el "tracker" decide si una métrica se persiste según el contexto. *Por qué es buena*: desacopla el motor de ejecución de la observabilidad y permite，我把幾何換成宏觀：把"哪些步驟值得記"變成可插拔策略，而不是硬編碼 if。 *Dónde*: `reagent/core/observers.py`, `reagent/core/tracker.py`.

## Qué podría tomar MegaDaemon
- **Gate de self-improvement**: MegaDaemon tiene un motor de auto-mejora. Adoptar el patrón de "registro congelado + unión autocompletada" en el motor de auto-mejora (`rust-core/src/` — el módulo que registra qué tipos de mejora son válidos) daría un contrato cerrado: sólo estrategias que se hayan registrado pueden auto-aplicarse, y el registro se congela al final de un ciclo para forzar revisión explícita. Es traducible a Rust con un macro procedural + una tabla estática de tipos.
- **Evaluación contrafactual de una política de delegación**: antes de que el motor de delegación cambie su estrategia (qué subagente lanza, con qué prompt), estimar el valor esperado offline con un estimador doubly-robust sobre los logs ya guardados. Punto de integración: el módulo de evaluación de `rust-core/src/` que hoy (si existe) sólo hace replay.
- **Observers para el motor de auto-mejora**: sustituir el logging directo por un bus de eventos + observers, de modo que la UI web, el ledger de métricas y el gate compartan un único flujo de eventos.

## Riesgos
- **Licencia BSD-3-Clause**: permisiva, con cláusula de distancias en commanders y endoso de Meta. El código es reutilizable legalmente; lo restringido es lo *moral*: copiar la implementación de Meta una obra que Meta ya ha sustituido (Pearl) es mala práctica de mantenimiento.
- **No copiar código**: el principio del proyecto es documentar, no transcribir. Aquí las ideas son de diseño (registro congelado, doubly-robust, observers) y son conocidas de la literatura académica; lo specificable es la *ubicación* (`registry_meta.py`, `evaluation/doubly_robust_estimator.py`).
- **Técnico**: Python/PyTorch/Spark es un stack que no encaja con el rust-core de MegaDaemon. Reimplementar doubly-robust en Rust es factable pero es trabajo de meses, no un port. Priorizar la idea (el estimador) sobre el artefacto (el fichero).
- **Riesgo de abandono**: repo archivado. Útil como referencia de diseño, no como dependencia.
