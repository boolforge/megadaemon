# robin421/CodexUsageBar

- URL: https://github.com/robin421/CodexUsageBar
- License: unknown (sin fichero LICENSE en el arbol) | Language: Rust | Stars: 1 | Last push: 2026-12-02
- Size: 97 files

## Que es

Una app de bandeja (menu bar) para ver en un vistazo **cuanta cuota le queda a cada herramienta de IA de programacion de la maquina y cuando se resetea**. Soporta macOS, Windows y Linux. Descubre automaticamente los logins ya hechos en el CLIPara no reautorizar nada: Codex (ChatGPT), Claude Code, Antigravity (Gemini), GitHub Copilot, OpenCode, Cursor, JetBrains, Codebuff, y un conjunto de proveedores por clave de API (OpenRouter, DeepSeek, Kimi, GLM, MiniMax...). El nucleo es una libreria Rust pura (quota-core) con un CLI propio, y la app Tauri con Svelte.

## Stack

- **Rust** (35 .rs) con crates/quota-core/ (puro, sin UI, testeable) y src-tauri/ (bandeja, ventana, refresco, notificaciones, ajustes).
- **Proveedores**: crates/quota-core/src/providers/ con 17 modulos (agy, bailian, claude, codebuff, codex, commandcode, copilot, cursor, grok, jetbrains, keyed, kiro, opencode, qianfan, qoder, volcengine, workbuddy).
- **Frontend**: Svelte (12 .svelte) + TypeScript, con estilos en src/styles/ y tokens de diseno en tokens.css.
- **CLI propio**: crates/quota-core/src/bin/usagebar.rs con salida legible o --json.
- **Iconos generados en Rust**: crates/quota-core/src/icon.rs (dibuja el icono de bandeja) + alerts.rs.
- **Mazos de mock en el navegador**: src/lib/mock.ts con escenarios (rich, calm, critical, empty, loading, failed), lo que permite trabajar la UI sin datos.

## Arquitectura

- crates/quota-core/          la libreria pura, sin dependencia de la UI
-   providers/               un modulo por servicio: lee el login local y consulta
-                            la API oficial de cuota
-   alerts.rs                la deduplicacion de avisos por ciclo de reset
-   cache.rs                 la cache con el ultimo valor conocido
-   icon.rs                  el dibujo del icono de bandeja
-   model.rs, format.rs, ctx.rs, error.rs, util.rs
-   bin/usagebar.rs          el CLI (humano o --json)
- src-tauri/                 bandeja (tray.rs), ventana de panel, refresco temporizado,
-                            notificaciones, ajustes (settings.rs), estado (state.rs)
- src/ (Svelte)              Panel.svelte, Gauge.svelte, Meter.svelte, Timeline.svelte,
-                            Settings.svelte, ProviderSection.svelte, Hero.svelte, Icon.svelte
- src/lib/mock.ts            escenarios de mock para la UI

## Las tres mejores ideas

### 1. Conservar el ULTIMO valor conocido cuando la lectura falla, y marcarlo como viejo

**La idea.** "Si la red se cae o las credenciales expiran, el panel sigue mostrando la cuota restante del ultimo registro, el tiempo de reset y la hora de la ultima actualizacion correcta. Tras el proximo refresco correcto se actualiza automaticamente." La cache (cache.rs) guarda ese ultimo estado con su marca de tiempo.

**Por que es buena.** Es exactamente la regla de "un motor caido es un estado, no una respuesta" que MegaDaemon ya tiene en agent_motor.rs, aplicada a la UI de cuota: **mostrar un cero cuando no sabes es mentir**. El panel muestra "no lo sé, esto es lo ultimo que se supia, y es de hace 3 horas".

**Donde esta.**
- crates/quota-core/src/cache.rs
- crates/quota-core/src/error.rs (la distincion entre "no hay dato" y "no se pudo leer")
- La seccion de privacidad del README (la garantia de conservar el ultimo valor)

### 2. La deduplicacion de avisos por ciclo de reset, con el MISMO umbral en la barra y en la notificacion

**La idea.** Dos umbrales configurables (por defecto 30% y 10%) que colorean la barra de progreso, y **la notificacion del sistema usa los mismos umbrales**; dentro del mismo ciclo de reset **solo se avisa una vez**. El aviso de error de refresco se marca con un punto rojo en el icono de bandeja.

**Por que es buena.** Es una politica de ruido bien resuelta: el umbral es uno solo (no dos valores distintos en dos sitios, que es el bug clasico), y la deduplicacion por ciclo evita el martilleo en cada refresco. Es un patron pequeno y muy aplicable a cualquier sistema de avisos.

**Donde esta.**
- crates/quota-core/src/alerts.rs (la deduplicacion)
- crates/quota-core/src/icon.rs (el punto rojo de error y el color por umbral)
- src/components/Meter.svelte y src/components/Gauge.svelte (los umbrales en la barra)

### 3. El icono de bandeja ES el dato: el anillo es la cuota minima global, y el color su estado

