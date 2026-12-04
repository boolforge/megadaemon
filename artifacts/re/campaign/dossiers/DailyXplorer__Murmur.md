# DailyXplorer/Murmur

- URL: https://github.com/DailyXplorer/Murmur
- License: MIT | Language: Rust | Stars: 17 | Last push: 2026-12-03
- Size: 864 files

## Que es

Dictado de voz gratuito para macOS y Windows: hablas y el texto limpio aparece donde escribes.
Todo el reconocimiento ocurre **en el dispositivo** (Parakeet), sin nube.
Ademas de la dictacion, el producto tiene una parte de **reuniones**: captura, segmentacion de
locutores y transcicion por hablante, con el diarizado hecho en local.

## Stack

- Rust + Tauri 2 (backend en `src-tauri/src/`); modelos de Parakeet en el dispositivo.
- macOS y Windows; captura de audio con CoreAudio en macOS.
- Servidor MCP propio en stdio (`murmur mcp`).
- Tauri, interfaz de escritorio con tema claro y oscuro.

## Arquitectura

- **Ruta de salida de audio** (`src-tauri/src/meetings/capture/route.rs`): "donde suena
  el Mac durante una reunion, y por tanto si el microfono [lo capta]"; `RouteFacts`,
  `OutputRoute`, con las rutas concretas `BUILT_IN`, `BLUETOOTH`,
  `BLUETOOTH_LE`, `USB`, `HDMI`, `DISPLAY_PORT`, `AIRPLAY`,
  `INTERNAL_SPEAKER`, `HEADPHONES_JACK`.
- **Parametros del pipeline de diarizado** (`src-tauri/src/meetings/diarize/config.rs`):
  "los parametros del pipeline, como constantes con nombre"; `WINDOW_SECONDS`,
  `SAMPLE_RATE`, `WINDOW_SAMPLES`, `STEP_SAMPLES`,
  `SEGMENTATION_FRAMES`, `LOCAL_SPEAKERS`, `POWERSET_CLASSES`,
  `FBANK_FRAMES`, `MEL_BINS`, `ENCODER_FRAMES`, `ENCODER_CHANNELS`,
  `EMBEDDING_DIM`, `PLDA_DIM`, `EMBEDDING_BATCH`, `EXCLUDE_OVERLAP`.
- **Sesion de dictado** (`src-tauri/src/codex_stream/session.rs`, `13 KB`): "la tarea
  que posee el socket de una dictacion: abre la sesion, envia..."; `SUBPROTOCOL`,
  `MESSAGE_SAMPLES`, `CLOSING_SILENCE`, `Params`, `Credentials`,
  `State`, `End`, `run()`, `open()`, `event_of()`, `send()`.
- **Prueba del servidor MCP** (`src-tauri/tests/mcp_stdio.rs`): "ejecuta el binario
  construido como `murmur mcp` sobre un directorio de datos **inventado** y...".

## Las tres mejores ideas

1. **Los parametros del pipeline son CONSTANTES CON NOMBRE, con su valor al lado.**
   `src-tauri/src/meetings/diarize/config.rs` lo declara: "los parametros del pipeline,
   como constantes con nombre", y ahi estan todos: `SAMPLE_RATE`, `WINDOW_SAMPLES`,
   `STEP_SAMPLES`, `ENCODER_FRAMES`, `EMBEDDING_DIM`, `PLDA_DIM`...
   Por que es buena: en un pipeline de audio y ML, los numeros magicos repartidos por el codigo
   son la fuente numero uno de "funciona en mi maquina". Con constantes con nombre, el valor es
   legible en un unico sitio, se puede cambiar de forma segura, y se puede citar en un informe.
   Es la misma disciplina que el proyecto MegaDaemon exige para la politica de energia y de
   aceleracion ("si una regla no esta validada con numeros, no la fijes").
   Donde esta: `src-tauri/src/meetings/diarize/config.rs`.

2. **Saber POR DONDE sale el sonido determina si el microfono capta ese sonido.**
   `src-tauri/src/meetings/capture/route.rs` documentea la razon: "donde suena el Mac
   durante una reunion, y por tanto si el microfono [lo recoge]", con `RouteFacts` y las
   rutas concretas (`BLUETOOTH`, `USB`, `HDMI`, `AIRPLAY`, ...).
   Por que es buena: es una dependencia del entorno que casi nadie modela. Si el audio sale por
   los altavoces integrados y el microfono tambien es integrado, la reunion se graba con
   realimentacion; si sale por Bluetooth con microfono de casco, no. La ruta de salida cambia el
   resultado del algoritmo, asi que tiene que ser un dato de primera clase.
   Donde esta: `src-tauri/src/meetings/capture/route.rs`.

3. **El servidor MCP se prueba con el binario real y un directorio de datos INVENTADO.**
   `src-tauri/tests/mcp_stdio.rs` "ejecuta el binario construido como `murmur mcp`"
   con un directorio de datos inventado. Es decir: prueba de extremo a extremo del proceso real,
   no de la funcion interna.
   Por que es buena: un servidor MCP que "funciona" en las unitarias puede fallar por la
   configuracion del transporte, por el arranque o por el directorio de datos. Con un directorio
   inventado, la prueba no toca nada real y aun asi ejercita el binario entero.
   Donde esta: `src-tauri/tests/mcp_stdio.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/mcp_server.rs`.**
  La idea de la prueba del binario real con datos inventados. Concreto: un test de
  integracion que arranque `run_stdio_mcp_server()` (o el binario construido) sobre un
  `<state_dir>` temporal y verifique el ciclo completo de una herramienta. Ganancia: se
  detectan los fallos de arranque, de permisos y de transporte, que son los que mas abundan.
- **Punto de integracion secundario: `rust-core/src/accelerator_policy.rs` y
  `rust-core/src/power_policy.rs`.**
  La idea de las constantes con nombre. Concreto: que los umbrales del enrutado CPU/GPU/NPU y de
  la politica energetica esten como constantes con nombre y valor visible, junto al motivo
  numerico, para que un informe pueda citar el numero y su origen.
- **Tercero: `rust-core/src/android.rs`.**
  La idea de "el entorno cambia el resultado y hay que modelarlo". Concreto: antes de medir o
  actuar sobre el movil (por ejemplo el brillo o el audio), leer las condiciones reales del
  dispositivo (por ejemplo que salida de audio esta activa) y tenerlas como dato de entrada del
  calculo, no como suposicion.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `src-tauri/src/meetings/diarize/config.rs` (`WINDOW_SECONDS, SAMPLE_RATE, WINDOW_SAMPLES`) -> `rust-core/src/accelerator_policy.rs`
- `src-tauri/src/codex_stream/session.rs` (`Params, State, End, run`) -> `rust-core/src/task_scheduler.rs`
- `src-tauri/tests/mcp_stdio.rs` (`WAIT, KillOnDrop, drop`) -> `rust-core/src/mcp_server.rs`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Madurez:** 17 estrellas, 6 issues, creado el 2026-06-22. Proyecto con uso real y con
  modelo local (que es un plus para la privacidad).
- **Riesgo de recursos:** los modelos de Parakeet y el pipeline de diarizado son pesados para un
  daemon de movil; la idea de las constantes con nombre es transferible, el pipeline no.
- **Limites del analisis:** se leieron el README (primeros 1400 caracteres de 30835) y la
  superficie publica de 22 ficheros Rust de 864. No se leyeron las implementaciones. El
  comportamiento exacto es NO VERIFICADO.
