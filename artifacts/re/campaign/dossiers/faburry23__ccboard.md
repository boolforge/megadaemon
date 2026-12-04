# faburry23/ccboard

- URL: https://github.com/faburry23/ccboard
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03T22:37:10Z
- Size: 470 files

## Que es
ccboard: monitor de escritorio de sesiones de Claude Code, al estilo "sala de control": muchos paneles vivos a la vez con comandos, cambios de fichero, mensajes, to-dos, tests, coste, preguntas y hallazgos, más una franja de estado que dice desde lejos si Claude está trabajando o si te está esperando. Lee el log de sesión que Claude Code ya escribe y **no devuelve nada**.

## Stack
Rust + Tauri v2 (`app/src-tauri/`) con el binario de línea de comandos en `crates/cli` (que lleva dentro el board), React/TypeScript en `app/src/` con Vite y tests (Vitest: `App.test.tsx`, `following.test.tsx`, etc.). `app/src-tauri/tauri.sidecar.json` para el sidecar. Tailwind/CSS propio con tokens (`app/src/lib/theme.css`, `theme.ts`). `.claude/settings.json` versionado y documentado en el propio repo.

## Arquitectura
- `app/src/lib/`: el núcleo de la UI — `activeLoop.ts`, `follow.ts`, `summary.ts`, `editor.ts`, `find.tsx`, `keys.ts`, `paneKeys.ts`, `ack.ts`, `edge.ts`, `jump.ts`, `links.ts`, `notice.ts`, `older.tsx`, `instruments.tsx`, `VirtualList.tsx`.
- `app/src/layout/`: `tree.ts` (la disposición de paneles), `Board.tsx`.
- `app/src/panes/`: un directorio por tipo de panel — `agents/`, `approvals/`, `commands/` (`manifest.ts`, `data.ts`), etc.
- `app/src-tauri/src/hook_menu.rs`, `menu.rs`, `tray.rs`, `shell.rs`: la integración con el sistema (tray, menú, hook).
- `crates/cli`: el comando (`status`, `search`, statistics, export, `query` SQL de sólo lectura, limpieza de archivo, `panes`).
- `docs/SECURITY.md` y `docs/USER_PANES.md`: contrato de seguridad y guía para escribir un panel propio.

## Las tres mejores ideas
1. **Observador de sólo lectura por construcción + comando `audit` con tus rutas reales.** El README: "It reads the session log Claude Code already writes and **never sends anything back**"; y `docs/SECURITY.md` "everything ccboard reads, writes, deletes and listens on, and what it never does", que `ccboard audit` imprime con las rutas reales del usuario. Por qué es buena: convierte "es inocuo" en algo verificable por el usuario final, y da un artefacto auditable que la UI puede mostrar tal cual. DÓNDE: `crates/cli` (subcomando `audit`), `docs/SECURITY.md`.
2. **Paneles como superficie de extensión por el usuario.** `docs/USER_PANES.md` explica cómo escribir un panel propio; `app/src/panes/` tiene un directorio por tipo y `app/src/layout/tree.ts` modela la disposición. Por qué es buena: la Extensibilidad sin tocar el core, con un contrato de datos común. DÓNDE: `app/src/panes/`, `app/src/layout/tree.ts`, `docs/USER_PANES.md`.
3. **El trabajo caro sólo corre si el panel está visible, enfocado o en vista completa.** En `app/src/lib/activeLoop.ts`, `loopShouldRun(p)` devuelve `p.visible && (p.focused || (p.mode === "full" && p.zoomed))` y `useActiveLoop` programa el `requestAnimationFrame` sólo mientras eso se cumple, cancelándolo al desmontar. Por qué es buena: un board con muchos paneles puede dejar de renderizar paneles ocultos sin cambiar la semántica de nada. DÓNDE: `app/src/lib/activeLoop.ts`.

## Qué podría tomar MegaDaemon
- **Comando `audit` del daemon**: MegaDaemon toca el móvil (`adb_client.rs`), backups (`backup_engine.rs`), sesiones (`acp_sesion_store.rs`), secretos (`secretos.rs`) y ficheros de otras apps. Un `mdctl audit` que imprima "qué lee, qué escribe, qué escucha y qué nunca hace", con las rutas reales, es exactamente la clase de garantía que da la directiva de unsafe/calidad ya registrada en MegaDaemon.
- **Vistas/pannels extensibles para la Web UI**: la Web UI de MegaDaemon (en /workspace/md-root/web) podría tomar el patrón de `app/src/panes/`: un directorio por vista con su manifiesto, para que añadir "vista de gates" o "vista de delegates" no toque el shell.
- **Ejecutar trabajo caro sólo con la vista visible** en la GUI de Antigravity y en la Web UI: evita que un board con muchos paneles queme CPU/batería en el móvil, que es un objetivo explícito del proyecto.
- **Consultas SQL de sólo lectura desde el CLI**: `crates/cli` expone `ccboard query` en modo lectura; MegaDaemon podría exponer lo mismo sobre su SQLite (sesiones, telemetría) sin dar nunca una ruta de escritura.

- **Puerto directo:** `app/src/lib/activeLoop.ts` (`loopShouldRun / useActiveLoop`) -> `rust-core/src/webui.rs`.
- **Puerto directo:** `app/src/layout/tree.ts` (`árbol de paneles`) -> `rust-core/src/board.rs`.
- **Puerto directo:** `app/src/panes/commands/manifest.ts` (`manifiesto de panel`) -> `rust-core/src/board_schema.rs`.
- **Puerto directo:** `docs/SECURITY.md` (`comando ccboard audit con rutas reales`) -> `rust-core/src/telemetria.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **En desarrollo**: el propio README dice "in development, macOS first. There is no installer yet". Tomar las ideas, no la maturity.
- **Acoplamiento con Claude Code**: lee el formato del log de sesiones de Claude Code; en MegaDaemon el equivalente sería el log ACP de las sesiones propias (`acp_sesion_store.rs`), que sí es terreno propio.
- **Superficie de UI muy grande** (470 ficheros, la mayoría tests de frontend): la valuable parte son tres ideas de diseño, no el volumen de código.
