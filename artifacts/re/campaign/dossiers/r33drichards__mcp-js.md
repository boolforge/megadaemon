# r33drichards/mcp-js

- URL: https://github.com/r33drichards/mcp-js
- License: AGPL-3.0 | Language: Rust | Stars: 64 | Last push: 2026-12-03
- Size: 1332 files (árbol HEAD; 714 en server/, 104 en experiments/, 88 en specs/, 84 en site-docs/)

## Que es
Runtime de JavaScript/TypeScript para agentes de IA, escrito en Rust, que expone un **aislado V8 en sandbox** como herramienta MCP.
La tesis: en lugar de cablear docenas de herramientas estrechas, se da al agente **una sola herramienta, run_js**, y el agente escribe código que hace bucles, ramifica, transforma datos y llama a otras herramientas, a menudo con muchos menos tokens que una cadena equivalente de llamadas a herramientas.
Con la persistencia de heap activada (--heap-store dir o s3) el heap V8 se guarda como snapshot direccionado por contenido, de modo que el agente puede acumular estado entre turnos.
Las capacidades del anfitrion (red, sistema de ficheros, subprocesos, WebAssembly, importacion de módulos y llamadas a otros servidores MCP) estan **apagadas por defecto** y se desbloquean solo por política explícita.
Va dirigido a quién quiere sustituir el menu de herramientas por un lenguaje de programacion dentro del agente.

## Stack
- **Rust** con V8 embebido (aislado), servidor MCP con transportes **stdio, Streamable HTTP y SSE**, un *sidecar* REST y ejecución asincrona con paginacion.
- **JWKS** para autenticación; clusterizacion replicada con **Raft**.
- Políticas escritas en **JavaScript** (directorio policies/) que se ejecutan en el propio motor como hooks de red y de sistema de ficheros.
- Cliente generado desde una **especificacion OpenAPI** en tiempo de build (progenitor + prettyplease).
- **Nix** para empaquetado (fetch-cargo-vendor), Docker y Railway para despliegue, y **k6** para las pruebas de carga.
- bindings de Python vía UniFFI, y un sitio de documentación con comprobación automatizada en navegador.

## Arquitectura
- **Una herramienta, capacidad ilimitada**: run_js es el punto de entrada; el resto de capacidades del anfitrion se conceden por política.
- **Estado durable entre turnos**: el heap V8 se serializa a un snapshot direccionado por contenido (--heap-store none | dir | s3), de modo que las variables y objetos sobreviven a la llamada.
- **Políticas como código en JS** (policies/fetch_hooks.js):
  - rechaza las peticiones que smugglean credenciales en la cadena de consulta ("credentials in query string", detectando api_key=);
  - **actualiza http:// a https:// antes de que la política lo vea**, es decir, endurece la petición en el punto de entrada;
  - elimina cabeceras sensibles de la respuesta antes de que el JS las vea (por ejemplo x-internal-trace).
- **policies/audit_fs_hooks.js** audita operaciones de escritura (writeFile, appendFile, mkdir, remove, rename, copyFile, symlink, truncate, chmod, utimes) y **no devuelve nada**: el propio código lo dice, "observe and abstain - the operation proceeds unchanged to the rest of the chain (and the policy, if configured)".
- **Cliente generado**: build.rs lee openapi.json, genera los tokens con progenitor, lo parsea con syn y lo formatea con prettyplease, con rerun-if-changed de la especificacion.
- **Pruebas de carga con umbrales duros** (loadtest/k6-load-test.js): executor de ritmo constante, y umbrales js_exec_success con rate>0.90 y js_exec_duration con p95<10000 y p99<30000.
- **Chequeo de documentación en navegador** (scripts/check_docs_browser.py): servidor HTTP concurrente porque "Chrome fetches page resources in parallel, and a single-threaded server deadlocks the page load".
- **Instalación reproducible**: nix/fetch-cargo-vendor con SHA-256 por fichero y versión de lockfile validada.

