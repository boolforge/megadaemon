# Hoja de Ruta: Resurrección y Refactorización del Monolito MegaDaemon (<20 MB)


> **What this is:** The roadmap to bring the monolith back under 20 MB, with the measured state.
> **Who should read it:** whoever is about to act on a dossier and needs the measured state first.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> **Fecha:** 2026-12-10 · **Base medida en repo (`rust-core` v13.4.0):**  
> - `bin/megadaemon-core` (build antiguo): **42 MB** (41,00 MiB, con `.symtab`/`.strtab` y payload sin comprimir)  
> - `dist/megadaemon-core-arm64` (build release optimizado): **11 MB** (`VERIFICADO EN DISPOSITIVO`, ELF64 ARM64 Bionic NDK r26c, stripped)  
> - Estructura actual: **206 módulos `.rs`** en `rust-core/src/` + **21 crates** en `crates/` (`gates`, `canal-guard`, `tunnel-watchdog`, `login`, `webhttp`, `webcdp`, `drive-oauth`, `drive-vault`, `forense`, `herramientas`, `hooks-payload`, `injector-payload`, `intel`, `megalint`, `npu-vs4l`, `oneliner`, `presupuesto`, `quality`, `redact`, `rescate`, `coronel`).  
> **Documentos base existentes:** [`historico/PLAN_OPTIMIZACION_BINARIO.md`](../../historico/PLAN_OPTIMIZACION_BINARIO.md) · [`historico/PLAN_S21_ULTRA_V15.md`](../../historico/PLAN_S21_ULTRA_V15.md) · [`REPO_TRIAGE.md`](../../REPO_TRIAGE.md)

---

## 1. Principio rector: Monolito intencional, modular por dentro

MegaDaemon mantiene un **único binario nativo Rust ARM64/Bionic** para minimizar sobrecoste de procesos, RAM residente (RSS), latencia IPC y complejidad de despliegue en Android. La mejora masiva no consiste en trocearlo en microservicios, sino en convertir un prototipo de 206 archivos acoplados en un **monolito con fronteras internas estrictas**:

1. **Núcleo puro testeable sin teléfono (`crates/*`):** contratos, parsers, máquinas de estado, redacción de secretos, retries, políticas de seguridad y *gates* corren en milisegundos en `cargo test` sin tocar el dispositivo.
2. **Adaptadores finos en `rust-core/`:** I/O de red, Android/Shizuku/CDP, NPU/NNAPI y servidor Cockpit `:3000` (fail-closed) delegan toda la lógica a los crates de dominio.
3. **Presupuesto estricto de tamaño (<20 MB objetivo, ~11 MB actual):**
   - Mantener `strip = true` en el override de perfil `[profile.release.package.megadaemon-core]`.
   - Mantener compresión `zstd` en `build.rs` para payloads embebidos (`hooks-payload`).
   - Preservar `panic = "unwind"` (necesario por `catch_unwind` en `cockpit_server.rs` y `webui.rs` para no tumbar el túnel ante fallos de ruta).
   - Evaluar `minSdk >= 28` (`--pack-dyn-relocs=relr`) y `-C llvm-args=-enable-machine-outliner=always` midiendo cada cambio con `readelf -SW`.

---

## 2. Fases de refactorización incremental (sin reescrituras big-bang)

| Fase | Objetivo | Criterio de salida (medible) |
| :--- | :--- | :--- |
| **F0 · Línea base y limpieza** | Fijar commit SHA, retirar artefactos duplicados (`bin/megadaemon-core` 42 MB obsoleto vs `dist/megadaemon-core-arm64` 11 MB), consolidar documentación dispersa bajo `docs/` y `docs/research/`. | `cargo build --release` y `cargo test` en verde; binario `dist/` ≤ 15 MB; 0 secretos en git (`gitleaks`). |
| **F1 · Desacoplamiento de `providers.rs` (213 KB)** | Trocear `providers.rs` en adaptadores tipados por proveedor (con contratos en `provider_catalog.rs`, `provider_dialect.rs`, `provider_retry.rs`), unificando streaming SSE, *rate limits*, jitter, cancelación y *fail-closed* auth. | Ningún archivo de proveedor > 500 LOC; tests contractuales con servidor HTTP local (0 red externa). |
| **F2 · Consolidación de herramientas y puente ClosePaw/Shelly** | Integrar el adaptador OpenAI-compatible de Antigravity (`tools/closepaw_agy_bridge.py` → módulo opcional en `rust-core`) y MCP limpio con Shelly/ClosePaw sin duplicar runtimes Python/Node. | Latencia p95 del puente local < 15 ms de overhead; pruebas E2E de `chat/completions` + *tool calls* pasando. |
| **F3 · Exportador nativo multi-proveedor** | Unificar exportación JSON/Markdown de conversaciones (ChatGPT, Gemini, Kimi, MiniMax, Grok, DeepSeek, Mistral/Vibe, Manus) usando `crates/webhttp` + `crates/redact` sin navegador en runtime cuando exista API/OAuth compatible. | Tests de regresión por proveedor + verificación de redacción de secretos en 100% de exportaciones. |
| **F4 · Endurecimiento, Fuzzing y Telemetría Real** | Añadir *fuzzing* de parsers (ELF, SSE, JSON, NDJSON), inyección de fallos de red/disco y benchmarks reproducibles de RSS, CPU-seconds y p50/p95/p99 en SM-G998B. | RSS idle < 25 MB, pico controlado, 0 panics no capturados, cobertura crítica verificada. |

---

## 3. Matriz de métricas verificables (traduciendo metas cualitativas a ingeniería)

| Meta del usuario | Métrica exacta | Base medida (2026-12-10) | Objetivo |
| :--- | :--- | :--- | :--- |
| **Binario < 20 MB** | Tamaño ELF64 ARM64 `release` (`stat -c %s`) | `42 MB` (old `bin/`) · **`11 MB`** (`dist/megadaemon-core-arm64`) | **< 20 MB** (techo duro en CI: `18 MiB`) |
| **Menor memoria** | RSS idle y pico (`VmRSS`/`VmHWM` en SM-G998B) | Pendiente medir v13.4 en vivo | Idle ≤ 20 MiB, pico acotado por cachés limitadas |
| **Menor CPU** | CPU-seconds por operación y latencia p50/p95/p99 | Ver `tools/bench_*.py` | Reducción verificada antes/después en cada PR |
| **Fiabilidad / Robustez** | `cargo test` + *contract tests* + *fuzzing* + 0 `unwrap()` en rutas de red | 93+ tests en `rust-core/tests/` | 100% suites en verde + `clippy -D warnings` + `unsafe-ceiling.tsv` |
| **Reutilización responsable** | Auditoría de licencia, tamaño y dependencias antes de importar código externo | Ver [`REPO_TRIAGE.md`](../../REPO_TRIAGE.md) y `deny.toml` | 0 licencias incompatibles; 0 dependencias infladas sin benchmark |
