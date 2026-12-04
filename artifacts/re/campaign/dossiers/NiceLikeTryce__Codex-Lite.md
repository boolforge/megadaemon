# NiceLikeTryce/Codex-Lite

- URL: https://github.com/NiceLikeTryce/Codex-Lite
- License: unknown (no hay fichero LICENSE en el repositorio; la API devuelve null) | Language: Rust (Win32) | Stars: 0 | Last push: 2026-12-01
- Size: 65 files (árbol HEAD; 50 en src/, 8 en assets/)

## Que es
Cliente ligero para Windows de Codex: usa tu login de ChatGPT ya existente y las conversaciones a través del **app server oficial de Codex**, en vez de la app de escritorio completa.
La cifra que da el README: en pruebas en reposo, la interfaz de Codex Lite consumia unos **20 MB de RAM**, frente a unos **1.800 MB** de la app de ChatGPT de escritorio (la cifra de Lite excluye el app server y las vistas web opcionales).
Incluye controles de modelo y de razonamiento, tareas programadas, uso y acceso remoto, con temas, tipografias, atajos y comportamiento de ventana configurables.
Va dirigido a quién quiere la experiencia de Codex en Windows sin el peso de la app oficial.

## Stack
- **Rust** con MSVC y el SDK de Windows; la UI es Win32 nativa (ventanas, menus, GDI+ para el pintado) con WebView2 solo donde hace falta (el panel de navegador).
- **app server oficial de Codex** como motor, en modo stdio; instalación del CLI con un script de PowerShell incrustado (install-cli.ps1) que se ejecuta codificado en base64 UTF-16LE con -EncodedCommand y las variables CODEXLITE_CLI_RUNTIME y CODEXLITE_CLI_PROVIDER.
- Recurso de Windows compilado con rc.exe en build.rs; icono y metadatos del producto.
- Protocolo JSON-RPC con métodos como thread/list y turn/started, turn/completed.

## Arquitectura
- **src/account_setup.rs** lanza el instalador del CLI: el script PowerShell va incrustado con include_str, codificado en base64 de UTF-16LE y ejecutado con -NoLogo -NoProfile -NonInteractive -EncodedCommand, con el proveedor elegido por variable de entorno (codex o **antigravity**), de modo que el mismo mecanismo instala el CLI de Antigravity.
- **src/browser.rs** y **src/browser.js** implementan el panel de navegador con WebView2 (CreateCoreWebView2Environment, CreateCoreWebView2Controller, manejadores de navegación, de nueva ventana, de descargas y de petición de permisos) y un puente de script inyectado.
- **src/browser.js** aplica tres reglas duras al inspeccionar la pagina: comprueba que **location.origin** sigue siendo el esperado ("The shared site changed"), filtra los elementos no visibles, y **excluye los campos sensibles** (input de tipo password o file, y los cuyo autocomplete case con password, one-time-code, cc-number o cc-csc) antes de ofrecerlos al modelo; además dirección los elementos con tokens aleatorios y limita el conjunto a 160.
- **Sharing revocable**: la pestaña Share permite a Codex inspeccionar, capturar pantalla, hacer clic, rellenar, desplazarse y navegar en el sitio actual; "Stop sharing" revoca el acceso, y al cerrar el panel se libera el controlador WebView2.
- **src/archive.rs** implementa la lista de conversaciones archivadas con paginacion por cursor (thread/list con archived, currentAccountOnly, sortKey updated_at, limit 15), coalesciendo peticiones por panel y descartando las duplicadas en vuelo.
- **src/document.rs** formatea la transcripcion en un Rich Edit nativo: al limpiar espacios finales distingue prosa de bloques de código (**rastreando el marcador de valla**, tres acentos graves o tildes) y nunca parte un bloque cercado ni una línea indentada con cuatro espacios o un tabulador.
- **src/completion.rs** contiene pruebas que crean una ventana real con CreateWindowExW y alimentan al objeto de aplicación con mensajes JSON-RPC sinteticos (turn/started, turn/completed) para comprobar el estado de ocupacion, el turno vivo y la lista de chats completados: **probar la GUI inyectando eventos en el modelo de la app**.
- **src/appearance.rs** usa GDI+ con antialiasing 8x8 y un OnceLock para arrancar el subsistema grafico una sola vez, liberando los recursos GDI+ al terminar.
- **src/chatmenu.rs** construye menus nativos con submenus, separadores, iconos, anchura minima, anclaje y soporte de DPI.

