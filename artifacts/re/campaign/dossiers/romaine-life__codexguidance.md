# romaine-life/codexguidance

- URL: https://github.com/romaine-life/codexguidance
- License: ninguna (sin fichero LICENSE en el arbol) | Language: Rust | Stars: 0 | Last push: 2026-12-03
- Size: 17 files

## Que es

Un instalador que monta la **cadena de instrucciones de Claude mantenida** para Codex: construye
`/.codex/AGENTS.md` y las skills y ajustes de Codex a partir de la misma cadena que carga
Claude, **previsualiza y repara solo lo que es suyo**, y deja todo lo demas como estaba.
La cadena se lee a traves de netfs. El repo fue el paquete `codexguidance` de
`agent-tools` hasta que los paquetes compartidos pasaron a tener repositorio propio
(AGT-85), y su equivalente en Rust esta en `rust/` para `agent-guidance` y
`home-sync`.

## Stack

- Un paquete Go (raiz) y su equivalente en Rust en `rust/`, con el crate publicado en un
  registro Forgejo propio (`forgejo.romaine.life`).
- Artefactos que produce: `AGENTS.md`, skills y ajustes de Codex, a partir de un manifiesto
  compartido.
- Todo el trabajo real es de **reconciliacion de ficheros**: crear, comparar, reparar.

## Arquitectura

- **Nucleo** (`rust/src/lib.rs`, `27 KB`): `Options`, `Plan`, `Error`,
  `build()`, y las constantes que describen el contrato de lo que se genera:
  `MANIFEST_NAME`, `FRONTMATTER`, `SKILL_NAME`, `VALID_NAME`,
  `EXPLICIT_ONLY`, `CLAUDE_FIELDS`, `DESCRIPTION`, `POLICY_LINE`,
  `POLICY_HEADER`, `SECTION`, `SHARE`.
- **Reconciliacion del sistema de ficheros** (`rust/src/osops.rs`): las llamadas a `os`
  que la reconciliacion hace en el home de Codex y que netfs no cubre; `is_not_exist()`,
  `LinkError`, `remove()`, `mkdir_all()`, `atomic_write()`,
  `rename()`.
- **Comparacion entre implementaciones** (`rust/src/compare.rs`): "el crate lado a lado con
  el paquete Go (ATT-94). El `TestCompare` de Go".
- **Compatibilidad de semantica** (`rust/src/gostr.rs`): "las funciones de string de Go tal
  como el paquete Go las llama sobre bytes"; `to_lower()`, `lower_has_prefix()`.
- **CLI** (`rust/src/cli.rs`): "la linea de comandos de agent-guidance (el `Main` de
  Go): los lugares de la cadena desde flags o desde..." y la constante `HOME_PROFILE`.
- **Tests** (`rust/src/tests.rs`): "los tests del paquete Go (`guidance_test.go`),
  traidos uno por uno".

## Las tres mejores ideas

1. **Declarar lo que se posee y reparar solo eso: el resto no se toca.**
   El README lo formula: el instalador "previsualiza y repara lo que le pertenece, y deja todo lo
   demas como estaba". En codigo, `build()` devuelve un `Plan` (lo que se va a hacer)
  antes de tocar nada, y `EXPLICIT_ONLY` documenta el criterio de exclusividad.
   Por que es buena: un instalador que reescribe ficheros de configuracion ajenos es un
   generador de conflictos silenciosos. Con la propiedad declarada y un plan previo, el usuario
   ve exactamente que va a cambiar y puede revisarlo. Es la diferencia entre "instalar" y
   "invadir".
   Donde esta: `rust/src/lib.rs` (`Plan`, `build()`, `EXPLICIT_ONLY`).

2. **Portar no es reimplementar: replicar la semantica EXACTA de la referencia, incluidas sus
   rarezas, y probarlo con una comparacion diferencial.**
   `rust/src/gostr.rs` replica "las funciones de string de Go tal como el paquete Go las
   llama **sobre bytes**" (`to_lower()`, `lower_has_prefix()`),
   `rust/src/compare.rs` hace la **comparacion lado a lado** con el paquete Go, y
   `rust/src/tests.rs` trae los tests del original "uno por uno".
   Por que es buena: es la disciplina correcta para una reescritura. No se reimplementa "lo que
   deberia hacer" la referencia, se replica **lo que hace de verdad**, incluidos los detalles que
   nadie documenta (el tratamiento de bytes no-UTF8, los espacios, los prefijos). Y la
   comparacion diferencial mas los tests heredados convierten la equivalencia en un hecho
   verificable en cada commit, en vez de una opinion.
   Donde esta: `rust/src/gostr.rs`, `rust/src/compare.rs`, `rust/src/tests.rs`.

