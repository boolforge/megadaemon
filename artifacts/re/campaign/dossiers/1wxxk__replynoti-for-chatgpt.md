# 1wxxk/replynoti-for-chatgpt

- URL: https://github.com/1wxxk/replynoti-for-chatgpt
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-11-30T07:19:45Z
- Size: 54 files

## Que es
ReplyNoti: notificación local de Windows cuando la app de escritorio de ChatGPT termina de generar una respuesta en modo Chat, para que no haya que quedarse mirando la ventana. Sin cuenta, sin API key y sin extensión de navegador.

## Stack
Rust (~133 KB) con Tauri v2 para la UI de ajustes (`settings-ui/`, React/TS) y el binario principal en `src/` (`main.rs`, `clicks.rs`, `settings.rs`, `tray.rs`). Instalador NSIS y ZIP portable, con `SHA256SUMS.txt` en cada release. `scripts/Collect-All-Licenses.py`. Documentación propia: `docs/COMPATIBILITY.md`, `docs/PRIVACY.md`, `docs/LAUNCH.md`. UI bilingüe (coreano/inglés).

## Arquitectura
- `src/clicks.rs`: la detección por interacción (cómo se sabe que la respuesta terminó).
- `src/settings.rs`: la configuración; `src/tray.rs`: el icono de bandeja.
- `settings-ui/src-tauri/`: la ventana de ajustes separada.
- `docs/`: los tres documentos de contrato (compatibilidad, privacidad, arranque).

## Las tres mejores ideas
1. **Declarar el alcance negativo en el propio README, no sólo las capacidades.** El README dice: "**ReplyNoti es sólo para la app de escritorio de ChatGPT en Windows.** Soporta únicamente el modo Chat de la app oficial instalada. No soporta el navegador web (chatgpt.com), ni macOS, ni las apps móviles, ni el modo Codex", y avisa de que "la detección no siempre es precisa". Por qué es buena: un producto pequeño y muy útil se define sobre todo por lo que NO hace;escribir los límites evita la mitad de los tickets y de las expectativas falsas. DÓNDE: `README.md` y `docs/COMPATIBILITY.md`.
2. **Documento de privacidad con lo que lee, lo que escribe y lo que no envía.** `docs/PRIVACY.md` es un contrato explícito para una utilidad que se engancha a otra app. Por qué es buena: en un daemon que intercepta tráfico, el equivalente es una página que diga exactamente qué se lee, qué se guarda y qué sale del dispositivo. DÓNDE: `docs/PRIVACY.md`.
3. **Integridad verificable de los binarios y licencias de terceros recogidas en un script.** Cada release publica `SHA256SUMS.txt` y el repo tiene `scripts/Collect-All-Licenses.py` que agrega las licencias de las dependencias. Por qué es buena: son dos costes de mantenimiento pequeños que todo proyecto Rust distribuible acaba pagando; automatizarlos los convierte en un gate. DÓNDE: `scripts/Collect-All-Licenses.py`, releases con `SHA256SUMS.txt`.

## Qué podría tomar MegaDaemon
- **Documento de alcance negativo para MegaDaemon** (p. ej. `rust-core/docs/SCOPE.md`): qué NO hace el daemon (no ejecuta X, no toca Y, no almacena Z). Reduce la superficie de discusión y protege al gate de propiedad intelectual.
- **`docs/PRIVACY.md` para el daemon**: qué lee, qué escribe, qué transmite y qué no. Con un `mdctl privacy` que lo imprima con las rutas reales (como el `ccboard audit` de otra tanda). Encaja con `secretos.rs` y `telemetria.rs`.
- **Recopilación automática de licencias** (`Collect-All-Licenses.py` equivalente): MegaDaemon distribuye binarios; un comando que agregue las licencias de todas las dependencias (y detecte AGPL, que es lo que obliga a tener cuidado con aidog) es un gate real.
- **SHA256SUMS en cada release**: trivial y evita[{...}] fricción en la instalación.

- **Puerto directo:** `src/settings.rs` (`Config / atomic_write / save / load`) -> `rust-core/src/config_efectiva.rs`.
- **Puerto directo:** `src/clicks.rs` (`Clicks / probe / Ticket`) -> `rust-core/src/automation_runtime.rs`.
- **Puerto directo:** `src/tray.rs` (`indicador de bandeja`) -> `rust-core/src/webui.rs`.
- **Puerto directo:** `docs/PRIVACY.md` (`contrato de privacidad`) -> `rust-core/src/devlog.rs`.
- **Puerto directo:** `docs/COMPATIBILITY.md` (`contrato de alcance`) -> `rust-core/src/devlog.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Depende de internals de la app de ChatGPT para Windows**: la detección (`src/clicks.rs`) se romperá con cualquier cambio de la UI. Es inherente al enfoque.
- **Windows-only, 54 ficheros**: útil como referencia de "utility pequeña y bien delimitada", no como base de código.
- **Sin licencia de firma**: el README avisa de que Windows mostrará avisos de seguridad; MegaDaemon, que se distribuye en un móvil, tiene un problema distinto (firma de APK) que este repo no resuelve.
