# glave-ai/glave

- URL: https://github.com/glave-ai/glave
- License: Apache-2.0 | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 3094 files

## Que es

Un "Claude o ChatGPT que ejecutas tu", donde cada conversacion puede tener **un ordenador real detras**. Corre en tu maquina (macOS y Linux), es privado y funciona con cualquier modelo. El agente lee, escribe y ejecuta codigo en tus carpetas de proyecto **dentro de un sandbox**, pregunta antes de lo arriesgado, y un **juez pequeno deja pasar lo que parece arriesgado pero que el usuario pidio claramente**, para no cansar con preguntas. Threads por proyecto, cada uno en su rama de git, con memoria que puedes ver, editar y borrar. Y un detalle de seguridad muy importante: **los tokens se sellan y se entregan por uso, nunca se quedan tirados en la maquina**.

## Stack

- **Rust** (1448 .rs) en muchos crates: cli (la app y el servidor), acme (certificados), aws (con sigv4.rs, sts.rs, container.rs, keys.rs), azure, bucket, mas el nucleo y la web.
- **Web**: 648 .ts + 136 .html + 138 .scss en web/ (front sin framework pesado, construido con Node 22).
- **Aislamiento**: crates/cli/src/computer/fence.rs (la valla del sandbox) con sus tests.
- **Credenciales**: crates/cli/src/credentials/ con abilities.rs, asked.rs, check.rs, device.rs, people.rs y renewing.rs (con sus tests).
- **Instalacion**: instalador curl, instalador de servidor (install/server.sh) con --private (Tailscale), --public (dominio + Lets Encrypt) y --docker (Cloudflare Tunnel).
- **Empresa**: OIDC, Postgres, modelos por contrato de nube y agentes en Kubernetes; el diseno en specs/ y el plan en ROADMAP.md.
- **Docs**: SECURITY.md, NOTICE, CONTRIBUTING.md con "las reglas que sigue cada contribucion", AGENTS.md, about.toml/about.hbs (otro informe de licencias generado).

## Arquitectura

- crates/cli/src/
-   computer/fence.rs     la VALLA: que puede hacer el agente en el sandbox
-   credentials/           abilities, asked, check, device, people, renewing
-                         (la credencial tiene capacidades, se pide, se comprueba,
-                         se renueva; y se entrega POR USO)
-   connected/             connectors, flows, tokens (las conexiones externas)
-   connections/           servers.rs, token.rs
-   allocator.rs, awake.rs, asking.rs, capabilities.rs, credits.rs, data.rs,
-   gateway.rs, identity.rs, keys.rs, memory.rs, mcp.rs, mcp/own.rs, people.rs
- crates/acme/             el certificado (https.rs, order.rs, resolver.rs, kept.rs)
- crates/aws/              sigv4.rs, sts.rs, container.rs, keys.rs, endpoint.rs
- crates/azure/            workload.rs, endpoint.rs
- crates/bucket/           almacenamiento de objetos

## Las tres mejores ideas

### 1. El JUEZ: lo que parece arriesgado pero el usuario pidio claramente, pasa sin preguntar

**La idea.** El agente pregunta antes de lo arriesgado. Pero hay una segunda capa: **un juez pequeno que deja pasar las cosas que parecen arriesgadas y que el usuario pidio de forma clara**, "so it does not nag". Es un modulo con nombre propio (fence.rs) y con tests al lado (fence/tests.rs).

**Por que es buena.** Resuelve el fallo clasico del gate por permisos: un gate que solo dice "no" produce un agente inusable (el usuario apaga el gate), y uno que dice "si" a todo no protege nada. El juez es la **tercera via**: permite lo que el usuario quiso, sin perder la proteccion. Y es un modulo pequeno y testeable, que es como debe ser un juez.

**Donde esta.**
- crates/cli/src/computer/fence.rs (el juez) y crates/cli/src/computer/fence/tests.rs
- La frase en el README: "a small judge lets through the risky-looking things you clearly asked for, so it does not nag"
- crates/cli/src/capabilities.rs (las capacidades que el juez consulta)

### 2. Los tokens se SELLAN y se entregan POR USO: nunca quedan tirados en la maquina

**La idea.** "Tokens are sealed and handed out per use, never left lying on the machine." El modulo de credenciales tiene seis ficheros, cada uno con sus pruebas: abilities.rs (que puede hacer una credencial), asked.rs (la peticion de permiso al usuario), check.rs (la comprobacion), device.rs (la credencial atada a un dispositivo), people.rs (a quien pertenece) y renewing.rs (la renovacion).

**Por que es buena.** Es el modelo de credenciales mas maduro de la tanda, con la idea clave: **una credencial no es un string que se guarda, es un objeto con capacidades, con dueno, con caducidad y con una renovacion**. Y el "se entrega por uso" (y no "esta en disco") elimina la categoria entera de fugas por volcado de fichero.

**Donde esta.**
- crates/cli/src/credentials/{abilities,asked,check,device,people,renewing}.rs (y sus tests.rs)
- crates/cli/src/connections/token.rs y crates/cli/src/connected/tokens.rs
- crates/cli/src/keys.rs y crates/cli/src/identity.rs

