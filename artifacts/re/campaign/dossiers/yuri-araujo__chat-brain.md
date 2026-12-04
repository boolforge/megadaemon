# yuri-araujo/chat-brain

- URL: https://github.com/yuri-araujo/chat-brain
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-11-29
- Size: 75 files

Mapa semantico 3D e interactivo de tu historial de ChatGPT, construido en Rust nativo como explorador de escritorio y como fondo de pantalla vivo en Windows.

## Que es

Chat Brain incrusta tus conversaciones de ChatGPT localmente en tu maquina, conecta hilos relacionados semanticamente, los agrupa por temas y los renderiza como una constelacion 3D acelerada por GPU. Cada nodo es una conversacion y cada filamento une chats relacionados por similitud del coseno, filtrable en tiempo real. Se puede ejecutar como ventana de escritorio o detras de los iconos del escritorio como fondo de pantalla vivo, con icono en la bandeja y atajo global.

## Stack

- Rust con wgpu y egui (egui-wgpu, egui-winit) para el render, winit para la ventana, glam para matematicas, ort para ejecutar el modelo de embeddings ONNX cuantizado en local, tokenizers para trocear por tokens, rayon para el paralelismo, rusqlite para la base y el indice de texto completo, blake3 para las identidades y la API de Windows para el modo fondo de pantalla.
- src/ con 30 ficheros: app.rs (ventana, bucle de eventos y pegamento por fotograma), database.rs, graph.rs, importer.rs, renderer.rs, settings.rs, sync.rs, telemetry.rs, ui.rs y wallpaper.rs.
- extension/ (12 ficheros) es una WebExtension que captura de forma pasiva las conversaciones nuevas o editadas de chatgpt.com hacia el mapa local por la direccion de loopback.
- assets/ con 17 ficheros (modelo de embeddings incluido), scripts/ y docs/.
- MIT.

## Arquitectura

El pipeline semantico es local de principio a fin: trocea los chats largos en segmentos conscientes de tokens, genera vectores de 384 dimensiones en local con el modelo multilingue cuantizado, enlaza los vecinos mas cercanos y precalcula disposiciones 3D (con ForceAtlas2, LinLog de red neuronal o PCA sobre los embeddings). El indice de texto completo lo da SQLite FTS5.

**src/app.rs** contiene el pegamento por fotograma entre la entrada, egui, las importaciones en segundo plano, la animacion del fondo de pantalla sensible a la energia y el renderizador 3D, con constantes de sensacion (umbral de arrastre en pixeles, limites de zoom como fraccion de la distancia que encaja el mapa completo, radianes de giro por pixel, y constantes de tiempo para la inercia, el suavizado de zoom y los cambios de paleta).

**src/wallpaper.rs** es la pieza mas interesante para un daemon: el fondo de pantalla vivo **se suspende por completo durante los juegos a pantalla completa o sin bordes**, destruyendo la ventana del fondo y liberando todo el dispositivo grafico DX12, aparcando la telemetria y aplazando la sincronizacion en segundo plano; ademas pausa las animaciones cuando el equipo esta en bateria.

La **extension** (background.js, content.js, page_hook.js, popup.js) captura las conversaciones enganchandose a las peticiones de la pagina: distingue las de obtencion de conversacion, las de creacion y las de generacion de titulo por patron de URL, y aplica esperas de asentamiento distintas segun el caso. El popup declara los origenes que necesita pedir permisos y muestra el estado de salud del proceso local.

## Las tres mejores ideas

1. **Suspender por completo y liberar el dispositivo grafico cuando otro proceso toma el control.** La idea: cuando una aplicacion entra en pantalla completa, el fondo de pantalla no se limita a pausarse: destruye su ventana, libera el contexto de GPU entero, aparca la telemetria y aplaza la sincronizacion, de modo que no queda ningun recurso retenido. Por que es buena: es la respuesta correcta a un problema real (un fondo de pantalla 3D consumiendo GPU mientras se juega), y el criterio es liberar, no pausar. Es el patron que un daemon movil necesita: cuando la pantalla se apaga o entra en economia de bateria, el daemon deberia soltar los recursos pesados, no solo dejar de pintar. En MegaDaemon, rust-core/src/power_policy.rs y battery_saver.rs son los sitios naturales, y telemetria.rs el que debe aparcar su actividad. Donde esta: src/wallpaper.rs y su coordinacion con src/app.rs y src/telemetry.rs.

