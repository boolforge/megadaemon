# mizaawa/ZakoProxyCLI

- URL: https://github.com/mizaawa/ZakoProxyCLI
- License: MIT | Language: Rust | Stars: 315 | Last push: 2026-11-27T16:49:18Z
- Size: 270 files

## Que es
ZakoAI Proxy: gateway autoalojado en Rust que reenvía peticiones a modelos de muchos proveedores (ChatGPT, Claude, Grok, Gemini, DeepSeek, GLM, Kimi…), con scheduling multi-cuenta, mapeo de modelos, claves de cliente independientes, sincronización de saldos de proveedores y consola web de administración. Además permite asociar a cada clave y modelo un "perfil" de prompt propio del proyecto.

## Stack
Rust (~558 KB) con `src/` (`api.rs`, `network.rs`, `playground.rs`, `profiles.rs`, `provider_keys.rs`, `providers.rs` + `providers/balances.rs`, `proxy.rs` + `proxy/cyber.rs`, `relay-catalog.json`) y un binario `zakoai-updater.rs`. Frontend TypeScript/CSS, Docker Compose, `deploy.py` (Python 3.11+) y `scripts/` con comprobaciones (`check-release-version.py`, `check-runtime-profiles.py`) y tests (`test_deploy.py`, `test_relay_catalog.py`, `test_release_version.py`, `test_source_profiles.py`). `docs/releases/` con las notas de cada versión.

## Arquitectura
- `src/proxy.rs`: el proxy; `src/providers.rs` + `providers/balances.rs`: proveedores y saldos; `src/provider_keys.rs`: claves por consumidor.
- `src/profiles.rs`: los perfiles de prompt, con sus plantillas por familia de modelo en `profiles/` (`coldcoffee-full/`, `hanshuang/`, `kimi-break/`, `ai-jailbreak/`, `dsh-purge/`) y su procedencia en `SOURCE.json`.
- `src/relay-catalog.json`: el catálogo de relay; `src/playground.rs`: el playground.
- Consola web en el frontend; `deploy.py` y `docker-compose.yaml` para el despliegue; `ZAKO_PORT`, `ZAKO_BIND_IP`, `BIND_ADDR`.

## Las tres mejores ideas
1. **Perfiles de prompt por familia de modelo, elegidos por el backend, con procedencia y validación.** Los perfiles viven en `profiles/<perfil>/<modelo>.md` con un `SOURCE.json` y un `index.json`; el backend los selecciona automáticamente según el modelo real ("«las plantillas y estrategias las elige el backend según el modelo real»", sin que el usuario elija), y hay `scripts/check-runtime-profiles.py` y `scripts/test_source_profiles.py` para verificar que lo desplegado corresponde a lo declarado. Por qué es buena idea: el concepto de "perfil por modelo" más la trazabilidad de origen (SOURCE.json) más el gate que verifica el runtime es un patrón sólido de configuración con contenido. DÓNDE: `src/profiles.rs`, `profiles/`, `scripts/check-runtime-profiles.py`, `scripts/test_source_profiles.py`.
2. **Configuración de estrategia por búsqueda y selección, no por plantillas anidadas.** La v0.14.7 sustituyó "añadir plantilla" por "buscar modelo, marcar modelo, guardar": el usuario elige modelos concretos y el backend asigna la plantilla; "un mismo modelo real muestra una sola casilla, con la fuente real de la estrategia en letra pequeña bajo el nombre del modelo". Por qué es buena: separa la *selección del usuario* (modelos) de la *estrategia del sistema* (plantilla), y hace visible de dónde salió cada cosa. DÓNDE: `src/profiles.rs` y `docs/releases/v0.14.7.md`.
3. **Notas de versión y comprobaciones de coherencia de versión como puerta.** `docs/releases/v0.14.x.md` detallan cada cambio, `scripts/check-release-version.py` verifica que el proxy y el actualizador reporten la misma versión, y `deploy.py` no sobrescribe un `.env` existente. Por qué es buena idea: en un producto con varios binarios (proxy + updater + consola) la deriva de versiones es la fuente nº1 de soporte; el gate es barato. DÓNDE: `scripts/check-release-version.py`, `deploy.py`, `docs/releases/`.

## Qué podría tomar MegaDaemon
- **Perfiles de prompt por modelo/familia con procedencia verificada** para `rust-core/src/agent_digest.rs` y `skills.rs`: si el daemon aplica "estilos" de prompt según el modelo (Claude vs GPT vs Gemini), cada perfil debería declararse con su origen y un gate que verifique que el runtime usa lo declarado. Es la traducción exacta del patrón `profiles/` + `SOURCE.json`.
- **Selección por modelo y no por plantilla anidada** en la Web UI: el usuario marca modelos; el sistema decide la estrategia. Simplifica la UI y evita la explosión de plantillas.
- **`docs/releases/` como changelog legible** para el daemon: notas por versión con los cambios de comportamiento (no sólo "bugfix"), que es lo que el usuario del daemon necesita para no romperse.
- **Gate de coherencia de versión entre varios binarios** (`check-release-version.py`) para MegaDaemon, que tiene varios (daemon, CLI, GUI de móvil, MCP): un `mdctl version --check` que compare todos los componentes.

- **Puerto directo:** `src/profiles.rs` (`Profile / ProfileTemplate / automatic_template / model_family`) -> `rust-core/src/agent_digest.rs`.
- **Puerto directo:** `src/profiles.rs` (`source_profile / bound_source`) -> `rust-core/src/config_efectiva.rs`.
- **Puerto directo:** `scripts/check-runtime-profiles.py` (`gate de perfiles en runtime`) -> `rust-core/src/gates.rs`.
- **Puerto directo:** `src/providers/balances.rs` (`run_balance_refresh / SessionLocks`) -> `rust-core/src/quota_guard.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribución en el aviso de licencias del daemon (patrón `docs/ACP_VENDOR_LICENSE.md`).
- **Los perfiles incluidos son plantillas de prompt de jailbreak** ("coldcoffee", "kimi-break", "ai-jailbreak", "dsh-purge"): su propósito es eludir las salvaguardas de los proveedores. **No deben adoptarse ni copiarse en MegaDaemon.** Se documenta aquí el *mecanismo* (perfiles por familia + procedencia + gate), nunca el contenido.
- **Producto comercial de relay con pagos**: la consola, el sistema de recargas y los saldos no son aplicables a un daemon personal.
- **Chino como lengua de primera clase**: la documentación y los mensajes están en chino; traducir el patrón (no el producto) es trabajo extra.
- **270 ficheros**: el núcleo interesante es `src/proxy.rs`, `src/profiles.rs` y `src/providers.rs`.

## Puertos ya en codigo (tanda 6)

**Puerto aplicado**: SI. Estas ideas ya estan DENTRO de rust-core, adaptadas
y con su test (el bloque de Puerto directo de arriba es el mapa; aqui esta
el codigo):

| modulo trasplantado | simbolos | test | upstream | commit |
|---|---|---|---|---|
| `rust-core/src/quota_saldos.rs` | `CierresSesion / RelojRefresco` | `las_credenciales_de_un_solo_uso_se_serializan_por_proveedor / el_reloj_pasa_inmediato_y_luego_cada_cinco_minutos_sin_rafaga` | mizaawa/ZakoProxyCLI: src/providers/balances.rs | `ad16f78` |

Validacion: crate AISLADO (`#[path]` al fichero real) con `cargo test --offline --lib`.
Nunca `cargo` contra `rust-core` (tumba el nodo por OOM).
