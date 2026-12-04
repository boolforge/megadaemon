# roundup-app/roundup

- URL: https://github.com/roundup-app/roundup
- License: MIT | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 5894 files

## Que es

Un "workbench" de Claude Code: terminales, agentes, tareas y scratchpads en una sola herramienta, extensible, macOS por ahora, sin cuentas ni sincronizacion ni telemetria. El estado del repo es "WIP: UNDER HEAVY DEVELOPMENT" (lo dice la descripcion del repo), aunque el daemon, el CLI (rup) y la app macOS ya corren. La parte mas interesante del repo no es el producto: es el **sistema de trabajo con agentes** que lleva dentro, y la disciplina documental que lo sostiene (GLOSSARY.md, docs/architecture.md, docs/extension-interface.md y una carpeta .agents/ con skills y datos compartidos).

## Stack

- **Rust** (1160 .rs) + TypeScript (1302) + TSX (842), workspace Cargo con crates/desktop/ y demas.
- **SQL**: 143 ficheros .sql.
- **Producto**: daemon (rupd) + CLI (rup) + app macOS; se apoya en herdr-core (0.1.21+) instalado aparte.
- **Agentes**: .agents/ con skills por carpeta (SKILL.md + references/ + scripts/ + agents/openai.yaml), mas .agents/data/ con datos compartidos.
- **Instalacion**: releases con canales stable y dev, binarios aarch64, actualizacion desde Settings.
- **Docs**: docs/architecture.md, docs/wireframes.md, docs/extension-interface.md, GLOSSARY.md.

## Arquitectura

- .agents/
-   builder.md, conflict.md, screen.md, design-critic.md   (roles)
-   data/gates.md, data/harness.md, data/journey.md, data/pr.md, data/work.md  (DATOS COMPARTIDOS)
-   skills/<nombre>/SKILL.md + references/ + scripts/ + agents/openai.yaml
- docs/            architecture.md, wireframes.md, extension-interface.md
- GLOSSARY.md     (cada termino lo define el escenario que lo introduce)
- crates/         desktop y demas (1160 rs, 1302 ts)
- (143 ficheros .sql, 829 markdown)

## Las tres mejores ideas

### 1. El GLOSSARIO donde el escenario que introduce un termino es quien lo define

**La idea.** El repo tiene un GLOSSARY.md con la regla explicita: "Terms are named in GLOSSARY.md; the scenario that introduces a term defines it." Es decir, no hay un diccionario abstracto al principio del proyecto: cada termino aparece definido en el escenario (la historia de uso) que lo introduce.

**Por que es buena.** Es el antidoto contra el glosario que se desincroniza: si el termino solo existe cuando alguien lo usa, no puede quedar huerfano. Y hace que el vocabulario del dominio crezca con el producto en vez de precederlo.

**Donde esta.**
- GLOSSARY.md (raiz del repo)
- La misma disciplina aparece en el Agent Skills de OpenAI: .agents/skills/domain-modeling/GLOSSARY-FORMAT.md

### 2. Los datos compartidos del agente (.agents/data/) como fuente unica, separados de las skills

**La idea.** El repo separa tres cosas que suelen mezclarse: los **datos** (gates.md, harness.md, journey.md, pr.md, work.md), las **skills** (SKILL.md con referencias y scripts) y los **roles** (builder.md, conflict.md, screen.md, design-critic.md). Los datos son la materia prima comun; las skills son recetas; los roles son perspectivas.

**Por que es buena.** Evita el efecto "cada agente re-inventa la definicion de gate": hay una sola definicion de que es un gate y de que es un journey, y las skills la referencian. Es exactamente la disciplina que un gate de la biblioteca crates/gates/ de MegaDaemon necesita para escalar a docenas de agentes.

**Donde esta.**
- .agents/data/gates.md, .agents/data/harness.md, .agents/data/journey.md, .agents/data/pr.md, .agents/data/work.md
- .agents/skills/<nombre>/SKILL.md (con references/, scripts/ y agents/openai.yaml que declara que modelo usar)
- .agents/builder.md, .agents/conflict.md, .agents/screen.md, .agents/design-critic.md

### 3. El fork de DATOS para poder tener Stable y Dev a la vez, con la misma app

