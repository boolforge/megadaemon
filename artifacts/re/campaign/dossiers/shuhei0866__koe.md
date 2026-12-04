# shuhei0866/koe

- URL: https://github.com/shuhei0866/koe
- License: MIT | Language: Rust | Stars: 6 | Last push: 2026-12-01
- Size: 76 files (árbol HEAD; 39 en src/, 13 en raiz, 7 en .github/, 4 en gnome-extensión/)

## Que es
Entrada de voz y transcripcion en vivo para escritorio, pensada para japones y para Ubuntu/GNOME/Wayland.
El flujo es: pulsar una tecla y hablar -> transcripcion en vivo -> la IAordea el texto -> el texto entra en la aplicación que tenias enfocada.
La IA (Claude, Ollama o ChatGPT) corrige los errores de reconocimiento, añade puntuacion y escribe bien los terminos técnicos; además la aplicación **aprende**: guarda los terminos y el contexto corregidos y los reutiliza como pista para el reconocedor y para el formateo.
Todo puede funcionar en local con whisper.cpp y Ollama, sin que salga ni el audio ni la transcripcion de la maquina.
Va dirigido a quién dicta en japones a un terminal o a un chat y quiere texto ya puntuado y sin errores de reconocimiento.

## Stack
- **Rust** con cpal para el audio, whisper.cpp local (con Vulkan para GPU) o la API de transcripcion de OpenAI (gpt-transcribe), y un motor de IA externo (Claude API, Ollama o la cuota de ChatGPT).
- **GNOME/Wayland** mediante los portales del escritorio (XDG), con una extensión de GNOME Shell para informar de la ventana activa.
- **D-Bus** para el estado del daemon (com.github.koe.Daemon en el bus de sesión) y un socket IPC para el resto.
- **PipeWire** para detectar reuniones y separar el microfono del audio del sistema.
- GTK4 / libadwaita para la ventana de ajustes y el icono de bandeja; extensión de GNOME Shell (4 ficheros) para el indicador de grabacion.
- Paquete .deb con fichero desktop, unidad systemd de usuario, diccionarios y extensión; configuración en ~/.config/koe/config.toml.

## Arquitectura
- **src/audio.rs** cruza los dispositivos de entrada de cpal con /proc/asound/cards para mostrar nombres amigables (por ejemplo "Logicool BRIO") en vez de nombres ALSA crudos, excluyendo las tarjetas solo de salida y recurrindo a los nombres crudos fuera de Linux o sin procfs.
- **src/config.rs** tiene una config por secciones (recognition, ai, hotkey, input, dictionaries, memory, feedback, history, limits, vad, live, meeting) con todos los campos con default, incluidos los de grabacion de reuniones (directorio de salida y de logs, aplicaciones vigiladas, debounce de detección).
- **src/dictionary.rs** implementa el diccionario de terminos (mal reconocido -> correcto), con notas y pistas de contexto adicionales, y carga y fusiona varios ficheros con un **límite de bytes por fichero** (read_to_string_limited): un diccionario que no existe se avisa y se salta; uno que excede el límite es un error, no una lectura sin fin.
- **src/dbus.rs** expone el estado en el bus de sesión y comprueba **quién puede enviar**: "Only GNOME Shell (our bundled extensión runs inside it) may report the focused app. Other session clients could otherwise pick our paste key", verificando que la cabecera del mensaje venga del propietario actual de org.gnome.Shell. Las peticiones D-Bus entran en la misma cola que el socket IPC, para que el tratamiento sea identico por las dos vias.
- **src/input.rs** decide el atajo de pegado segun la aplicación enfocada: una lista de fragmentos de WM_CLASS (ptyxis, ghostty, kgx, kitty, alacritty, wezterm, foot, konsole...) más el app-id nativo de GNOME Terminal, con coincidencia por subcadena; en modo automático usa la aplicación que informa la extensión y cae a Ctrl+V si no ha informado nada.
- **src/context.rs** obtiene la ventana activa en X11 leyendo el atomo _NET_ACTIVE_WINDOW; en Wayland devuelve el contexto vacio, porque ahí lo aporta la extensión de GNOME Shell.
- **src/daemon.rs** crea un hilo GTK dedicado para el indicador y **no lo muestra en GNOME/Wayland**, con el motivo escrito: un toplevel Wayland normal puede robar el foco de la entrada prevista.
- **Silero VAD** para quitar el silencio, con el objetivo concreto de evitar que en una grabacion muda entre el "gozyoshokan arigatou gozaimashita" (el sintagma de fin de los anuncios de television japoneses) aparezca en el texto.
- **Reuniones**: detección por PipeWire, separacion de microfono y audio del sistema, y guardado en Markdown legible directamente por un agente de IA.
- **Interruptor de privacidad** (--no_context): no enviar el título de la ventana ni el nombre de la app a la IA.

