# HTMLGuyLLC/NoActually

- URL: https://github.com/HTMLGuyLLC/NoActually
- License: MIT | Language: Rust (Tauri) + TypeScript | Stars: 7 | Last push: 2026-12-02
- Size: 247 files (árbol HEAD; 116 en app/, 68 en crates/, 20 en scripts/, 20 en .github/)

## Que es
Tarjeta de puntuacion para ti frente a tu IA: lee el historial de chat que ya esta en tu ordenador y responde a una pregunta grande construida a partir de dos pequenas: "podría una IA reemplazarte?" y, en cascada, "haces que adivine?" y "lo corriges?".
Se apoya en la idea de que **un prompt mejor significa menos errores que corregir**, y de que corregir de más deja de aportar (una vez corregido varias veces, se demuestra que revisas el trabajo, y cada corrección extra ya no suma).
Todo ocurre sin llamar a ninguna IA: el marcador es gratuito y las respuestas se derivan de reglas.
Va dirigido a quién quiere saber en que es buen prompt y que'$' significa ser el que manda en el trabajo con la IA.

## Stack
- **Rust** (crates/ con 68 ficheros) con la lógica en motores y fuentes, y el shell de escritorio en **Tauri 2** (app/ con 116).
- Frontend en TypeScript con vitest y cobertura v8.
- Lectura de los chats de Claude Code, Claude Cowork, Codex, ChatGPT y Claude.ai en local.
- Plugins para Claude Code y Codex que generan "report cards" (/grade:me y $grade-me) usando la propia IA del usuario.
- Firma y notarizacion de Apple en el Mac, actualizaciones firmadas y SHA256SUMS.txt en cada release.

## Arquitectura
- **Números, no chats**: los mensajes corrientes **solo se cuentan, nunca se almacenan**; para las correcciones el usuario elige texto completo, fragmento (por defecto) o solo la categoría, y el texto guardado caduca segun un temporizador que el usuario fija; los prompts, objetivos y lecciones guardan solo números, y el comprobador de prompts no guarda nada de lo que se escribe.
- **Redacción en el texto conservado**: se eliminan claves, correos, enlaces, rutas del home y números largos; el README admite que es basado en patrones y puede fallar, y por eso ofrece el modo "solo categoría".
- **Pregunta antes y olvido**: cada fuente esta apagada hasta que se **Autoriza**; se puede pausar, detener u **Olvidar** (borra lo que leyo, dejando solo las semanas de objetivo completadas y los trofeos, que son totales).
- **delete_all.rs**: el borrado completo tiene un **orden explícito** porque cada paso depende del anterior: primero lo que la app agrego a otras herramientas (mientras un fallo todavia se puede reportar y no se ha perdido nada), luego la base de datos, luego las carpetas, y por ultimo se sale. Y nada puede escribir después en la carpeta de datos: se detienen los hilos de seguimiento y de actualizacion (y se impide que una actualizacion empiece, porque un reinicio crearia una base nueva), se cierran de verdad las conexiones y se sustituyen por conexiones en memoria para que lo que quede escribiendo (la colocacion de la ventana al salir, un clic) no llegue a ningún fichero, las report cards rechazan trabajo nuevo y se mantiene el bloqueo para que una comprobación de arranque no se quede a medias, y el log se desactiva porque en Linux esta dentro de la carpeta de datos.
- **logging.rs**: lo que hace que el log sea compartible es que los panics se escriben con el **texto entre comillas recortado** y con la carpeta del home escrita como ~, porque el texto de un panic puede citar una ruta o una línea de chat.
- **commands.rs**: separacion de escritores y lectores: los comandos de escritura pasan por App::writer, que una pasada de sincronización retiene durante toda su duración, y se ejecutan fuera del hilo principal para que esperar nunca congele la ventana; los de solo lectura usan App::reader y vuelven al instante (una segunda conexión con SQLite en WAL para que la UI nunca espere a una sincronización).
- **Deduplicacion de errores** (commands.rs): se recuerdan los errores devueltos recientemente con una ventana de tiempo y un maximo de entradas, para que log_error no escriba dos veces el mismo error y para poder detectar si el informe de una ventana corresponde a un error ya registrado.
- **milestones.rs**: las lecturas masivas (primer arranque, una fuente recien autorizada, un recálculo de reglas) **solo mueven la línea base**, de modo que recuperar historico no dispara una avalancha de avisos viejos; y una semana de objetivo ya cumplida se sigue anunciando aunque la pasada fuera silenciosa.
- **CI**: una comprobación que abre una base de datos temporal, construye la app y sale con código 0, sin ventana y sin red.
- **Honestidad sobre la fiabilidad**: "your AI writes the report card, so a grade is a judgment call and can differ between runs, unlike your score"; y el tamano de la ventana afecta a la pregunta que se hace (con menos de 28 dias en Windows se piden menos correcciones, con más de 28 se piden las mismas tres), algo que el README explica en vez de esconderlo.
- **Reglas de contribucion sin mockups**: las report cards "graded by eye" cuando se instalan como plugin, sin historial ni cifras de coste.

