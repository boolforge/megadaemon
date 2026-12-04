# vezlin1/SwitchAI-Account-Manager

- URL: https://github.com/vezlin1/SwitchAI-Account-Manager
- License: MIT | Language: Rust (Tauri) + React/Tailwind | Stars: 14 | Last push: 2026-11-27
- Size: 160 files (árbol HEAD; 87 en ui/, 48 en src-tauri/, 8 en docs/)

## Que es
Gestor de cuentas de escritorio para **ChatGPT/Codex** y **Antigravity/Gemini**: añade tus cuentas una vez, mira los límites disponibles de cada una y cambia de cuenta sin copiar ficheros de autenticación a mano.
Funciona sobre las superficies reales de cada ecosistema: ChatGPT Desktop (Windows y macOS), Codex CLI (~/.codex/auth.json) y, por el lado de Google, Antigravity 2.0, su CLI (agy) y Antigravity IDE.
Incluye busqueda de la cuenta más sana con más cuota útil restante, refresco en segundo plano y permanencia en la bandeja del sistema.
Va dirigido a quién tiene varias cuentas de IA y quiere alternar sin pelearse con ficheros de credenciales.

## Stack
- **Rust** con Tauri en src-tauri/ (48 ficheros) y front **React + Tailwind** en ui/ (87), con Vite y división manual de chunks (vendor-react, vendor-dnd, vendor-tauri, vendor-icons).
- **Integración con el Credential Vault del sistema operativo** para Antigravity y las cuentas de Google.
- **Servidor de callback OAuth** local con un hilo por conexión, un candado de arranque y una bandera atomica de "ya arrancado".
- Compilación con el manifiesto de Common Controls v6 de Windows.
- Releases con sumas SHA-256 y firmadas cuando hay certificados de plataforma configurados.

## Arquitectura
- **Cambio de cuenta tocando el fichero de autenticación correcto y reiniciando lo que haga falta.** El flujo es: abrir la seccion de Codex o de Antigravity, **Add account** o **Sign in with Google**, completar el login normal en el navegador, seleccionar la cuenta y **Switch**; SwitchAI actualiza el login local del servicio seleccionado y, cuando hace falta, reinicia Codex o la app de Antigravity elegida para que la cuenta nueva surta efecto de inmediato.
- **Importar la sesión actual en vez de volver a añadir la cuenta**: "Already signed in to Antigravity? Use Import current session instead of adding the same Google account again."
- **Eleccion de que apps de Antigravity reciben el cambio**: se puede elegir de forma explícita cuales de las apps instaladas deben cambiar de cuenta, en lugar de escribir en todas.
- **Recomendación de la mejor cuenta siguiente**: la app ayuda a encontrar una cuenta sana con la mayor cuota restante útil, **pesando el tamano del plan y los límites que reinician pronto**, no solo el porcentaje restante.
- **Estado de salud del token explícito** (src-tauri/src/models.rs): un enum TokenHealthStatus con Unknown, Healthy, Refreshed, NeedsRelogin, NetworkError y ServerError, más last_checked_at, last_refreshed_at y last_error; los estados Unknown son el default, de modo que lo que no se ha comprobado no se presenta como sano.
- **Ventanas de cuota por proveedor con su procedencia**: used_percent, limit_window_seconds, reset_at y fetched_at; para Antigravity, las ventanas principal y secundaria pertenecen en exclusiva a los modelos Gemini, y además hay un grupo claude_and_gpt presente en **cada** instantanea, incluidas las ventanas de partner vacias.
- **Candados por ambito en el estado compartido** (src-tauri/src/app_state.rs): refresh_codex_gate, refresh_gemini_gate y reachability_gate como mutexes asincronos separados, y los candados por cuenta guardados como Weak, para no retener un candado fuerte en un mapa que lo mantendria vivo para siempre.
- **Flujos OAuth podados por tiempo** (prune_oauth_flows con now_ts) y un servidor de callback arrancado una sola vez, con candado de arranque y bandera atomica, y un hilo por conexión aceptada.
- **Refresco manual, por cuenta, de todas, o programado**, con la cuenta actualizable desde la bandeja.
- Busqueda, reordenacion y filtrado de cuentas por suscripcion o por etiquetas propias del usuario.

