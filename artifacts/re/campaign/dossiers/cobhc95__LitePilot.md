# cobhc95/LitePilot

- URL: https://github.com/cobhc95/LitePilot
- License: none (no LICENSE file in the tree) | Language: Rust | Stars: 3 | Last push: 2026-11-29T08:56:42Z
- Size: 86 files

## Que es
LitePilot: ventana emergente nativa de Windows para chatear con IA. Un atajo la abre sobre lo que estés haciendo, Esc la oculta, todo es de teclado primero. Soporta login de ChatGPT o Claude, claves compatibles con OpenAI o Anthropic, adjuntos (imágenes, PDF, texto), memoria persistente ("recuerda que…"), y con login puede consultar el PC en modo sólo lectura. Pesa ~1,2 MB en disco y 9-14 MB de RAM con la ventana abierta.

## Stack
Rust nativo (~1,06 MB) sin Tauri: `src/core/` (`attach.rs`, `backup.rs`, `config.rs`, `copilot_key.rs`, `diag.rs`, `fix.rs`, `history.rs`, `keys.rs`, `mcp.rs`, `memory.rs`, `models.rs`, `need.rs`, `office.rs`, `protocol.rs`, `resident.rs`, `tidy.rs`, `tools.rs`, `update.rs`, `usage.rs`) y `src/windows/` con la capa nativa (wndproc, richedit, rtf, scroll, paint, hotkeys, `secrets.rs`, `backup_crypt.rs`, `resident.rs`). `tools/e2e.py` para pruebas end-to-end. Claude.md como guía del repo.

## Arquitectura
- `src/core/`: la lógica (memoria, claves, diagnóstico, herramientas, MCP, uso, respaldo).
- `src/windows/`: la ventana nativa y su render (`wndproc.rs`, `paint.rs`, `richedit.rs`, `rtf.rs`).
- `src/windows/secrets.rs` y `backup_crypt.rs`: secretos y respaldo cifrado.
- `src/core/resident.rs` y `src/windows/resident.rs`: el proceso residente.
- `src/core/update.rs`: el actualizador.

## Las tres mejores ideas
1. **Actualizar sólo cuando nadie está escribiendo.** El README: el flujo ofrece "Update now (downloads, **verifies** and restarts **once no reply is being written**), Later, or Never show again", con comprobación de versión una vez al día y un interruptor para desactivarla. Por qué es buena idea: reiniciar una app mientras el usuario escribe pierde texto; el reinicio condicionado a "no hay respuesta en curso" es una regla pequeña y correcta. DÓNDE: `src/core/update.rs`, `src/windows/updater.rs`.
2. **Presupuesto de recursos declarado como requisito del producto.** "about 1,2 MB on disk and about 9 to 14 MB of RAM with the window open", con su propia sección `Performance` en el README. Por qué es buena: en un móvil Android, el presupuesto de RAM del proceso es una restricción dura; publicar las cifras (y medirlas) es lo que permite decidir si una función cabe. DÓNDE: `README.md` (sección Performance), `src/core/tidy.rs`.
3. **Memoria comoIVEDA de frase, no como configuración.** "say 'remember that ...' and it keeps the fact for every future chat", con `src/core/memory.rs` y `src/windows/memory_store.rs`. Por qué es buena: en lugar de un editor de memoria, la memoria se crea por una frase en la conversación; para un daemon agéntico, la versión equivalente es un comando explícito del agente ("recuerda esto") que entra en el store con su procedencia. DÓNDE: `src/core/memory.rs`, `src/windows/memory_store.rs`.

## Qué podría tomar MegaDaemon
- **Reinicio/actualización del daemon sólo en punto seguro**: `rust-core/src/update.rs` no existe aún, pero el principio aplica al ciclo de vida del proceso en el móvil (`android.rs`): no reiniciar el daemon mientras haya una tarea en curso; `agent_motor.rs` tendría que exponer "hay una respuesta en curso".
- **Presupuesto de RAM/CPU como requisito medido y publicado**: el móvil de MegaDaemon es un recurso estrecho; una sección `Performance` con cifras medidas por ruta (sin el daemon, con el daemon, con la GUI) es lo que permite decidir qué functionalities se pueden meter.
- **Memoria creada por una frase del agente, con procedencia**: `rust-core/src/agent_core.rs` / `acp_sesion_store.rs`; el "recuerda que…" explícito con su origen es más auditable que la memoria implícita.
- **Diagnóstico y reparación automáticos** (`src/core/diag.rs`, `fix.rs`, `tidy.rs`): módulos "diagnóstico" y "repara" separados, que MegaDaemon podría tener en `cockpit_doctor.rs`.

- **Puerto directo:** `src/core/update.rs` (`is_newer / Download::parse`) -> `rust-core/src/self_update.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `src/core/memory.rs` (`parse_command / forget_named / looks_secret / MAX_CHARS`) -> `rust-core/src/agent_core.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `src/windows/backup_crypt.rs` (`respaldo cifrado local`) -> `rust-core/src/backup_crypto.rs` (reimplementar: no hay permiso de copiar).
- **Puerto directo:** `src/core/resident.rs` (`proceso residente`) -> `rust-core/src/supervisor.rs` (reimplementar: no hay permiso de copiar).

## Riesgos

- **Sin fichero LICENSE en el árbol: no hay cesión de derechos y por tanto NO HAY PERMISO DE COPIAR.** Las líneas de puerto de arriba son el mapa (fichero upstream :: símbolo -> módulo destino), no una orden de copia: el puerto práctico es reimplementar la idea en destino (200-400 líneas por idea).
- **Windows-only y con GUI propia** (wndproc, RichEdit, RTF): nada de eso es portable a Android/Tauri; el valor son tres ideas de producto.
- **"PC diagnostics" en modo lectura** con login de Claude/ChatGPT: superficie de privacidad importante; en MegaDaemon hay que decidir explícitamente si el daemon puede leer el dispositivo y con qué gate (`gates.rs`).
- **0.1 alpha, 3 estrellas**: verificar cada idea contra el código.
