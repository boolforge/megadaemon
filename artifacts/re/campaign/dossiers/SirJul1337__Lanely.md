# SirJul1337/Lanely

- URL: https://github.com/SirJul1337/Lanely
- License: MIT | Language: Rust | Stars: 1 | Last push: 2026-11-30
- Size: 98 files

## Que es

Un tablero para agentes de IA que corres en tus propias maquinas. Es **un solo programa (lanely) con dos trabajos**: el **hub** sirve el tablero, autentica a la gente y responde a las apps de IA (Claude, ChatGPT, Cursor) por MCP, y **nunca ejecuta agentes**; un **runner** en cada maquina se **conecta hacia fuera** al hub, ejecuta cada tarea en su propio git worktree, y **comprueba cada llamada a herramienta contra las reglas de ESA maquina**. Desde el movil se ve el tablero y se acepta lo que pida permiso.

## Stack

- **Rust** (32 .rs) en tres crates: crates/hub (auth, chat, db, hub, mcp, notify, oauth, passkey, signing, social, store, totp, waitlist), crates/runner (adapters, config, deploy, facts, git, limits, policy, trust) y crates/protocol (seal.rs, sign.rs).
- **Web del hub**: crates/hub/web/ con app.js, index.html, manifest.webmanifest, sw.js (PWA) y setup.md.
- **MFA y passkeys**: crates/hub/src/totp.rs y passkey.rs.
- **Protocolo firmado y sellado**: crates/protocol/src/sign.rs y seal.rs.
- **Despliegue**: Dockerfile, docker-entrypoint.sh, scripts/build-all.ps1.
- **Scripts de verificacion**: scripts/security-check.py, scripts/signing-check.py, scripts/chat-check.py, scripts/labels-check.py.
- **Integracion de shell**: integrations/omarchy/ con Panel.qml.
- **Docs**: docs/DESIGN.md, docs/HOSTING.md, docs/SIGNING.md, docs/ENCRYPTION.md.

## Arquitectura

- crates/hub/       el hub: tablero, cuentas, OAuth, passkeys, TOTP, MCP, firmas
- crates/runner/    el runner: adapters (Claude Code, Codex, Gemini), deploy (el
-                   worktree por tarea), facts, git, limits, policy, trust
- crates/protocol/  el protocolo entre hub y runner: sign.rs, seal.rs
- integrations/omarchy/  integracion con un shell (Panel.qml)

## Las tres mejores ideas

### 1. El runner CONECTA HACIA FUERA: el hub nunca abre un puerto hacia las maquinas del usuario

**La idea.** El runner "connects out to the hub". El hub es el unico que escucha (y lo hace con control de acceso: solo esta PC, red local u online). Las maquinas del usuario **no aceptan conexiones entrantes**. Y cada llamada a herramienta que el runner hace **se comprueba contra las reglas de ESA maquina**, no contra las del hub (runner/policy.rs, runner/limits.rs, runner/trust.rs).

**Por que es buena.** Invierte el modelo de confianza: el componente que tiene los recursos (la maquina del usuario) es el que tira del hilo y el que aplica sus propias reglas. Asi, un hub comprometido no puede ampliar los permisos de una maquina. Es una separacion de privilegios bien puesta, y es el patron correcto para un daemon que actua sobre el dispositivo de alguien.

**Donde esta.**
- crates/runner/src/{policy.rs,limits.rs,trust.rs} (las reglas por maquina)
- crates/runner/src/adapters.rs (los adaptadores de agente, que se ejecutan localmente)
- crates/protocol/src/{sign.rs,seal.rs} (el protocolo firmado)
- La seccion "Add more machines" del README (el comando join con el codigo)

### 2. El codigo de emparejamiento: un solo uso, con caducidad, y con penalizacion por intentos

**La idea.** "The code works once, for 10 minutes. It cannot be used to replace a machine the board already has." Y del lado del telefono: "Scanning it signs that phone in, once, within 10 minutes" y "**Ten wrong codes from one address lock it out for 10 minutes**."

**Por que es buena.** El emparejamiento por codigo corto es comodo, pero necesita tres limites: un uso, una caducidad y una penalizacion por fuerza bruta. Los tres estan ahi. La penalizacion por direccion es el detalle que evita el ataque de fuerza bruta sin molestar al usuario legitimo.

**Donde esta.**
- La seccion "Start on one PC" y "Add more machines" del README (las tres reglas)
- crates/hub/src/auth.rs (la validacion del codigo y el bloqueo por intentos)
- crates/hub/src/totp.rs (el segundo factor) y passkey.rs