## Las tres mejores ideas
1. **La memoria de correcciones como pista para el reconocedor, no solo como regla de formateo.** Lo que la IA corrige (un termino técnico, un nombre propio) se guarda y se reutiliza como pista de Whisper en la siguiente pasada y como instrucción de formateo. *Por que es buena:* los errores de reconocimiento en un dominio técnico son sistematicos, no aleatorios; aprender del propio error y realimentarlo al reconocedor reduce el error en vez de solo maquillarlo después. La idea es portable a cualquier pipeline de voz de MegaDaemon. *Donde esta:* la seccion MemoryConfig de src/config.rs y el uso de la memoria en el pipeline de reconocimiento y de post-proceso.
2. **El D-Bus restringido a quién corresponde: solo GNOME Shell puede informar de la app enfocada.** El módulo comprueba el emisor de la cabecera y lo exige frente al propietario actual de org.gnome.Shell, porque "other session clients could otherwise pick our paste key"; además las peticiones de D-Bus entran en la misma cola que el socket IPC. *Por que es buena:* un bus de sesión es un canal público dentro del escritorio, y un cliente cualquiera podría Falsear el foco para que la aplicación pegue en otro sitio. La idea general es: **el bus de sesión no es una zona de confianza**, hay que autenticar al emisor. *Donde esta:* src/dbus.rs (la comprobación del emisor y la cola compartida de peticiones).
3. **Diccionarios con límite de bytes y fusional los que existen, saltando los que no.** Cada fichero tiene un max_file_bytes y la lectura es acotada; un diccionario ausente genera un aviso y se continua; el resultado es la fusion de todos los ficheros con sus terminos, dominios y notas. *Por que es buena:* un fichero de configuración es una entrada no confiable que el usuario puede editar a mano; un límite de tamano y una fusion sin fallo evitan tanto el agotamiento de memoria como que un typo en un diccionario tumbe el daemon. *Donde esta:* src/dictionary.rs (load con max_file_bytes) y src/config.rs (read_to_string_limited).

Extra: el **VAD como corrección de una alucinacion concreta y con nombre** (el sintagma de fin de los anuncios de TV japoneses) es un recordatorio útil: el ruido de fondo del modelo no es un problema abstracto, es un texto concreto que se cuela en las transcripciones.

## Qué podría tomar MegaDaemon
- **rust-core/src/agent_voice.rs + rust-core/src/voice_runtime.rs**: la idea del **ciclo de corrección cerrado entre el reconocedor y la IA** es directamente aplicable al módulo de voz de MegaDaemon: lo que el modelo de voz transcribe mal y la IA corrige debe volver como pista al reconocedor. Concreto: en agent_voice.rs, un almacen de terminos por usuario/dominio que se inyecta como pista en el reconocimiento y como instrucción en el post-proceso.
- **rust-core/src/android.rs + rust-core/src/movil/**: la idea del **VAD con casos concretos documentados** es aplicable a la captura de audio en Android de MegaDaemon: evitar las alucinaciones clasicas del modelo de voz sobre silencio.
- **rust-core/src/daemon_socket.rs + rust-core/src/service_bus.rs**: la idea de **el bus de sesión no es zona de confianza y hay que autenticar al emisor**, más unificar el camino de procesamiento de D-Bus y del socket IPC en la misma cola, es un patrón generalizable a cualquier interfaz IPC de MegaDaemon (adb_tool.rs, mcp_control.rs).
- **rust-core/src/config_efectiva.rs**: la idea de la **lectura acotada de ficheros de configuración del usuario, con aviso y continuación si falta** es aplicable a cualquier fichero que el usuario pueda editar (diccionarios, listas de palabras, plantillas): límite de bytes, aviso y seguir.
- **rust-core/src/secretos.rs**: la idea del **interruptor de privacidad explícito sobre que contexto sale de la maquina** (--no_context) encaja con el modelo de datos de MegaDaemon: el usuario debe poder desactivar el envío de metadatos (título de ventana, nombre de app) sin desactivar la funcion.

**Puerto directo:**

- `src/config.rs` (`Config`) -> `rust-core/src/agent_voice.rs`.
- `src/dbus.rs` (`DbusEmitter`) -> `rust-core/src/android.rs`.
- `src/dictionary.rs` (`DictionaryFile`) -> `rust-core/src/contexto.rs`.

- **Puerto aplicado (2026-12-04):** la idea ya esta en CODIGO dentro de MegaDaemon: `rust-core/src/diccionario_limitado.rs` (modulo propio, con test), cableado en `rust-core/src/lib.rs`; upstream: shuhei0866/koe, `src/dictionary.rs` (`Dictionary::load`).
## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Altamente específico de entorno**: Ubuntu 26.04 con GNOME y Wayland; el propio README dice que en otras distribuciones podría funcionar pero no esta comprobado. Wayland, GNOME, PipeWire, X11 y D-Bus hacen que el código sea muy dependentede del escritorio.
- **Doble motor de reconocimiento**: whisper.cpp local y la API de OpenAI, con plataformas, cualidades y formatos de respuesta distintos; el post-proceso de la IA añade otra capa de variabilidad.
- **La extensión de GNOME Shell es una dependencia dura**: sin ella no hay indicador de grabacion ni información de la ventana activa, y su versión debe coincidir con el GNOME del usuario.
- **La IA en el bucle significa latencia y coste**: cada fragmento pasa por el modelo; sin un modo local bien resuelto la experiencia se resiente.
- **6 estrellas y push reciente**: sin adopción; el valor esta en los tres patrones (realimentacion del reconocedor, bus no confiable, ficheros de configuración acotados).
