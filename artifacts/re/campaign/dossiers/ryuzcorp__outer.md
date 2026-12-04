# ryuzcorp/outer

- URL: https://github.com/ryuzcorp/outer
- License: Apache-2.0 (partes derivadas de Noite, tambien Apache-2.0, con NOTICE) | Language: Rust | Stars: 1 | Last push: 2026-12-03
- Size: 654 files

## Que es

Una PaaS donde **tu agente construye la app y Outer la ejecuta**: el agente se conecta por MCP, escribe el codigo de la app y lo sube; Outer lo construye y lo sirve en un subdominio en segundos, con base de datos, registro, correo y un enlace compartible. El README define tres terminos que se usan en todas partes: **App** (la web app que el agente construyo, no listada por defecto), **Agent** (el agente conectado por MCP) y **Deploy** (un cambio publicado, que siempre informa de su resultado).

## Stack

- **Rust** (146 .rs) + TypeScript (117) + MDX (175) para la web, SQLite con migraciones numeradas (21 ficheros .sql en crates/outer/migrations/).
- **Cloudflare**: D1, KV, Durable Objects, R2, queues, cron y realtime (src/cloudflare.rs).
- **Git**: src/git/ (commit.rs, drafts.rs, export.rs, format.rs, local.rs, manifest.rs, symbol.rs).
- **Fleet**: src/fleet/ con cgroups.rs, egress.rs, health.rs, manager.rs, nft.rs, sandbox.rs, supervisor.rs.
- **Hooks git**: .githooks/pre-commit (comprueba credenciales vivas, migraciones, pins y landings) y .githooks/pre-push (clippy y build web).
- **Crate de guards propio**: crates/outer-guards/.

## Arquitectura

- crates/outer/src/
-   deploy/         check.rs, manifest.rs, migrate.rs, pipeline.rs   el deploy como pipeline
-   fleet/          cgroups, egress (nft), health, manager, sandbox, supervisor
-   apps/           always_on, delete, domains, local, rename, serving, slug
-   auth/           attribution, cimd, disposable, email, limits, oauth, pages, tokens
-   billing/        downgrade, stripe
-   git/            commit, drafts, export, format, local, manifest, symbol
-   http/           console, console_admin*, console_billing, badge, client_ip, c_js.js
-   access.rs, accounts.rs, age.rs, alerts.rs, browser.rs, cron.rs, d1_backup.rs,
-   collaborators.rs, cookies.rs, handoff.rs, config.rs, db/mod.rs
- crates/outer/migrations/0001_init.sql ... 0009_signup_attribution.sql
- crates/outer-guards/   los guards en un crate aparte

## Las tres mejores ideas

### 1. El deploy como objeto con TRES resultados, uno de ellos "blocked con las lineas exactas a arreglar"

**La idea.** Cada cambio espera su deploy y **siempre informa**: "success" con la URL, "failed" con la cola del log, o "blocked" con **las lineas exactas que hay que arreglar**. El README lo formula como un concepto de primer orden ("Deploy: one shipped change. Every change waits for its deploy and reports back...").

**Por que es buena.** Es un resultado de operacion bien disenosado. La mayoria de los pipelines devuelven exito o error; el tercer estado, "bloqueado con el arreglo", es el que evita el ciclo de "fallo -> el agente adivina -> reintento -> fallo". Y obliga al que implementa a **preparar el diagnostico** en vez de dejar que el consumidor lo infiera.

**Donde esta.**
- crates/outer/src/deploy/{check.rs, pipeline.rs, manifest.rs, migrate.rs}
- El MCP que reporta el estado del deploy al agente
- docs: la seccion "Core concepts" del README define los tres estados

### 2. Un crate de guards aparte, y hooks de git que comprueban credenciales vivas, migraciones, pins y landings

**La idea.** Los guards viven en crates/outer-guards/ (un crate propio, no un modulo). Y el pre-commit de .githooks/ comprueba los ficheros Rust y shell preparados, **busca credenciales vivas**, y ejecuta las comprobaciones de migracion, pin y landing cuando se cambian esas rutas. El pre-push corre clippy y el build web. Y deploy/release.sh **exige CI verde para el commit exacto que se empuja a main**.

**Por que es buena.** Es una defensa en capas donde cada capa comprueba algo distinto: el codigo (clippy), el secreto (credenciales vivas), el esquema (migraciones), la dependencia (pins), el aterrizaje (landings), y la publicacion (CI verde del commit exacto). Y el crate separado hace que los guards se puedan ejecutar sin el resto del daemon, que es exactamente lo que hace MegaDaemon con crates/gates/.

**Donde esta.**
- crates/outer-guards/src/lib.rs
- .githooks/pre-commit, .githooks/pre-push
- deploy/release.sh (la condicion de CI verde sobre el commit exacto)
- El README explica como activarlo con git config core.hooksPath .githooks

