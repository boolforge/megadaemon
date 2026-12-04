# rdmontgomery/eigenform

- URL: https://github.com/rdmontgomery/eigenform
- License: Apache-2.0 | Language: Rust | Stars: 2 | Last push: 2026-12-03
- Size: 269 files

## Que es
Una "superficie de control" sobre Claude Code (y Claude Chat importado) que hace tres cosas: **cirugía de contexto** sobre las sesiones (fork/rewind/edit/inject), un **bosque de sesiones** vivo, y un terminal de navegador a plena fidelidad. Todo en un binario Rust autocontenido. El lema del README: "los manuscritos no arden".

## Stack
Rust, workspace: `crates/daemon` (el servidor HTTP/WS + PTY), `crates/forest` (lectura de sesiones), `crates/surgery` (cirugía sobre JSONL), `crates/memory`, `crates/projects`, `crates/inspect`, `crates/skills`, `crates/render`, `crates/codex`, `crates/eigenform-cli`. Frontend TypeScript con xterm.js (`webterm/`), empaquetado con `pack.rs`. Dual-licensed MIT OR Apache-2.0.

## Arquitectura
- `crates/daemon/src/pty.rs` — sesiones de terminal reales (PTY) servidas por el daemon: sobreviven a cerrar el navegador o caer el socket.
- `crates/daemon/src/session.rs`, `forest.rs`, `events.rs`, `watch.rs`, `feeds.rs`, `focus.rs`, `claims.rs`, `pins.rs`, `outbox.rs`, `navigate.rs`, `plan_gate.rs`, `snooze.rs`, `themes.rs`, `launcher.rs`, `host.rs`, `graph.rs`, `inspect.rs`, `artifacts.rs`, `paths.rs`.
- `crates/forest/src/digest.rs` — la extracción incremental de facetas (PR, issue, repo, rama, ticket Jira) leyendo **sólo las líneas añadidas** desde la última vez.
- `crates/surgery/src/lib.rs` — el modelo *passthrough*: sólo se modelan los turnos user/assistant/system y las filas `last-prompt`; **toda otra fila se conserva literal**. Escritura con `AlreadyExists` (nunca sobrescribe).
- `crates/memory/src/lib.rs`, `crates/skills/src/lib.rs`, `crates/projects/src/lib.rs`.
- Rutas de estado en `~/.eigenform/state` (pins en `pins.json`).