### 3. La cola que espera a la maquina: una tarea dirigida a un PC apagado ESPERA, no falla

**La idea.** "A task for a machine that is offline waits in **Queued** and starts when the machine connects." La cola es por maquina, y el estado Queued es un estado de primera clase, no un error. Ademas, el runner ejecuta **cada tarea en su propio git worktree** (runner/deploy.rs, runner/git.rs), de modo que dos tareas en la misma maquina no se pisan.

**Por que es buena.** Convierte la ausencia de una maquina en un estado normal del sistema, con su propia semantica y su propia visibilidad. Y el worktree por tarea es la misma idea que aplican Troupe, Girard y Octopus de forma independiente: **es el patron correcto para ejecutar agentes en paralelo sobre el mismo repositorio**.

**Donde esta.**
- crates/runner/src/deploy.rs (el despliegue de la tarea con su worktree) y git.rs
- crates/hub/src/store.rs y db.rs (la cola y su estado)
- La seccion "Add more machines" del README (el estado Queued)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/daemon_socket.rs + rust-core/src/service_identity.rs + rust-core/src/tool_policy.rs + rust-core/src/task_scheduler.rs.**

1. **El daemon tira del hilo hacia el cliente, no al reves.** MegaDaemon tiene hoy la cadena movil, tunnel, relay y agentes, con problemas medidos (el tunnel que daba NXDOMAIN, el 403 por la key en una ruta distinta). La idea de Lanely, aplicada al caso de MegaDaemon: **el componente que tiene el recurso (el movil) mantiene la conexion con el hub y el hub no acepta conexiones entrantes al movil**. Con service_identity.rs y la firma de los mensajes (sign.rs y seal.rs), el hub podria autenticar al movil y no al reves. Esto elimina de raiz una clase de problemas de red.
2. **Cada llamada a herramienta se comprueba contra las reglas de ESA maquina.** tool_policy.rs define las CapabilityClass en el daemon. La idea: **las reglas viven tambien en el cliente (el movil), y el gate final se evalua ahi**. Con el patron de firma (el runner firma, el hub verifica), el movil puede demostrar que aplico sus propias reglas. Es defensa en profundidad con una frontera criptografica, no solo logica.
3. **La tarea dirigida a una maquina apagada ESPERA, con su propio estado.** task_scheduler.rs y job_queue.rs de MegaDaemon podrian tener un estado **Queued** explicito por destino (por ejemplo, este APK se analisara en el PC cuando conecte), en vez de fallar o quedarse en un limbo. Es un cambio pequeno de semantica de cola que evita la perdida de trabajo.

**Extra reutilizable:** los scripts de verificacion del repo (security-check.py, signing-check.py, chat-check.py, labels-check.py) son checks por categoria ejecutables, que es exactamente el patron de los hooks deterministas de claude-code-config aplicado a la seguridad y a las etiquetas de i18n. Para MegaDaemon, que tiene un gate de language e i18n, un check de que las etiquetas de la UI son consistentes es un check natural.

**Puerto directo:**

- `crates/runner/src/policy.rs` (`policy`) -> `rust-core/src/tool_policy.rs`.
- `crates/protocol/src/sign.rs` (`sign`) -> `rust-core/src/service_identity.rs`.
- `crates/runner/src/deploy.rs` (`deploy`) -> `rust-core/src/task_scheduler.rs`.
- `crates/hub/src/auth.rs` (`auth`) -> `rust-core/src/coordination.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **1 star, sin topics, y el propio README dice que es un preview v0.1 cuya seccion Status dice que se ha probado y que no**: sin validacion externa; la parte de seguridad (firmas, cifrado, passkeys) esta declarada pero no verificada por esta tanda.
- **Producto de hub multi-usuario**: la cuenta, el TOTP, el passkey, la lista de espera y el bloque social son de una aplicacion multi-tenant. MegaDaemon es un daemon personal: la mayor parte de esa capa no aplica.
- **El cambio de arquitectura (conexion saliente) tiene un coste**: el movil tendria que mantener la conexion y el heartbeat, con el coste de bateria correspondiente. El README de CodexUsageBar expone el problema del trafico de fondo en un movil, y OpenGateway prohibe explicitamente el trafico no solicitado. **El patron de conexion saliente debe llevar su politica de trafico de fondo**, si no, se cambia un problema de red por uno de bateria.
- **Riesgo de copiar la forma sin el fondo**: sin el protocolo firmado (sign y seal) y las passkeys, la conexion saliente sola no aporta seguridad; es solo una inversion de roles.
