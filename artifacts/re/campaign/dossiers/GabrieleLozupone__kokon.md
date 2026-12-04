# GabrieleLozupone/kokon

- URL: https://github.com/GabrieleLozupone/kokon
- License: AGPL-3.0 | Language: Rust (+ TypeScript, Tauri) | Stars: 526 | Last push: 2026-11-29
- Size: 941 files, 228 MB

## Que es
Editar fotos describiendo el cambio, **en tu propia GPU**: alternativa libre a "Nano Banana" y al relleno generativo. Un instalador para Windows, Mac y Linux monta el mejor modelo abierto para tu hardware (Qwen-Image 2.1); pintas una zona, escribes lo que quieres y obtienes la edición. Las fotos no salen del ordenador y no hay límite diario. Además expone un **servidor MCP** para que los agentes usen el editor. El público: quien edita imágenes y no quiere pagar ni subir sus fotos.

## Stack
Rust en crates: `qls-core` (motor, planificador, pipeline, configuración, catálogo) y `qls-service` (API HTTP con `AuthCtx` y CORS). Tauri (`src-tauri/`) con front React (`src/components/`). `engine-mac/` para el motor en Mac, `engine.json`, `docker/`, `mcp/`, `site/`, `marketing/`, `docs/`, `AGENTS.md`, `CLAUDE.md`, `SECURITY.md`, `NOTICE`.

## Arquitectura
- `crates/qls-core/src/planner.rs` — **el planificador**: `Mode`, `ResolvedMode`, `InpaintAction`, `subject`, `UpscaleMethod`, `UpscaleSpec`, `resolve`. Traduce la petición a un modo de operación concreto.
- `crates/qls-core/src/pipeline.rs` — la ejecución: `BackendOptions`, `PreparedJob`, `EnhancerView`, `EnhancerKind`, `prompt`, `vae_tiling_params`.
- `crates/qls-core/src/engine.rs` — el estado: `Job`, `JobView`, `JobStatus`, `is_terminal`, `Event`, `LoraView`, `LoraPatch`.
- `crates/qls-core/src/config.rs` — el backend por máquina: `GpuBackend`, `TextEncoderPlacement`, `device_prefix`, `engine_subdir`, `for_vendor`, `RefineMode`.
- `crates/qls-core/src/catalog.rs` — el catálogo de descargas: `FileKind`, `Download`, `join_rel`, `is_zip`, `urls`, `at`.
- `crates/qls-service/src/api.rs` — la API: `router`, `AuthCtx`, `ApiError`, `cors`.

## Las tres mejores ideas
1. **Un planificador que resuelve el modo antes de ejecutar nada.** `planner.rs` (`Mode`, `ResolvedMode`, `InpaintAction`, `resolve`, `subject`, `UpscaleSpec`) decide de forma determinista qué operación corresponde a la petición: no hay que adivinarlo dentro del motor. La idea: **separar "qué hay que hacer" de "cómo se hace"**, como un compilador pequeño. Dónde vive: `crates/qls-core/src/planner.rs`.
2. **El estado del trabajo tiene terminalidad explícita y una vista pública.** `engine.rs` (`JobStatus`, `is_terminal`, `Job`, `JobView`, `Event`): la UI consume una vista, no el estado interno. La idea: **un tipo "vista" separado del tipo "estado" evita filtrar datos internos a la interfaz**. Dónde vive: `crates/qls-core/src/engine.rs`.
3. **La configuración se resuelve por vendedor de GPU con prefijo de dispositivo.** `config.rs` (`GpuBackend`, `device_prefix`, `for_vendor`, `engine_subdir`, `TextEncoderPlacement`): el motor se coloca donde el hardware lo pide. La idea: **la configuración "de dónde va cada cosa" se deriva del entorno, no se escribe a mano**. Dónde vive: `crates/qls-core/src/config.rs`.

## Qué podría tomar MegaDaemon
- **El patrón "resolver" como etapa explícita antes de ejecutar.** MegaDaemon tiene `rust-core/src/format_oracle.rs`, `agent_coding.rs` y `tool_policy.rs`: un planificador que convierte una petición en un modo concreto, antes de tocar el sistema, es la forma de evitar efectos improvables. Concreto: `rust-core/src/format_oracle.rs`.
- **Estado con terminalidad y vista pública.** Concreto: `rust-core/src/subagentes.rs` (`EstadoSubagente`) y `rust-core/src/webui.rs`.
- **Catálogo de descargas con rutas relativas calculadas.** Concreto: `rust-core/src/state_dir.rs` y `self_update.rs`.
- **El MCP como puerta del editor para los agentes.** Concreto: `rust-core/src/mcp_server.rs`.


**Puerto directo:** `crates/qls-core/src/planner.rs` (`Mode`, `ResolvedMode`, `InpaintAction`, `resolve`, `UpscaleSpec`) -> `rust-core/src/format_oracle.rs` (resolver el modo de operación antes de tocar el sistema).

**Puerto directo:** `crates/qls-core/src/engine.rs` (`Job`, `JobStatus`, `is_terminal`, `Event`, `JobView`) -> `rust-core/src/job_queue.rs` (estado del trabajo con terminalidad explícita y vista pública separada).

**Puerto directo:** `crates/qls-core/src/pipeline.rs` (`BackendOptions`, `PreparedJob`, `EnhancerKind`) -> `rust-core/src/agent_coding.rs` (preparación del trabajo antes de ejecutarlo).

**Puerto directo:** `crates/qls-core/src/config.rs` (`GpuBackend`, `device_prefix`, `for_vendor`, `TextEncoderPlacement`) -> `rust-core/src/hw_mapper.rs` (la configuración se deriva del hardware, no se escribe a mano).

**Puerto directo:** `crates/qls-core/src/catalog.rs` (`FileKind`, `Download`, `join_rel`, `is_zip`) -> `rust-core/src/state_dir.rs` (catálogo de descargas con rutas relativas calculadas).

## Riesgos
- **Licencia AGPL-3.0** (dato de cabecera): el fichero se copia, pero el conjunto enlazado queda copyleft, así que hay que decirlo en la licencia del daemon.
- **Dominio ajeno**: edición de imágenes con modelos locales; casi nada de esto aplica al daemon agéntico. Lo aprovechable es la **forma** (planificador / pipeline / estado / configuración por hardware), no el contenido.
- **Dependencias de modelos pesados**: Qwen-Image, LoRA (`LoraView`, `LoraPatch`), tensores; en un daemon de Android eso es inviable. No trasladar.
- **Riesgo de modelo de licencia mixto**: AGPL en el repo + modelos con sus propias licencias; el `NOTICE` y `licenses/` hay que leerlos antes de cualquier uso.
- **Producto comercial con mucho front y assets** (228 MB, 941 ficheros): la proporción no es la de MegaDaemon.