### 3. El daemon solo para lo que es suyo: lo que el usuario quiere vivo, vive fuera

**La idea.** "What glave starts for a thread, a command or a tool server, ends with that thread or with glave; **something you mean to keep running belongs to launchd, systemd or Docker, which glave never stops**." Es una regla de propiedad del ciclo de vida, enunciada de forma explicita.

**Por que es buena.** Evita el fallo clasico de un daemon que se queda con procesos zombis y con servicios que nadie sabe quien gestiona. Para MegaDaemon, que ya tiene supervisor.rs, persistent_shell.rs y un problema medido de procesos que sobreviven al daemon, esta regla es **la que falta**: **el daemon solo gestiona lo que el daemon arranca, y nada mas**. Lo demas tiene un dueno explicito.

**Donde esta.**
- La seccion "Run it" del README (la regla enunciada)
- crates/cli/src/allocator.rs (la asignacion de recursos) y awake.rs
- crates/cli/src/computer/fence.rs (la valla que delimita que puede hacer el proceso del agente)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/tool_policy.rs + rust-core/src/credenciales.rs + rust-core/src/api_registry.rs + rust-core/src/supervisor.rs.**

1. **El juez de lo "claramente pedido".** tool_policy.rs tiene CapabilityClass y decide. La idea de glave: **un segundo nivel que distingue "el usuario quiere esto" de "esto es peligroso en abstracto"**. Concretamente, si la peticion del jefe a una tool viene dentro de una cadena que ya contiene una peticion explicita del mismo tipo (por ejemplo, "descompila este APK" seguido de "extrae la cadena X"), el juez la deja pasar sin interrumpir. Es un gate con contexto, y el contexto es la peticion del usuario. Con un modulo propio (rust-core/src/tool_policy/judge.rs) y sus tests, es un cambio acotado y de alto impacto en la usabilidad.
2. **La credencial como objeto con capacidades, dueno y renovacion.** credenciales.rs y api_registry.rs de MegaDaemon guardan claves. La idea: **cada credencial es un objeto con capacidades declaradas, con dueno, con caducidad y con una renovacion**, y se entrega por uso (no se deja en disco en claro). Esto conecta directamente con api_key.rs, secretos.rs y con el problema medido del proyecto (la key del daemon buscando en una ruta distinta de la del instalador, con 403). Una credencial con dueno y ruta de renovacion declarada evita esa clase de fallo.
3. **La regla de ciclo de vida del daemon.** MegaDaemon tiene supervisor.rs, persistent_shell.rs y el caso medido de que el motor local estaba CAIDO porque nadie lo levantaba: el supervisor de shell lo hacia, el supervisor de Rust no. La regla de glave: **el daemon arranca solo lo suyo y lo para cuando debe; lo demas (tunnels, relays, servicios que el usuario quiere vivos) tiene un dueno explicito y vive fuera**. Escribir esa regla en la cabecera de supervisor.rs convertira el bug medido en una invariante.

**Extra reutilizable:** el principio de que el servidor no tiene permisos de nube propios (el README cita el caso #421: los comandos que glave ejecuta en el servidor podrian usar el rol IAM de la maquina) es una leccion de seguridad de primera clase: **el proceso que ejecuta codigo de un agente no debe heredar credenciales del host**. Para MegaDaemon, que ejecuta codigo en un movil y en un PC, la version aplicable es: el proceso que ejecuta acciones del agente no debe tener los permisos del daemon padre.

**Puerto directo:**

- `crates/cli/src/computer/fence.rs` (`fence`) -> `rust-core/src/tool_policy.rs`.
- `crates/cli/src/credentials/abilities.rs` (`abilities`) -> `rust-core/src/secretos.rs`.
- `crates/cli/src/credentials/renewing.rs` (`renewing`) -> `rust-core/src/secretos.rs`.
- `crates/cli/src/allocator.rs` (`allocator`) -> `rust-core/src/supervisor.rs`.

## Riesgos

- **Licencia Apache-2.0**: permiso de copia claro; puerto directo, con la cabecera NOTICE y la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **3094 ficheros, 0 stars, y el propio README dice "Early... it is young. Expect rough edges and changes."**: la envergadura es enorme para un producto en estado temprano. La profundidad de lectura por modulo no es posible en esta tanda; lo que se documenta es lo que la estructura del repo permite confirmar.
- **El contexto es un producto de empresa (OIDC, Postgres, Kubernetes, multi-tenant)**: la mitad de lo que hace no aplica a un daemon personal. Y el caso de uso (agente que trabaja en tu repositorio) es distinto del de MegaDaemon (agente que hace RE sobre un dispositivo).
- **El nucleo de sandbox (fence.rs) es macOS y Linux**: en Android, el aislamiento es otro (SELinux, namespaces de Android). Lo transferible es la idea del juez y la regla de ciclo de vida, no el mecanismo.
- **El repo declara cifrado pero con huecos honestos**: "messages, files, memories, secrets are encrypted there; **ids and times are not yet**". La honestidad es buena, pero el estado de cifrado real debe verificarse antes de tomar la idea como referencia.