3. **Escribir un fichero es siempre una operacion atomica: escribir a temporal y renombrar.**
   `rust/src/osops.rs` expone `atomic_write()` y `rename()` (mas
   `mkdir_all()`, `remove()`, `is_not_exist()`, y el tipo de error
   `LinkError` para el caso de que el destino sea un enlace simbolico).
   Por que es buena: un fichero de configuracion a medio escribir, con un corte de luz o un
   OOM en medio, deja el sistema en un estado que no se puede arrancar. Escribir a un temporal
   y renombrar hace que el cambio sea todo o nada. Y tratar el caso del enlace simbolico como
   error explicito evita escribir a través de un enlace sin querer (un clásico de los
   instaladores).
   Donde esta: `rust/src/osops.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/self_update.rs` y el despliegue en el
  movil.**
  La idea de "reconciliacion: esto es lo que poseo, esto es lo que cambio, esto no se toca" es
  exactamente la que necesita el despliegue de MegaDaemon en el S21 Ultra, donde se escriben
  ficheros de configuracion y de estado en directorios del sistema. Concreto: un manifiesto de
  ficheros poseidos, un plan previo (`Plan`) y una reconciliacion que solo toque lo
  declarado. Ganancia: el despliegue deja de ser una operacion de riesgo y pasa a ser
  idempotente y auditable.
- **Punto de integracion secundario: el proyecto de regeneracion de codigo Go desde el binario
  de Antigravity.**
  La idea de replicar la semantica exacta de la referencia, con una comparacion diferencial y
  tests heredados uno a uno, es la metodo correcta para regenerar codigo a partir de un
  binario. Concreto: una herramienta de "comparacion diferencial" que ejecute el binario
  original y el codigo regenerado sobre las mismas entradas sinteticas y compare salidas byte a
  byte. Ganancia: la regeneracion deja de ser "parece equivalente" y pasa a ser "demostrado
  equivalente en CI".
- **Tercero: `rust-core/src/state/` y las escrituras de estado.**
  La idea de `atomic_write()` + `rename()` como unica via de escritura. El proyecto
  escribe mucho estado (journal del planificador, notas de aprendizaje, cola). Concreto: un
  helper unico de escritura atomica en el estado, con el caso del enlace simbolico tratado
  explicitamente.
- **Alcance del puerto:** sin fichero LICENSE no hay cesion de derechos: el puerto es la REIMPLEMENTACION del comportamiento (200-400 lineas por idea) en los modulos destino del bloque de puerto; de las citas se toman la idea y los nombres, no el codigo.

**Puerto directo:**

Sin cesion de derechos: las lineas siguientes son el mapa de QUE reproducir y DONDE, no de fichero a copiar (reimplementacion de 200-400 lineas por idea).

- `rust/src/lib.rs` (`build, Plan, EXPLICIT_ONLY`) -> `rust-core/src/self_update.rs`
- `rust/src/osops.rs` (`atomic_write, rename, LinkError`) -> `rust-core/src/util_fs.rs`
- `rust/src/compare.rs` (`hex, set_readonly, run_case`) -> `crates/gates`
- `rust/src/tests.rs` (`put, at, Fixture`) -> `crates/gates`

**Puerto aplicado (tanda 5, ola 2):** la idea ya vive en el daemon: modulo nuevo `rust-core/src/comparacion_diferencial.rs` (no se edita a bruto `rust-core/src/gates.rs), con 6 tests en el crate aislado (al mutar el codigo cae el test) y el `pub mod` en el commit 1903c25. Ese repo NO tiene LICENSE en la raiz: es REIMPLEMENTACION de la idea, no copia.

## Riesgos

- **Sin fichero LICENSE en el arbol: no hay cesion de derechos, no hay permiso de copiar.** El puerto practico es reimplementar: 200-400 lineas por idea, tomando la idea y el comportamiento medido de los ficheros y simbolos citados.
- **Madurez y escala:** 17 ficheros, 0 estrellas, 0 issues, creado el 2026-11-30. Es un paquete
  pequeno y bien focalizado (instalar una cadena de instrucciones), pero sin uso verificable.
- **Riesgo de dependencia:** lee la cadena por netfs (un share propio). La cadena de
  instrucciones es de otro (Anthropic/Claude), y el propio README lo reconoce con "la cadena de
  instrucciones de Claude mantenida". Copiar el contenido de esa cadena seria copiar material de
  un tercero; la **idea** de montar una cadena compartida entre agentes es lo unico que se toma.
- **Limites del analisis:** se leyeron el README (4 KB) y la superficie publica de 6 ficheros
  Rust de 17 (todos los del crate Rust). No se leyeron las implementaciones de
  `rust/src/lib.rs` (`27 KB`) ni de `compare.rs`, ni el paquete Go. El
  comportamiento exacto de la reconciliacion y de la comparacion es NO VERIFICADO.
