# Richards-LLC/cassy

- URL: https://github.com/Richards-LLC/cassy
- License: Apache-2.0 | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 7272 files

Fabrica de agentes de codificacion multi-agente con memoria persistente. Tres cosas en un binario: una fabrica (un supervisor y una flota de trabajadores en paralelo, cada uno en su propio worktree de git), un sistema de contexto (servidor MCP con memoria, tareas, reglas, skills, entidades y busqueda, sobre SQLite y un indice BM25 de Tantivy) y una wiki que se auto-condensa del propio repositorio.

## Que es

Cassy es el producto mas completo del lote en cuanto a orquestacion. El supervisor planifica epicas, corta tareas, las asigna, revisa el trabajo y fusiona las ramas; los trabajadores reclaman una tarea cada vez, trabajan en un checkout aislado bajo el directorio de worktrees y reportan por la base de datos compartida. Los trabajadores pueden ser Claude Code, Codex o Grok, mezclados en la misma sesion.

## Stack

- Workspace Cargo con crates: cas-types, cas-store, cas-core, cas-code (con tree-sitter para Python, TypeScript y Rust), cas-diffs, cas-operator-crypto, cas-search (Tantivy), cas-mux, cas-recording, cas-factory-protocol, cas-factory, cas-pty (con ghostty_vt), mas el binario cas-cli.
- cas-cli/ con 1917 ficheros, la mayor parte documentacion de comandos y capturas; el nucleo usa crossterm y ratatui para la TUI, rusqlite para la base, tantivy mas grep-searcher y rayon para la busqueda, shell-words para el parseo de comandos, quick-xml para el formato de las capturas de inicio, tree-sitter para el analisis de codigo, y toml_edit para editar configuracion sin romper el formato.
- hub-web/ (559 ficheros) es el hub web con Playwright para las pruebas de extremo a extremo, incluida una configuracion separada para la bandeja del operador en vivo.
- docs/ con 2300 ficheros (la mayor parte son informes de release y peticiones), vendor/ con 1633 (codigo de terceros), scripts/ (321), slack-bridge/ (26), migration/ (18) y changelog.d/ para las notas de cambio.
- Dependencias de primer nivel: anyhow, thiserror, blake3, crossterm.
- Apache-2.0.

## Arquitectura

La **fabrica** es la parte de orquestacion: el supervisor y los trabajadores comparten la base de datos (cas-store) a traves del protocolo de fabrica (cas-factory-protocol). El aislamiento es por worktree de git, o por directorio compartido si se desactiva, o con la raiz de worktrees configurable. Cada trabajador corre un CLI distinto, con su perfil de cuenta y su nivel de esfuerzo, y la asignacion de perfiles se hace por ranura con una especificacion en JSON.

Las **tareas** llevan dependencias, prioridades, leases y puertas de cierre: un cierre se rechaza cuando la rama no esta fusionada o el arbol no es verificable. Hay ademas un triage de bloqueo (clasificar y recuperar un trabajador atascado) y un preflight que informa de la disponibilidad antes de lanzar nada.

El **sistema de contexto** es un servidor MCP con memoria persistente, tareas, reglas, skills, entidades y busqueda, respaldado por SQLite con un indice BM25 de Tantivy.

Lo mas notable para MegaDaemon esta en los ficheros de auditoria de gates: cas-cli/gate_audit.rs y cas-cli/gate_audit_refusals.rs. El primero declara que hay **un unico inventario de fuentes** para la auditoria de politica generada y para el gate de completitud, y que las clasificaciones viven junto al codigo, de modo que **el informe nunca es una lista curada a mano**. Define con precision que es una comprobacion de fabrica (una negacion de politica de una peticion que de otro modo seria valida y ejecutable) y que es un aceptor de bypass (cualquier parametro, variable de entorno o flag que deja pasar una peticion negada). El segundo descubre las negaciones condicionadas a autoridad **de forma independiente de los marcadores de gate**, con raices de politica declaradas, una resolucion que sigue las llamadas auxiliares y una nocion de valor de autoridad (las APIs que producen identidad; los campos genericos de rol o propietario y los nombres no son raices).

## Las tres mejores ideas

1. **Auditoria de politica generada por analisis estatico, no declarada a mano.** La idea: en vez de mantener una lista de los puntos que son gates, el sistema descubre las negaciones condicionadas a autoridad (**buscando lecturas de identidad**, no por marcadores en el codigo), las clasifica automaticamente (comprobacion de fabrica o aceptor de bypass) y genera el informe de auditoria y el gate de completitud a partir de ese inventario unico. Por que es buena: es la unica forma de que la auditoria no se quede obsoleta en cuanto alguien anade un parametro nuevo; convierte la politica en una propiedad verificable del codigo. Es, con diferencia, la idea mas relevante del lote para un proyecto con gates de propiedad intelectual. Donde esta: cas-cli/gate_audit.rs (el inventario unico y la definicion de comprobacion y de aceptor de bypass) y cas-cli/gate_audit_refusals.rs (el descubrimiento independiente de marcadores y las raices de politica).

