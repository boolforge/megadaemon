# sstpnk/agent-limit-monitor

- URL: https://github.com/sstpnk/agent-limit-monitor
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-11-29
- Size: 37 files

## Que es

Un widget compacto para la barra de tareas de Windows que reune los limites de ChatGPT, los
creditos de Z.AI AutoClaw, el saldo de DeepSeek, las cuotas de Claude Code, de Antigravity y de
GitHub Copilot en una sola ventana. Sin panel de ajustes, sin barras y sin temas.
Al pasar el raton aparece el detalle por modelo habilitado (ventanas de limite, creditos,
saldo, cuotas); con el boton derecho, un menu.

## Stack

- Rust, solo Windows (widget nativo de la barra de tareas).
- Interop nativo con Windows: `src/native_interop.rs` (`WS_POPUP_STYLE`,
  `WS_CHILD_ST...`), autostart via registro
  (`src/autostart.rs`: `RUN_KEY`, `VALUE_NAME`, `CREATE_NO_WINDOW`,
  `is_enabled()`, `set_enabled()`).
- Credenciales en el almacen de credenciales de Windows (`src/credentials.rs`:
  `CRED_TYPE_GENERIC`, `read_generic()`).
- HTTP propio (`src/http.rs`: `get_json()`, `get_bytes()`,
  `post_json()`).
- i18n propio (`src/i18n.rs`, `15 KB`): `Lang`, `Strings`, con
  constantes `EN`, `ZH`, `ES`, `HI`, `FR`, `RU`, y
  `set()`, `current()`, `for_config()`, `s()`, `font_name()`.

## Arquitectura

- **Configuracion** (`src/config.rs`): `Config`, `ProvidersConfig`,
  `ChatGptConfig`, `ZaiConfig`, `DeepSeekConfig`, `ClaudeConfig`,
  `AntigravityConfig`, `CopilotConfig`, `DisplayConfig`,
  `PositionConfig`, con `config_path()`, `load()` y `save()`.
- **Formateo** (`src/format.rs`, `7 KB`): toda la presentacion numerica esta aislada
  en funciones puras: `now_unix()`, `unix_to_system_time()`,
  `format_countdown()`, `format_percent()`, `format_credits()`,
  `format_money()`, `row_value()`, `row_reset()`, `format_reset_detail()`,
  `parse_iso8601()`.
- **Diagnostico** (`src/diagnose.rs`): `DIAGNOSE_STATE`, `init()`, `log()`,
  `log_error()`.

## Las tres mejores ideas

1. **Toda la presentacion numerica vive en funciones puras y aisladas.**
   `src/format.rs` concentra `format_countdown()`, `format_percent()`,
   `format_credits()`, `format_money()`, `row_value()`, `row_reset()`,
   `format_reset_detail()` y el parseo `parse_iso8601()`, sin ningun estado global.
   Por que es buena: cuando el formato de un dato aparece en tres sitios (el widget, el menu y
   el tooltip), la duplicacion es casi segura; al aislarlo en funciones puras, el formato se
   cambia en un unico sitio y se puede testear (formatear una cuenta atras no necesita UI).
   Es la disciplina basica de un buen modulo de presentacion, y MegaDaemon la necesita igual en
   el cockpit y en la salida de texto del agente.
   Donde esta: `src/format.rs`.

2. **El multilinguismo con la fuente como parte del dato.**
   `src/i18n.rs` no solo traduce cadenas: `font_name()` indica la fuente adecuada,
   y `for_config()` deriva el idioma de la configuracion. Las cadenas estan como constantes
   por idioma (`EN`, `ZH`, `ES`, `HI`, `FR`, `RU`).
   Por que es buena: el idioma no es solo un parametro del formateador: afecta al ancho de los
   textos, a la fuente que cabe en un widget compacto y al formato de las cifras. Ligar idioma y
   fuente en la misma funcion evita el widget "bien traducido pero cortado".
   Donde esta: `src/i18n.rs`.

3. **La configuracion por proveedor, con un tipo por proveedor y una vista comun.**
   `src/config.rs` tiene `ProvidersConfig` que agrupa `ChatGptConfig`,
   `ZaiConfig`, `DeepSeekConfig`, `ClaudeConfig`, `AntigravityConfig` y
   `CopilotConfig`, mas los ajustes de presentacion (`DisplayConfig`,
   `PositionConfig`), con `load()`/`save()` y `config_path()`.
   Por que es buena: un tipo por proveedor permite que cada uno tenga sus parametros propios
   (la URL, la clave, que ventana mirar) sin ensuciar un struct comun con campos opcionales
   siempre vacios. Y el hecho de que exista un grupo comun (`ProvidersConfig`) hace que
   "activar un proveedor" sea una operacion uniforme.
   Donde esta: `src/config.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/cockpit_server.rs` y
  `rust-core/src/agent_core.rs`.**
  La idea de aislar la presentacion numerica en funciones puras. Concreto: un modulo
  `formato` (por ejemplo `rust-core/src/util_text.rs`, que ya existe) con las
  funciones de formateo de tokens, de dinero, de porcentajes y de cuenta atras, usadas por
  igual desde el cockpit, desde la salida de texto del agente y desde las alertas
  (`rust-core/src/alerts.rs`). Ganancia: un unico lugar donde cambia el formato y tests
  sin UI.
- **Punto de integracion secundario: `rust-core/src/provider_catalog.rs`.**
  La idea del tipo por proveedor con un grupo comun. Concreto: cada proveedor del catalogo con
  su propia struct de configuracion (que por defecto), y un grupo comun para las opciones
  comunes (activado, intervalo de refresco). Ganancia: activar o desactivar un proveedor deja de
  ser una excepcion en el codigo.
- **Tercero: `rust-core/src/alerts.rs` / `rust-core/src/agent_digest.rs`.**
  La idea del idioma como parte del dato de presentacion, mas el diagnostico con estado
  (`DIAGNOSE_STATE`, `init()`, `log()`, `log_error()`). Concreto: que el
  daemon tenga un modulo de diagnostico propio con un estado inicializable, de modo que los
  problemas del propio daemon (permisos, falta de red,APK invalido) queden registrados y no
  se pierdan en el log del sistema.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `src/format.rs` (`format_countdown, format_percent, format_money, parse_iso8601`) -> `rust-core/src/util_text.rs`
- `src/config.rs` (`ProvidersConfig, ChatGptConfig, CopilotConfig`) -> `rust-core/src/provider_catalog.rs`
- `src/diagnose.rs` (`init, log, log_error`) -> `rust-core/src/alerts.rs`
- `src/i18n.rs` (`Lang, Strings, font_name`) -> `rust-core/src/cockpit_server.rs`

## Riesgos

- **Licencia MIT** (fichero `LICENSE` de la raiz, leido). Veredicto de puerto: permiso de copia claro; el fichero upstream se porta a `rust-core/src/` y la atribucion se anota en el aviso de licencias del daemon (patron `docs/ACP_VENDOR_LICENSE.md`).
- **Madurez:** 0 estrellas, 0 issues, creado el 2026-10-24. Proyecto joven.
- **Riesgo de plataforma:** todo es Windows (barra de tareas, registro, Credential Manager). No
  hay nada portable salvo las ideas.
- **Limites del analisis:** se leieron el README (9.1 KB, en ruso) y la superficie publica de 22
  ficheros Rust de 37. No se leyeron las implementaciones. El comportamiento exacto es
  NO VERIFICADO.
