# Hax-0x0F/leyline

- URL: https://github.com/Hax-0x0F/leyline
- License: GPL-3.0 | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 804 files

## Que es

Un gestor nativo de conexiones para macOS, GNOME y KDE que mantiene cada conexion junto al
**conocimiento de como trabajar con ella**, y abre Claude Code con ese contexto.
Un espacio de trabajo es un repositorio git, una carpeta o un unico fichero `.leyline`, y
vive **fuera** de este repositorio. No hay servidor: todo es local.
El propio README declara el estado real: "fase 0 (diseno) no esta terminada. La primera rebanada
de la fase 2 esta en `main`: el nucleo Rust lee y comprueba una carpeta de espacio de
trabajo y la busca, con un comando `leyline`. **Todavia no hay aplicacion**".

## Stack

- Rust en `core/` (workspace con `core/crates/leyline-core`,
  `core/crates/leyline-vault` y mas) mas prototipos en `prototypes/`.
- Documentacion de arquitectura como elemento de primer orden: `docs/adr/` (ADRs 0001-0004
  y 0013-0021 **aceptadas**; las demas, **propuestas**), `docs/roadmap.md`,
  `docs/features.md`, `docs/glossary.md` (glosario con terminos EN y PL),
  `docs/data-model.md`, `docs/threat-model.md`, y `AGENTS.md`.
- Esquema de datos validado contra un JSON Schema versionado
  (`schema/v0/leyline.schema.json`).
- Boveda con clave de sesion mantenida en memoria mientras esta desbloqueada.

## Arquitectura

- **Validacion de esquema** (`core/crates/leyline-core/src/schema.rs`, `24 KB`):
  "validacion contra `schema/v0/leyline.schema.json`"; `V0_SOURCE`,
  `SCHEMA_V0`, `KEYWORDS`, `SchemaError`, `ErrorKind`, `Schema`,
  `is_date()`.
- **Clave de sesion de la boveda** (`core/crates/leyline-vault/src/session.rs`): "la clave
  de sesion `bw`, que el ayudante mantiene mientras la boveda esta desbloqueada";
  `SessionKey`.
- **Estado local** (`core/crates/leyline-core/tests/local_state.rs`, `21 KB`): "estado
  local (ADR 0004, decidido el 2026-12-02: se guarda en el ... de la plataforma)".
- **Concurrencia con git** (`core/crates/leyline-core/tests/git_state.rs`, `10 KB`):
  "escribir en un arbol de trabajo de git mientras git esta en mitad de algo".
