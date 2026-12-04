# 177911-juling/Juling-Router

- URL: https://github.com/177911-juling/Juling-Router
- License: Apache-2.0 | Language: Rust (Tauri) + TypeScript/React | Stars: 0 | Last push: 2026-12-03
- Size: 1571 files (árbol HEAD; 506 en src/, 459 en src-tauri/, 210 en docs/)

## Que es
Centro de control de escritorio para herramientas de IA y proveedores de LLM: instala, actualiza y lanza más de 20 CLI y agentes de escritorio (Claude Code, Codex CLI, Cursor, Grok Build, Kimi CLI, Qwen Code, Aider, OpenCode y más), manteniendo cuentas, logins y cuotas en un único sitio.
Escribe la configuración nativa de cada herramienta cuando cambias de modelo, de modo que no hay que editar TOML o JSON a mano.
Levanta además un endpoint local compatible con OpenAI Chat Completions y Anthropic Messages que hace failover automático entre hasta 20 modelos, con cooldowns, y un gestor de modelos locales (llama.cpp) consciente del hardware.
Va dirigido a quién ya paga varias suscripciones de IA y quiere una sola ventana desde la que moverse entre ellas sin editar ficheros de configuración.

## Stack
- **Tauri + Rust** en src-tauri/ (459 ficheros) y **React + TypeScript + Tailwind** en src/ (506 ficheros), con Vite como bundler y carga perezosa de paginas (src/App.tsx).
- Un **catálogo de herramientas** en JSON versionado en el repo (docs/api/tools/install/index.json más un fichero por herramienta), validado en tiempo de compilación desde src-tauri/build.rs.
- Claves de API cifradas en reposo con **AES-256-GCM** y **vinculadas a la maquina**.
- Scripts de mantenimiento en Python (scripts/refresh_free_models.py, scripts/build_en_pulse.py, scripts/filter_pulse.py, scripts/vendor-website-assets.py).
- Multiplataforma: Windows, macOS y Linux, con instaladores y actualizaciones.

## Arquitectura
Separacion clara en tres capas, con el catálogo como fuente de verdad:
- **App Manager** - detecta CLIs y apps de escritorio instaladas, ofrece instalación de un clic y las lanza. Cada herramienta se maneja "a nivel de su configuración nativa" (los ficheros de Claude, Codex, Grok Build y Kimi Code), no con un protocolo genérico inventado.
- **Model Nexus** - catálogo único de proveedores y modelos (OpenAI, Anthropic, Gemini, DeepSeek, APIs compatibles de terceros, relays y modelos locales). Al elegir una entrada se prueba la latencia y se apuntan todas las herramientas compatibles a ella.
- **Account Center** - varias cuentas de ChatGPT Desktop, Codex CLI y Claude Code, con login por navegador, plan, cuota restante de 5 h y 7 dias, y cuenta atrás de reinicio.
- **Auto Router** - endpoint local que intenta los modelos en el orden que el usuario fijo y hace failover ante rate limit, cuota agotada o indisponibilidad; las cooldowns expiran y el enrutado vuelve a empezar por arriba.
- **Extras** - entrada de voz, asistente de chat y gestion SSH, resumen diario de noticias de IA, panel de uso, hub de plugins y un "token pet".
- **Scripts de sitio/CI** - scripts/filter_pulse.py normaliza fechas de publicación; scripts/vendor-website-assets.py recorta las fuentes web al subconjunto de caracteres realmente usado.

## Las tres mejores ideas
1. **Un único endpoint local con dos protocolos y failover por orden explícito, con cooldowns.** Auto Router expone Chat Completions de OpenAI y Messages de Anthropic, prueba los modelos en el orden que el usuario arrastro (no un heuristico de precio o tarea) y, cuando uno falla por límite o cuota, lo pone en cooldown; al expirar la cooldown el enrutado **vuelve a empezar por el principio**. Además reutiliza las entradas ya configuradas en Model Nexus, sin reescribir claves. *Por que es buena:* separa la *configuración* del *enrutado* y convierte el fallo de proveedor en un estado gestionado (enfriamiento) en lugar de un error opaco. *Donde esta:* el módulo de Auto Router en src-tauri/ (enrutador y almacen de cooldowns) y la ordenacion de prioridades en la UI de src/pages/ModelNexus/.
2. **Validación del catálogo de herramientas en tiempo de compilación.** src-tauri/build.rs lee docs/api/tools/install/index.json, comprueba que cada id es alfanumerico ASCII con guiones, que no hay duplicados y que el id del fichero de referencia coincide con el del indice; si algo falla, la build se rompe. *Por que es buena:* convierte el catálogo de más de 20 herramientas (con sus rutas y su configuración nativa) en un dato verificado por el compilador, en vez de una tabla que se pudre. *Donde esta:* src-tauri/build.rs y docs/api/tools/install/.
3. **Salidas deterministas en CI: la referencia temporal es el propio payload, no el reloj.** scripts/filter_pulse.py reescribe published_at cuando queda por delante del reloj de snapshot usando como referencia el generated_at del propio payload (determinista entre re-ejecuciones del workflow), con un margen de futuro, y devuelve el número de elementos reescritos para observabilidad. *Por que es buena:* sin esto, dos ejecuciones del mismo workflow producen ficheros distintos y los diffs son ruido; con el reloj como referencia, el pipeline es reproducible. *Donde esta:* scripts/filter_pulse.py (parseo ISO y reescritura) y scripts/build_en_pulse.py.

