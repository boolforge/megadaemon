# BarryAllen53/barry-harness

- URL: https://github.com/BarryAllen53/barry-harness
- License: MIT | Language: Rust (Tauri) + frontend | Stars: 0 | Last push: 2026-12-03
- Size: 417 files (árbol HEAD; 129 en crates/, 116 en src-tauri/, 103 en frontend/)

## Que es
Harness de escritorio (Windows) y CLI para chatear con Claude, ChatGPT, Gemini y Antigravity y trabajar sobre proyectos, con los servicios que el usuario ya tiene (OpenRouter, OpenCode Go, DeepSeek, Groq, Ollama, LM Studio y cualquier API compatible).
Permite conectar cuentas por login de navegador o clave de API, elegir modelo, trabajar con ficheros de una carpeta de proyecto y adjuntar ficheros, con un menu de permisos de tres niveles (Ask first / Allow tools / No tools).
Soporta skills, plugins y servicios MCP; las credenciales se guardan en el Windows Credential Manager.
Va dirigido a quién quiere una única interfaz de escritorio sobre varios proveedores y modelos, reutilizando suscripciones ya pagadas.

## Stack
- **Rust** con workspace de crates (crates/bh-auth, crates/bh-anthropic, ...) y shell **Tauri** (src-tauri/, frontend/ con 103 ficheros).
- OAuth 2.0 con PKCE: SHA-256 y base64url sin padding sobre un verificador aleatorio de 32 bytes (crates/bh-auth/src/pkce.rs).
- Servidor de redireccion local: TcpListener de Tokio sobre 127.0.0.1 (puerto fijo u 0) con un segundo binding en ::1 al mismo puerto, multiplexado por un canal mpsc (crates/bh-auth/src/loopback.rs).
- Almacenamiento de credenciales con el Windows Credential Manager y una capa de credenciales compatibles con su origen (crates/bh-auth/src/store.rs).
- Anthropic con **planificacion de cache de prompt** (crates/bh-anthropic/src/cache_plan.rs).
- Build: trunk 0.22.2 (cargo install --locked trunk), trunk build --release --locked y cargo build --package bh-app --features tauri/custom-protocol.

## Arquitectura
- crates/bh-auth es una crate de autenticación **agnostica del proveedor**, con sub-módulos por responsabilidad: endpoints.rs (tabla declarativa de proveedores), pkce.rs, loopback.rs, refresh.rs, fingerprint.rs, store.rs y lib.rs (tipos de error).
- La **tabla de endpoints** (endpoints.rs) declara por proveedor: authorize, token, client_id, client_secret_variable, redirect (Loopback con puerto fijo o variable, o PasteCode), scopes, extra y token_format. El método redirect_uri(port) construye la URI segun el tipo de redireccion; sign_in_secret() decide si ese proveedor exige secreto de cliente.
- **Errores de autenticación tipados** (lib.rs): AuthErrorKind con variantes CodeRequired, Timeout, StateMismatch, Provider y Network, cada una con su mensaje. StateMismatch detecta que la respuesta del proveedor no corresponde a la petición, es decir, la protección CSRF del flujo.
- **Refresh** (refresh.rs) define el contrato de almacen de tokens (load, save, delete por proveedor y modo OAuth) y ejecuta el trabajo bloqueante fuera del worker asincrono con block_in_place cuando el runtime es multi-hilo.
- **Huella de credenciales** (fingerprint.rs): una sal por maquina, persistida, con degradacion elegante; la huella es SHA-256 sobre sal, proveedor y credencial.
- **Cache de prompt** (cache_plan.rs): calcula puntos de ruptura a partir de las definiciones de herramientas y de la *estabilidad* de cada segmento del prompt de sistema, eligiendo TTL de una hora o de cinco minutos segun las capacidades del proveedor y un minimo de tokens de prefijo.
- **Historial** - sesiones en sessions.db con copia sessions.db.bak y recuperacion de 30 dias; si el historial es ilegible y no hay copia usable, la app **deja el fichero donde esta y muestra un error**, en vez de arrancar con historial vacio.

## Las tres mejores ideas
1. **Planificador de puntos de cache de prompt por estabilidad de segmento.** cache_plan.rs no cachea "todo el prompt": recalcula cuantos caracteres lleva cada bloque (tools, prompt de sistema), localiza el ultimo segmento con estabilidad Project o menor, y coloca un breakpoint ahí si supera el minimo de tokens de prefijo del proveedor; el TTL degrada a cinco minutos si el proveedor no ofrece el de una hora. *Por que es buena:* convierte el prompt caching, que exige que el prefijo sea byte-identico, en una decisión automática sobre que parte del contexto es estable, y hace explícita la degradacion de TTL. *Donde esta:* crates/bh-anthropic/src/cache_plan.rs (CacheCapabilities, Breakpoint, BreakpointAt::LastTool, Stability).
2. **Redireccion OAuth local con IPv4 e IPv6 en el mismo puerto.** loopback.rs hace bind en 127.0.0.1 (con puerto fijo u 0) y, si puede, también en ::1 con el **mismo puerto**, canalizando ambas conexiones a un receptor común; bind devuelve el puerto realmente asignado. *Por que es buena:* los navegadores resuelven localhost a IPv6 en muchas maquinas, y un servidor que solo escucha en IPv4 produce fallos de OAuth intermitentes y desconcertantes. *Donde esta:* crates/bh-auth/src/loopback.rs (Loopback::bind).
3. **Degradacion elegante y redacción en las credenciales.** fingerprint.rs (load_or_create) recrea la sal si el fichero esta danado o ilegible, avisando por log y aceptando que dure lo que la sesión, en vez de abortar el arranque; store.rs implementa Debug propio para que una clave de API se imprima como <redacted> y el origen de una credencial compatible siga siendo visible. *Por que es buena:* separa el fallo duro del fallo recuperable en material de credenciales y evita que un volcado de log filtre la clave. *Donde esta:* crates/bh-auth/src/fingerprint.rs y crates/bh-auth/src/store.rs (Credential, CompatCredential, Debug).