## Las tres mejores ideas
1. **Una sola herramienta de programacion en lugar de un menu de herramientas, con las capacidades del anfitrion apagadas por defecto.** Red, ficheros, subprocesos, WebAssembly, imports y llamadas a otros MCP solo se desbloquean por política explícita. *Por que es buena:* reduce el número de herramientas (y por tanto el contexto) drasticamente y hace que el modelo pueda encadenar lógica sin Thousands de llamadas, pero sin abrir la caja de Pandora: lo que no se concede no se puede usar. *Donde esta:* la herramienta run_js del servidor y el directorio policies/ con la denegacion por defecto.
2. **La política de red se ejecuta en el punto donde la petición y la respuesta se ven, y endurece ambas.** El hook de fetch rechaza credenciales en la query string, convierte http:// en https:// **antes** de que la política evalue, y borra cabeceras sensibles de la respuesta **antes** de que el JS las vea. *Por que es buena:* el JS del guest es el componente menos confiable del sistema; darle una vista ya saneada y endurecida de la red es la única forma de que esa política sea fiable. *Donde esta:* policies/fetch_hooks.js.
3. **Auditar sin poder decidir: el hook de observacion no altera la operación.** audit_fs_hooks.js registra las operaciones de escritura en un log y devuelve sin valor, dejando pasar la operación intacta; el propio código lo declara, "observe and abstain". *Por que es buena:* separa el hook de auditoria del hook de control: el primero nunca puede romper el trabajo, y por eso se puede activar en todas las ejecuciones sin riesgo. *Donde esta:* policies/audit_fs_hooks.js.

Extra: el **snapshot de heap direccionado por contenido** resuelve el estado persistente entre turnos sin inventar un esquema de memoria: el propio estado del V8 es el estado.

## Qué podría tomar MegaDaemon
- **rust-core/src/mcp_server.rs + rust-core/src/mcp_ext.rs**: la idea de **una herramienta de ejecución en vez de un menu de herramientas** es la alternativa más interesante a la estrategia actual de MegaDaemon, que expone MCP, ADB, RE y un arsenal de comandos. Concreto: en mcp_server.rs, exponer una herramienta de script (parecida a script_sandbox.rs) que evalue código en un runtime aislado y deje que el agente componga, en vez de exponer decenas de tools. Ganancia: menos contexto, más expresividad y una superficie de permisos más pequena (un solo permiso, con sandbox).
- **rust-core/src/script_sandbox.rs + rust-core/src/sandbox_linux.rs + rust-core/src/tool_policy.rs**: la idea de **capacidades apagadas por defecto que se conceden por política** encaja con tool_policy.rs: cada capacidad del anfitrion (red, ficheros, subprocesos, red móvil) estará desactivada hasta que una política la conceda, y la política se puede auditar como código.
- **rust-core/src/crypto_scan.rs + rust-core/src/secretos.rs**: la idea del **saneado de la respuesta antes de que el agente la vea** (cabeceras internas, URLs con credenciales en la query) es una defensa concreta: en el camino de red de MegaDaemon (http_transfer.rs, drive_client.rs), ninguna cabecera interna ni parámetro de credencial debe llegar al contexto del modelo.
- **rust-core/src/gates.rs**: la idea del **hook que observa y se abstiene** permite registrar auditoria de herramientas sin riesgo de bloquear trabajo legitimo: en gates.rs, un nivel de observacion que nunca altera el resultado.
- **rust-core/src/agent_mejora.rs**: la idea de los **umbrales de carga y de latencia como criterio de calidad** (rate de éxito, p95, p99) es la forma de medir de verdad si el motor de MegaDaemon aguanta: en agent_mejora.rs, umbrales por operación.

- **Sin fichero LICENSE en la raiz**: no hay cesion de derechos, asi que **no hay permiso de copiar**; el puerto pratico es **reimplementar** la idea (200-400 lineas por idea) en rust-core/src/, citando la ruta upstream como referencia.

**Puerto directo:**

- `server/src/mcp.rs` (`built_in_tool_catalog`) -> `rust-core/src/mcp_server.rs`.
- `policies/fetch_hooks.js` (`pre`) -> `rust-core/src/script_sandbox.rs`.
- `policies/audit_fs_hooks.js` (`pre`) -> `rust-core/src/crypto_scan.rs`.

## Riesgos
- **Licencia AGPL-3.0**: **puerto directo** a rust-core/src/ permitido; el fichero portado conserva la cabecera AGPL y su aviso, y el conjunto enlazado queda copyleft tambien por la red (hay que decirlo en la licencia del daemon).
- **V8 embebido es una dependencia enorme**: build, binarios, superficie de ataque. El aislamiento de V8 en Rust no es trivial y el proyecto invierte mucho en ello (experiments/, specs/). Trasplantar la idea no trasplanta el riesgo.
- **Ejecutar código del agente es intrinsecamente peligroso**: el sandbox de V8 no sustituye a un gate de permisos de MegaDaemon; el patrón correcto es que la política sea el único camino de entrada (que es justo lo que este proyecto hace).
- **Documentación y sitio muy pesados** (84 ficheros en site-docs, 104 en experiments) respecto al producto: el ratio investigacion/producto es alto.
- **64 estrellas, AGPL, Cluster con Raft**: adopción moderada y una licencia que limita el uso comercial del código.
