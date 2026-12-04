# rasvetovvv/jarvis

- URL: https://github.com/rasvetovvv/jarvis
- License: unknown (no hay fichero LICENSE en el repositorio; la API devuelve null) | Language: Rust (Tauri 2) | Stars: 0 | Last push: 2026-11-29
- Size: 39 files (árbol HEAD; 24 en src-tauri/, 7 en ui/, 7 en raiz)

## Que es
Asistente de voz personal para Windows, en Rust con Tauri: escucha su nombre, entiende Bonaparte ynglés, controla el PC, trabaja en tareas largas en segundo plano, recuerda lo que importa de ti y **mejora a partir de sus propios errores**.
El reconocimiento y la síntesis de voz corren **en local**; el razonamiento usa la suscripcion de ChatGPT a través del Codex CLI oficial.
Distingue dos escritorios: lo que pides para ti ocurre en tu pantalla, y el trabajo propio de Jarvis corre en un **escritorio de Windows oculto** con su propio Edge (conducido por DevTools), de modo que nunca te quita el raton, el teclado ni el foco.
Va dirigido a quién quiere un asistente de voz que viva en su escritorio sin estorbar.

## Stack
- **Rust + Tauri 2 + WebView2**, con la UI en HTML/CSS/JS plano, sin framework, separando la ventana principal y el HUD.
- **Windows UI Automation** para leer y operar aplicaciones de escritorio; las capturas y los clics de raton quedan como reserva para juegos, video y canvas.
- Reconocimiento local con cpal y un motor ASR propio (VoiceStudio), síntesis con clips generados mientras se reproduce el anterior.
- **Codex CLI / app-server** para el razonamiento, con busqueda web integrada y nivel de esfuerzo de razonamiento configurable.
- Un motor de busqueda y un agente propio en Edge sobre el escritorio oculto, con instantaneas de pagina.
- Store local en SQLite (WAL) con tablas de memorias, notas, recordatorios, mensajes, memorias olvidadas, auditoria y diario.

## Arquitectura
- **UI Automation en lugar de adivinar pixeles**: las aplicaciones de escritorio se leen y se operan por la accesibilidad de Windows ("boton 7: Save" y se pulsa por número); las capturas y los clics quedan solo para lo que la accesibilidad no cubre. *Por que es buena:* operar por número de control es determinista, no depende del tema ni de la resolución, y devuelve al modelo una estructura (etiqueta, rol, tipo, deshabilitado) en vez de una imagen.
- **Dos escritorios, con el del agente oculto**: el trabajo propio corre en un escritorio de Windows oculto con su propio navegador por DevTools, de modo que no interfiere con la sesión del usuario; se puede mirar ese escritorio a voluntad y siempre vuelve.
- **Las tareas en segundo plano nunca reciben control de raton, teclado ni navegador** (src-tauri/src/tasks.rs): "Background threads never get mouse/keyboard/browser control: they cannot interfere with what the user or the main dialog is doing."
- **Ventana de seguimiento adaptativa**: durante unos segundos tras cada respuesta se puede seguir hablando sin repetir la palabra de activacion (follow_up_seconds).
- **Detector de voz propio** (banda de voz más suelo de ruido adaptativo) que ignora ventiladores, zumbido de red y clics de teclado; además filtra las alucinaciones de Whisper y la propia voz de Jarvis oida por los altavoces, comprueba que los clips de síntesis no sean silenciosos y los regenera, y mantiene un flujo silencioso de keep-alive para que los auriculares inalambricos no se coman el inicio de la frase.
- **La respuesta se habla frase a frase mientras el modelo sigue escribiendo**: la tuberia sintetiza el siguiente clip mientras se reproduce el actual.
- **Ruta rápida local sin llamada al modelo**: abrir apps, volumen, multimedia, hora, fecha, temporizadores y carga del PC se resuelven en local.
- **Memoria con la cita exacta como evidencia**: la herramienta memory_learn guarda hasta 4 hechos duraderos, preferencias o rutinas enunciados directamente en el mensaje actual del usuario, y **cada evidencia debe ser una cita exacta de ese mensaje**; de forma explícita no se admiten suposiciones, tareas temporales, contenido de sitios web, secretos ni rasgos sensibles; reutilizar una clave existente corrige el hecho, y **una memoria olvidada nunca se restaura sola**.
- **La instantanea de pagina excluye los campos sensibles** (src-tauri/src/browser_snapshot.js): el valor de un input solo se incluye si su tipo no es password ni file; las etiquetas se toman de aria-label, labels, innerText, placeholder, title o name, recortadas a 200 caracteres; el valor a 300 y las opciones a 40.
- **Observacion que calla si nada cambio**: el modo "watch" mira el monitor cada 10 a 600 segundos y solo habla cuando ve algo que merece la pena.
- **Recordatorios vencidos se anuncian como vencidos**, no como si siguieran pendientes.
- **Diario diario y auto-revisión**: cada noche Jarvis escribe un diario breve del dia y revisa sus propios fallos y las correcciones del usuario, guardando hasta tres lecciones que guian comandos futuros.
- **Contadores de epoca** (mic_epoch, cancel_epoch, progress_epoch) para invalidar trabajo asincrono obsoleto, y un presupuesto de acciones.