2. **Capturar los datos propios enganchandose al trafico de la pagina, con esperas de asentamiento por tipo de evento.** La idea: en lugar de raspar el DOM (fragil y lento), la extension se engancha a las peticiones de la propia aplicacion web y distingue por patron que evento es (obtencion de conversacion, creacion, generacion de titulo), esperando un tiempo de asentamiento distinto segun el caso para no capturar datos a medio formar. Por que es buena: es una tecnica de intercepcion estable que sobrevive a los cambios de maquetacion, y la distincion por evento evita el ruido. Es la misma familia que la intercepcion de rust-core/src/antigravity_intercept.rs y sqlite_mitm.rs en MegaDaemon, con una leccion adicional: distinguir por patron de URL y fijar esperas por tipo. Donde esta: extension/page_hook.js (los patrones de URL y las esperas de asentamiento) y extension/content.js.

3. **Cola de captura acotada, con enfriamiento y alarma de vaciado, e identidad por hash del contenido.** La idea: el lado de la extension usa una cola con maximo de elementos y maximo de firmas, un enfriamiento para no reintentar en bucle lo reciente y una alarma periodica de vaciado; ademas el nucleo Rust usa blake3 para identificar los recursos. Por que es buena: acota de forma explicita el peor caso de una extension que captura en segundo plano (memoria, red y duplicados), que es donde estos productos suelen fallar. Para un daemon, el equivalente es acotar la cola de tareas y de capturas, que en MegaDaemon son job_queue.rs y recordings.rs. Donde esta: extension/background.js (los limites de cola y firmas, el enfriamiento y la alarma) y src/sync.rs.

## Qué podría tomar MegaDaemon

- La **liberacion completa de recursos bajo presion** es la idea con mejor encaje: MegaDaemon tiene rust-core/src/power_policy.rs, battery_saver.rs y energy_automation.rs; el criterio de destruir y reponer (en vez de pausar) evita el fallo clasico del daemon que se queda con un contexto pesado abierto mientras la pantalla esta apagada.
- La **cola de captura acotada con enfriamiento** encaja con rust-core/src/job_queue.rs y cola_mensajes.rs: los limites explicitos (elementos, firmas, enfriamiento) son un patron de robustez que el daemon deberia aplicar a cualquier captura o tarea de segundo plano.
- El **hash de identidad del contenido** (blake3) es el patron de rust-core/src/state_dir.rs y de las caches del motor de auto-mejora: un recurso se identifica por su contenido, no por su nombre, de modo que la cache se invalida cuando el contenido cambia.

- **Puerto directo:** `src/renderer/gpu.rs` (`Gpu`) -> `rust-core/src/power_policy.rs`.
- **Puerto directo:** `extension/page_hook.js` (`CONV_GET_RE`) -> `rust-core/src/antigravity_intercept.rs`.
- **Puerto directo:** `extension/background.js` (`MAX_QUEUE_ITEMS`) -> `rust-core/src/cola_mensajes.rs`.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Producto de escritorio con GPU y fondo de pantalla**: no es portable a Android ni al daemon. Lo transferible son los tres patrones (liberacion de recursos, intercepcion por patron con esperas por evento, cola acotada).
- **Extension que captura el trafico de la propia web de ChatGPT**: misma zona gris que el resto de la tanda; ademas captura contenido privado del usuario (todas sus conversaciones) y lo guarda en local. El diseno local y sin telemetria es una mitigacion real, pero el alcance de los datos es enorme.
- **Coste computacional en la importacion**: los embeddings locales con ONNX son la parte pesada; en un movil eso es inviable en caliente, y por eso el propio producto solo los calcula durante importaciones o sincronizaciones. La leccion para MegaDaemon es que el trabajo pesado debe ser por lotes y con presupuesto de bateria.
- **Madurez**: 1 estrella, 75 ficheros, muchas variantes visuales. Producto muy personal y con mucho detalle de interfaz; el valor esta en los patrones, no en el producto.
