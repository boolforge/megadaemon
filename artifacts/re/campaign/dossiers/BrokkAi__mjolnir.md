# BrokkAi/mjolnir

- URL: https://github.com/BrokkAi/mjolnir
- License: GPL-3.0 | Language: Rust + Go | Stars: 125 | Last push: 2026-12-03
- Size: 6440 files (árbol HEAD; 2205 en .agents/, 1935 en go/, 577 en mj-core/, 147 en mj-tui/, 139 en mj-worker/)

## Que es
Dashboard de terminal y servicio en segundo plano para ejecutar muchos agentes de codificacion a la vez (Claude Code, Codex, Kimi Code, Grok Build, Muse Code, OpenCode, DSH y Antigravity) y mantenerlos trabajando cuando te vas.
Cada sesión corre en tu portátil, en un contenedor, en cualquier maquina accesible por SSH o en EC2, y **sobrevive al cierre de la terminal**: te despegas, cierras la ventana o reinicias el daemon y el agente sigue; luego te reenganchas donde lo dejaste.
Una sesión puede pasar a otra cuenta, otro agente o otra maquina sin empezar de cero, y la sesión se **checkpointea y verifica antes de desmontar nada**.
Va dirigido a quién trabaja en varios repositorios con varias suscripciones y necesita que el trabajo continue sin su presencia.

## Stack
- **Rust** con muchos binarios y crates: mj-core, mj-daemon, mj-worker, mj-controller, mj-store, mj-session-runtime, mj-targets, mj-accounts, mj-checkpoint, mj-microvm, mj-transcript, mj-tui, mj-chat, mj-server, mj-cli, mj-client.
- **Go** en un árbol de 1935 ficheros (la parte de worker/servicios).
- **Web UI** accesible desde el móvil por Tailscale, además del dashboard de terminal.
- Targets de ejecución: directorio local, Docker, Podman, contenedor de Apple, host Linux por SSH o instancia EC2.
- API HTTP y un modo **ACP** para editores (mj acp).
- Se pueden instalar binarios por release, npm o un script de instalación propio.

## Arquitectura
- **Sesiones que sobreviven al terminal**: detach, cierre de ventana o reinicio del daemon; el agente continua y se reanuda donde se quedó (mj-daemon, mj-session-runtime, mj-store).
- **Aislamiento por defecto**: cada sesión trabaja en su propio checkout, para que los agentes no se pisen entre si ni con tu árbol de trabajo.
- **Delegación entre agentes**: una sesión puede repartir trozos de su trabajo a sesiones subagente en un modelo más barato o más fuerte, en cualquier target, y recoger sus informes.
- **Mudanza de trabajo con checkpoint verificado**: cambiar de cuenta, de Codex a Claude Code o del portátil a EC2 exige checkpoint y verificación antes de desmontar nada (mj-checkpoint).
- **Revisores independientes**: revisores en otro proveedor cuando hay uno disponible, que comprueban el trabajo ya comprometido y reportan hallazgos.
- **Memoria de proyecto compartida** entre sesiones y maquinas.
- **Cuotas y capacidad en una vista** (mj quota, mj hosts): varias cuentas por agente, cuota restante de suscripcion y capacidad de los hosts; una sesión que agota su límite puede reanudarse sola tras el reinicio.
- **Privacidad declarada de forma explícita**: por defecto se envia texto reciente de conversacion a un clasificador alojado (Jev, el GLiDE de Fastino, alcanzado por un proxy de Brokk) para distinguir si el agente espera al usuario o ha terminado; se puede desactivar en Settings o en config.toml, y la configuración lista todo lo que sale de la maquina.
- **Clasificador de atención como código** (scripts/attention-live-*.py): una funcion de decisión que convierte probabilidades en acciones (recover_quota, await_input, retry_provider) con umbrales FLOOR y cortes por versión, con un techo de democion en la versión 2; además redacta cadenas alfanumericas largas de 24 o más caracteres conservando los identificadores, y **conserva el orden de claves registrado** porque el clasificador puede serializar objetos en texto de modelo, de modo que objetos estructuralmente iguales no tienen por que dar puntuaciones iguales (la canonica para el hash usa claves ordenadas, el fichero no).
- **Higiene de scripts de build** (mj-core/build.rs): ese script **no debe leer Git**, porque todas las crates dependen de el y Cargo recompila la dependencia cuando el build script se vuelve a ejecutar, de modo que seguir HEAD recompilaria el workspace tras cada commit; la revisión y el digest de entradas se compilan en el crate mj-build-id, del que solo dependen los programas.
- **Pila de Windows** (mj-cli/build.rs): el hilo principal sondea futuros enteros; Linux y macOS dan 8 MiB de pila, pero Windows reserva 1 MiB por defecto y un daemon-run de depuración desborda antes de servir, así que se pide explícitamente el mismo 8 MiB.
- **SPA embebida en Rust puro** (mj-server/build.rs): el crate se pública en crates.io y se compila en jobs sin Node, así que el script solo usa std::fs, nunca invoca npm, y comprueba que exista index.html en el dist.