Extra: las **fuentes web se vendorizan recortadas al subconjunto de caracteres usado** (scripts/vendor-website-assets.py), lo que permite un sitio que funciona offline sin cargar megabytes de tipografia.

## Qué podría tomar MegaDaemon
- **rust-core/src/provider_catalog.rs + rust-core/src/model_catalog.rs + rust-core/src/llm_gateway.rs**: la idea del **Auto Router con orden explícito, failover y cooldowns** encaja directamente, porque MegaDaemon ya tiene catálogo de proveedores y gateway. Concreto: un mapa modelo-a-hasta-enfriamiento en llm_gateway.rs, consumido por provider_retry.rs para no reintentar a ciegas el mismo modelo que acaba de fallar. Ganancia: menos llamadas perdidas y reintentos más baratos.
- **rust-core/src/api_registry.rs + rust-core/src/credenciales.rs**: la idea de **un punto de entrada y muchas herramientas**: al cambiar de proveedor o de clave en MegaDaemon, todo lo que consume ese catálogo (agentes, subagentes, MCP) sigue al mismo punto sin reconfigurar. Y el **cifrado AES-256-GCM vinculado a la maquina** es directamente aplicable a secretos.rs y cert_vault.rs.
- **rust-core/src/agent_adapters.rs + rust-core/src/antigravity_bridge.rs**: la idea de **escribir la configuración nativa de cada herramienta externa** en vez de inventar un protocolo paralelo. MegaDaemon ya habla con CLIs de IA; mantener un escritor de config nativa por herramienta haría que "cambiar de modelo" sea una operación de una línea.
- **rust-core/src/catalogo_vivo.rs + rust-core/src/webui.rs**: la validación del catálogo puede modelarse como un check de integridad al arrancar (ids únicos, referencias resolubles) con aviso en doctor.rs si queda inconsistente.
- **rust-core/src/cron.rs + rust-core/src/agent_digest.rs**: el resumen diario y el panel de uso son el mismo patrón que el digest de agente: un job programado que resume el estado y lo deja en el board.

- **Licencia Apache-2.0**: permiso de copia claro; **puerto directo** a rust-core/src/, con la cabecera NOTICE, el aviso de licencia y la declaracion de modificacion (patron docs/ACP_VENDOR_LICENSE.md).

**Puerto directo:**

- `src-tauri/src/commands/smart_router_commands.rs` (`get_smart_router_config`) -> `rust-core/src/provider_catalog.rs`.
- `src-tauri/build.rs` (`main`) -> `rust-core/src/api_registry.rs`.
- `scripts/filter_pulse.py` (`normalize_future_timestamps`) -> `rust-core/src/agent_adapters.rs`.

## Riesgos
- **Licencia Apache-2.0**: permiso de copia claro; **puerto directo** a rust-core/src/, con la cabecera NOTICE, el aviso de licencia y la declaracion de modificacion (patron docs/ACP_VENDOR_LICENSE.md).
- **Cadena de dependencias con licencias propias**: parte de la superficie (plugins de comunidad, feeds, fuentes) hereda licencias ajenas; hay que auditar por componente antes de trasplantar nada.
- **0 estrellas y push muy reciente**: sin senal de adopción ni historial de issues; la calidad se juzga por el estilo del código, no por la comunidad.
- **Coste de mantenimiento**: 1571 ficheros y un catálogo de más de 20 herramientas con rutas nativas que se rompe con cada cambio upstream.
- **Riesgo de credenciales**: el proyecto gestiona cuentas de terceros cifradas en reposo; cualquier zona de trasplantar esto cae bajo secretos.rs, cert_vault.rs y service_identity.rs, y no debe exponer la configuración nativa de herramientas de terceros a agentes no confiables.
- **La parte realmente propietaria es el Auto Router** (heurísticas de failover y cooldowns): la idea general de "orden explícito más cooldown" es portable, la implementación no debe copiarse.
