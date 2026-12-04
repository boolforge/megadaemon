# skyline-e/Local-AI-Route

- URL: https://github.com/skyline-e/Local-AI-Route
- License: MIT | Language: Rust | Stars: 86 | Last push: 2026-11-30
- Size: 116 files

## Que es

Un lanzador de proxy y gestor de cuentas multiples para las aplicaciones de IA de escritorio
(ChatGPT, Claude, Gemini, **Antigravity**, Factory y otras). La caracteristica que define el
producto: **sin TUN y de ambito de proceso**, de modo que no choca con las VPN corporativas.
Ademas: monitorizacion de cuota en vivo, diagnostico profundo, y una conexion unica por
aplicacion con varios perfiles de cuenta.
Windows, macOS y Linux, con Tauri 2 y Vue 3.

## Stack

- Rust + Tauri 2 (backend en `src-tauri/src/`) + Vue 3 (frontend).
- Modulos del backend: `core/proxy.rs`, `commands.rs`, `accounts/` (con un
  modulo por aplicacion: `antigravity.rs` de `100 KB`, y otros), `settings`,
  `quota`, `diagnostics`.
- Proxy con soporte de tunel, deteccion de puertos locales y lista de excepciones.
- Monitorizacion de cuota contra los endpoints de cada proveedor.

## Arquitectura

- **Construccion del entorno de proxy** (`src-tauri/src/core/proxy.rs`):
  `PROXY_ENV_KEYS`, `build_proxy_env_vars()`, `split_bypass_entries()`,
  `format_chromium_bypass_list()`, `format_no_proxy_env()`,
  `scan_local_proxy_ports()`.
- **Superficie de comandos** (`src-tauri/src/commands.rs`, `19 KB`), que es un buen
  indice del producto: `get_settings()`, `get_effective_targets()`,
  `get_default_launch_args()`, `save_settings()`, `scan_proxy_ports()`,
  `auto_detect_target()`, `get_app_statuses()`, `resolve_and_heal_target()`,
  `launch_app()`, `stop_app()`, `run_diagnostics()`, `create_shortcut()`,
  `get_accounts()`, `import_current_account()`, `add_manual_account()`,
  `switch_account()`, `delete_account()`, `refresh_quota()`,
  `prepare_new_claude_login()`, `prepare_new_factory_login()`,
  `reset_app_login_state()`, `start_oauth_login()`, `poll_oauth_login()`,
  `submit_oauth_callback()`, `cancel_oauth_login()`, `open_external_url()`,
  y el par de elegibilidad `get_eligibility_status()`/`apply_eligibility_patch()` con
  `restore_eligibility_patch()` y el tipo `EligibilityStatusDto`.
- **Cuentas de Antigravity** (`src-tauri/src/accounts/antigravity.rs`, `100 KB`):
  `get_oauth_client_id()`, `get_oauth_client_secret()`, `TOKEN_URL`,
  `CLOUD_CODE_DAILY_BASE_URL`, `CLOUD_CODE_PROD_BASE_URL`,
  `CLOUD_CODE_AUTOPUSH_SANDBOX_BASE_URL`, `LOAD_CODE_ASSIST_PATH`,
  `ONBOARD_USER_PATH`.

## Las tres mejores ideas

1. **El proxy es de ambito de PROCESO: se inyecta en el entorno del hijo y no toca el sistema.**
   `src-tauri/src/core/proxy.rs` construye las variables de entorno
   (`build_proxy_env_vars()`, `PROXY_ENV_KEYS`), la lista de excepciones en formato
   Chromium (`format_chromium_bypass_list()`) y `NO_PROXY`
   (`format_no_proxy_env()`), y detecta puertos de proxy locales
   (`scan_local_proxy_ports()`). Nada de TUN, nada de tocar la configuracion del sistema.
   Por que es buena: el proxy global rompe las VPN corporativas y hace imposible diagnosticar
   quien rompe que. Con el proxy en el entorno del proceso afectado, el resto del sistema no se
   entera, el conflicto desaparece y el diagnostico es trivial.
   Es la misma disciplina que necesita MegaDaemon: cualquier tunel o relay del daemon debe
   aplicarse al subproceso, no al sistema.
   Donde esta: `src-tauri/src/core/proxy.rs`.

