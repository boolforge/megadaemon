# Moodsterapp/orbit

- URL: https://github.com/Moodsterapp/orbit
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-01
- Size: 88 files

Asistente privado que corre en tu propio ordenador. Una barra de cristal se abre sobre lo que estas haciendo, preguntas y responde un modelo que corre en tu Mac. Tras la descarga del modelo, nada tiene que salir del equipo.

## Que es

Orbit es un asistente local con atajo global: escribe en lenguaje natural y el modelo de tu Mac responde. Puede escribir en otras aplicaciones (usa el texto que habia seleccionado, inserta en el cursor), buscar en la web y leer paginas, tener su propio navegador (una ventana de Chrome aparte donde abre, hace clic y escribe), leer y modificar ficheros dentro de carpetas que tu enlaces, manejar el Mac como una persona (Accessibility, AppleScript y capturas con el extra de vision) y hablar (reconocimiento local con whisper.cpp y lectura en voz alta con las voces del sistema). Ademas tiene objetivos: trabajos largos que resuelve paso a paso, con plan y comprobaciones antes de decir que ha terminado.

## Stack

- Tauri 2 en src-tauri/ (45 ficheros) con tauri-plugin-global-shortcut y tauri-plugin-dialog.
- Motor de inferencia: llama.cpp embebido, con los modelos de Hugging Face; antes de descargar, Orbit comprueba que caben en la memoria y el disco disponibles.
- Voz: whisper-rs para el reconocimiento local y cpal para la salida de audio; objc2-app-kit, objc2-foundation, objc2-core-graphics y objc2-metal para la integracion con el sistema; security-framework para el llavero; arboard para el portapapeles; ring y sha2 para criptografia; png para capturas; glob para el alcance de carpetas; reqwest y tokio para red.
- evals/ con 27 ficheros: un banco de tareas reales y humanas con sus comprobaciones, y un runner en JavaScript que lanza la app y verifica resultados linea a linea.
- MIT. El .dmg va firmado con Developer ID y notarizado por Apple.

## Arquitectura

El nucleo es un daemon local con una interfaz de barra flotante que se abre con una combinacion global. El estado del modelo, los folders enlazados y el registro de acciones viven en el directorio de la app.

La **politica de seguridad** es la parte mas importante y esta escrita con precision: Orbit **siempre pregunta primero, mostrando la accion exacta**, antes de cualquier cosa que envie, sublime, compre, publique o borre, y antes de cada comando que fuera a ejecutar. El modo automatico (opt-in) se salta las preguntas para el trabajo ordinario, pero **nunca antes de enviar, comprar o publicar**. Un registro de acciones anota lo que hizo.

El sistema de **objetivos** es el otro bloque interesante: trabajos largos con un plan explicito y comprobaciones antes de declarar el trabajo terminado.

Las **evaluaciones** son un banco de pruebas real: cada tarea define un setup, la pregunta tal como la escribiria el usuario, la comprobacion, la limpieza y un timeout; algunas tareas las evalua una persona. El runner responde Allow a las preguntas de Orbit salvo a las que borrarian, enviarian, publicarian o comprarian, que se rechazan (las tareas nunca las necesitan), y emite una linea de resultado por tarea.

## Las tres mejores ideas

1. **Dos niveles de aprobacion, con una clase que el modo automatico nunca salta.** La idea: las acciones se clasifican en irreversibles (enviar, enviar correo, publicar, comprar, borrar) y ordinarias; el modo automatico solo puede saltarse la confirmacion de las ordinarias, y las irreversibles siempre preguntan, aunque el modo automatico este activo. Por que es buena: un unico interruptor de automatico es un interruptor peligroso; separar por clase de consecuencia es lo que hace que el modo automatico sea aceptable. Es directamente transferable a `rust-core/src/tool_policy.rs` y a `protocol_acp/permisos.rs`: el gate de MegaDaemon deberia poder decir que clase de accion es. Donde esta: la logica de confirmacion previa y el registro de acciones, y la regla de que el modo automatico no cubre la clase irreversible.

