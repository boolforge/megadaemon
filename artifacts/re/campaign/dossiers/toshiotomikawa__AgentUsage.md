# toshiotomikawa/AgentUsage

- URL: https://github.com/toshiotomikawa/AgentUsage
- License: MIT | Language: Rust (egui) | Stars: 0 | Last push: 2026-12-03
- Size: 48 files (árbol HEAD; 24 en src/, 7 en assets/, 6 en docs/)

## Que es
Panel de escritorio que muestra, en una sola pantalla, la cuota restante de Antigravity, Claude, Codex, Grok Build y OpenCode Go, con varias cuentas de Claude en paralelo.
Lee los logins locales y los envia solo a su proveedor, por HTTPS; en el caso de Claude usa el programa oficial claude y **nunca lee su credencial de sesión**.
Muestra barras de porcentaje restante y tiempo hasta el reinicio, con una animación de tic uniforme.
Va dirigido a quién tiene varias cuentas y proveedores de IA con cuotas de 5 horas y semanales, y quiere saber de un vistazo cual le queda.

## Stack
- **Rust con egui/eframe**, ventana propia con chrome dibujado a mano (src/chrome.rs) en vez del marco nativo.
- Iconos generados en compilación: build.rs produce la mascara del logo y el .ico, dibujando cada tamano con su propio supersampling en vez de reducir uno grande, para evitar bordes oscuros.
- Ficheros de sesión de los proveedores leidos en local: ~/.codex/auth.json, %APPDATA%/Cursor/auth.json, ~/.local/share/opencode y las carpetas ~/.claude y ~/.claude-*.
- Config opcional en TOML: carpetas extra de Claude, desactivar Antigravity, refresco (minimo 15 s) y un puerto para un snapshot de solo lectura en 127.0.0.1.
- i18n de dos idiomas (src/i18n.rs), con traducción de los textos que producen los propios proveedores.

## Arquitectura
- **Lectura por proveedor segun una tabla explícita**: Antigravity usa la sesión de agy y consulta "agy -p /usage"; Claude usa "claude -p /usage" y su login nunca se lee; Codex lee ~/.codex/auth.json y consulta el backend de ChatGPT; Grok Build lee el auth de Cursor y consulta api2.cursor.sh; OpenCode Go consulta opencode.ai.
- **Ejecución invisible** (src/hidden.rs): en Windows, CREATE_NO_WINDOW solo oculta el programa y la consola puede parpadear; el código lo evita ejecutando el programa dentro de una pseudoconsola sin ventana, con un job object que ata la vida de los ayudantes a la llamada (no queda ninguno colgado y la tuberia de salida siempre cierra), con límite de bytes leidos y tiempo de espera.
- **Cache compartida entre instancias** (src/cache.rs): guarda la ultima buena lectura de las fuentes lentas en el directorio de datos local; todas las copias de la app (la ventana y la de fondo) la leen, de modo que la tarjeta aparece al instante y una lectura hecha por una copia no obliga a las otras a preguntar al proveedor. Un fichero de lease hace que solo una copia lea una fuente a la vez. Solo se guardan porcentajes, horas de reinicio, etiquetas y el nombre de la cuenta.
- **Arranque automático honesto** (src/autostart.rs): la opcion aparece como activada solo cuando Windows va a arrancar de verdad ese ejecutable: el valor del registro apunta a ese exe (no a una copia movida) y el Administrador de tareas no lo ha deshabilitado.
- **Modo demo** (src/demo.rs) con lecturas ficticias y fecha de obtencion nula, para que una demo abierta nunca caduque.
- **Animaciones** (src/anim.rs) como un almacen de tweens con easing, indexado por identificador de cadena.

