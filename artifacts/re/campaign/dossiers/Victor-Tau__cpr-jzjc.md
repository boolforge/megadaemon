# Victor-Tau/cpr-jzjc

- URL: https://github.com/Victor-Tau/cpr-jzjc
- License: MIT | Language: Rust (+ TypeScript front) | Stars: 13 | Last push: 2026-12-03
- Size: 159 files (97 `.md`, 16 `.rs`, 7 `.py`, 5 `.ts`)

## Que es
Plugin para la plataforma Codex Proxy RS: sirve para **detectar si una cuenta está siendo servida por un modelo peor del que dice** (lo que el proyecto llama "降智", degradación silenciosa). La técnica es la *huella digital numérica* de lm-detector: se manda una batería de desafíos al modelo, se calculan rasgos estadísticos de la respuesta (cifras, sumas, formas de secuencia, transiciones) y se compara con una biblioteca de referencias para obtener una probabilidad por modelo candidato. Si la cuenta no responde como el modelo declarado, el plugin puede deshabilitar su asignación, moverla a un grupo de cuarentena y avisar. El público son operadores de un pool de cuentas, no desarrolladores.

## Stack
Rust en backend (`backend/src/`) + front TypeScript (`frontend/src/`). El kernel de scoring es un **port nativo en Rust del SDK de lm-detector** (`backend/src/lmfpd/`: `features.rs`, `ranker.rs`, `codec.rs`, `data.rs`, `analysis.rs`, `challenge.rs`), sin runtime de Python. Depende del SDK del anfitrión por git con rev fijado (`gateway-plugin-sdk`). `unsafe_code = "forbid"` en `[lints.rust]`; release con `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`. Empaquetado como tar.gz por arquitectura con `.sha256`.

## Arquitectura
- `backend/src/domain.rs` — modelo: `Config`, `Schedule`, `Filter`, `DegradeRule`, `RequestRejectedAction`, `Account`, `Group`, `Challenge`, `Sample`, `Candidate`, `Family`, `Score`, con `validate` y `canonical` (normalizar config antes de persistir).
- `backend/src/engine.rs` — el motor: `Engine::new`, `challenges`, `sample`, `score`, `cached`; los tests comparan contra el comportamiento del detector upstream (`upstream_conformance_scores_match`).
- `backend/src/banks.rs` — la biblioteca de huellas: `Bank`, `Model`, `Update`, `hash`, `engine_commit`, `builtin_bytes`, `validate`, `decompress`, `download_from`, `persist`.
- `backend/src/manager.rs` — persistencia de config, jobs y bancos; `recover_interrupted` (reanuda jobs tras caída) y `migrate_banks`.
- `backend/src/progress.rs` — progreso publicable y cancelación cooperativa (`is_cancelled`).
- `backend/src/host.rs` — puente con el anfitrión: `accounts`, `groups`, `keys`, `RequestLog`, `parse_request_log`, `model_execute_request`.
- `frontend/src/` — la página de gestión (cuentas, parámetros, informes).

## Las tres mejores ideas
1. **Verificar que el modelo que responde es el modelo que pediste.** Es la idea madre del repo: comparar la respuesta real contra referencias y obtener una probabilidad por candidato, con calibración (`Calibration`, `calibrate`) y estado de probabilidad (`ProbabilityStatus`). Es "detección de suplantación de modelo" hecha con estadística y sin depender de que el proveedor diga la verdad. Dónde vive: `backend/src/lmfpd/ranker.rs` (`Ranker`, `nearest`, `baseline`, `positional_decision`, `calibrate`), `backend/src/lmfpd/features.rs`, `backend/src/engine.rs` (`score`).
2. **No decidir con una sola muestra: regla de re-test, umbral de confianza y confirmaciones consecutivas.** `DegradeRule` admite dos criterios (modelo degradado presente / no coincide con el objetivo), con desafíos por ronda (1-3), umbral de confianza y número de rondas de confirmación consecutivas; además, los resultados de baja confianza **se repiten automáticamente**. Dónde vive: `backend/src/domain.rs` (`DegradeRule`, `default_challenges_per_round`, `default_max_concurrency`, `default_trigger_cooldown`, `next_due`), `backend/src/engine.rs`.
3. **La biblioteca de referencias es un artefacto versionado, verificable y reversible.** `banks.rs` la guarda con hash, commit del motor, copia *built-in* de fábrica, validación y compressed round-trip; y la UI permite **revertir a la versión anterior** y restaurar la incluida. La idea: un detector es tan bueno como sus referencias, y las referencias son datos que hay que versionar como el código. Dónde vive: `backend/src/banks.rs` (`hash`, `engine_commit`, `builtin_bytes`, `validate`, `persist`, `fetch`).