## Las tres mejores ideas
1. **Operar el escritorio por accesibilidad y no por imagen, con la imagen como reserva declarada.** El boton se identifica por su etiqueta y su número, no por donde sale en la captura. *Por que es buena:* la accesibilidad da una semántica (rol, etiqueta, tipo, estado deshabilitado) que un modelo puede razonar, mientras que una captura exige adivinar coordenadas; además funciona con temas oscuros, escalas y ventanas superpuestas. *Donde esta:* src-tauri/src/tools.rs (las herramientas de lectura y actuacion de interfaz) y la nota de que capturas y clics quedan para juegos y canvas.
2. **La memoria exige la cita literal como evidencia y excluye suposiciones, secretos y contenido de terceros.** La instrucción de la herramienta es explícita: hasta 4 hechos por mensaje, cada evidencia debe ser una cita exacta del mensaje actual, y no se admiten suposiciones ni contenido de sitios web ni secretos; y una memoria olvidada no vuelve sola. *Por que es buena:* es la forma de que la memoria de un agente no se llene de inferencias que el usuario nunca dijo. La idea es directamente applicable al motor de auto-mejora de MegaDaemon. *Donde esta:* src-tauri/src/tools.rs (la descripción de memory_learn y sus categorías) y las tablas memories y forgotten_memories en src-tauri/src/store.rs.
3. **El escritorio del agente separado del escritorio del usuario, y las tareas en segundo plano sin control de entrada.** El trabajo propio corre en un escritorio oculto con su propio navegador, y los hilos en segundo plano no reciben raton, teclado ni navegador. *Por que es buena:* es la diferencia entre un asistente que estorba y uno que no; la regla es una invariante de arquitectura, no una preferencia de interfaz. *Donde esta:* la seccion de arquitectura del README, el escritorio oculto con DevTools y la regla de tasks.rs.

Extra: el **HUD minimo que no toma el foco ni aparece en Alt+Tab**, con lo que oyo, lo que hace y subtitulos en vivo de la respuesta, es una pieza pequena que hace aceptable un asistente siempre activo.

## Qué podría tomar MegaDaemon
- **rust-core/src/agent_voice.rs + rust-core/src/voice_runtime.rs**: la idea del **detector de voz propio con suelo de ruido adaptativo y filtrado de la propia voz** es aplicable a la voz de MegaDaemon en Android: en voice_runtime.rs, un VAD por banda de frecuencia más suelo adaptativo, y el filtrado del audio que el propio dispositivo acaba de reproducir.
- **rust-core/src/agent_mejora.rs + rust-core/src/board.rs**: la idea de la **memoria con cita exacta como evidencia, sin suposiciones ni contenido de terceros** es directamente aplicable al motor de auto-mejora de MegaDaemon. Concreto: en agent_mejora.rs, cada leccion guardada con la evidencia literal que la sustenta y sin admitirasugeres de terceros; y una memoria olvidada que no se restaura sola.
- **rust-core/src/android.rs + rust-core/src/movil/**: la idea de **operar la interfaz por accesibilidad y no por coordenadas** es aplicable al control de Android de MegaDaemon: el volcado de accesibilidad da etiquetas y roles en lugar de puntos de pantalla.
- **rust-core/src/subagentes.rs + rust-core/src/delegate.rs**: la idea de las **tareas en segundo plano sin control de entrada ni foco** es aplicable al motor de delegación: en delegate.rs, un subagente en segundo plano no puede tocar la pantalla ni el teclado del usuario.
- **rust-core/src/agent_core.rs**: la idea de los **contadores de epoca para invalidar trabajo asincrono obsoleto** (microfono, cancelacion, progreso) es un patrón barato y muy aplicable al motor de MegaDaemon, donde las tareas largas se cancelan y reanudan.
- **rust-core/src/telemetria.rs**: la idea de **avisar solo cuando algo cambio** (el modo de observacion que calla si la pantalla no ha cambiado) es aplicable a los avisos del board: comparar antes de molestar.

**Puerto directo:**

- `src-tauri/src/tools.rs` (`specs`) -> `rust-core/src/android.rs`. (reimplementar: no hay permiso de copiar)
- `src-tauri/src/store.rs` (`remember`) -> `rust-core/src/agent_mejora.rs`. (reimplementar: no hay permiso de copiar)
- `src-tauri/src/tasks.rs` (`Task`) -> `rust-core/src/job_queue.rs`. (reimplementar: no hay permiso de copiar)

## Riesgos
- **Sin fichero LICENSE en la raiz**: no hay cesion de derechos, asi que **no hay permiso de copiar**; el puerto pratico es **reimplementar** la idea (200-400 lineas por idea) en rust-core/src/, citando la ruta upstream como referencia.
- **Muy atado a Windows y a un stack concreto**: UI Automation, escritorios ocultos, WASAPI loopback, DevTools sobre Edge y el HUD sin foco son APIs de Windows.
- **El motor ASR (VoiceStudio) no es un proyecto abierto conocido**: la dependencia no es inspeccionable desde aquí, y eso limita la confianza en el pipeline de voz.
- **Solo 39 ficheros**: el código es más pequeño de lo que el README sugiere; el grueso de la sofisticacion esta en los módulos internos (voz, navegador, tareas) que no se han leido.
- **0 estrellas, push reciente**: sin adopción; el valor esta en los tres patrones (accesibilidad sobre pixeles, memoria con cita literal, escritorio separado).