## Las tres mejores ideas
1. **Cirugía de contexto sobre el JSONL de sesión con modelo passthrough y uuid seguro** (`crates/surgery/src/lib.rs`). Sólo se modelan los turnos user/assistant/system y `last-prompt`; el resto se conserva byte a byte. Al reescribir el session id, el reemplazo **sólo** afecta a valores en claves `sessionId`; si el uuid aparece en otro sitio, la operación **se niega** (`RewriteError::StrayOccurrence`) en vez de corromper el contenido. Y escribir en un fichero que ya existe falla con `AlreadyExists`: la cirugía nunca sobrescribe. *Por qué es buena*: es un patrón de "edición quirúrgica con negativa explícita" que evita tanto la corrupción silenciosa como la pérdida de evidencia. *Dónde*: `crates/surgery/src/lib.rs`, tipos `SurgeryError`, `RewriteError`, `WriteError`.
2. **Búsqueda por "lo que una sesión tocó", extraída en la misma pasada incremental** (`crates/forest/src/digest.rs` + gramática en `webterm/src/facets.ts`). Un término simple encuentra la sesión (`103` = su PR #103, `app` = el repo, `login` = la rama), y hay facetas explícitas (`pr:56`, `issue:12`, `repo:app`, `branch:feat`, `ticket:ABC-123`). El prefijo `~` amplía a sesiones que sólo lo *mencionaron*. Por defecto se|matchean las sesiones que *trabajaron en* la cosa (corrieron en ese checkout, ejecutaron `gh pr`, commitearon, llamaron a una herramienta de GitHub); con `~`, también las que la mencionaron. El digest se cachea por sesión y **sólo parsea las líneas añadidas desde la última lectura**. *Por qué es buena*: convierte un log opaco en un índice navegable, con una distinción explícita entre "tocó" y "mencionó", y coste incremental. *Dónde*: `crates/forest/src/digest.rs`, `webterm/src/facets.ts`.
3. **Un reloj de prompt-cache por sesión, visible en la propia UI** (`crates/daemon/src/session.rs` / el estado del forest). Cada pestaña lleva un reloj: minutos desde la última respuesta de la API, ámbar al 75% del TTL que Claude Code cacheó (leído del transcript, 1 h asumido si no lo dice), rojo al 90%, `cold` al expirar. Se detiene mientras hay un turno en curso, porque cada llamada refresca el cache. *Por qué es buena*: convierte una propiedad invisible (el TTL del prompt cache) en un indicador accionable; y "lee el TTL del transcript en vez de suponerlo" es el detalle correcto. *Dónde*: `crates/forest/src/digest.rs` / `crates/daemon/src/session.rs`.

## Qué podría tomar MegaDaemon
- **Cirugía de contexto**: si MegaDaemon guarda el historial de una sesión, poder hacer *fork* (bifurcar una sesión desde un turno) y *rewind* es una capacidad de primer orden para el motor de auto-mejora: "reintenta desde el turno N con otra estrategia". Punto de integración: el almacén de sesiones/memoria de `rust-core/src/` y el motor de auto-mejora.
- **Búsqueda por lo que la sesión tocó**: la Web UI de MegaDaemon debería poder encontrar una sesión por "el PR en el que trabajó" o "la rama que tocó", no sólo por texto. Punto de integración: el índice de sesiones de `rust-core/src/`.
- **Modelo passthrough en la persistencia**: al guardar el transcript de un subagente, conservar literal todo lo que no sea un turno modelado. Es la misma tesis que "la captura cruda es la autoridad" de mind-place. Punto de integración: el módulo de persistencia de transcripts.
- **Reloj de prompt-cache**: si MegaDaemon reescribe el prompt del sistema en cada turno, paga el cache entero; mostrar el TTL en la UI es lo que hace visible el coste.
- **Negativa explícita ante corrupción**: el patrón `StrayOccurrence` → negativa en vez de mangle es exactamente lo que un gate debe hacer cuando no puede garantizar la invariante.

### Puerto directo

**Puerto directo:** `crates/surgery/src/lib.rs` (`rewrite_session_id`, `rewrite_session_fields`, `RewriteError::StrayOccurrence`, `WriteError::AlreadyExists`) -> `rust-core/src/agent_mejora.rs`.
**Puerto directo:** `crates/forest/src/digest.rs` (`Facets`, `Digest`, `push_unique`, `STATE_CAP`) -> `rust-core/src/agent_digest.rs`.
**Puerto directo:** `crates/daemon/src/pty.rs` (`spawn_registered`, `resume_or_attach`, `ensure_cwd`) -> `rust-core/src/persistent_shell.rs`.
**Puerto directo:** `crates/daemon/src/plan_gate.rs` (`PlanGate`, `decide`, `DEFAULT_HOLD`) -> `rust-core/src/gates.rs`.


**Puerto aplicado (2026-12-04):** la pieza vive en `crates/gates/src/plan_gate.rs`, con 14 tests propios y mutation check, en el commit `dcb51655` (etiqueta `tanda2-plan-gate`). Va en un modulo propio y no en `gates.rs` porque ese modulo lo comparten varias piezas y no se edita a lo bruto. Puerta de revision de planes: aprobar, devolver con critica o sin decision (vacio); la puerta puede retrasar un plan pero nunca lo aprueba en silencio.

**Puerto aplicado (2026-12-04, 2o puerto):** la pieza vive en `rust-core/src/session_identity.rs`, con 8 tests propios, en el commit `791415e0` (etiqueta `tanda2-session-identity`). Va en un modulo propio y no en `agent_mejora.rs` porque ese modulo lo comparten varias piezas y no se edita a lo bruto. Cambio de identidad de sesion: el identificador solo se cambia en las claves `sessionId`/`session_id` y, si aparece con su valor exacto en otro sitio, la operacion se rechaza en vez de alterar el historial.
## Riesgos
- **Reutilizacion:** Apache-2.0. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).