## Las tres mejores ideas
1. **Filtrar los campos sensibles ANTES de que el modelo pueda ver la pagina.** El script inyectado descarta input de password y de fichero, y todo elemento cuyo autocomplete case con password, one-time-code, cc-number o cc-csc, además de comprobar que el origen de la pagina no ha cambiado. *Por que es buena:* el caso de uso (dejar a un agente "compartir" la pestana) es precisamente donde un error de filtrado es una fuga de credenciales; el filtro va en el punto de exposición, no en el prompt. *Donde esta:* src/browser.js (las funciones visible y secret, y la lista de elementos seleccionados).
2. **Compartir el navegador es revocable y con alcance acotado, y el recurso se libera al cerrar.** La pestaña Share es un permiso con principio y fin: Stop sharing lo revoca, cambiar de conversacion cierra el panel y se suelta el controlador WebView2, y el conjunto de elementos expuestos esta topado a 160. *Por que es buena:* el acceso del agente a una pagina viva es de los permisos más delicados que existen;darle una vida corta y revocable reduce el daño. *Donde esta:* src/browser.rs (los manejadores de permisos y de nueva ventana) y el flujo de cierre en el README.
3. **Probar la interfaz nativa sin herramientas de GUI: crear la ventana real y bombear eventos JSON al modelo de la app.** Las pruebas de completion.rs construyen la ventana de Win32 de verdad y llaman a los manejadores de eventos del objeto App con mensajes del protocolo, comprobando estados que un test de unidad normal no podría alcanzar. *Por que es buena:* prueba el camino de verdad (ventana, cola de eventos, estado) sin duplicar la lógica en un mock, y es la forma de cubrir una GUI que casi nadie prueba. *Donde esta:* src/completion.rs.

Extra: la instalación del CLI como **script codificado en base64 UTF-16LE con -EncodedCommand** evita los problemas de comillas y de codificacion del PowerShell al pasar argumentos largos, y el proveedor se elige por variable de entorno, lo que permite instalar indistintemente el CLI de Codex o el de Antigravity con el mismo código.

## Qué podría tomar MegaDaemon
- **rust-core/src/webui.rs + rust-core/src/cockpit_server.rs**: la idea del **filtro de campos sensibles antes de exponer una vista al modelo** es aplicable a cualquier lugar donde MegaDaemon muestre al agente contenido de una pantalla o de una web: el filtro va en el punto de exposición. Concreto: un filtro de campos de formulario sensibles en la ruta de "inspección" de la UI.
- **rust-core/src/antigravity_bridge.rs + rust-core/src/agyshim.rs**: la idea de **instalar el CLI de un proveedor con el mismo mecanismo y elegir el proveedor por variable de entorno** es directamente aplicable: MegaDaemon ya trabaja con agy; un instalador único parametrizado evita duplicar el camino de instalación.
- **rust-core/src/agent_voice.rs + rust-core/src/message_tree.rs**: la idea de **probar la UI y la maquina de eventos inyectando eventos reales** es aplicable a los tests de MegaDaemon: en vez de un mock de la cola, inyectar los eventos del protocolo en el despachador real y comprobar el estado resultante. Concreto: en webui.rs o cockpit_server.rs, un arnes de pruebas que alimente el bucle de eventos.
- **rust-core/src/contexto.rs**: la idea del **cuidado al limpiar espacios finales distinguiendo prosa de bloques de código** es aplicable a cualquier formateador de Markdown que MegaDaemon use para construir contexto (contexto.rs, agent_digest.rs): el formateador no debe "arreglar" el código.

**Puerto directo:**

- `src/browser.js` (`secret`) -> `rust-core/src/webui.rs`. (reimplementar: no hay permiso de copiar)
- `src/browser.rs` (`tool_spec`) -> `rust-core/src/antigravity_bridge.rs`. (reimplementar: no hay permiso de copiar)
- `src/completion.rs` (`restore_saved_reply`) -> `rust-core/src/agent_voice.rs`. (reimplementar: no hay permiso de copiar)

## Riesgos
- **Sin fichero LICENSE en la raiz**: no hay cesion de derechos, asi que **no hay permiso de copiar**; el puerto pratico es **reimplementar** la idea (200-400 lineas por idea) en rust-core/src/, citando la ruta upstream como referencia.
- **Muy atado a Windows y a Win32**: la UI nativa, GDI+, WebView2, rc.exe y el instalador de PowerShell hacen que el código no sea portable; las ideas si.
- **Depende del app server oficial de Codex**: un endpoint interno no documentado; si OpenAI lo cambia, la app deja de funcionar. El README lo reconoce ("endpoint or authentication changes can interrupt these features" en el caso del otro repo del mismo lote).
- **El modo "compartir" hereda el riesgo del navegador**: aunque el filtro excluya campos sensibles, el resto del contenido de la pagina queda expuesto al modelo y a su proveedor.
- **0 estrellas, push reciente, sin tests visibles en el árbol** salvo los internos: la calidad se juzga por el estilo del código.
