# mixpeek/amux

- URL: https://github.com/mixpeek/amux
- License: MIT + Commons Clause | Language: Rust | Stars: 583 | Last push: 2026-12-03
- Size: 3747 files

Plano de control de agentes: ejecuta agentes de Claude Code, Codex y Gemini CLI en paralelo desde un panel o desde el movil. Comparten un tablero de tareas, se escriben entre si, esperan a que se acaben los limites de uso y siguen trabajando mientras duermes.

## Que es

amux es el control plane mas orientado a producto del lote: servidor local (o nube propia), panel web, apps nativas para Mac, iPhone y iPad, plugins para que Claude Code, Codex o Gemini CLI puedan delegar tareas a un trabajador de amux, y una version en la nube donde el servidor sigue vivo cuando el portatil se duerme. Todo el estado vive en SQLite en el directorio propio del usuario.

## Stack

- Workspace Cargo con crates en crates/ (976 ficheros): el servidor, el dashboard, el panel y los clientes. Dependencias: axum y axum-server para HTTP, rusqlite con pool r2d2, tokio, rustls y rustls-pemfile con rcgen para el TLS, reqwest, cron para las programaciones, calamine para leer hojas de calculo, jsonwebtoken, ulid para identificadores ordenables, rust-embed para incrustar la interfaz, y proptest para pruebas de propiedades.
- e2e/ con 838 ficheros (personas, caos, ciclo de vida), site/ con 584 (el sitio de marketing y las guias), scripts/ con 459, docs/ con 293, business-ui/ con 102 (el sistema de diseno), cloud/ (76), desktop/ (76), ios/ (71), skills/ (41), research/ (41).
- La app de Mac es una ventana nativa sobre el WebKit del sistema, de unos 1,5 MB, sin Electron.
- License NOASSERTION en la API de GitHub, aunque el README declara MIT mas una clausula Commons Clause para el nucleo.

## Arquitectura

El servidor expone el panel y una API sobre HTTPS; el acceso remoto se hace con Tailscale y el servidor sirve el certificado de la tailnet, de modo que las apps se conectan a una direccion sin abrir puertos. En la nube, el mismo producto se ejecuta en una caja propia.

El **tablero de tareas** es compartido: los agentes toman tareas, se escriben entre si y el planificador (cron) lanza trabajo programado. El producto contempla explicitamente la **espera por limites de uso**: un agente que agota su cuota no es un error, es un estado que el planificador sabe gestionar.

Las **ventanas** son parte del modelo: la app de Mac abre varias ventanas y pestanas, mantiene notas fijadas por encima de otras apps, muestra un indicador en la barra de menus y un badge en el Dock cuando un agente necesita atencion, y **cada ventana recuerda su sitio**: si se cierra, se rompe o se reinicia, cada una reabre en la misma pantalla y escritorio, mostrando el mismo trabajador, pestana o fichero. La disposicion se guarda como espacio de trabajo con nombre y se cambia con atajos numerados.

Hay ademas exportacion e importacion del estado (export e import hacia la nube) y un script de diagnostico de la nube (cloud/cloud_autofix.py) que comprueba entornos, registros, reinicia el gateway, revisa disco, copias de seguridad y procesos huerfanos, y escala el problema a un tablero cuando no lo resuelve solo.

## Las tres mejores ideas

1. **La ventana recuerda su sitio, incluso tras un crash.** La idea: cada ventana guarda su posicion en pantalla, su escritorio, y que trabajador, pestana o fichero estaba mostrando, de modo que al reabrir la aplicacion todo vuelve exactamente donde estaba. Por que es buena: convierte la disposicion de trabajo (la parte mas pessoal y menos recuperable de un escritorio) en estado persistente, y sobrevive al fallo mas comun de una app de escritorio. Es un patron que aplica a la Web UI de MegaDaemon: la `rust-core/src/webui.rs` podria persistir la disposicion de paneles y pestanas con el mismo criterio. Donde esta: la persistencia de la disposicion de ventanas en el cliente de escritorio y su restauracion al arrancar.