### 3. El fleet: una flota de sandboxes con egress controlado por nftables, cgroups, health y supervisor

**La idea.** Un directorio fleet/ con cgroups (limite de recursos), egress (reglas de nftables), sandbox, health, manager y supervisor. Es decir: cada app que se despliega corre en un entorno con **salida de red acotada por reglas**, limite de recursos y supervision.

**Por que es buena.** Es el patron correcto para "ejecutar codigo que escribio un agente": no confiar en el codigo, acotar el entorno. Y los componentes estan separados por responsabilidad (red, recursos, salud, ciclo de vida), que es lo que hace que se puedan razonar por separado.

**Donde esta.**
- crates/outer/src/fleet/{sandbox.rs, egress.rs, nft.rs, cgroups.rs, health.rs, manager.rs, supervisor.rs}
- src/apps/serving.rs y src/apps/always_on.rs (el ciclo de vida de la app servida)

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/sandbox_linux.rs + rust-core/src/script_sandbox.rs + crates/gates/ + rust-core/src/deploy (o el equivalente del release).**

1. **Los tres estados del deploy, aplicados al daemon.** MegaDaemon tiene su propio pipeline de despliegue (install_megadaemon.sh, tools/acceptance_release.sh, deploy/). Adoptar el resultado de tres estados: **success** (con la URL o la ruta), **failed** (con la cola del log) y **blocked** (con las lineas exactas a arreglar). Con el agente_motor.rs como consumidor, el agente recibiria una instruccion accionable en lugar de un error generico. Esto es coherente con la honestidad que ya exige el modulo: "un fallo disfrazado de respuesta" esta prohibido; un fallo con el arreglo es una respuesta.
2. **El crate de guards y el pre-commit por categoria.** MegaDaemon ya tiene crates/gates/ como libreria sin dependencias, ejecutada en proceso y como binario. Adoptar la disciplina de Outer: **una capa de checks que se ejecuta en el hook de git** (no solo en CI), y que compruebe por categoria lo que corresponda a los ficheros tocados (migraciones, pins, aterrizajes). El beneficio es que el error se ve ANTES del push, no despues del merge: dado el patron medido en MegaDaemon de "los merges en masa revierten el trabajo ya integrado", un gate en el hook local es una barrera real.
3. **El fleet con egress acotado.** MegaDaemon tiene sandbox_linux.rs y script_sandbox.rs, y su riesgo conocido es que "el sandbox es solo EGRESS" (nota del proyecto). La idea de Outer: **cada ejecucion aislada con reglas de red propias (nftables), limites de recursos (cgroups), salud y supervisor**. Es el patron que permitiria que el motor ejecutase codigo generado por un agente sin riesgo para el host. Dado que el motor de RE de MegaDaemon ya ejecuta descompiladores y hooks, esta es la diferencia entre "puede" y "no se puede".

**Extra reutilizable:** el par de hooks (pre-commit que busca credenciales vivas + pre-push que corre clippy) es barato y esta alineado con el trabajo de MegaDaemon sobre push protection y secretos (crates/redact, secrets.rs). Y "release.sh exige CI verde del commit exacto" evita publicar un commit que nadie ha verificado.

**Puerto directo:**

- `crates/outer/src/deploy/check.rs` (`check`) -> `rust-core/src/agent_motor.rs`.
- `crates/outer/src/deploy/pipeline.rs` (`pipeline`) -> `rust-core/src/agent_motor.rs`.
- `crates/outer-guards/src/lib.rs` (`guards`) -> `crates/gates/`.
- `crates/outer/src/fleet/egress.rs` (`egress`) -> `rust-core/src/sandbox_linux.rs`.

## Riesgos

- **Licencia Apache-2.0**: permiso de copia claro; puerto directo, con la cabecera NOTICE y la atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **1 star, sin topics, open beta**: producto en beta, con signup abierto. La validez de los patrones (los tres estados del deploy, los guards por categoria, el fleet) es teorica.
- **Cloudflare Workers / D1 / Durable Objects**: la arquitectura es de una PaaS serverless; MegaDaemon corre en un movil Android y en un PC. El patron de fleet es transportable, la implementacion (nftables, cgroups) es de servidor Linux con privilegios.
- **Producto de hosting, no de RE**: Outer no tiene nada de ingenieria inversa ni de agentes de analisis; su valor para MegaDaemon esta en las tres ideas de operacion, no en el dominio.
- **Riesgo de copiar la forma sin el fondo**: un "fleet" con egress y cgroups en un daemon que corre en un movil sin privilegios es imposible. Lo que es realista extraer ya es el patron de los tres estados y el de los guards por categoria.