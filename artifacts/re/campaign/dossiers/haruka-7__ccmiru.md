# haruka-7/ccmiru

- URL: https://github.com/haruka-7/ccmiru
- License: GPL-3.0 | Language: Rust (ratatui) | Stars: 0 | Last push: 2026-12-03
- Size: 26 files (árbol HEAD; 9 en src/, 7 en raiz, 5 en assets/, 3 en .github/)

## Que es
Dashboard de terminal (TUI) para observar sesiones de Claude Code, sus subagentes y los límites de uso de 5 horas y semanales.
Todo se lee en local, en solo lectura, y se refresca cada segundo: no hay que instalar ningún hook ni servidor, y no se detiene ni se senala nunca a ningún proceso.
Muestra una tarjeta por sesión activa (con estado, proyecto, rama de git, modelo, uso de contexto, tokens de salida, subagentes y ultimas líneas de actividad) y una vista de detalle con la sesión, sus subagentes y la actividad completa.
Va dirigido a quién quiere ver de un vistazo que estan haciendo sus agentes, sin tocar su sesión ni alterar su estado.

## Stack
- **Rust** con **ratatui** para el render; instalable con cargo install ccmiru.
- Sin dependencias específicas de plataforma: el mismo binario compila en Windows, Linux y macOS.
- Lectura de los ficheros de Claude Code: sessions/<pid>.json, projects/<project>/<session>.jsonl y projects/<project>/<session>/subagents/agent-<id>.meta.json.
- **Detección de WSL** leyendo /proc/sys/kernel/osrelease, y consulta de PIDs de Windows con tasklist o tasklist.exe.
- Modos de diagnostico: --dump (instantanea de texto), --frame WxH (render de la interfaz a texto) y un generador de fixtures (demo/fixtures.py) que crea un árbol .claude realista, con actividad viva opcional.

## Arquitectura
- **src/paths.rs** resuelve la carpeta de configuración con un orden explícito: opcion de línea de comandos, CCMIRU_CLAUDE_DIR, CLAUDE_CONFIG_DIR, la carpeta .claude de Windows bajo WSL (la más recientemente usada) y por ultimo ~/.claude; y valida que la carpeta contenga projects o sessions.
- **src/procs.rs** comprueba si el proceso de una sesión sigue vivo. Los ficheros sessions/<pid>.json llevan un pidDomain (win32:<maquina> para sesiones Windows); bajo Windows y WSL se consulta tasklist **en solo lectura**, con un intervalo de refresco para no martillearlo. El módulo documenta el invariante: "aucun signal n'est jamais envoye a un processus".
- **src/store.rs** reconstruye el estado de las sesiones y sus subagentes en cada tick: un subagente sin escritura desde hace un rato se considera en reposo, los subagentes terminados siguen visibles un tiempo y la tecla correspondiente los muestra todos.
- **src/transcript.rs** lee las transcripciones JSONL de forma **incremental**: recuerda el offset alcanzado y solo relee los bytes anadidos; en la primera carga de un fichero muy grande lee solo la cola. Como el formato no esta documentado, todo se lee con serde_json::Value y **cada campo ausente se ignora en silencio**.
- **src/ui.rs** dibuja la rejilla de tarjetas (que se adapta al ancho del terminal) y la vista de detalle dividida en árbol de agentes y actividad, con un layout de cuatro bandas (cabecera, uso, cuerpo, pie).
- **src/fmt.rs** centraliza el formateo compartido por la interfaz y por el modo dump: números.compactos (1.2k, 226k, 1.2M), duraciones cortas y horas relativas ("16:30" si es hoy, "Mon 09:00" si no).
- **Umbrales declarados**: una sesión esta activa si trabaja, si tiene un subagente en marcha o si cambio en los ultimos 10 minutos; un subagente lleva más de 2 minutos sin escribir esta en reposo; los subagentes terminados permanecen visibles 15 minutos.
- **Uso de contexto** definido como entrada más cache leida más cache creada, que es la misma definicion que usa el harness de cache de otro repo del lote.

