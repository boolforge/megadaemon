# hollmmes/Yet-Another-Widget-by-Tufancan

- URL: https://github.com/hollmmes/Yet-Another-Widget-by-Tufancan
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-11-28
- Size: 53 files

## Que es
Una "isla" estilo Dynamic Island para Windows: una cápsula negra pegada al borde superior de la pantalla que se abre con una animación elástica al pasar el ratón. Reúne en un sitio la música con letras sincronizadas, vídeo, los **límites de uso de IA** (5 horas y semanales de varias cuentas de Claude y ChatGPT, con el tiempo que falta para el reinicio), las baterías de dispositivos (ratones ATK/Compx de 2.4 GHz), notificaciones y un pomodoro. Escrito en Rust con egui, en turco.

## Stack
Rust + egui. 53 ficheros: `src/app.rs` (+ `app/island.rs`), `src/config.rs`, `src/devices.rs`, `src/i18n.rs`, `src/instance.rs`, `src/install.rs`, `src/log.rs`, `src/login.rs`, `src/lyrics.rs`, `src/media.rs`, `src/video.rs`, `src/tray.rs`, `src/update.rs`, `src/demo.rs`, `src/providers/` (`claude.rs`, `codex.rs`, `mod.rs`). Windows 10/11. Auto-instalador (copia a sí mismo, se añade al menú de inicio y a la lista de apps). Seis idiomas. Actualización automática.

## Arquitectura
- `src/providers/` — un módulo por proveedor de IA (`claude.rs`, `codex.rs`) para leer el uso y las cuentas activas. La app lee de los propios ficheros de sesión de los CLIs (Codex CLI / Claude Code) para saber qué cuenta está activa.
- `src/media.rs` + `src/lyrics.rs` — integración con el panel multimedia de Windows y letras sincronizadas vía LRCLIB.
- `src/i18n.rs` — seis idiomas.
- `src/install.rs` — auto-instalación en el sistema.
- `src/update.rs` — actualización automática.
- `src/config.rs` — configuración; `src/demo.rs` — modo demo.

## Las tres mejores ideas
1. **Los límites de cuota de IA como señal de sistema operativo, no como un panel** (`src/providers/claude.rs`, `src/providers/codex.rs`). La cuota de 5 h y semanal de varias cuentas vive en la barra del sistema, junto a la batería del ratón, y se avisa cuando se renueva o se acerca al límite. *Por qué es buena*: un dato que requiere acción (quedarse sin cuota a media tarea) debe estar visible sin abrir nada. Punto de integración: la Web UI de MegaDaemon y, sobre todo, un **mecanismo de aviso** del daemon (notificación de escritorio o banner) cuando se aproxima un límite de cuota. Punto de integración: el módulo de cuotas de `rust-core/src/`.
2. **La isla se abre con una animación elástica al pasar el ratón y se cierra al alejarse; al hacer clic queda abierta** (`src/app/island.rs`). *Por qué es buena*: la información secundaria (letras, batería, notificaciones) está disponible sin ruido permanente; el estado "fijado" permite el uso attentive. Es un patrón de densidad de información útil para la UI de MegaDaemon, que también tiene mucha señal secundaria. Punto de integración: la Web UI.
3. **Multimedia del sistema como fuente de datos reutilizable** (`src/media.rs`, la integración con el panel multimedia de Windows y las letras por LRCLIB). *Por qué es buena*: no crear un reproductor; observar lo que el sistema ya reproduce. Generalizable: el daemon debe poder observar el estado real del host (procesos, ficheros, git) en vez de mantener su propia copia.

## Qué podría tomar MegaDaemon
- **Aviso de cuota sin abrir la UI**: cuando un subagente esté por quedarse sin cuota, el daemon debería notificarlo de forma visible y no sólo registrarlo. Punto de integración: el módulo de cuotas y de notificaciones de `rust-core/src/`.
- **"Qué cuenta está activa ahora"**: leer el estado real del host (CLI en uso, rama actual, fichero abierto) en vez de mantener una copia paralela que se desincroniza. Punto de integración: el módulo de estado del host en `rust-core/src/`.
- **Densidad de información en la UI**: separar la señal que requiere acción de la que no.

### Puerto directo

**Puerto directo:** `src/providers/claude.rs` (`get_usage`, `cli_identity`, `refresh`, `TOKEN_URLS`) -> `rust-core/src/quota_guard.rs`.
**Puerto directo:** `src/providers/codex.rs` (`get_usage`, `file_identity`, `auth_path`) -> `rust-core/src/quota_guard.rs`.
**Puerto directo:** `src/media.rs` (`probe`, `thumbnail`, `pos_now`) -> `rust-core/src/automation.rs`.
**Puerto directo:** `src/update.rs` (`check`, `is_newer`, `install`, `cleanup`) -> `rust-core/src/self_update.rs`.

## Riesgos
- **Reutilizacion:** MIT. **Puerto directo**: el fichero se copia tal cual a rust-core y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).