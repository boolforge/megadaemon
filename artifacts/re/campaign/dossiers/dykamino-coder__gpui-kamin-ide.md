# dykamino-coder/gpui-kamin-ide

- URL: https://github.com/dykamino-coder/gpui-kamin-ide
- License: ninguna (sin fichero LICENSE en el arbol) | Language: Rust | Stars: 1 | Last push: 2026-12-03
- Size: 9138 files

## Que es

KaminIDE es un IDE basado en GPUI (el framework de Zed) que ademas incorpora un **servidor
"Claude Bridge"**: un puente que expone las capacidades del IDE a un agente externo.
El repositorio es enorme (9138 ficheros) y muy estructurado: `crates/` con 4483 ficheros,
`extensions/` con 2021, `vendor/` con 1587, `parity/` con 513 y `scripts/`
con 202.
Nota importante: **el README no existe** (la ruta `README.md` devuelve 404), de modo que
todo lo que sigue procede de la estructura del arbol y de la superficie publica del codigo.

## Stack

- Rust con GPUI; workspace con decenas de crates (`crates/engine`, `crates/shell`,
  `crates/model`, `crates/html-style`, `crates/engine-bench`, ...).
- `extensions/` con 2021 ficheros: el sistema de extensiones, con extensiones integrated
  (`builtin-extensions/claude-bridge/` con `extension.js`, `chat.html`,
  `tools.html`, `customize.html` y un tema JSON).
- `parity/` (513 ficheros): comparaciones de paridad.
- `vendor/` (1587): codigo de terceros vendorizado, lo que hace que el numero de ficheros
  del repo no refleje el trabajo propio.
- CI con `.github/workflows/`: `bridge-browser.yml`, `bridge-workspace.yml`,
  `engine-compare.yml`, `incident-log-checks.yml`, `main-baseline.yml`,
  `native-windows-smoke.yml`, `page-reduce.yml`, `pr-checks.yml`,
  `pr-metadata.yml`, `cargo-cache.yml`, `docker.yml`.

## Arquitectura

- **Estado de sesiones** (`crates/model/src/sessions.rs`): "modelo de sesiones/proyectos,
  espejo del sessions.json del host"; `Project`, `OpenFile`, `EditorState`,
  `Session`, `SessionsSnapshot`, `SESSION_COLORS`.
- **Persistencia de la disposicion** (`crates/shell/src/layout_store.rs`):
  `layout.json`; `LayoutPreset`, `load_presets()`, `save_presets()`,
  `load_string_list()`, `load_tree_expanded()`, `load_raw_key()`,
  `load_default_preset()`, `select_startup_layout()`, `save_patch()`,
  `flush_now()`, con `SAVER` y `PENDING` (un escritor y lo pendiente).
- **Cache de proceso** (`crates/html-style/src/cache.rs`): "cache de proceso de resultados
  que **no dependen del documento** (rasters, imagenes parseadas, ...)"; `MIB`,
  `ENTRY_OVERHEAD`, `BoundedCache`, con submodulos `evict`, `holders`,
  `keys` y `why`.