## Las tres mejores ideas
1. **Contar sin guardar: los mensajes solo se cuentan, y lo que se guarda caduca.** El usuario elige el nivel de detalle de lo que se conserva (texto completo, fragmento o solo categoría), y el fragmento por defecto caduca con un temporizador que el usuario fija; los objetivos y las lecciones son solo números. *Por que es buena:* un producto que analiza tu actividad necesita guardar mucho, y el minima razonable es **contar en vez de transcribir**. La idea es directamente aplicable a la telemetria de MegaDaemon (telemetria.rs): la metricas agregadas se pueden guardar sin el contenido de las conversaciones. *Donde esta:* la política de fuentes en app/src-tauri/src/ y el ajuste de caducidad de lo conservado.
2. **El borrado total con un orden que hace que cada paso dependa del anterior y que nada pueda volver a escribir.** Primero lo que la app toco en otras herramientas (mientras un fallo se puede reportar y no se ha perdido nada), luego la base de datos, luego las carpetas, luego salir; y además se detienen los escritores (hilos, conexiones, report cards, log) para que nada escriba después. *Por que es buena:* el "borrar todo" que deja restos o que deja una app viva escribiendo en una carpeta vacia es un fallo de privacidad grave; el orden documentado y el cierre de los escritores lo evitan. *Donde esta:* app/src-tauri/src/delete_all.rs.
3. **El log listo para compartir: panics con el texto citado recortado y las rutas del home convertidas en ~.** *Por que es buena:* el log de un panic es el artefacto que se pega en un informe de fallo, y a veces contiene una ruta o un fragmento de conversacion. Redactar en el punto de escritura, y no al compartir, es lo correcto. *Donde esta:* app/src-tauri/src/logging.rs (strip_quoted y el reemplazo de la carpeta del home).

Extra: el **deduplicador de errores devueltos** (ventana de tiempo y maximo de entradas) evita el ruido en los logs y, a la vez, permite saber si lo que reporta una ventana es un error real o un eco.

## Qué podría tomar MegaDaemon
- **rust-core/src/telemetria.rs + rust-core/src/gasto_datos.rs**: la idea de **contar sin guardar** es la que más falta en la telemetria de MegaDaemon, que corre en la maquina del usuario. Concreto: en telemetria.rs, por defecto se guardan contadores y categorías, nunca el texto de las conversaciones, y lo que se conserve tiene caducidad configurable. Ganancia: la telemetria deja de ser un riesgo de privacidad y sigue siendo útil.
- **rust-core/src/crypto_scan.rs + rust-core/src/secretos.rs**: la idea de la **redacción en el punto de escritura** (claves, correos, enlaces, rutas del home y números largos) es aplicable a los logs de MegaDaemon (logs.rs) y a cualquier exportacion: redactar antes de escribir, no después.
- **rust-core/src/secretos.rs + rust-core/src/state_dir.rs + rust-core/src/store_manager.rs**: la idea del **borrado ordenado con cierre de escritores** es aplicable al "olvidar" o "borrar todo" de MegaDaemon: en store_manager.rs, un procedimiento que para los escritores (jobs, tareas, indexadores), cierra las conexiones, borra y sale, sin que nada pueda reescribir después.
- **rust-core/src/webui.rs + rust-core/src/cockpit_server.rs**: la idea de la **separacion de lectores y escritores con retencion de la pasada de sincronización y ejecución fuera del hilo principal** es un patrón de concurrencia aplicable a la Web UI de MegaDaemon (que tiene webui.rs y cockpit_server.rs): las escrituras se serializan y las lecturas no esperan.
- **rust-core/src/board.rs + rust-core/src/telemetria.rs**: la idea de los **avisos que no se disparan por lecturas masivas** (solo mueven la línea base) es aplicable a las notificaciones del board: recuperar historico no debe producir una avalancha de avisos viejos.

**Puerto directo:**

- `crates/sources/src/lib.rs` (`SourceTurn`) -> `rust-core/src/telemetria.rs`.
- `app/src-tauri/src/delete_all.rs` (`remove_own_folder`) -> `rust-core/src/crypto_scan.rs`.
- `app/src-tauri/src/logging.rs` (`strip_quoted`) -> `rust-core/src/secretos.rs`.

## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Lectura del historial de otros productos**: el proyecto depende de los formatos internos de Claude Code, Codex y ChatGPT; upstream puede cambiarlos y la aplicación se quedara sin datos.
- **Las reglas de puntuacion estan escritas para ingles**: el README lo dice y por eso los mensajes en otros idiomas no se puntuan de forma justa (que es, en el fondo, una limitacion de honestidad del producto).
- **El modelo de "en el fondo no, en realidad..."** es una cuenta atrasada de kilometres con el prompt: mide comportamiento del usuario, no calidad del modelo, y conviene no presentarlo como más de lo que es.
- **Solo ingles y conMarkets de plugins en desarrollo**: 7 estrellas y push reciente; el valor esta en los tres patrones (contar sin guardar, borrado ordenado, log redactado).