## Las tres mejores ideas
1. **Un monitor que no puede perturbar lo que monitoriza, y lo dice en la primera línea del README.** "Everything is read locally, read-only, and refreshed every second. There is no hook or server to install, and no process is ever stopped or signalled." El módulo de procesos concreta que la comprobación de vida se hace con tasklist en solo lectura. *Por que es buena:* las herramientas de observabilidad de agentes que se instalan como hook o que mandan senales introducen fallos nuevos en el sistema quedutiven observar; hacer la no-invasividad una propiedad estructural (y no una cortesia) es la decisión de diseño correcta. *Donde esta:* src/procs.rs (la comprobación de PID y su cache) y el encabezado del README.
2. **Lectura incremental de un formato no documentado, con tolerancia total a campos ausentes.** El lector recuerda el offset y relee solo lo nuevo; en la primera carga de un fichero enorme lee solo la cola; y todo se parsea con serde_json::Value de modo que un campo que desaparezca no rompe nada. *Por que es buena:* es el patrón correcto para observar el almacenamiento de otro producto: no puedes exigir un esquema, solo ser liberal en lo que aceptas y estricto en lo que consumes. *Donde esta:* src/transcript.rs (offset, partial, skip_first_line, el campo mtime y la comprobación loaded).
3. **El guion de testers de la interfaz que renderiza a texto y sale, más unos fixtures que crean un árbol realista.** El modo --frame 120x40 imprime el render de la interfaz y termina, lo que permite probar el layout sin terminal interactiva; y demo/fixtures.py genera un .claude con sesiones, subagentes y actividad viva durante 40 segundos. *Por que es buena:* una TUI es difícil de testear y por eso casi no se testea; darle un modo de render determinista y unos fixtures generados la hace testeable, y de paso cualquiera puede probar la herramienta sin tener Claude Code. *Donde esta:* src/main.rs (las opciones --dump y --frame) y demo/fixtures.py.

Extra: los **umbrales de actividad declarados como constantes** (10 minutos, 2 minutos, 15 minutos) hacen que "activo" sea una regla reproducible y no una sensacion.

## Qué podría tomar MegaDaemon
- **rust-core/src/subagentes.rs + rust-core/src/agent_loop.rs**: la idea de **reconstruir el estado de las sesiones y subagentes en cada tick leyendo solo lo nuevo** es aplicable al estado de los subagentes de MegaDaemon: con un offset por fichero de transcript, el board se actualiza sin releer historiales. Concreto: en subagentes.rs, un lector incremental con offset y mtime.
- **rust-core/src/quota_guard.rs + rust-core/src/model_options.rs**: la idea de **definir el uso de contexto como entrada más cache leida más cache creada** y de exponerlo junto a los tokens de salida es exactamente lo que necesita el indicador de contexto de MegaDaemon (contexto.rs, compaction_epoch.rs): el número que se muestra al usuario debe ser el mismo que se usa para decidir compactar.
- **rust-core/src/board.rs + rust-core/src/webui.rs**: la idea del **render determinista a texto** puede servir a MegaDaemon para su Web UI y sus informes: una vista de texto reproducible del board permite compararlo entre versiones y detectar regresiones visuales.
- **rust-core/src/hooks_bridge.rs + rust-core/src/gates.rs**: la idea del **monitor no invasivo** es una restricción que MegaDaemon debería declarar en su propio hooks: si el board observa a los agentes, debe poder hacerlo sin instalar hooks ni tocar el proceso observado.
- **rust-core/src/agent_digest.rs**: la idea de los **fixtures generados para poder probar sin el sistema real** aplica al digest de agente de MegaDaemon: un generador de fixtures de sesión Allows probar el digest y el board sin gastar llamadas de modelo.

- **Licencia GPL-3.0**: **puerto directo** a rust-core/src/ permitido; el fichero portado conserva la cabecera GPL-3.0 y su aviso, y el conjunto enlazado queda copyleft (hay que decirlo en la licencia del daemon).

**Puerto directo:**

- `src/procs.rs` (`ProcChecker`) -> `rust-core/src/subagentes.rs`.
- `src/transcript.rs` (`Transcript`) -> `rust-core/src/contexto.rs`.
- `src/main.rs` (`dump`) -> `rust-core/src/board.rs`.

## Riesgos
- **Licencia GPL-3.0**: **puerto directo** a rust-core/src/ permitido; el fichero portado conserva la cabecera GPL-3.0 y su aviso, y el conjunto enlazado queda copyleft (hay que decirlo en la licencia del daemon).
- **Formato interno no documentado**: las rutas sessions/, projects/ y subagents/ y el formato de los JSONL son de Claude Code; upstream puede cambiarlos y el monitor se queda vacio sin avisar. Es el precio de observar sin instrumentar.
- **Solo lectura pero con lecturas agresivo**: un tick de un segundo sobre ficheros que crecen puede ser una carga apreciable en un portátil; el intervalo es configurable, lo cual es una mitigacion y a la vez un compromiso.
- **26 ficheros, 0 estrellas**: sin adopción ni issues; el valor esta en el criterio (no invasivo, incremental, tolerante) y en los fixtures.
- **Idioma**: el código y los comentarios estan en frances, lo que no afecta al valor técnico pero si a la adopción en un equipo hispanohablante.