- **Prototipo de boveda** (`prototypes/05-kdbx/src/~/BT~): `commit.rs` ("reemplaza una
  base de datos con una copia de seguridad, una comprobacion de hash y un unico paso atomico";
  `Step`, `STEPS`, `Swap`, `Outcome`, `hash()`, `temp_path()`,
  `commit()`); `diff.rs` ("dos vistas independientes de una base de datos, aplanadas
  a `clave -> valor`"; `Views`, `views()`, `to_key()`, `show_text_date()`,
  `show_iso_date()`); `controls.rs` ("**controles negativos**: tests de la
  comparacion, no de un metodo"; `run()`, `OLD`).

## Las tres mejores ideas

1. **Las decisiones se registran como ADRs, y se distingue lo decidido de lo propuesto.**
   El README lo dice con precision: "los ADR 0001-0004 y 0013-0021 estan aceptados; los demas son
   propuestas". Hay ademas un roadmap con decisiones abiertas
   (`docs/roadmap.md`), un glosario bilingue (`docs/glossary.md`) y un modelo de
   datos con version (`docs/data-model.md`).
   Por que es buena: en un proyecto con muchos agentes (y con reglas como las del proyecto
   MegaDaemon: comentarios en espanol, identificadores en ingles, reutilizar antes de reimplementar),
   las reglas no pueden vivir en la cabeza de nadie. Un ADR con estado (aceptada / propuesta)
   convierte cada regla en un artefacto con historial, y el estado evita que se aplique una
   decision que todavia no se ha tomado.
   Donde esta: `docs/adr/`, `docs/roadmap.md`, `AGENTS.md`.

2. **Controles negativos: tests de la COMPARACION, no del metodo.**
   `prototypes/05-kdbx/src/controls.rs` lo enuncia: "controles negativos: tests de la
   comparacion, no de un metodo. Cada caso...". Es decir, en vez de comprobar que una funcion
   hace lo que debe, se comprueba que **la comparacion detecta la diferencia**: es la forma de
   probar que el detector de diferencias funciona, no que las dos bases de datos son iguales.
   Por que es buena: es la disciplina de "un gate que siempre pasa es un gate roto" aplicada a
   las pruebas. Si tu metodo de comparar esta mal, todos los tests "de igualdad" pasan y no
   detectan nada. Un control negativo es el que falla cuando deberia fallar.
   Es exactamente la forma de probar la regeneracion de codigo: no "el codigo regenerado
   compila", sino "el comparador detecta una diferencia inyectada".
   Donde esta: `prototypes/05-kdbx/src/controls.rs` y
   `core/crates/leyline-core/tests/git_state.rs`.

3. **Un commit atomico con copia de seguridad y verificacion de hash, en un solo paso.**
   `prototypes/05-kdbx/src/commit.rs` ("reemplaza una base de datos con una copia de
   seguridad, una comprobacion de hash y un unico paso atomico") lo descompone en `Step` y
   `STEPS`, con `Swap`, `Outcome`, `hash()`, `temp_path()` y
   `commit()`. Y `diff.rs` aporta la pieza complementaria: "dos vistas
   independientes de una base de datos, aplanadas a `clave -> valor`", con `Views`,
   `views()`, `to_key()`, y dos formatos de fecha
   (`show_text_date()`, `show_iso_date()`).
   Por que es buena: un cambio de formato de datos (por ejemplo una migracion de estado) es
   arriesgado. Con la secuencia copia -> hash -> swap atomico, un fallo a mitad deja la version
   anterior intacta y verificable; y con las dos vistas aplanadas, se puede **comparar** la
   version nueva con la anterior antes de acceptarla.
   Donde esta: `prototypes/05-kdbx/src/commit.rs` y `prototypes/05-kdbx/src/diff.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: la raiz de la documentacion del proyecto.**
  La idea de los ADR con estado. Concreto: una carpeta `docs/adr/` con un fichero por
  decision tecnica (numerado, con estado aceptada/propuesta, contexto, decision y
  consecuencias), enlazada desde el `AGENTS.md` que ya existe en el proyecto. Las reglas
  que hoy viven en los prompts de los agentes (comentarios en espanol, identificadores en
  ingles, no reimplementar lo que ya existe, medir antes de optimizar) se convertirian en
  decisiones numeradas y con historial. Ganancia: las reglas sobreviven a los agentes.
- **Punto de integracion secundario: `crates/gates` y `rust-core/src/gates.rs`.**
  La idea de los controles negativos. Concreto: cada gate del proyecto deberia tener su control
  negativo (un caso en el que el gate **debe** fallar), igual que el propio modulo `gates.rs`
  ya exige ("un gate que siempre pasa es un gate roto"). Y el mismo patron para los
  comparadores de la regeneracion de codigo: un test que inyecta una diferencia y comprueba que
  el comparador la ve. Ganancia: la confianza en los gates pasa de "creo que funciona" a
  "demostrado que detecta".
- **Tercero: `rust-core/src/state/` y las migraciones de formato.**
  La idea del commit atomico con copia y hash. Concreto: una migracion de estado (por ejemplo al
  cambiar el formato del journal NDJSON o de la cola SQLite) que (a) haga copia del estado
  anterior, (b) verifique su hash, (c) escriba la nueva version en un temporal, (d) compare las
  dos vistas aplanadas y (e) haga el swap en un solo paso. Ganancia: migrar el estado de un
  movil deja de ser una operacion de riesgo.
- **Tambien: el esquema de datos validado contra un JSON Schema versionado**
  (`schema/v0/leyline.schema.json`, `SCHEMA_V0`, `V0_SOURCE`,
  `ErrorKind`) es la forma de que el formato del estado del daemon tenga un contrato
  verificable, en vez de unParser que se acepta lo que venga.
- **Alcance del puerto:** el codigo upstream de los ficheros citados se lleva a los modulos destino del bloque de puerto; la adaptacion se limita a la firma publica del proyecto y a su estilo.

**Puerto directo:**

- `core/crates/leyline-core/src/schema.rs` (`Schema, SCHEMA_V0, ErrorKind`) -> `rust-core/src/capability.rs`
- `prototypes/05-kdbx/src/commit.rs` (`commit, STEPS, hash`) -> `rust-core/src/util_fs.rs`
- `prototypes/05-kdbx/src/controls.rs` (`OLD, Place, object`) -> `crates/gates`
- `core/crates/leyline-vault/src/session.rs` (`SessionKey`) -> `rust-core/src/cert_vault.rs`

## Riesgos

- **Licencia GPL-3.0** (fichero `LICENSE` de la raiz, leido; cabecera "GNU GENERAL PUBLIC LICENSE Version 3, 29 June 2007", no AGPL). Veredicto de puerto: el fichero se copia, pero el conjunto enlazado queda GPL-3.0: hay que decirlo en la licencia del daemon.
- **Madurez: fase 0 sin terminar.** 0 estrellas, **43 issues abiertas**, creado el 2026-12-03
  (el mismo dia de esta campana) y con el propio README diciendo que "todavia no hay
  aplicacion". Es un proyecto en fase de diseno. Las ideas (ADRs, controles negativos, commit
  atomico) son validas con independencia de la implementacion.
- **Riesgo de idioma y de alcance:** el glosario es bilingue EN/PL y el producto es para GNOME,
  KDE y macOS. Nada de eso es transferible.
- **Limites del analisis:** se leyeron el README (3.5 KB) y la superficie publica de 22 ficheros
  Rust de 804. No se leyeron los ADR ni el modelo de datos ni el modelo de amenazas (que son
  justamente los documentos mas fragiles), ni las implementaciones. El comportamiento exacto es
  NO VERIFICADO.