## Las tres mejores ideas
1. **La recomendación de "que cuenta uso ahora" pesa el plan y el momento del reinicio, no solo el porcentaje restante.** *Por que es buena:* el porcentaje actual no dice cual es la mejor opcion: una cuenta al 95% con el límite de 5 horas casi agotado es peor que una al 60% con un límite semanal amplio. Ponderar el tamano del plan y el tiempo hasta el reinicio convierte un número en una recomendación accionable, que es justo lo que un motor de delegación necesita para no malgastar cuota. *Donde esta:* la seccion "See which account is best to use next" del README y el modelo de ventanas de cuota en src-tauri/src/models.rs.
2. **Los candados por ambito y los candados por cuenta guardados como Weak.** Hay un candado de refresco para Codex, otro para Gemini y otro de alcanzabilidad, y los candados por cuenta se guardan como Weak para que el mapa no mantenga vivo un mutex que ya no hace falta. *Por que es buena:* un mapa de "Weak<Mutex>" es el patrón correcto cuando el candado es de vida corta: si nadie lo sostiene, se recoge solo, y no se bloquea una operación por un candado de una cuenta que ya no esta activa. *Donde esta:* src-tauri/src/app_state.rs (los campos account_update_gates con Weak y los tres gates globales).
3. **La salud del token es un estado con valor por defecto desconocido y con su ultimo error.** TokenHealthStatus distingue Healthy, Refreshed, NeedsRelogin, NetworkError y ServerError, con marca de comprobación, de refresco y ultimo error; lo no comprobado queda en Unknown, no en sano. *Por que es buena:* es el patrón "estado observado, no estado configurado" que ya aparece en otros repos del lote, aplicado a las cuentas: la UI puede mostrar "hay que volver a iniciar sesión" sin adivinar. *Donde esta:* src-tauri/src/models.rs (TokenHealthStatus y sus marcas de tiempo).

Extra: el **grupo claude_and_gpt presente en todas las instantaneas**, incluso vacio, evita el fallo típico de "el campo a veces no viene" y hace que el consumidor no tenga que tratar un ausente distinto de un vacio.

## Qué podría tomar MegaDaemon
- **rust-core/src/antigravity_sessions.rs + rust-core/src/antigravity_model.rs**: la idea del **cambio de cuenta tocando el login local correcto y reiniciando la superficie afectada** es directamente aplicable al soporte de Antigravity de MegaDaemon. Concreto: en antigravity_sessions.rs, un método de cambio de cuenta que actualiza el fichero de sesión y reinicia solo lo necesario (la CLI, no el daemon entero).
- **rust-core/src/api_registry.rs + rust-core/src/quota_guard.rs**: la idea de la **recomendación de la mejor cuenta siguiente** es aplicable al quota_guard de MegaDaemon: cuando varias cuentas de Antigravity estan disponibles, elegirla por cuota restante ponderada por el tiempo de reinicio y el plan, no solo por porcentaje. Concreto: un selector de cuenta con esa ponderacion.
- **rust-core/src/quota_guard.rs + rust-core/src/model_options.rs**: la idea de la **salud de la credencial con estado y ultimo error** es aplicable: cada cuenta de antigravity_sessions.rs lleva su estado (desconocido, sana, necesita reinicio, error de red) y su ultimo error, en vez de asumir que una credencial guardada funciona.
- **rust-core/src/credenciales.rs + rust-core/src/service_identity.rs**: la idea de los **candados por ambito (un refresco por proveedor, otro de alcanzabilidad) y por cuenta** es aplicable al almacen de credenciales de MegaDaemon, que ya gestiona varias cuentas de distintos proveedores.
- **rust-core/src/webui.rs**: la idea del **campo de grupo siempre presente aunque este vacio** evita que la UI tenga que distinguir "no hay dato" de "cero"; un patrón comodo para el board.

**Puerto directo:**

- `src-tauri/src/models.rs` (`QuotaWindow`) -> `rust-core/src/quota_guard.rs`.
- `src-tauri/src/app_state.rs` (`account_update_gate`) -> `rust-core/src/api_registry.rs`.
- `src-tauri/src/models.rs` (`TokenHealthStatus`) -> `rust-core/src/credenciales.rs`.

## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Gestiona credenciales de terceros y las escribe en ficheros de otros programas**: es la funcion del producto, y también su mayor riesgo; cualquier trasplantar a MegaDaemon cae bajo credenciales.rs, secretos.rs y service_identity.rs.
- **Reiniciar aplicaciones de terceros**: el reinicio automático de Codex o de Antigravity para que la cuenta surta efecto puede interrumpir trabajo en curso; el producto asume ese coste.
- **Endpoints de cuota no documentados**: los límites por cuenta se obtienen de endpoints internos de cada proveedor.
- **Sin firma en los releases si no hay certificados configurados**: el README lo dice, y hay que decidir si eso es aceptable.