2. **El banco de evaluaciones incluye la Negative Case en el protocolo.** La idea: el runner de tareas responde Allow a las preguntas ordinarias y **rechaza** las de la clase irreversible, y el banco de tareas esta escrito para que nunca necesite esas acciones; ademas, el runner comprueba que el refusal es el comportamiento correcto. Por que es buena: verifica no solo que el agente hace bien lo que debe, sino que **no hace lo que no debe**; es la unica forma de que un gate de permisos se valide a nivel de comportamiento y no de codigo. Es el patron que le falta a la campana de pruebas del instalador de MegaDaemon (los 119 escenarios), que comprobarian precisamente ese refusal. Donde esta: evals/runner.js (la politica de respuestas a las preguntas y la rechazo de la clase irreversible) y evals/human_tasks.py (el formato de tarea con su comprobacion y su cleanup).

3. **Comprobar que el modelo cabe antes de descargarlo.** La idea: antes de bajar un modelo de Hugging Face, Orbit comprueba que la memoria y el disco disponibles lo permiten. Por que es buena: convierte una degradacion de rendimiento en un mensaje de error al inicio, en vez de un fallo a mitad de una conversacion. Es el mismo principio que el **suelo de inactividad** de AI-Proxy (que ya aparece en otro dosier de esta tanda) aplicado al otro extremo: presupuesto de recursos antes de empezar. Donde esta: la comprobacion de recursos del gestor de modelos, antes de la descarga.

## Qué podría tomar MegaDaemon

- La **clasificacion de acciones por consecuencia** es la idea mas directamente aplicable a `rust-core/src/tool_policy.rs`: las herramientas del daemon (adb, shell, escritura de ficheros, install de APK, push) deberian declararse en clases de consecuencia, y el gate de permisos deberia permitir un modo automatico solo para la clase ordinaria. Con `protocol_acp/permisos.rs` como sitio de la politica y `rust-core/src/gates.rs` como verificador.
- El **banco de tareas con verificacion negativa** encaja con el banco de 119 escenarios del instalador: la idea de que cada escenario compruebe tambien que el daemon **rechaza** la accion prohibida. Es una ampliacion pequena con un rendimiento alto de deteccion de fallos.
- El **registro de acciones** encaja con `rust-core/src/recordings.rs` y con el paquete de auditoria de ergon: cada accion ejecutada, con su resultado, guardada de forma consultable.

- **Puerto directo:** `src-tauri/src/permits.rs` (`asks`) -> `rust-core/src/clase_consecuencia.rs`.
- **Puerto directo:** `evals/runner.js` (`DENY`) -> `rust-core/src/diagnostico.rs`.
- **Puerto directo:** `src-tauri/src/fit.rs` (`estimate`) -> `rust-core/src/model_options.rs`.
- **Puerto materializado (2026-12-04)**: la pieza vive en `rust-core/src/clase_consecuencia.rs`, con 7 tests propios, en el commit 6ed8c0b. Va en un modulo propio y no en `tool_policy.rs` porque ese modulo lo comparten varias piezas y no se edita a lo bruto.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Producto de escritorio macOS**: la UI, Accessibility, AppleScript y el llavero no son portables. Lo transferible son los tres patrones (clase de consecuencia, banco con negativa, comprobacion de recursos), no el producto.
- **El sandbox citado es el de macOS**: Orbit delega en el aislamiento del sistema, que en un daemon Android no existe. En MegaDaemon, que ya tiene `script_sandbox.rs` y `sandbox_linux.rs`, la traduccion de ese sandbox a un modelo de permisos por herramienta es trabajo real, no un cambio de fichero.
- **Navegador propio y escritura en otras aplicaciones**: es un producto con permisos amplios sobre el sistema del usuario. La mitigacion (preguntar siempre, registro de acciones) es correcta pero depende de que el usuario lea las preguntas; un daemon que opera en segundo plano necesita un modelo mas estricto, no mas laxo.
- **Madurez**: 0 estrellas, 88 ficheros, push de hace dias. Hay un banco de evals real, que es la mejor senal de este lote para un producto tan temprano.
