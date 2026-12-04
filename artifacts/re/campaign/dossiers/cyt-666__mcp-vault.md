# cyt-666/mcp-vault

- URL: https://github.com/cyt-666/mcp-vault
- License: unknown (sin fichero LICENSE en el arbol) | Language: Rust | Stars: 2 | Last push: 2026-11-29
- Size: 511 files

## Que es

Un servicio autoalojado en Rust que hace de **gateway de un vault de Obsidian**: sincroniza por WebDAV y expone por MCP herramientas para que los agentes descubran, busquen, recuerden, lean y escriban notas de forma segura. Incluye OAuth con PKCE para ChatGPT, historial con revisiones, autenticacion con alcance de vault, busqueda hibrida opcional y memorias Markdown duraderas. La documentacion esta en chino. La idea que mas importa para esta campana es la **separacion estricta de lo que es canonico y lo que es derivado**, y el hecho de que **ningun manejador de protocolo accede al almacenamiento por su cuenta**.

## Stack

- **Rust** (159 .rs) en crates/: domain (actor, error, id, maintenance, path, permission, revision, vault), auth (oauth, origin, password, secret, service, service/local_oauth), mcp (oauth_server, presentation), memory (con un subpaquete v3/ con canonical, initialization, model, overview, review, selection, service, work), providers (adapter, error, fastembed, native_stream, policy, product_surface, proxy, service, sse, stream_response, transport), indexer (relevance, source_context), admin-api (con semantic), backup, eval (con binarios de diagnostico y de sonda de capacidades).
- **MCP** sin estado, Streamable HTTP, con recursos y herramientas.
- **Despliegue**: Dockerfile (multi-stage, usuario no root mcpvault), compose.yaml (datos en 8080, admin en 127.0.0.1:8081), SHA256SUMS, Makefile.
- **Administracion**: panel Admin en un listener de control separado, con OIDC opcional.
- **Docs**: README.md (chino), AGENTS.md, PLANS.md.

## Arquitectura

- Obsidian -- WebDAV ----------+
-                              |
- ChatGPT/Agent -- MCP --------+--> plano de DATOS (:8080)
-                              |
- cliente OAuth -- OAuth ------+
- 
- navegador admin --> plano de CONTROL (:8081, loopback)
-                              |
-                              v
-                     Application Services
-                              |
-                              v
-                         Vault Core
-              +--------------+--------------+
-              v              v              v
-         ficheros del     SQLite      Outbox/Jobs
-                         vault
-              |
-              v
-       indice / memoria / worker de providers

## Las tres mejores ideas

### 1. El VaultContext obligatorio: ningun manejador de protocolo toca el almacenamiento

**La idea.** "Cada operacion de datos esta ligada a un VaultContext, y el manejador del protocolo **no puede acceder por su cuenta a los ficheros ni ejecutar SQL**." El nucleo (Vault Core) es el unico que ve el almacenamiento, y todo lo que llega por MCP, WebDAV o Admin pasa por una capa de aplicacion que exige un contexto.

**Por que es buena.** Es la forma de hacer que el aislamiento sea estructural y no accidental. Con un contexto obligatorio, **no puede existir una ruta que acceda a un vault que no sea el autorizado**, porque la ruta no tiene con que hacerlo: el contexto se pasa. Es el mismo principio que el perimetro de host de Troupe (un gate por origen, no por funcion) y que el perimeter de wattetheria.

**Donde esta.**
- crates/domain/src/{vault.rs,path.rs,permission.rs,actor.rs} (los tipos del dominio)
- crates/mcp/src/{lib.rs,presentation.rs} (los manejadores, que no ven el almacenamiento)
- crates/domain/src/revision.rs (las revisiones)

### 2. La tabla de que es CANONICO y que es RECONSTRUIBLE

**La idea.** Una tabla explicita de datos: las notas del usuario, los adjuntos y las memorias semanticas ya confirmadas viven en la raiz de contenido del vault y **no son reconstruibles** (son el contenido canonico); las credenciales, la configuracion, las revisiones, las tareas y la auditoria viven en SQLite y tampoco son reconstruibles pero deben estar en las copias de seguridad; y **los indices de texto completo, los embeddings, los temas y las proyecciones de consulta son estado derivado y se pueden borrar y reconstruir**.

**Por que es buena.** Es la propiedad que hace que el sistema **siga siendo un vault de Obsidian**: si copias la raiz de contenido, sigue siendo un vault normal. Y la clasificacion de "derivado" es lo que permite regenerar lo que se corrompe sin miedo. Para MegaDaemon, cuyo estado esta repartido entre ficheros JSON, SQLite y caches, esta tabla es un buen instrumento: **cada dato se declara canonico, backup-requerido o derivado**.

**Donde esta.**
- La seccion "数据边界" (limites de datos) del README: la tabla con las tres categorias
- crates/indexer/src/lib.rs (el indice, que es derivado) y crates/memory/src/semantic/ (las proyecciones)
- crates/domain/src/maintenance.rs (el mantenimiento de lo derivado)

### 3. Dos planos de red y tres planos de autenticacion, con el control en loopback

**La idea.** El plano de datos (MCP, WebDAV, salud, metadatos OAuth) escucha en 8080 y **las rutas de Admin no aparecen en ese listener**. El plano de control (Admin UI/API) escucha en 8081, **por defecto en loopback**. Y las credenciales son de tres planos distintos e intercambiables: la contrasena de Admin, la de WebDAV, el PAT de MCP y la de OAuth de vault **no se sustituyen entre si**. El README lo repite: "Las cuatro son planos de seguridad distintos y no pueden reemplazarse entre si."

