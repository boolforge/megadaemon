# foksa/codex-img

- URL: https://github.com/foksa/codex-img
- License: Apache-2.0 | Language: Rust | Stars: 2 | Last push: 2026-11-25
- Size: 160 files

## Que es
Genera imágenes desde la línea de comandos con tu suscripción de ChatGPT/Codex, sin API key y sin ejecutar el agente `codex`. Llama directamente al mismo endpoint de imágenes que usa el CLI de Codex, una petición JSON por imagen, sin modelo de chat en medio, reutilizando el login que `codex login` guardó en `~/.codex/auth.json`. La segunda mitad del producto es un **pipeline local de assets** que no necesita login ni cuota: convierte, recorta, redimensiona y quita fondos, ajusta a paletas, genera contact sheets, empaqueta atlases de texturas y construye pirámides de tiles. Todo lo que escribe es determinista: las mismas entradas dan los mismos bytes.

## Stack
Rust. Workspace con `crates/codex-img-core/` (núcleo: `atlas.rs`, `conversion.rs`, `conversion_record.rs`, `images.rs`, `output.rs`, `palette.rs`, `pixel_grid.rs`, `pyramid.rs`, `schemas.rs`, `settings.rs`, `sheet.rs`, `tile.rs`, `transform.rs`) y el binario en `src/` (`auth.rs`, `backend.rs`, `batch.rs`, `batch_refine.rs`, `convert.rs`, `json_edit.rs`, `manifest.rs`, `presets.rs`, `history.rs`, `events.rs`). Incluye un **agent skill** en `skills/codex-img/` (con un `codex_img.py`). Binarios precompilados para macOS (Apple Silicon/Intel), Linux (x86-64 y ARM64 estáticos) y Windows.

## Arquitectura
- Dos mitades con frontier claro: la mitad "generar" (`src/backend.rs`, `src/auth.rs`) habla con el endpoint de imágenes reutilizando `~/.codex/auth.json`; la mitad "pipeline local" (`crates/codex-img-core/`) es puro, offline y determinista.
- `src/batch.rs` + `src/batch_refine.rs` + `src/manifest.rs` — los "asset batches": de un spec JSON a ficheros generados, limpiados y convertidos en una pasada.
- `crates/codex-img-core/src/conversion_record.rs` — el **registro** de conversiones: cada transformación queda registrada, lo que la hace auditable y reversible en el flujo de lotes.
- `crates/codex-img-core/src/schemas.rs` — esquemas de los ficheros de entrada/salida.
- `src/events.rs` / `src/history.rs` — el historial de las operaciones.

## Las tres mejores ideas
1. **Determinismo estricto como contrato del pipeline local** ("Everything it writes is deterministic: the same inputs give the same bytes"). *Por qué es buena*: un asset pipeline determinista es cacheable, diffeable y reproducible; y permite que un agente que genera assets no introduzca deriva entre ejecuciones. Para MegaDaemon, el motor de auto-mejora debería tener la misma propiedad: aplicar la misma mejora dos veces produce el mismo estado. Punto de integración: el motor de auto-mejora de `rust-core/src/`.
2. **Un registro de conversiones (`conversion_record.rs`)**: cada transformación aplicada a cada asset queda registrada. *Por qué es buena*: convierte un pipeline de imágenes en algo auditable y explicable ("esto lo hizo el paso 3"), que es lo mismo que necesita el gate de MegaDaemon para justificar por qué un fichero cambió. Punto de integración: el módulo de "changes"/trazas del motor de auto-mejora en `rust-core/src/`.
3. **Un skill de agente incluido en el propio binario** (`skills/codex-img/` con `codex_img.py` y el instalador de skills con backups fuera del directorio de skills). *Por qué es buena*: el agente que puede invocar la herramienta también aprende cómo usarla; y el instalador resuelve el fallo de la "copia obsoleta cargada como skill" (ver `askcodex`). Punto de integración: el empaquetado de skills del motor de auto-mejora de `rust-core/src/`.

## Qué podría tomar MegaDaemon
- **Determinismo del motor de auto-mejora**: poder reejecutar una mejora aprendida y obtener el mismo resultado byte a byte (o detectar la deriva). Punto de integración: el pipeline de auto-mejora y su lock/manifest.
- **Registro de transformaciones**: cada cambio aplicado por el motor deja una entrada en un log estructurado, lo que permite mostrar en la Web UI "qué se cambió y por qué". Punto de integración: el módulo de trazabilidad en `rust-core/src/`.
- **Separar la mitad "red" de la mitad "puro"**: el acceso a un servicio externo y la parte determinista en módulos y procesos separados, con la parte pura testeable offline. Punto de integración: los módulos de backend del motor de delegación.
- **Batches desde un spec declarativo**: "de un JSON a los ficheros generados en una pasada" es el mismo patrón que un flujo de delegación declarativo (ver `auto`).

### Puerto directo

**Puerto directo:** `crates/codex-img-core/src/conversion_record.rs` (`build`, `set_manifest`, `palette_for_spec`) -> `rust-core/src/agent_digest.rs`.
**Puerto directo:** `src/manifest.rs` (`fingerprint`, `changed`, `Record`, `capture`) -> `rust-core/src/agent_mejora.rs`.
**Puerto directo:** `src/batch.rs` (`BatchOptions`, `Spec`, `raw_path`, `out_path`) -> `rust-core/src/job_queue.rs`.
**Puerto directo:** `src/auth.rs` (`token_expires_soon`, `EXPIRY_MARGIN_SECS`, `credentials_from`) -> `rust-core/src/credenciales.rs`.

## Riesgos
- **Reutilizacion:** Apache-2.0. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).