## Qué podría tomar MegaDaemon
- **El gateway honesto que *verifica* el modelo.** El proyecto ya tiene una directriz de honestidad del gateway (`rust-core/src/llm_gateway.rs`). Esta es la técnica que la hace verificable: una comprobación estadística del estilo de la respuesta, con calibración y umbral, antes de dar por bueno un `model` solicitado. Concreto: `rust-core/src/llm_gateway.rs` + `rust-core/src/antigravity_model.rs` + `rust-core/src/model_catalog.rs`.
- **Reglas de decisión con re-test y umbral, no con una sola muestra.** El motor de auto-mejora (`rust-core/src/agent_mejora.rs`) y el motor de delegación (`rust-core/src/delegate.rs`) toman decisiones sobre cuentas con una estadística; la regla "si la confianza es baja, repite antes de actuar" y "actúa sólo tras N confirmaciones consecutivas" es directamente aplicable y evita castigar una cuenta por un fallo puntual. Concreto: `rust-core/src/delegate.rs` (`AccountStats`, `AccountLearning`, `Adjustment`).
- **Disparar la comprobación desde el log de errores.** `backend/src/host.rs` (`parse_request_log`, `message_codes`) encadena un 503 del host con la cuenta afectada y encola una detección, con cooldown y excluyendo las peticiones del propio plugin. MegaDaemon tiene `rust-core/src/logs.rs`, `diagnostico.rs` y `alerts.rs`: la verificación de una cuenta debería dispararse **por el síntoma**, no por polling. Concreto: `rust-core/src/diagnostico.rs`.
- **Catálogo de referencias versionado con reversión.** `rust-core/src/model_catalog.rs` y `price_table.rs` (con `price_provenance` y `pricing_stale` en `delegate.rs`) ya viven en esa línea; la idea del banco con hash, copia de fábrica y *rollback* es el mismo patrón para el catálogo de modelos. Concreto: `rust-core/src/model_catalog.rs` + `crates/gates/src/arnes.rs`.


**Puerto directo:** `backend/src/lmfpd/ranker.rs` (`Ranker`, `nearest`, `calibrate`) -> `rust-core/src/antigravity_model.rs` (verificar estadísticamente que el modelo que responde es el modelo pedido).

**Puerto directo:** `backend/src/domain.rs` (`DegradeRule`, `default_challenges_per_round`, `default_trigger_cooldown`) -> `rust-core/src/delegate.rs` (regla de degradación con re-test, umbral de confianza y cooldown).

**Puerto directo:** `backend/src/banks.rs` (`hash`, `builtin_bytes`, `validate`, `persist`) -> `rust-core/src/model_catalog.rs` (catálogo de referencias versionado, con copia de fábrica y reversión).

**Puerto directo:** `backend/src/host.rs` (`parse_request_log`, `message_codes`) -> `rust-core/src/diagnostico.rs` (disparar la comprobación por el código de error del log de peticiones).

## Riesgos
- **Licencia MIT** (dato de cabecera): puerto directo del código, con la atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`). Depende del SDK del anfitrión por *git rev* (`zyycn/codex-proxy-rs`): el plugin no compila fuera de esa plataforma y su API pública no es estable.
- **Riesgo de falso positivo con consecuencias reales**: una statistically wrong veredicto deshabilita una cuenta y corta el trabajo de un usuario. Con una regla de degradación y acción automática ("deshabilitar cuenta"), un error del detector es un incidente. En MegaDaemon esto aplica al `delegate.rs`: una regla que apaga cuentas por una métrica heurística necesita umbrales y confirmationes, además de reversión manual.
- **Sesgo del detector**: la huella depende de la biblioteca de referencias y de la plantilla de desafíos (`challenge.rs`, `Language`, `Templates`); cambia el modelo y la huella cambia. Un detector sin versionar referencias queda obsoleto en silencio.
- **Docs enormes (97 `.md`)**: la mitad del repo es documentación de uso y changelog de compatibilidad con el anfitrión. El código útil es una fracción.
- **Madurez**: 13 estrellas, plugin 2.1.8,hostCompat entre 3.54 y 3.61. La técnica es transferible; la implementación, no.