2. **El limite de uso como estado planificado, no como error.** La idea: el planificador trata la cuota agotada como una condicion esperada que se espera y se reintenta mas tarde, de modo que los agentes siguen trabajando en paralelo sin que el sistema se caiga ni avise por cada incidente. Por que es buena: es el caso general de todo daemon que usa cuentas con cuota (MegaDaemon lo tiene en `rust-core/src/quota_guard.rs` y `gasto_datos.rs`): la cuota es una senal que se integra en la planificacion, no una excepcion que se propaga. Donde esta: el planificador de tareas y la logica de espera por limite, junto con el indicador que pide atencion en la barra de menus.

3. **Exportar e importar el estado completo para mudarse de self-hosted a nube.** La idea: el producto ofrece un comando de exportacion y otro de importacion con destino, de modo que una instalacion local se convierte en una de la nube sin rehacer la configuracion. Por que es buena: en productos que compiten entre local y nube, la migracion sin friccion es la funcion que decide la conversion. Es tambien una disciplina de formato: si el estado se puede exportar a un fichero, esta versionado y es portable. Donde esta: los comandos de exportacion e importacion del cliente de linea de comandos y el formato del fichero exportado.

## Qué podría tomar MegaDaemon

- La **persistencia de la disposicion de la interfaz** encaja con `rust-core/src/webui.rs`: el panel de tareas, el visor de artefactos y el chat podrian recordar su disposicion en el movil y en el escritorio, de modo que el usuario vuelve a su sitio tras una interrupcion. Es el mismo motivo por el que `rust-core/src/state_dir.rs` guarda el estado de las sesiones.
- El **limite de cuota integrado en la planificacion** es directamente aplicable a `rust-core/src/task_scheduler.rs` y `job_queue.rs`: cuando el proveedor agota la cuota, la tarea no falla, se reprograma con un reasoned delay, y el usuario lo ve como un estado, no como un fallo.
- El **diagnostico automatico con escalado** (comprobar, reparar, y escalar a un tablero lo que no se arregla) es un patron util para `rust-core/src/cockpit_doctor.rs` y `doctor.rs`: el daemon comprueba su propio estado, repara lo mecanico y escala lo que requiere intervencion.

- **Puerto directo:** `crates/amux-server/src/api/layout_presets.rs` (`upsert`) -> `rust-core/src/webui.rs`.
- **Puerto directo:** `crates/amux-core/src/limits.rs` (`ExecutionLimits`) -> `rust-core/src/quota_guard.rs`.
- **Puerto directo:** `crates/amux-core/src/task_graph.rs` (`analyze`) -> `rust-core/src/task_sync.rs`.

## Riesgos


- **Licencia MIT + Commons Clause**: permiso de copia claro con una condicion, la licencia no concede el derecho a vender el software; la atribucion va al aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **Producto con componente de nube y apps propias**: el nucleo es Rust (bueno), pero el conjunto incluye un sitio de marketing, un panel de negocio, apps de iOS y un script de operacion en Python. La mayor parte del valor transferible esta en el nucleo y en las cuatro ideas de arriba, no en el producto.
- **Dependencia fuerte de CLIs de terceros y de cuentas de suscripcion**: el producto ejecuta Claude Code, Codex y Gemini CLI con las cuentas del usuario. Es exactamente el area donde MegaDaemon tiene historico de riesgo (Antigravity, cuentas baneadas por uso fuera del cliente). La idea de esperar por limites sin caer no implica Adoptar el resto.
- **tmux como dependencia**: el instalador pide tmux 3.2 y lo usa para la multiplexacion. En Android no hay tmux, asi que la idea de multiplexar sesiones tendria que apoyarse en `rust-core/src/movil/supervisor.rs`, que ya hace ese papel.
- **Riesgo de superficie**: un plano de control que puede lanzar agentes, escribir en repos y exponer una API remota es un objetivo de alto valor. La mitigacion (Tailscale, TLS con rcgen, JWT) hay que conservarla al tomar cualquier parte.
