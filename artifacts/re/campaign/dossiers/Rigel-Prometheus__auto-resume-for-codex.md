# Rigel-Prometheus/auto-resume-for-codex

- URL: https://github.com/Rigel-Prometheus/auto-resume-for-codex
- License: MIT | Language: Rust | Stars: 14 | Last push: 2026-12-03T15:46:06Z
- Size: 73 files

## Que es
auto-resume: deja un prompt en una conversación de Codex y lo manda más tarde, justo después de que se reinicie tu cuota de uso, o a la hora que elijas. Se presenta como una "píldora" flotante pegada a la ventana de Codex, para programarlo desde la conversación en la que ya estás. El README es explícito: el proyecto fue escrito casi por entero por agentes de código (DeepSeek, Claude, Gemini), dirigidos por una persona.

## Stack
Rust con Tauri v2 para la píldora (`desktop/` con `tauri.conf.json`, `src/main.rs`, `src/update.rs`) y un núcleo de librería (`src/: `codex.rs`, `scheduler.rs`, `gate.rs`, `attach.rs`, `detection.rs`, `header.rs`, `model.rs`, `paths.rs`, `store.rs`, `service.rs`, `platform/` con `macos.rs`, `windows.rs`, `uia.rs`, `fallback.rs`). UI propia en JS plano (`desktop/ui/app.js`, `i18n.js`, `tokens.js`). `anyhow` + `chrono` + `serde_json`. Scripts de empaquetado por SO (`desktop/scripts/`) y un `scripts/check-release-source.sh`. Sitio de proyecto con Jekyll.

## Arquitectura
- `src/scheduler.rs`: el planificador (ticks, cola, disparo).
- `src/gate.rs`: parseo y validación de las ventanas de rate limit.
- `src/codex.rs`: el cliente del AppServer de Codex (`AppServer`, `QueueError`).
- `src/attach.rs`, `src/detection.rs`, `src/platform/uia.rs`: la UI automation para pegar la píldora sobre la ventana de Codex y detectar la ventana.
- `src/store.rs`: persistencia de runs y horarios; `src/model.rs`: `Run`, `Schedule`, `ScheduleState`.
- `src/service.rs`: el servicio en segundo plano; `src/header.rs`, `src/paths.rs`: rutas y cabeceras.

## Las tres mejores ideas
1. **Cooldown con el reloj del proveedor, acotado, y re-evaluación en el mismo tick.** En `src/scheduler.rs`, el margen tras un reset es una constante (`RESET_MARGIN_MIN = 2`); una fila que sigue en `queueing` más de `STALE_QUEUEING_SECS = 300` pertenece a un proceso parado (``comment: "well past the `codex queue` timeout, so a live insertion in another process is never touched"`); y el `tick` **re-evalúa** tras resolver `fire_at` y las transiciones de cola para que un schedule recién condicionado entre en vigor en el mismo tick. Por qué es buena: el planificador distingue "obsoleto" de "vivo" con una constante explícita y evita que un schedule se quede sin disparar por un tick de retraso. DÓNDE: `src/scheduler.rs`.
2. **Gate de cuota con validación estricta por rangos.** En `src/gate.rs`, `window()` extrae `usedPercent`, `windowDurationMins` y `resetsAt`, falla con `bail!` si falta cualquiera de los tres, y **rechaza** `usedPercent` fuera de `0.0..=100.0`; `RateLimits::from_value` acepta tanto el objeto anidado (`rateLimits`) como el plano. Por qué es buena: un dato de cuota corrupto o truncado se detecta en el borde en vez de propagarse a una decisión de disparo. DÓNDE: `src/gate.rs`.
3. **Modo dry-run de primera clase en el planificador.** `Scheduler::new(store, dry_run)` y `tick()` con `if !self.dry_run` antes de cada efecto (`ensure_keep_awake`, escrituras). Por qué es buena: permite auditar "qué habría disparado" sin tocar nada — imprescindible cuando lo que dispara es "mandar un prompt a un servicio externo" (y por tanto tiene coste). DÓNDE: `src/scheduler.rs`.

## Qué podría tomar MegaDaemon
- **Gate de cuota validado por rangos en `rust-core/src/quota_guard.rs`**: el mismo patrón (campo ausente → error explícito; porcentaje fuera de rango → error) evita que un `None` silencioso se interprete como "quota infinita" y dispare una oleada de peticiones.
- **Scheduler con dry-run, cooldown acotado y detección de obsoleto en `rust-core/src/agent_motor.rs`**: el motor de delegación podría planear reintentos diferidos (reintentar una tarea cuando el proveedor libere cuota) con las mismas garantías: constante de margen, marca de "obsoleto" por antigüedad, y un modo dry-run para inspeccionar la cola.
- **Keep-awake con gracias explícitas** (`KEEP_AWAKE_WAIT_GRACE_SECS = 600`, `KEEP_AWAKE_QUEUED_GRACE_SECS = 300`): en un móvil, mantener el dispositivo despierto durante una tarea larga y soltarlo con margen tras la cola; el mismo esquema sirve para `rust-core/src/android.rs`.
- **Píldora flotante pegada a la app anfitriona** en lugar de una app aparte: aplicable a la GUI de Antigravity en MegaDaemon (integrarse en la ventana del host en vez de exigir una app nueva).

- **Puerto directo:** `src/gate.rs` (`Window / RateLimits::from_value`) -> `rust-core/src/quota_guard.rs`.
- **Puerto directo:** `src/scheduler.rs` (`Scheduler::tick / STALE_QUEUEING_SECS / RESET_MARGIN_MIN`) -> `rust-core/src/task_scheduler.rs`.
- **Puerto directo:** `src/store.rs` (`Store de runs y horarios`) -> `rust-core/src/state_dir.rs`.
- **Puerto directo:** `src/platform/uia.rs` (`adjuntar la pila a la ventana`) -> `rust-core/src/automation_runtime.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Automatización de UI (UI Automation en Windows, `platform/uia.rs`)**: frágil y específico de cada app; en MegaDaemon ya existe un camino más robusto (el endpoint de Antigravity, `antigravity_endpoint.rs`), así que la lección es de UX, no de técnica.
- **El propio README declara el método**: "built almost entirely by AI coding agents". Es una advertencia sobre el proceso (buena señal de transparencia, mala señal de revisión humana); conviene auditar el código antes de tomar detalle.
- **Producto de un solo propósito** (73 ficheros): útil como referencia de estructura de scheduler, no como base de código.
