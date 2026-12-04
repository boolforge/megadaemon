# iyazerski/fettle

- URL: https://github.com/iyazerski/fettle
- License: MIT | Language: Rust | Stars: 4 | Last push: 2026-12-03
- Size: 99 files

App nativa de macOS (10 MB, unos 12 MB de RAM en reposo) que corrige gramatica, reescribe, traduce y dicta en cualquier app del sistema, sin cuenta y sin extension de navegador. Alternativa libre a Grammarly.

## Que es

Fettle se integra con las demas aplicaciones de macOS a traves del Accessibility API: marca los errores mientras escribes (subrayados que hacen clic), y sobre un texto seleccionado aplica reescritura a Formal, Friendly, Shorter o Clearer, o traduccion a 40 idiomas, devolviendo el resultado con un diff en linea donde cada cambio se puede aceptar o descartar individualmente. Tambien hace dictado limpio usando el reconocedor de Apple, con modelos locales (Apple Intelligence u Ollama/LM Studio) o tu suscripcion de ChatGPT.

## Stack

- Rust puro para el binario (10 MB), con bindings objc2 a AppKit, Foundation, CoreGraphics, CoreFoundation, Speech y AVFoundation (objc2-speech, objc2-av-foundation, objc2-avf-audio).
- UI: winit mas wgpu-hal mas parley_engine mas accesskit_macos (accesibilidad), y rune, rune-kit y rune-theme-opencode para la interfaz de escritorio (opencode, no el de OpenAI).
- Red: reqwest con rustls y ring, eventsource-stream para streaming SSE, url.
- Diff: similar. Seguridad: security-framework (Keychain), base64.
- Un modulo Swift embebido y compilado en build.rs (swift/on_device.swift) para el modelo en el dispositivo.
- src/i18n/ con 13 idiomas (ar, de, en, es, fr, hi, ja, ko, pl, pt, ru, zh) como modulos Rust.
- Instalacion: .dmg por release, Homebrew cask, o install.sh que verifica SHA-256 y firma.

## Arquitectura

Los modulos de src/ estan partidos por responsabilidad tecnica y por UI:

- src/ax.rs: el puente con Accessibility (arbol de accesibilidad, rangos de texto, atributos). Documenta que los rangos cuentan unidades UTF-16, y acota cada llamada (TIMEOUT de 0,25 s) y el recorrido (MAX_ELEMENTS 500, MAX_DEPTH 64) para que una app colgada no bloquee el comprobador.
- src/document.rs: el modelo de documento y la politica de comprobacion, solo parrafos editados uno a uno; los errores ya conocidos en texto intacto se conservan.
- src/diff.rs: diff a nivel de palabra con Kind y Piece, tokenizacion por limites Unicode (tokens) y numbered y keep para numerar y descartar cambios.
- src/hyphens.rs: normalizacion de artefactos de modelo (guiones).
- src/dictation.rs: dictado con objc2-speech, autorizando el microfono antes de escuchar y distinguiendo el no se hablo de un error real.
- src/llm/: chatgpt.rs, compat.rs, on_device.rs y sse.rs, los cuatro modos de backend.
- src/ui/: checker/ (worker de comprobacion en segundo plano), client.rs, view.rs, pending.rs, saver.rs, dictating.rs, draft.rs, menu_bar.rs, onboarding.rs.
- keychain.rs, settings.rs, underlines.rs, prompts.rs, update.rs, login_item.rs, mac.rs, json_file.rs.

## Las tres mejores ideas

1. **Diff en linea numerado por cambio, con conservar el original cambio a cambio.** La idea: el diff no se muestra como un bloque rojo/verde replacement sino como una lista de cambios numerados, y el usuario puede descartar individualmente el cambio n manteniendo el resto. Por que es buena: convierte una operacion binaria (aceptar o rechazar todo) en un control granular que preserva la voz del usuario, que es el requisito real de un corrector gramatical. Donde esta: src/diff.rs (Kind, Piece, words, numbered, keep) y su uso en src/ui/draft.rs y src/ui/pending.rs.

2. **Comprobar solo lo editado y conservar los errores ya conocidos.** La idea: el motor no revalida el documento entero en cada pulsacion; marca los parrafos pendientes y procesa uno a uno, y cuando un parrafo no ha cambiado recupera los errores que ya conocia en vez de volver a preguntar al modelo. Por que es buena: es la diferencia entre una peticion por parrafo editable y una por pulsacion; el README lo dice: cada parrafo editado es una peticion al modelo. Donde esta: src/document.rs (Document::new, mistakes, checking, el enum Check) y src/ui/checker/worker.rs.

3. **Normalizar artefactos conocidos del modelo antes de mostrar el texto.** La idea: los modelos de lenguaje sustituyen guiones por rayas aunque se les diga que no; el codigo restaura los guiones del original que el modelo perdio, y deja guiones simples entre digitos, como en los rangos. Por que es buena: es una defensa contra un fallo sistematico y verificable del modelo, no contra un estilo, y se puede auditar sin llamar al modelo. Donde esta: src/hyphens.rs (restore, la constante DASHES).

## Qué podría tomar MegaDaemon

La idea 1 es la mas directamente aplicable a la Web UI de MegaDaemon: hoy las ediciones del agente se muestran como diff de fichero; un diff por cambio numerado y descartable individualmente encaja en rust-core/src/webui.rs y en el componente que pinta el diff de rust-core/src/git_ops.rs. Con rust-core/src/state_dir.rs se podria persistir que cambio el usuario descarto, para que una edicion regenerada no vuelva a proponerlo.

La idea 2 sugiere un patron de trabajo incremental con presupuesto en rust-core/src/agent_loop.rs: el agente deberia poder reanudar un plan sin re-preguntar al modelo lo que ya sabe, y rust-core/src/agent_digest.rs es el sitio natural para el indice de que se ha comprobado ya.

La idea 3 es un recordatorio util para rust-core/src/agent_digest.rs y para el modulo de reescritura de la Web UI: hay normalizaciones baratas, deterministas y verificables que se pueden aplicar entre el modelo y la pantalla sin coste de tokens. Es la misma familia que rust-core/src/i18n.rs y rust-core/src/util_text.rs.

- **Puerto directo:** `src/diff.rs` (`numbered`) -> `rust-core/src/agent_coding.rs`.
- **Puerto directo:** `src/document.rs` (`Document`) -> `rust-core/src/diagnostico.rs`.
- **Puerto directo:** `src/hyphens.rs` (`restore`) -> `rust-core/src/util_text.rs`.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Atado a macOS**: el 80 por ciento del valor (Accessibility, objc2, Swift on-device, Keychain via security-framework) no es portable a Android. MegaDaemon solo puede absorber la parte algoritmica (diff, politica de comprobacion, normalizacion), no la de plataforma.
- **Dependencias muy especificas**: rune (opencode), accesskit_macos, objc2-speech. Nada de eso es reutilizable como dependencia en un daemon Rust multiplataforma.
- **UX de escritorio**: el modelo de subrayar mientras escribes en otra app no aplica a un daemon movil; el equivalente seria una superficie de revision de ediciones dentro de la Web UI (webui.rs), no una extension del sistema.
- **Riesgo de cuota**: el propio README advierte que cada parrafo editado es una peticion al modelo; en un daemon con auto-mejora, aplicar esto sin control (rust-core/src/quota_guard.rs, gasto_datos.rs) puede disparar el gasto.
