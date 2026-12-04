# c4nng/ai-usage-widget

- URL: https://github.com/c4nng/ai-usage-widget
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-24
- Size: 66 files

Widget de escritorio para Windows que muestra cuanto de cada plan de IA has gastado y cuando se reinicia, sin robarte el foco de la ventana en la que trabajas.

## Que es

Un widget pixel monocromo que vive detras de las ventanas (o colgado del borde superior, o como nota en cualquier sitio). Muestra el consumo de Claude Pro/Max (sesion de 5 horas, limite semanal, limite semanal de Opus, cuentas atrasadas), los limites de Codex de ChatGPT (5 horas y semanales), y el gasto del mes de las APIs de Anthropic y OpenAI, con presupuesto opcional. Cada proveedor es una fila y se pueden anadir varias filas del mismo tipo (una API de trabajo y otra personal).

## Stack

- Tauri 2 con Rust en src-tauri/ (40 ficheros), del que **usage-core** (10) es un crate separado con la logica de proveedores, y src-tauri/src (7) el shell de la app.
- Frontend sin framework: solo el paquete de Tauri (src/ con 13 ficheros TypeScript), con api.ts, appearance.ts, format.ts, i18n.ts y pixel.ts (los glifos pixel art dibujados a mano).
- Dependencias Rust: reqwest, keyring (Gestor de credenciales de Windows), dirs, tokio, serde, base64, windows-sys, tauri-plugin-autostart, tauri-plugin-single-instance.
- Solo Windows 10 y 11, que ya incluyen WebView2. Sin Electron y sin framework de frontend.
- MIT.

## Arquitectura

El nucleo de proveedores vive aparte, en el crate usage-core, de modo que la logica de lectura de cuotas y de gasto es testeable sin Tauri y sin interfaz. El shell de la app se limita a la ventana, la bandeja, el autostart y la instancia unica.

La app lee las credenciales ya existentes de los CLIs: el login de Claude Code desde el fichero de credenciales en el perfil del usuario, y el login de Codex CLI. Si el login ya existe cuando el widget arranca por primera vez, los proveedores se anaden solos.

El comportamiento de red es deliberadamente conservador: refresca en segundo plano, **retrocede cuando un servicio dice que hay demasiadas peticiones**, y **deja de llamar a la red cuando un login caduca**, hasta que se vuelva a iniciar sesion. En cuanto a privacidad: las claves de API se guardan en el Gestor de credenciales de Windows, los tokens van solo al servicio que los emitio, y no hay telemetria.

Dos colocaciones: la gota, que cuelga del borde superior de la pantalla y muestra solo el numero mas urgente (al pasar el raton se abre el panel y al alejarse se cierra; al hacer clic queda fija y se puede arrastrar), y la nota, que se coloca en cualquier sitio del escritorio. Por defecto se queda en la capa de escritorio, por debajo de todas las ventanas, incluso despues de mostrar el escritorio; si se quiere siempre visible hay una opcion. **Hacer clic nunca toma el foco del teclado**.

## Las tres mejores ideas

1. **Una sola cifra: el numero mas proximo a agotarse, entre proveedores heterogeneos.** La idea: cada proveedor expone varias ventanas (5 horas, semanal, gasto del mes) y la fila principal muestra la que antes se agota; el resto se ve al hacer clic. Por que es buena: el objetivo real del usuario es saber cuando se va a quedar sin margen, no un panel de seis cifras; condensar a la cifra mas urgente convierte un widget en algo util sin ocupar pantalla. Es un patron transferible a la Web UI de MegaDaemon (`rust-core/src/webui.rs`) y a las alertas (`alerts.rs`). Donde esta: la composicion de la fila en el frontend (src/pixel.ts y src/format.ts) y la logica de seleccion en usage-core.

2. **El presupuesto de red se degrada solo y se detiene cuando no puede funcionar.** La idea: ante una respuesta de exceso de peticiones, el widget retrocede su frecuencia de refresco; ante un login caducado, deja de llamar a la red por completo hasta que haya un nuevo inicio de sesion. Por que es buena: es la politica correcta para un componente de escritorio que observa, y evita tanto el bucle de reintentos como el gasto de cuota por el propio observador. Es exactamente lo que un daemon como MegaDaemon deberia hacer con `rust-core/src/telemetria.rs` y con `quota_guard.rs`. Donde esta: el cliente de datos en usage-core y la logica de refresco en src-tauri/src.

3. **El nucleo de dominio separado del shell, con una UI que no usa framework.** La idea: usage-core no sabe nada de Tauri ni de la interfaz, y el frontend es TypeScript plano sin framework, con los glifos del widget dibujados a mano como arrays de caracteres. Por que es buena: el binario es pequeno, la UI no puede quedar bloqueada por el refresco de red, y la logica de proveedores se puede testear. Es la misma disciplina que la de MegaDaemon con los modulos de `rust-core/src/` (que no dependen de `webui.rs`) frente al frontend React de `webui.rs`. Donde esta: el crate src-tauri/usage-core/ y el layout de src/.

## Qué podría tomar MegaDaemon

- La **cifra unica mas urgente** es un patron de UI que encaja en la Web UI y en el widget del movil de MegaDaemon: en vez de mostrar todas las cuotas (que `rust-core/src/quota_guard.rs` ya sabe medir), mostrar la que antes se agota, con el detalle a un toque. Eso reduce el ruido de las notificaciones de `rust-core/src/alerts.rs`.
- El **retroceso ante exceso de peticiones y la parada ante login caducado** es directamente aplicable al cliente de telemetria y a las sondas de salud de MegaDaemon (`telemetria.rs`, `doctor.rs`): un daemon que vigila no debe gastar la cuota que vigila.
- La **separacion del core de dominio respecto de la UI** ya existe en MegaDaemon (los modulos de `rust-core/src/` no dependen de `webui.rs`); lo que aporta este repo es el criterio explicito de mantenerlo y el contrapunto de un cliente ligero sin framework para el widget.

- **Puerto directo:** `src-tauri/usage-core/src/claude.rs` (`window_percent`) -> `rust-core/src/quota_guard.rs`.
- **Puerto directo:** `src-tauri/usage-core/src/cost.rs` (`month_meter`) -> `rust-core/src/gasto_datos.rs`.
- **Puerto directo:** `src-tauri/usage-core/src/codex.rs` (`windows`) -> `rust-core/src/provider_catalog.rs`.

## Riesgos


- **Licencia MIT**: permiso de copia claro; puerto directo, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Solo Windows, y con sobra de plataforma**: el widget usa el Gestor de credenciales de Windows y WebView2. En el movil de MegaDaemon no hay equivalente, asi que las ideas de comportamiento de red son lo transferible, no el producto.
- **Lee credenciales de otros programas**: el widget lee el login de Claude Code y de Codex CLI del disco. Es una decision de producto razonable (el usuario ya esta autenticado) pero es un acceso a secretos de terceros: en MegaDaemon, `rust-core/src/secretos.rs` y `crypto_scan.rs` imponen reglas sobre esto, y leer credenciales ajenas tiene que quedar registrado y justificado.
- **Riesgo de desactualizacion de los limites**: las cuotas de las suscripciones cambian sin aviso y las APIs no exponen siempre el mismo dato. Un widget que miente es peor que no tener widget; el patron de mostrar la mas urgente exige que cada proveedor declare su fuente y su fecha.
- **Madurez**: 0 estrellas, 66 ficheros y ultimo push hace dias. Producto pequeno y con cobertura de proveedores incompleta.