**Por que es buena.** Es la separacion de la superficie expuesta, hecha por construccion: el plano que sale a internet no tiene la administracion, y el plano de administracion no sale a internet por defecto. Con cuatro tipos de credencial que no se sustituyen, un PAT robado no da acceso a WebDAV ni a la administracion. Ademas, el servicio remoto (el modelo en la nube) es **opcional y no bloquea**: "un modelo remoto es una mejora opcional, no bloquea WebDAV, la escritura de ficheros, la busqueda lexica ni el recuerdo de memorias existentes".

**Donde esta.**
- crates/auth/src/{password.rs,secret.rs,oauth.rs,origin.rs,service.rs} y service/local_oauth.rs
- crates/auth/src/error.rs (los errores de autenticacion diferenciados por plano)
- crates/admin-api/src/lib.rs y crates/mcp/src/oauth_server.rs (los dos listeners)
- compose.yaml (el mapeo de 8080 y de 127.0.0.1:8081) y la seccion de despliegue

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/tool_policy.rs + rust-core/src/mcp_server.rs + rust-core/src/cockpit_server.rs + rust-core/src/state_dir.rs.**

1. **El contexto obligatorio: ninguna tool accede al dispositivo sin un contexto que la autorice.** tool_policy.rs tiene CapabilityClass, pero la ruta de acceso al almacenamiento puede ser varied. La idea de mcp-vault: **todas las operaciones de datos (ficheros del movil, base de datos, artefactos) pasan por una capa que exige un contexto, y las tools del MCP no pueden tocar el almacenamiento directamente**. En la practica: un modulo (rust-core/src/contexto.rs ya existe como nombre; otro seria rust-core/src/vault_context.rs) que las tools usen en lugar de abrir ficheros. Es el patron que evita el fallo de "una tool nueva que se salta el gate".
2. **La tabla de que es canonico y que es derivado, aplicada al estado del daemon.** state_dir.rs, board.rs, agent_loop.rs, tool_policy.rs (SQLite) y las caches estan repartidos. La idea: **un inventario explicito que declare, para cada dato, si es canonico (no se puede regenerar), si requiere backup, o si es derivado (se puede borrar y reconstruir)**. Eso es lo que permite hacer copias de seguridad del daemon sin arrastrar basura, y lo que permite regenerar caches e indices tras una actualizacion sin miedo. Un documento (o un fichero de datos) con esa tabla seria util y barato.
3. **El control en loopback, y las credenciales que no se sustituyen.** MegaDaemon tiene cockpit_server.rs, que ya exige token en los endpoints de datos (la A-18 cerrada segun la memoria del proyecto). La idea de mcp-vault va mas lejos: **separar en dos listeners el plano de datos (cockpit, MCP, ADB) del plano de control (configuracion, credenciales, backups)**, y que el segundo escuche solo en loopback por defecto. En el caso de MegaDaemon, donde el daemon se expone por tunnel, esto significa que **tunelear no expone la administracion**. Y las credenciales por tipo (token del cockpit, PAT del MCP, clave de proveedor) no se sustituyen entre si.

**Extra reutilizable:** la memoria a dos fases con Markdown inspeccionable (extraccion y merge, con memory/v3/ donde estan canonical.rs, review.rs, selection.rs, work.rs, overview.rs y document_policy.rs con document_retirement.rs) es un modelo de memoria que se puede leer y corregir. Para el motor de auto-mejora de MegaDaemon (agent_mejora.rs), la idea de **la memoria en Markdown, revisable, con una politica de documentos y una retirada documentada** es una evolucion natural de la nota que hoy se escribe en markdown 0600 mas un indice NDJSON.

Mecanica del puerto: sin cesion de derechos no se copia el fichero upstream; se **reimplementa** la idea en el modulo destino (200-400 lineas por idea) leyendo el upstream como especificacion y el README como documentacion de la idea.
**Puerto directo:**

- `crates/domain/src/vault.rs` (`VaultContext`) -> `rust-core/src/tool_policy.rs` (reimplementar: no hay permiso de copiar).
- `crates/auth/src/password.rs` (`password`) -> `rust-core/src/secretos.rs` (reimplementar: no hay permiso de copiar).
- `crates/memory/src/v3/review.rs` (`review`) -> `rust-core/src/agent_mejora.rs` (reimplementar: no hay permiso de copiar).
- `crates/indexer/src/lib.rs` (`indexer`) -> `rust-core/src/state_dir.rs` (reimplementar: no hay permiso de copiar).

## Riesgos

- **No hay cesion de derechos**: el repo no tiene fichero LICENSE en la raiz, asi que **no hay permiso de copiar**. El puerto practico es **reimplementar** la idea (200-400 lineas por idea) en el modulo destino, tomando el upstream como especificacion.
- **2 stars, sin topics, reciente**: sin validacion externa. La documentacion esta en chino, lo que limita la verificabilidad por parte de esta tanda.
- **Producto multi-tenant con Vault por administrador, OAuth, y panel Admin**: un contexto de servidor, no de daemon personal. La mitad de la arquitectura (Admin, OAuth DCR, multi-vault) no aplica a MegaDaemon.
- **El modelo de "memoria semantica" depende de proveedores de embedding**: la parte opcional y con mas dependencias externas. Lo que se toma de ahi es la estructura (derivado vs canonico), no el mecanismo.
- **El riesgo de copiar la FORMA sin el fondo**: el contexto obligatorio solo funciona si todas las rutas de acceso pasan por el. Si MegaDaemon lo aplica a medias, da falsa sensacion de seguridad. Es el mismo aviso que hice para el perimetro de host de Troupe.