- **Banco de pruebas del motor** (`crates/engine-bench/src/~/BT~): `plan.rs` ("plan
  (`--plan PLAN.json`): todas las fases de una pagina en un solo proceso"), con
  `Phase`, `Plan`, `run()`; `usage.rs` ("recursos del frame: CPU entre
  limites de fases y picos selectivos de memoria cada 5 ms"), con `Capture`, `Sample`;
  `profile_state.rs`.

## Las tres mejores ideas

1. **Cache de proceso acotada, con el MOTIVO de cada eviction como parte del codigo.**
   `crates/html-style/src/cache.rs` cachea resultados que no dependen del documento
   (rasters, imagenes ya parseadas) y ademas del limite (`MIB`, `ENTRY_OVERHEAD`)
   tiene un modulo entero llamado `why`, junto a `evict`, `holders` y
   `keys`.
   Por que es buena: una cache que se vacia sin explicar por que es un misterio cuando el
   proceso va lento. Separar el "por que se expulsa" del "como se expulsa" (`evict`) y
   hacerlo un modulo propio permite responder "por que se recalculo esto" con una respuesta
   concreta, y testear cada politica de expulsion por separado.
   Donde esta: `crates/html-style/src/cache.rs` (submodulos `evict`, `holders`,
   `keys`, `why`).

2. **La medida se hace POR FASES, con picos de memoria y no solo promedios.**
   `crates/engine-bench/src/usage.rs` mide "recursos del frame: CPU **entre limites de
   fases** y picos selectivos de memoria cada 5 ms", y `crates/engine-bench/src/plan.rs`
   define un plan donde "todas las fases de una pagina" se ejecutan "en un solo proceso", con
   `Phase`, `Plan` y `run()`.
   Por que es buena: un promedio no dice donde se va el tiempo. Atribuyendo el coste a las
   fases, se sabe que parte hay que optimizar, y el muestreo de picos de memoria (cada 5 ms)
   captura los momentos en que se reserva, que es donde se muere un proceso por OOM.
   Es tambien la disciplina que necesita la politica energetica de MegaDaemon: decidir si una
   tarea es "pesada" exige saber cuanto pesa de verdad, no estimarlo.
   Donde esta: `crates/engine-bench/src/usage.rs`, `crates/engine-bench/src/plan.rs`.

3. **La extension es la unidad de capacidad, con su propio recurso empaquetado.**
   `builtin-extensions/claude-bridge/` es una extension completa (`extension.js`,
   `chat.html`, `tools.html`, `customize.html`, `themes/claude-bridge-dark.json`,
   `package.json`), y los workflows de CI separan la verificacion por ambito
   (`bridge-browser.yml` frente a `bridge-workspace.yml`).
   Por que es buena: la capacidad del producto se define en un directorio autocontenido con su
   interfaz, sus recursos y sus pruebas, en vez de repartirse por el codigo principal. Y
   verificar por ambito (navegador / espacio de trabajo) acota el radio de un fallo.
   Donde esta: `builtin-extensions/`, `extensions/` y
   `.github/workflows/bridge-*.yml`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/accelerator_policy.rs` y
  `rust-core/src/power_policy.rs`.**
  La idea de medir por fases con picos de memoria es lo que permitiria al daemon decidir con
  datos si una tarea es pesada. Concreto: un medidor que rodee cada fase de una tarea con
  marcas de tiempo y que registre picos de memoria, de modo que `allow_heavy` y
  `max_turns` se deriven de mediciones reales y no de umbrales inventados (que es
  justamente lo que el propio modulo exige: "si una regla no esta validada con numeros, no la
  fijes"). Ganancia: la politica energetica deja de ser una opinion.
- **Punto de integracion secundario: `rust-core/src/capability.rs`.**
  La idea de la extension autocontenida y de la verificacion por ambito encaja con el catalogo
  de capacidades: cada capacidad con su directorio, sus recursos y sus pruebas, y el cockpit
  mostrando solo lo que la extension expone. Concreto: una capacidad = un modulo con su
  manifiesto (fichero, ruta, API) y su test, y el motor de gates verificando cada una.
- **Tercero: `rust-core/src/shell.rs` (o equivalente) y las caches en memoria.**
  La idea de la cache acotada con el motivo de expulsion. En un movil, la memoria es el recurso
  escaso y el OOM mata el daemon. Concreto: un tipo de cache generico en el proyecto (por ejemplo
  `rust-core/src/util_text.rs` o un modulo nuevo) con limite en bytes y un campo de motivo
  en cada entrada, de forma que el digest del agente pueda explicar una recalculacion.
- **Tambien: el patron de escritura con escritor unico** (`SAVER` + `PENDING` +
  `save_patch()` + `flush_now()` en `crates/shell/src/layout_store.rs`), que ya
  se ha visto en otros repos de esta tanda, encaja con el estado del daemon.
- **Alcance del puerto:** sin fichero LICENSE no hay cesion de derechos: el puerto es la REIMPLEMENTACION del comportamiento (200-400 lineas por idea) en los modulos destino del bloque de puerto; de las citas se toman la idea y los nombres, no el codigo.

**Puerto directo:**

Sin cesion de derechos: las lineas siguientes son el mapa de QUE reproducir y DONDE, no de fichero a copiar (reimplementacion de 200-400 lineas por idea).

- `crates/html-style/src/cache.rs` (`BoundedCache, MIB, ENTRY_OVERHEAD`) -> `rust-core/src/util_text.rs`
- `crates/engine-bench/src/usage.rs` (`Capture, Sample`) -> `rust-core/src/power_policy.rs`
- `crates/engine-bench/src/plan.rs` (`Phase, Plan, run`) -> `rust-core/src/accelerator_policy.rs`
- `crates/shell/src/layout_store.rs` (`save_patch, flush_now, PENDING`) -> `rust-core/src/task_scheduler.rs`

## Riesgos

- **Sin fichero LICENSE en el arbol: no hay cesion de derechos, no hay permiso de copiar.** El puerto practico es reimplementar: 200-400 lineas por idea, tomando la idea y el comportamiento medido de los ficheros y simbolos citados.
- **Portabilidad del codigo:** sin permiso de copiar; lo que se lleva es una reimplementacion de 200-400 lineas por idea hacia `rust-core/src/util_text.rs`, `rust-core/src/power_policy.rs`, `rust-core/src/accelerator_policy.rs`, `rust-core/src/task_scheduler.rs`. Lo que se cita (fichero y simbolo) es la guia de QUE reproducir y DONDE, no codigo a copiar.
- **Riesgo de escala y mantenimiento:** 9138 ficheros, 4483 en `crates/`, con un
  `vendor/` de 1587. La escala hace que cualquier afirmacion sobre "el proyecto" sea
  difusa. Y `plan/` (43 ficheros), `scripts/` (202) y `.claude/` (32) sugieren
  mucha automation.
- **Madurez:** 1 estrella, **37 issues abiertas**, creado el 2026-08-04. Hay trabajo real (CI
  ausente, `main-baseline.yml`, `incident-log-checks.yml`, `page-reduce.yml`) pero
  tambien una carga de trabajo grande sin cerrar.
- **Limites del analisis:** **el README no existe** (404), asi que la parte de "Que es" se ha
  deducido del nombre del repo, de la descripcion de GitHub y de la estructura del arbol. Se
  leyeron la superficie publica de 22 ficheros Rust de 9138. No se leyeron las
  implementaciones. Todo lo que se afirma sobre el comportamiento es NO VERIFICADO.
