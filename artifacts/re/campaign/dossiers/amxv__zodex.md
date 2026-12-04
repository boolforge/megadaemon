# amxv/zodex

- URL: https://github.com/amxv/zodex
- License: Apache-2.0 | Language: Rust | Stars: 11 | Last push: 2026-12-01
- Size: 343 files

Da a ChatGPT una terminal de verdad en una maquina de verdad. Zodex es un arnes MCP pequeno que da a ChatGPT las primitivas que los agentes de codificacion ya conocen (comando, entrada estandar y parche), sin envolver tu entorno de desarrollo en una abstraccion nueva.

## Que es

Hay dos modos. **Zodex Local** ejecuta en tu propia maquina (Mac Apple Silicon, Linux 64, Windows x86-64) a traves de un tunel MCP seguro de OpenAI: no hay puerto de entrada publico, ni proxy, ni contenedor, ni maquina remota entre el modelo y tu entorno. **Zodex Sprite** usa las mismas herramientas de ejecucion sobre un espacio de trabajo Linux remoto que se despierta por demanda.

## Stack

- Rust en src/ (168 ficheros) con rmcp (SDK de MCP), axum, tokio, jsonwebtoken, fs2 (bloqueo de ficheros), rusqlite, reqwest con rustls, schemars, ratatui y crossterm para el visor de terminal, similar para diffs, sysinfo, rpassword, keyring, security-framework, nix, windows-sys y los crates de Codex para aplicar parches y para el servidor de ejecucion.
- apps/ (88 ficheros): Liveboard (panel web de observabilidad), visor de terminal, apps/keychain-helper/, apps/tray/ (bandeja del sistema en Windows y Linux), apps/menubar/ (app nativa Swift para macOS).
- services/cloudflare-proxy/ (5) y crates/ (2) con los crates de Codex.
- Apache-2.0.

## Arquitectura

El nucleo expone **cuatro herramientas MCP**: las tres de ejecucion compartidas (exec_command, write_stdin y apply_patch) y, opcionalmente, set_agent_alias para nombrar al agente en el Liveboard. Un unico runtime puede servir a varias conversaciones de ChatGPT a la vez; cada conversacion tiene su propia identidad corta de agente, un historial de ejecucion durable, y todo se ve en vivo (comandos, salida, diffs, estado de procesos y lineas de tiempo) en el navegador o en el visor de terminal.

El entorno es **real**: shell, git, cadenas de herramientas, credenciales y ficheros se ejecutan como el usuario que ha iniciado sesion (en Linux y macOS con la shell de login capturada; en Windows con PowerShell y el entorno del usuario capturado). El README lo dice sin rodeos: Local es un modo de host de confianza, no un sandbox; ChatGPT recibe el mismo acceso al sistema de ficheros y a las herramientas que tiene el usuario, sujeto a los permisos normales del sistema operativo.

**src/apply_patch.rs** tiene la logica mas interesante: las operaciones de fichero independientes se aplican aunque otro fichero tenga contexto obsoleto; cada trozo de actualizacion lo calcula el Codex de arriba antes de escribir el fichero; y **un fallo devuelve un unico error MCP que contiene tanto las operaciones ya aplicadas como las que el agente debe reintentar**. El modulo devuelve ademas la evidencia que produce la propia mutacion. Hay modulos separados de evidencia, recuperacion y reemplazo, con sus propios tests.

**src/invocation.rs** define el contexto de invocacion: identificador de invocacion, identificador de correlacion, metadatos de la llamada al proveedor (tipo y clave de sesion), identificador de agente, y que objetivo creo el agente. Eso permite que cada llamada quede trazada de extremo a extremo.

**src/config.rs** acota los parametros: el tiempo de espera de ejecucion se recorta a un rango (50 ms como minimo, 60 s como maximo), el timeout de ejecucion tiene su propio minimo (1 s) y el bundle de publicacion tiene un tope de 128 MiB. El modulo de redaccion (src/redaction.rs) forma parte del nucleo, no es un anadido de la UI.

## Las tres mejores ideas

1. **El contexto de invocacion propagado por toda la cadena: id de invocacion, id de correlacion, agente y proveedor.** La idea: cada llamada MCP viaja con un contexto que identifica quien la pidio (agente), en que sesion y con que correlacion, de modo que el historial durable y el Liveboard pueden reconstruir la cadena completa. Por que es buena: sin correlacion, un daemon que sirve varios agentes a la vez no puede responder a la pregunta de por quien fue una operacion concreta; con ella, la observabilidad deja de ser un registro plano. Es exactamente el patron que necesita `rust-core/src/agent_digest.rs` y `rust-core/src/recordings.rs` en MegaDaemon, que sirven varios agentes simultaneamente. Donde esta: src/invocation.rs (la estructura de contexto y sus metodos de construccion) y su uso en el protocolo de src/protocol.rs.