**La idea.** "La longitud del anillo de la bandeja es igual a la cuota restante minima global, y el color cambia con ella (verde / ambar / rojo), con un punto rojo en la esquina si falla el refresco." En macOS, en modo normal, se usa una plantilla de icono para que se funda con la barra de menus.

**Por que es buena.** No hace falta abrir la aplicacion para saber si hay un problema. Y la eleccion de "la MINIMA global" (no la media, no la de un servicio) es la correcta: lo que importa es si algun servicio esta a punto de agotarse. El mismo patron (un indicador resumido que se pueda leer de un vistazo) aplica al estado del daemon en la Web UI de MegaDaemon.

**Donde esta.**
- crates/quota-core/src/icon.rs (la forma del anillo y los colores)
- src-tauri/src/tray.rs (la bandeja y el icono dinamico)
- src/components/Icon.svelte y src/lib/brand_icons.ts

## Qué podría tomar MegaDaemon

**Punto de integración principal: rust-core/src/quota_guard.rs + rust-core/src/telemetria.rs + rust-core/src/cockpit_server.rs.**

1. **Conservar el ultimo valor conocido con su marca de tiempo.** quota_guard.rs ya mide el uso real y parsea los errores de cuota. La idea de CodexUsageBar es la regla de presentacion: **cuando no se puede leer la cuota, el estado conserva el ultimo valor conocido CON su hora, y la UI lo dice**. Es la diferencia entre "0 disponibles" (falso) y "hace 20 minutos quedaban 12%; ahora no se que". Con el estilo *MEASURED* de MegaDaemon, el estado correcto seria { valor, observado_en, fresco: bool }.
2. **Un solo umbral para la barra y para el aviso, con deduplicacion por ciclo.** quota_guard.rs ya tiene umbrales de aviso configurables y ya viaja el estado de cuota dentro de la respuesta del chat. Adoptar la regla de CodexUsageBar: **el aviso del sistema y el color de la barra usan el mismo umbral**, y **dentro de un mismo ciclo de reset solo se avisa una vez**. Es un detalle de calidad de vida que evita el efecto "el daemon me avisa cada 30 segundos".
3. **El indicador resumido que se lee de un vistazo.** La idea del anillo (la cuota minima global) es aplicable al cockpit web de MegaDaemon: un indicador que muestre **el estado real del sistema en una sola glance** (por ejemplo, el estado del motor local, el de la cuota mas ajustada, y el de la conexion con el movil) sin obligar a abrir paneles. Y el punto rojo de "la lectura fallo" es el equivalente del "motor caido" de agent_motor.rs.

**Extra reutilizable:** los lectores de cuota por proveedor (17 modulos, todos leyendo el login local y consultando la API oficial) son una tabla de referencia muy util para el proveedor que MegaDaemon tiene: **Antigravity**, que ya aparece con su modulo agy.rs. Y el patron de "credenciales solo de lectura" (el README lo garantiza: no reescribe auth.json ni .credentials.json) es el minimo razonable que cualquier herramienta que toque credenciales de otro producto debe respetar.

Mecanica del puerto: sin cesion de derechos no se copia el fichero upstream; se **reimplementa** la idea en el modulo destino (200-400 lineas por idea) leyendo el upstream como especificacion y el README como documentacion de la idea.
**Puerto directo:**

- `crates/quota-core/src/providers/agy.rs` (`agy`) -> `rust-core/src/antigravity_endpoint.rs` (reimplementar: no hay permiso de copiar).
- `crates/quota-core/src/cache.rs` (`cache`) -> `rust-core/src/quota_guard.rs` (reimplementar: no hay permiso de copiar).
- `crates/quota-core/src/alerts.rs` (`alerts`) -> `rust-core/src/quota_guard.rs` (reimplementar: no hay permiso de copiar).
- `crates/quota-core/src/icon.rs` (`icon`) -> `rust-core/src/cockpit_server.rs` (reimplementar: no hay permiso de copiar).

## Riesgos

- **No hay cesion de derechos**: el repo no tiene fichero LICENSE en la raiz, asi que **no hay permiso de copiar**. El puerto practico es **reimplementar** la idea (200-400 lineas por idea) en el modulo destino, tomando el upstream como especificacion.
- **1 star, sin topics, muy reciente**: el producto se ve acabado (tiene scenarios de mock, CLI, internacionalizacion en 4 idiomas, releases multiplataforma), pero sin validacion externa.
- **El formato de los ficheros de credenciales de terceros es fragil**: leer el login local de Claude Code, Codex o Antigravity significa depender de un formato que no es publico. Cuando esos clientes cambien el formato, los lectores se rompen. Para MegaDaemon, que ya tiene su propio extractor (antigravity_env.rs, antigravity_sessions.rs), esto es un riesgo conocido y asumido.
- **Multi-plataforma con trampas**: la bandeja en Linux requiere AppIndicator y una extension de GNOME; en macOS requiere plantilla de icono. Multiplicar el trabajo de la UI para un panel de cuota.
- **La app vive en el escritorio, no en el movil**: el valor para MegaDaemon esta en el patron (ultimo valor conocido, umbral unico, indicador resumido), no en la app.