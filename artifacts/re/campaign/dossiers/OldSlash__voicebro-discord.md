# OldSlash/voicebro-discord

- URL: https://github.com/OldSlash/voicebro-discord
- License: MIT | Language: Rust (Tauri 2) | Stars: 3 | Last push: 2026-11-27
- Size: 703 files (árbol HEAD; 443 en openspec/, 162 en crates/, 54 en apps/, 20 en scripts/)

## Que es
Asistente de voz con IA para el canal de voz de Discord: dices una frase de activacion, preguntas en voz alta y oyes la respuesta mientras sigues jugando.
Es totalmente manos libres: la palabra de activacion se reconoce **en local** (Vosk, diez idiomas, con modelos que se descargan solo después de que aceptes) y entre sesiones no llega nada al asistente.
Tres motores (Codex por defecto, Claude Code, OpenCode) y tres modos: voz en tiempo real a través del CLI oficial de Codex con tu cuenta de ChatGPT, o Whisper local más una voz local que lee la respuesta, o Whisper con la respuesta publicada como texto en Discord.
Va dirigido a quién juega en Discord y quiere un asistente sin tocar el teclado.

## Stack
- **Rust** con Tauri 2 y WebView2 en el escritorio (apps/desktop), nucleo en crates/ y un desarrollo gobernado por **openspec/** (443 ficheros de especificacion).
- **Vosk** para la palabra de activacion offline, con modelos para diez idiomas (ingles, ruso, checo, neerlandes, frances, aleman, italiano, polaco, portugues y espanol).
- **Whisper** local (CPU o GPU NVIDIA) para el reconocimiento y una voz local para la síntesis, de modo que solo sale el texto.
- **Codex CLI**, Claude Code u OpenCode como motor de la conversacion, con sus propios logins.
- Discord con los ambitos bot y applications.commands, y permisos de ver canales, conectar, hablar, enviar mensajes y embeber enlaces.
- Instaladores de Windows (setup con entrada en el menu de inicio, o portable), con SHA256SUMS.txt por release.

## Arquitectura
- **Instalación por paquete con los tamanos declarados** (apps/desktop/src/codex_install.rs): la pestaña de estado ofrece Codex 0.167.1 (OpenAI.Codex, 200 MB de descarga y 370 MB en disco), Claude Code 2.1.318 (portable, 327 MB) y OpenCode 2.3.2 (zip de 119,8 MB y 247,7 MB en winget), con la fuente de cada uno y las medidas fechadas.
- **Nada se instala sin el clic del usuario y no se acepta ningún acuerdo en su nombre**: winget se ejecuta en una consola que el usuario ve, de modo que si pide aceptar algo, lo pide ahí; la misma consola sirve para el login propio de Claude Code.
- **Modo local por defecto para el reconocimiento**: la palabra de activacion se reconoce en el PC y no llega nada al asistente entre sesiones; los modelos de Vosk se descargan solo tras el consentimiento y se pueden añadir a mano.
- **Tu voz, no la de cualquiera**: enlazando tu cuenta de Discord una vez con un código de un solo uso, solo tu voz llega al asistente, aunque cualquiera pueda traer el bot al canal.
- **"Mientras nadie usa /join, nada del asistente se ejecuta"**: el trabajo pesado solo arranca cuando hay alguien en el canal.
- **Anillo de log en memoria** (apps/desktop/src/log_ring.rs): cada registro que va al fichero de log se guarda también en un anillo de las ultimas 500 líneas y se emite a la ventana como app-log; la ventana pide el anillo al cargar, de modo que **también ve lo que se registro antes de que existiera**; un guardia EMITTING evita que el propio registro emitido se vuelva a emitir.
- **Lectura de memoria como la muestra el Administrador de tareas** (apps/desktop/src/memory.rs): el conjunto de trabajo privado de voicebro.exe, de los procesos WebView2 que arranco y del proceso del motor (Codex, Claude Code u OpenCode) con sus ayudantes, leido cada 3 segundos en un hilo propio mientras el ajuste de diagnostico esta activo; la ventana pide la ultima lectura, que es None mientras esta apagado.
- **Consola adjunta solo en depuración** (apps/desktop/src/console.rs): la app es un programa de ventana en todas las compilaciones; en depuración, si se arranca desde una terminal, se adjunta a esa consola con AttachConsole(ATTACH_PARENT_PROCESS) y captura sus senales, **ignorando Ctrl+C y Ctrl+Break**, de modo que cerrar la terminal desengancha la app pero no la mata.
- **Ficheros del modelo de UI separados del nucleo** (apps/desktop/ui-dev/mock.js): el mock mantiene la forma exacta del objeto de ajustes (versión 2, con las frases de cada modelo de activacion bajo su id, los modos y el motor), lo que permite trabajar en la UI sin backend.
- **El nucleo nunca llama a Tauri**: la shell de escritorio cablea voicebro-core a los comandos y eventos de Tauri, instala el log de ficheros y sirve la UI estatica.

## Las tres mejores ideas
1. **Reconocimiento de la palabra de activacion en local y silencio absoluto entre sesiones.** La activacion se detecta con Vosk en el PC, y nada llega al asistente hasta que de verdad hay una petición; además los modelos de idioma se descargan solo cuando el usuario acepta. *Por que es buena:* es el equilibrio correcto entre asistente activo y privacidad: el sistema esta pendiente pero no escucha hacia fuera, y el coste (la descarga del modelo) se pide antes de pagarlo. *Donde esta:* la configuración de wake (engine, modelo, frases de activacion y desactivacion por id) y el modo local de los motores.
2. **El anillo de log que la ventana consulta al abrir, para no perder lo anterior a su existencia.** Cada línea del log de fichero se guarda en un anillo de 500 líneas y se emite en vivo; al cargar la ventana pide el anillo completo, de modo que ve también lo que se registro antes. *Por que es buena:* en una app de escritorio, el log en fichero es la única traza cuando algo va mal, y la ventana es donde se mira. El patrón (buffer circular en memoria más difusion en vivo) es general y barato. *Donde esta:* apps/desktop/src/log_ring.rs (CAPACITY, el anillo y el guardia EMITTING).
3. **La medicion de memoria y el estado se leen del propio proceso, nunca se inventan.** La pestana de Sistema muestra versión, marca de compilación, pid, uptime, runtime, plataforma, arquitectura y nucleos, todo leido del proceso; la lectura de memoria se renueva cada 3 s en un hilo propio y es None mientras el ajuste esta apagado. *Por que es buena:* es el patrón "estado observado, no estado configurado" que ya aparecia en otros repos del lote: el indicador dice la verdad o no dice nada. *Donde esta:* apps/desktop/src/system.rs y apps/desktop/src/memory.rs.

Extra: la **consola adjunta en depuración que ignora Ctrl+C** (para que la app no muera al cerrar la terminal) es un detalle de operación pequeno que evita el clasico "la app se muere cuando cierro la terminal de depuración".

## Qué podría tomar MegaDaemon
- **rust-core/src/agent_voice.rs + rust-core/src/voice_runtime.rs**: la idea de **activacion local y silencio entre sesiones** es aplicable a la voz de MegaDaemon: la palabra de activacion (o la palabra clave) se reconoce en local y el resto no sale del dispositivo hasta que hay una petición real. Concreto: en voice_runtime.rs, un detector local con confirmacion de umbral y un modelo que solo se descarga con consentimiento.
- **rust-core/src/logs.rs + rust-core/src/telemetria.rs**: la idea del **anillo de log en memoria que la ventana consulta al abrir** es directamente aplicable al panel de logs de la Web UI de MegaDaemon (webui.rs): además del fichero, un buffer circular que se sirve al abrir para no perder la historia previa.
- **rust-core/src/diagnostico.rs + rust-core/src/doctor.rs**: la idea de **leer la memoria y el estado del propio proceso y no mostrarlos cuando el diagnostico esta apagado** encaja con doctor.rs de MegaDaemon: un estado real, con la opcion de apagar la lectura y devolver None.
- **rust-core/src/antigravity_bridge.rs + rust-core/src/agyshim.rs**: la idea del **instalador que ofrece la versión, la fuente y los tamanos de descarga e instalación, y que exige el clic del usuario y no acepta acuerdos en su nombre**, es aplicable a la instalación de Antigravity y Codex que MegaDaemon gestiona.
- **rust-core/src/messaging.rs + rust-core/src/service_bus.rs**: la idea de **"mientras nadie pide, nada del motor se ejecuta"** es una regla de recursos aplicable al servicio de voz y a los subagentes.

**Puerto directo:**

- `crates/voicebro-core/src/wake/catalog.rs` (`ModelEntry`) -> `rust-core/src/agent_voice.rs`.
- `apps/desktop/src/log_ring.rs` (`CAPACITY`) -> `rust-core/src/logs.rs`.
- `apps/desktop/src/system.rs` (`SystemFacts`) -> `rust-core/src/diagnostico.rs`.

## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Solo Windows 10/11 de 64 bits**: la medicion de memoria con el conjunto de trabajo privado y el WebView2 son específicos de Windows.
- **Dependencia de Discord, de Vosk y de los tres motores**: cuatro superficies externas que cambian.
- **La voz del usuario viaja al motor elegido**: con el enlace de cuenta, solo su voz llega al asistente, pero sigue saliendo de su maquina hacia el proveedor de IA; hay que revisar elconsentimiento en ese contexto.
- **openspec/ con 443 ficheros**: el proceso de desarrollo basado en especificacion es agotador pero el repositorio se lee como más largo de lo que es; el código real esta en crates/ y apps/.