Extra: **la app nunca destruye el historial del usuario**: si no puede leerlo, deja el fichero intacto y muestra el error.

## Qué podría tomar MegaDaemon
- **rust-core/src/compaction_epoch.rs + rust-core/src/contexto.rs + rust-core/src/model_options.rs**: la idea del **planificador de cache de prompt** es la más transferible: MegaDaemon ya gestiona contexto y compactacion; calcular donde poner los puntos de cache segun la *estabilidad* de cada segmento (system, proyecto, tarea) y degradar el TTL segun el proveedor es una optimización directa del coste por token. Concreto: un módulo de cache_plan en contexto.rs que placement los breakpoints, consumido por llm_gateway.rs antes de cada llamada.
- **rust-core/src/ls_auth.rs + rust-core/src/ls_auth/ + rust-core/src/google_auth.rs**: la idea de la **tabla declarativa de endpoints OAuth por proveedor** (authorize, token, client_id, scopes, tipo de redireccion, formato de token) es la forma de hacer escalable el soporte multi-proveedor: añadir un proveedor es añadir una fila, no escribir un flujo OAuth nuevo. Y el **doble binding IPv4/IPv6 en el mismo puerto** evita fallos de login intermitentes.
- **rust-core/src/api_key.rs + rust-core/src/secretos.rs + rust-core/src/cert_vault.rs**: la **degradacion elegante de la sal por maquina** y la **redacción en los Debug** son patrones baratos y valiosos para el almacen de secretos de MegaDaemon: que un fichero de material local corrupto degrade a "dura esta sesión" en vez de tumbar el daemon.
- **rust-core/src/provider_retry.rs**: los AuthErrorKind (CodeRequired, Timeout, StateMismatch, Provider, Network) son un enum de fallo accionable: CodeRequired significa "hay un código pegado en el navegador" (interaccion humana), StateMismatch es un fallo de seguridad, Network es reintentable. MegaDaemon puede clasificar igual en provider_retry.rs para decidir entre reintentar, degradar o escalar a la UI.
- **rust-core/src/state_dir.rs + rust-core/src/store_manager.rs**: el patrón de "copia de seguridad del fichero de estado y no sobrescribir nunca con un historial vacio" encaja con el gestor de estado de MegaDaemon: ante corrupción, dejar el fichero y avisar.

**Puerto directo:**

- `crates/bh-anthropic/src/cache_plan.rs` (`plan_cache`) -> `rust-core/src/compaction_epoch.rs`.
- `crates/bh-auth/src/loopback.rs` (`bind`) -> `rust-core/src/ls_auth.rs`.
- `crates/bh-auth/src/fingerprint.rs` (`load_or_create`) -> `rust-core/src/api_key.rs`.

**Puerto materializado (2026-12-04):** la idea 1 (planificador de cache de prompt por estabilidad de segmento) ya esta MATERIALIZADA en `rust-core/src/cache_prompt.rs`: modulo propio nuevo con test, cableado en `rust-core/src/lib.rs` (commit e7a6e81).
- **Puerto aplicado (2026-12-04):** la idea ya esta en CODIGO dentro de MegaDaemon: `rust-core/src/cache_prompt.rs` (modulo propio, con test), cableado en `rust-core/src/lib.rs`; upstream: BarryAllen53/barry-harness, `crates/bh-anthropic/src/cache_plan.rs` (`plan_cache`).
## Riesgos
- **Licencia MIT**: permiso de copia claro; **puerto directo** a rust-core/src/, con la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Específico de Windows**: Credential Manager, Tauri y el empaquetado limitan el trasplantar directo a Linux o Android; las ideas (tabla de endpoints, plan de cache, doble binding) si son portables.
- **Antigravity como proveedor**: el README dice que Barry se conecta a Antigravity corriendo en el PC del usuario. Es la misma vía que usa MegaDaemon en antigravity_bridge.rs; el riesgo es la fragilidad del endpoint, no del harness.
- **Zona gris de condiciones del proveedor**: el README admite que el login de suscripcion de Claude identifica las peticiones como Claude Code e incluye una instrucción de Claude Code. No debe replicarse en un producto sin revisar las condiciones.
- **La parte más sensible es la autenticación**: cualquier regresion en fingerprint.rs o store.rs puede filtrar credenciales. Es material de auditoria manual, no de copia.