2. **Puertas de cierre en las tareas, con el estado del arbol como condicion.** La idea: una tarea no se cierra porque el agente diga que termino; se cierra solo si se cumplen sus dependencias y si su rama esta fusionada y el arbol es verificable. Por que es buena: convierte la finalizacion de una tarea en una condicion comprobable por el sistema y no en una declaracion del modelo, que es el modo habitual de fallo de los sistemas multi-agente. Donde esta: el modelo de tareas de cas-store y el gate de cierre en cas-factory.

3. **Sin degradaciones silenciosas en la seleccion de proveedor.** La idea: si un trabajador de un tipo concreto no esta disponible, el sistema no lo redirige en silencio a otro tipo de agente; hay un modo estricto que rechaza la operacion y, por defecto, avisa. Por que es buena: una redireccion silenciosa cambia la calidad del trabajo sin que nadie lo sepa, y luego nadie puede reproducir el resultado. Donde esta: la opcion de linea de comandos estricta en cas-cli y la seleccion de CLI de supervisor y trabajador.

## Qué podría tomar MegaDaemon

- La **auditoria de politica generada** es la estrella. rust-core/src/gates.rs ya tiene gates de propiedad intelectual y de seguridad, pero la lista de lo que protege cada gate esta escrita a mano y se queda obsoleta. La idea de casy (descubrir las negaciones condicionadas a autoridad leyendo el codigo, clasificar cada una como comprobacion o aceptor de bypass, y generar el informe) se podria portar a gates.rs con un modulo de auditoria al lado, y su salida alimentaria el indice automatico de la campana de ingenieria inversa.
- La **puerta de cierre de tareas** encaja con rust-core/src/board.rs y task_scheduler.rs: en MegaDaemon una tarea del tablero deberia poder exigir, para cerrarse, una verificacion del estado real (por ejemplo, que el cambio esta aplicado y verificado) y no solo que el agente lo declaro.
- El **rechazo de degradaciones silenciosas** encaja con rust-core/src/agent_adapters.rs y con provider_retry.rs: si el proveedor configurado no esta disponible, avisar o rehusar, nunca cambiar de proveedor en silencio.

- **Puerto directo:** `cas-cli/gate_audit_refusals.rs` (`reads_authority`) -> `rust-core/src/gates.rs`.
- **Puerto directo:** `cas-cli/src/gates/declarations.rs` (`GateDeclaration`) -> `rust-core/src/board.rs`.
- **Puerto directo:** `cas-cli/src/gates/mod.rs` (`ApprovalPolicy`) -> `rust-core/src/providers.rs`.
- **Puerto directo:** `cas-cli/src/gates/facts.rs` (`record_refusal`) -> `rust-core/src/historial_rechazos.rs`.
- **Puerto materializado (2026-12-04)**: la pieza vive en `rust-core/src/historial_rechazos.rs`, con 10 tests propios, en el commit 6ed8c0b. Va en un modulo propio y no en `gates.rs` porque ese modulo lo comparten varias piezas del gate y no se edita a lo bruto.

## Riesgos


- **Licencia Apache-2.0**: permiso de copia claro; puerto directo, con la cabecera NOTICE y la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Masa del repositorio**: 7272 ficheros, de los cuales 2300 son documentos y 1633 son codigo vendorizado. La proporcion de codigo propio es menor que la aparente; el diseno de la fabrica y los dos ficheros de auditoria son el valor, no el conjunto.
- **Dependencia de CLIs externos**: los trabajadores son Claude Code, Codex o Grok. La seleccion por perfil de cuenta y por nivel de esfuerzo es util, pero acopla el comportamiento a productos de terceros, igual que el protocol_acp/ de MegaDaemon.
- **Riesgo de las credenciales por perfil**: el sistema mantiene varios perfiles de cuenta por agente, cada uno con su almacen de credenciales. Es un area sensible, con la misma advertencia que en el resto de la tanda: aislar perfiles es una buena idea, la gestion de credenciales hay que revisarla con lupa.
- **Madurez**: 0 estrellas en un repo de 7272 ficheros indica un desarrollo muy reciente y posiblemente una base de codigo generada en parte. Las ideas de auditoria son solidas; el resto del conjunto no esta validado por usuarios.