2. **Un par aplicar/restaurar para cualquier cambio de estado del sistema, mas la curacion del
   destino.**
   `apply_eligibility_patch()` / `restore_eligibility_patch()` con
   `EligibilityStatusDto` y `get_eligibility_status()`, y
   `resolve_and_heal_target()` (que repara un destino invalido en vez de fallar).
   Por que es buena: cualquier modificacion del entorno del usuario (un flag, un permiso, un
   estado de app) necesita tres garantias: poder ver el valor original, poder volver a el, y
   poder reparar cuando el destino no existe. El patron aparece dos veces en el mismo modulo, lo
   que sugiere que es una convencion del proyecto y no un caso aislado.
   Donde esta: `src-tauri/src/commands.rs`.

3. **El login OAuth como un PROTOCOLO por fases, con sus propios comandos y su cancelacion.**
   `prepare_new_claude_login()`, `prepare_new_factory_login()`,
   `start_oauth_login()`, `poll_oauth_login()`, `submit_oauth_callback()`,
   `cancel_oauth_login()`, `import_current_account()`, `switch_account()`,
   `reset_app_login_state()`.
   Por que es buena: el login por navegador con callback es un flujo largo, con esperas, con
   reintentos y con la posibilidad de que el usuario se arrepienta. Modelarlo como fases
   explicitas (preparar, arrancar, sondear, entregar el callback, cancelar) permite reanudar,
   diagnosticar y limpiar, en vez de dejar un proceso colgado esperando.
   Donde esta: `src-tauri/src/commands.rs` y `src-tauri/src/accounts/`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/android.rs` y `rust-core/src/android.rs`
  (el entorno de los subprocesos).**
  La idea del proxy de ambito de proceso. Concreto: cuando el daemon lance un subproceso que
  necesita salir por un relay o un tunel (por ejemplo el puente MITM de
  `rust-core/src/deploy/magisk-mitm-sqlite/`), el proxy se inyecta solo en ese subproceso,
  con su lista de excepciones, sin tocar el sistema. Ganancia: no se rompen las redes
  corporativas ni el routing del usuario, y el diagnostico es local al subproceso.
- **Punto de integracion secundario: `rust-core/src/brightness.rs` y cualquier modulo que
  modifique el estado del sistema.**
  La idea del par aplicar/restaurar con la visibilidad del valor original. Concreto: guardar el
  valor previo del brillo (y del modo automatico) antes de asertar, exponer
  `get_eligibility_status()`-equivalente como estado, y restaurar al soltar el control.
  La idea de `resolve_and_heal_target()` encaja con el despliegue en el movil: si la ruta
  destino no existe (por ejemplo tras una actualizacion del sistema), se repara en vez de fallar.
- **Tercero: `rust-core/src/delegate.rs` y `rust-core/src/api_key.rs`.**
  La idea del login OAuth por fases. Concreto: el alta de una cuenta de proveedor
  (`ProviderAccount`) seria un protocolo con fases (preparar, arrancar, sondear, entregar
  el callback, cancelar) y con un estado de "login en curso" visible en el cockpit, de modo que
  el daemon pueda reanudar o limpiar sin dejar credenciales a medias.
- **Tambien: `get_effective_targets()`** (lo configurado frente a lo efectivo) es la misma
  idea que se ha visto en otros repos de esta tanda y que aplica a `capability.rs`.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `src-tauri/src/core/proxy.rs` (`build_proxy_env_vars, format_no_proxy_env, scan_local_proxy_ports`) -> `rust-core/src/android.rs`
- `src-tauri/src/commands.rs` (`resolve_and_heal_target, apply_eligibility_patch, restore_eligibility_patch`) -> `rust-core/src/brightness.rs`
- `src-tauri/src/commands.rs` (`start_oauth_login, poll_oauth_login, submit_oauth_callback`) -> `rust-core/src/api_key.rs`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Madurez:** 86 estrellas, 0 issues abiertas, creado el 2026-10-30: uso real y sin backlog
  abierto. Es uno de los proyectos con mas traction de la tanda.
- **Riesgo de superficie y de credenciales:** el producto gestiona credenciales OAuth de varias
  aplicaciones de terceros y expone endpoints internos de cada proveedor. Cualquier idea que se
  trasplante a MegaDaemon debe respetar la regla del proyecto: secretos en el almacen cifrado,
  nunca en el repo ni en logs, y superficie HTTP fail-closed.
- **Riesgo de un modulo gigante:** `src-tauri/src/accounts/antigravity.rs` son `100 KB`
  con las URLs del proveedor escritas a mano. Es la parte que mas envejece y la que hay que
  mantener en un modulo por proveedor, no en un fichero comun.
- **Limites del analisis:** se leyeron el README (primeros 1400 caracteres de 13409) y la
  superficie publica de 22 ficheros Rust de 116. No se leyeron las implementaciones. El
  comportamiento exacto es NO VERIFICADO.