## Las tres mejores ideas
1. **Estado observado, no estado intentions: "activado" significa que el sistema va a hacerlo.** El módulo de arranque automático comprueba la clave del registro, verifica que apunta a este ejecutable concreto y consulta StartupApproved del Explorador para saber si el Administrador de tareas lo desactivo; solo entonces lo muestra como activado. *Por que es buena:* en cualquier ajuste de sistema, el ajuste mostrado y el comportamiento real divergen (copias renombradas, tareas deshabilitadas, políticas de grupo); un indicador que miente sobre lo que va a pasar es peor que no tener indicador. *Donde esta:* src/autostart.rs (enabled_as, la comprobación del valor y de StartupApproved).
2. **Cache de lecturas con lease entre instancias, y una copia que no caduca nunca.** La cache guarda la ultima buena lectura y la comparten todas las copias de la app; un lease garantiza que solo una copia interrogue al proveedor cada vez; además la lectura guardada se descarta si es demasiado vieja o si una ventana de cuota ya se ha reiniciado, porque "older readings are not worth showing, even for a few seconds". *Por que es buena:* resuelve a la vez el arranque lento, el martilleo contra la API del proveedor y el dato caducado, que es el fallo clasico de los paneles de cuota. *Donde esta:* src/cache.rs (remember, el lease, la comprobación de ventana reiniciada).
3. **Ejecución de herramientas de consola sin destello y sin procesos huerfanos.** En vez de CREATE_NO_WINDOW, el helper corre dentro de una pseudoconsola sin ventana y con un job object que ata su vida a la llamada; la lectura de la tuberia tiene tope de bytes (MAX_OUTPUT + 1) y tiempo de espera, y se marca abortada en cuanto aparece un marcador. *Por que es buena:* los CLIs de los proveedores (agy, claude) se ejecutan desde una app grafica; sin este patrón, cada lectura deja un proceso zombi o un parpadeo de consola en el escritorio del usuario. *Donde esta:* src/hidden.rs (la pseudoconsola, el job object, el límite de salida y el abort).

Extra: el **modo demo con fecha de obtencion nula** (para que la UI no marque la demo como caducada) es un detalle de calidad de producto que evita el "bug" más habitual de las demos.

## Qué podría tomar MegaDaemon
- **rust-core/src/quota_guard.rs + rust-core/src/model_options.rs**: la idea de la **lectura de cuota por el propio CLI del proveedor, sin tocar su credencial**, es exactamente lo que ya hace MegaDaemon con Antigravity. Concreto: en quota_guard.rs, cada proveedor expone una vía de lectura propia (session de agy, clave de Codex) y el guard nunca lee ni copia el token: pide el dato al binario que ya lo tiene. Ganancia: menos superficie de manejo de secretos y menos riesgo de filtrar tokens al operar el quota guard.
- **rust-core/src/quota_guard.rs + rust-core/src/provider_retry.rs**: la idea de la **cache de lecturas con lease entre procesos** es aplicable a MegaDaemon, que puede tener varias instancias (daemon, CLI, Web UI) preguntando la misma cuota. Concreto: un lease por fuente en quota_guard.rs, más una cache local de la ultima lectura con marca de tiempo y con la comprobación de ventana reiniciada.
- **rust-core/src/persistent_shell.rs + rust-core/src/procs.rs**: la idea de la **ejecución de un proceso de consola sin ventana y con vida atada a la llamada** (job object o equivalente) es una mejora real para MegaDaemon, que lanza CLIs como agy, claude o codex desde un daemon. Concreto: un envoltorio en persistent_shell.rs que cree el proceso en su propio grupo de trabalho y lo muera al terminar, con límite de salida y timeout.
- **rust-core/src/config_efectiva.rs**: la idea del **valor minimo y maximo por parámetro** (refresh_secs con minimo 15) es un detalle barato: todo parámetro de refresco de MegaDaemon debería tener suelo para no martillear al proveedor.
- **rust-core/src/i18n.rs**: el patrón de **traducir también los textos que produce el proveedor** (la tabla de src/i18n.rs traduce "claude chamou o modelo - leitura parada") es lo que hace que un panel de cuota sea utilizable en un solo idioma.

**Puerto directo:**

- `src/autostart.rs` (`enabled_as`) -> `rust-core/src/quota_guard.rs`.
- `src/cache.rs` (`Lease`) -> `rust-core/src/acp_sesion_store.rs`.
- `src/hidden.rs` (`run`) -> `rust-core/src/persistent_shell.rs`.

## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Solo Windows en la práctica**: el arranque automático, el registro y la pseudoconsola son específicos de Windows; la idea del lease y de la cache si es portable.
- **Lee credenciales de proveedores**: Codex, Grok Build y OpenCode Go se leen de ficheros de auth locales. En MegaDaemon esto cae bajo credenciales.rs y service_identity.rs: la idea a tomar es "leer el dato del binario, no el token", no "leer el fichero de auth".
- **0 estrellas, push reciente, sin tests visibles**: el valor esta en los patrones (estado observado, lease, ejecución invisible), no en la implementación.
- **Dependencia de endpoints internos**: el backend de cuota de ChatGPT y api2.cursor.sh son endpoints internos de terceros; pueden cambiar sin aviso, igual que las rutas de los ficheros locales.