**La idea.** Stable y Dev se instalan uno al lado del otro y **nunca comparten datos**. El mecanismo es explicito: rup data fork ~/.roundup/forks/dev --name Dev --colour violet, que copia los datos vivos a traves del daemon de Stable (su socket no lo encuentra una shell normal: no Daemon answered at ~/.roundup/rupd.sock; echo $RUPD_SOCKET imprime la ruta).

**Por que es buena.** Es la separacion entre *codigo* y *datos* aplicada a una herramienta de escritorio, resuelta de la forma mas simple posible: un fork de datos con su propio socket. Para un daemon, la misma idea (perfil de datos por instancia) es lo que permite que el movil, el PC y las pruebas no se pisen.

**Donde esta.**
- El comando rup data fork y la variable RUPD_SOCKET (documentados en el README)
- El daemon rupd con su socket en ~/.roundup/rupd.sock

## Qué podría tomar MegaDaemon

**Punto de integracion principal: rust-core/src/skills.rs + crates/gates/ + rust-core/src/state_dir.rs.**

1. **Separar DATOS, SKILLS y ROLES en el arbol de agentes.** MegaDaemon tiene skills.rs y una biblioteca de gates (crates/gates/) que ya separa modulos por concepto (lang, lex, higiene, medir, sintaxis, propietario, unsafe_gate...). Adoptar la estructura de tres niveles: **.agents/data/** con los datos compartidos (que es un gate, que es un journey, que es una plantilla de PR), **.agents/skills/** con las recetas, y **.agents/roles** con las perspectivas. Con un solo gate hoy, la estructura parece overkill; con veinte, es la diferencia entre mantener el sistema o no.
2. **El glosario definido por el escenario.** MegaDaemon tiene un vocabulario grande y en español (gate, enjambre, motor, Improvement, delegacion). Un GLOSSARY.md con la regla "el escenario que introduce un termino lo define" es barato y evita que dos modulos usen la misma palabra para cosas distintas. Concretamente, seria util para los terminos que ya estan duplicados entre delegate.rs, agent_mejora.rs y subagentes.rs.
3. **El fork de datos por instancia.** state_dir.rs de MegaDaemon ya existe; la idea del fork con su propio socket y su propia identidad (nombre y color) evita que dos instancias se pisen. En el caso de MegaDaemon (movil + PC + relay), cada instancia deberia tener su perfil de datos propio y su identificador, para que los logs y los journals se puedan atribuir sin ambiguedad.

**Extra reutilizable:** el patron de skill con agents/openai.yaml (que declara que modelo debe usarla) es una forma de **fijar el modelo por tarea**, que encaja con la idea de "tier" de cuenta de team-agents y con el enrutado por dificultad de delegate.rs.

**Puerto directo:**

- `.agents/skills/domain-modeling/GLOSSARY-FORMAT.md` (`GLOSSARY.md Format`) -> `rust-core/src/skills.rs`.
- `.agents/data/gates.md` (`gates`) -> `crates/gates/`.
- `docs/extension-interface.md` (`extension-interface`) -> `rust-core/src/mcp_server.rs`.

## Riesgos

- **MIT:** PUERTO DIRECTO con atribucion en el aviso de licencias del daemon (patron docs/ACP_VENDOR_LICENSE.md).
- **WIP declarado y 0 stars**: el propio repo se marca "UNDER HEAVY DEVELOPMENT"; los ficheros del repo son de 5894 (828 .md, 1302 .ts, 1160 .rs, 842 .tsx) y en su mayoria documentacion y agentes, no codigo de producto. La validez de lo observado se limita a la organizacion del repo.
- **Producto macOS con dependencia externa (herdr-core)**: la arquitectura esta atada a un stack que MegaDaemon no usa. Solo la capa de organizacion del trabajo con agentes es transferible.
- **El riesgo mayor es de copia conceptual**: la estructura .agents/ con skills es ahora un patron muy extendido (el propio Anthropic la popularizo). Adoptarla esta bien; copiar sus ficheros de skill seria copiar contenido de terceros.
- **Escala falsa**: 5894 ficheros en un repo WIP pueden ser mas ruido que senal. Conviene tomar tres ideas y descartar el resto, no intentar replicar el sistema.