2. **El parche devuelve, en un solo error, lo aplicado y lo que hay que reintentar.** La idea: cuando una operacion de fichero falla a mitad, la respuesta de error incluye el detalle de las operaciones que si se aplicaron y de las que el agente debe reintentar, de modo que el agente puede reintentar solo lo que falta sin duplicar lo ya hecho. Por que es buena: el fallo parcial en un parche multiple es la causa tipica de que un agente repita cambios o se atasque; devolver el estado exacto convierte un error opaco en un punto de reanudacion. Ademas el parche aporta la evidencia que produce la propia mutacion, no una reconstruccion posterior. Donde esta: src/apply_patch.rs (la funcion de aplicacion del parche y sus modulos de evidencia, recuperacion y reemplazo).

3. **Ciclo de vida explicito del acceso, con TTL opcional y parada limpia.** La idea: el acceso del modelo se enciende cuando se quiere, se puede acota con un tiempo de vida, y se para de forma limpia; el menu o la bandeja arrancan con el inicio de sesion pero el runtime permanece apagado salvo que se marque explicitamente el arranque automatico del tunel. Por que es buena: en un producto que da acceso de ejecucion a un modelo remoto, el estado por defecto correcto es cerrado, y la distincion entre arrancar la interfaz y arrancar el acceso evita el fallo tipico de exponer el host sin querer. Donde esta: el arranque del runtime en src/service.rs y src/local/, y las opciones de inicio automatico en la app de bandeja y de barra de menus.

## Qué podría tomar MegaDaemon

- El **contexto de invocacion con id de correlacion** es el cambio mas barato y mas util: `rust-core/src/agent_digest.rs` (que ya resume la actividad del agente) y `rust-core/src/recordings.rs` podrian registrar, por cada operacion, que agente la pidio, en que sesion, con que correlacion y que proveedor la ejecuto. Con eso, la Web UI puede mostrar la cadena completa y el motor de auto-mejora puede atribuir cada cambio.
- El **parche con estado de aplicacion parcial** encaja con `rust-core/src/agent_loop.rs` y con `git_ops.rs`: una edicion multi-fichero en MegaDaemon (por ejemplo, un parche de auto-mejora) deberia poder devolver que se aplico y que falta, con la evidencia de la propia escritura. Es la diferencia entre reintentar a ciegas y reanudar.
- El **ciclo de vida con TTL del acceso remoto** encaja con `rust-core/src/antigravity_gateway.rs` y con `mesh.rs`: el tunel o el proxy del daemon deberian poder encenderse, acotarse en el tiempo y apagarse limpiamente, con el estado por defecto cerrado.

- **Puerto directo:** `src/invocation.rs` (`InvocationContext`) -> `rust-core/src/agent_core.rs`.
- **Puerto directo:** `src/apply_patch.rs` (`apply_patch`) -> `rust-core/src/agent_coding.rs`.
- **Puerto directo:** `src/redaction.rs` (`redact_api_key_query_params`) -> `rust-core/src/api_key.rs`.

## Riesgos


- **Licencia Apache-2.0**: permiso de copia claro; puerto directo, con la cabecera NOTICE y la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Modo de host de confianza, sin sandbox, por diseno declarado**: ChatGPT recibe los mismos permisos que el usuario. Es una decision consciente del autor y esta escrita, pero es exactamente el escenario que MegaDaemon debe evitar: su `rust-core/src/tool_policy.rs`, `sandbox_linux.rs` y `protocol_acp/permisos.rs` existen para que el daemon no ejecute por encima del usuario. La idea transferible es la observabilidad y el contexto, no el modo de confianza.
- **Superficie de ejecucion remota**: un tunel que expone ejecucion de comandos a un modelo es un objetivo de alto valor. La mitigacion (sin puerto de entrada, credenciales en el portapapeles del sistema, TLS con jsonwebtoken) es razonable y hay que conservarla.
- **Dependencia de crates de Codex** (codex-apply-patch, codex-exec-server, codex-utils-path-uri): el nucleo se apoya en piezas de otro proyecto; eso ata el ritmo de evolucion al de Codex.
- **Madurez**: 11 estrellas y 343 ficheros. Producto activo y bien pensado, pero joven.