## Las tres mejores ideas
1. **Checkpoint verificado antes de desmontar, para poder mover el trabajo entre cuentas, agentes y maquinas.** Cambiar una sesión de tu cuenta personal a la de trabajo, de Codex a Claude Code o del portátil a EC2 exige chackpointar y **verificar** antes de tirar nada. *Por que es buena:* la mudanza de sesión es la operación que más duele cuando sale mal (sesión perdida, trabajo duplicado, rama sucia). Con un checkpoint verificado, el peor caso es repetir trabajo, no perderlo. *Donde esta:* mj-checkpoint y el flujo de mudanza de la sesión.
2. **Un clasificador de atención como código con versionado de reglas y redaction, en vez de un prompt libre.** La decisión (await_input, recover_quota, retry_provider) se toma con umbrales FLOOR y cortes por versión, y hay un techo de democion cuando la probabilidad de "input requerido" es baja; además la redacción de cadenas largas se aplica antes de salir de la maquina. *Por que es buena:* "el agente espera a que yo haga algo" es la senal que más afecta a la experiencia de un orquestador, y decidirla con reglas versionadas y auditables es mejor que decidirla con un modelo opaco. *Donde esta:* scripts/attention-live-score.py (los umbrales y la tabla de etiquetas), scripts/attention-live-corpus.py (las acciones derivadas) y scripts/attention-live-glide.py (la redacción y el hash canonico).
3. **La disciplina de build scripts: si todos dependen de ti, no leas Git.** El build script de mj-core esta prohibido leer Git precisamente porque Cargo recompila las dependencias cuando un build script se rerunea, y el commit y el digest de entradas se compilan en un crate aparte (mj-build-id) del que solo dependen los programas. *Por que es buena:* es un fallo de rendimiento de compilación clasico y muy costoso en monorepos; la regla de "el build script no toca Git" es una invariante barata de declarar. *Donde esta:* mj-core/build.rs (el comentario que lo prohibe) y mj-build-id/build.rs (la lectura de .git/HEAD, siguiendo commondir y worktrees).

Extra: la **petición explícita de pila de 8 MiB en Windows** con el motivo (1 MiB por defecto desborda el daemon-run de depuración) es el tipo de detalle de portabilidad que solo aparece cuando alguien lo ha suffered.

## Qué podría tomar MegaDaemon
- **rust-core/src/agent_core.rs + rust-core/src/delegate.rs + rust-core/src/subagentes.rs**: la idea de la **delegación entre agentes con modelo distinto y recoleccion de informes** es casi la misma que ya tiene MegaDaemon en delegate.rs; lo que se toma del otro lado es la **mudanza de sesión con checkpoint verificado**, para poder mover una sesión de Antigravity a Codex o entre maquinas sin perder el hilo. Concreto: en agent_core.rs, un "handoff" que chackpointea, verifica y solo entonces desmonta.
- **rust-core/src/snapshot.rs + rust-core/src/store_manager.rs**: la idea del **checkpoint verificado antes de desmontar** encaja con el sistema de snapshots de MegaDaemon: cualquier operación que destruya estado (migrar de runtime, cambiar de maquina, rotar credenciales) debería pasar por snapshot + verificación previa.
- **rust-core/src/agent_digest.rs + rust-core/src/quota_guard.rs**: la idea del **clasificador de atención con reglas versionadas** es una alternativa interesante al prompt libre para decidir si un agente espera accion: en MegaDaemon, el digest de agente y el panel de la Web UI podrían clasificar el estado de cada subagente (esperando, trabajando, bloqueado por cuota, error transitorio) con umbrales explicitos y versionados.
- **rust-core/src/telemetria.rs + rust-core/src/secretos.rs**: la idea de **declarar en la configuración todo lo que sale de la maquina y poder desactivarlo** es un requisito de confianza que MegaDaemon debería cumplir: si su motor de mejora envia transcripciones a un clasificador externo, eso debe ser visible y desactivable.
- **rust-core/src/antigravity_bridge.rs + rust-core/src/antigravity_sessions.rs**: la idea de **aislar por checkout** (cada sesión en su propio checkout) es la misma que ya se ve en otros repos del lote y encaja con el trabajo de MegaDaemon sobre Android y RE: dos agentes no deben compartir el árbol de trabajo.

- **Licencia GPL-3.0**: **puerto directo** a rust-core/src/ permitido; el fichero portado conserva la cabecera GPL-3.0 y su aviso, y el conjunto enlazado queda copyleft (hay que decirlo en la licencia del daemon).

**Puerto directo:**

- `mj-checkpoint/src/checkpoint.rs` (`NativeCheckpointState`) -> `rust-core/src/agent_core.rs`.
- `scripts/attention-live-score.py` (`final_labels`) -> `rust-core/src/snapshot.rs`.
- `mj-build-id/build.rs` (`git_revision`) -> `rust-core/src/agent_digest.rs`.

## Riesgos
- **Licencia GPL-3.0**: **puerto directo** a rust-core/src/ permitido; el fichero portado conserva la cabecera GPL-3.0 y su aviso, y el conjunto enlazado queda copyleft (hay que decirlo en la licencia del daemon).
- **Enorme superficie**: 6440 ficheros, con un árbol Go de 1935 y 2205 ficheros de .agents; es un producto de organización.
- **Clasificador alojado por defecto**: enviar conversaciones a un servicio de terceros es un riesgo de privacidad y de condiciones de servicio, aun siendo desactivable y declarado. Cualquier trasplantar a MegaDaemon tiene que decidir esto explícitamente antes.
- **Dependencia fuerte de CLIs de terceros** (Claude Code, Codex, Kimi Code, Grok Build, Muse Code, OpenCode, DSH, Antigravity): cada uno con su formato de sesión y su CLI.
- **Complejidad operativa**: daemon, worker, controller, store, checkpoint, microvm, cuentas, targets y CLI son muchos componentes con estados persistidos; la superficie de fallo es grande.
