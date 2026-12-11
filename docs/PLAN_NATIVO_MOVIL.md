# Plan: software nativo, optimizado y reutilizado (MegaDaemon)


> **What this is:** The plan for native, optimized and reusable software: the five phases, the reuse map and the robustness requirements.
> **Who should read it:** an engineer who changes the daemon and needs to know what it will break.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> Fecha: 2026-11-30 · Estado: **propuesta para ejecutar** · Rama: `integracion/todas`
> Pedido del jefe: *"podrías mejorar todo y hacerlo software nativo ultrapotenciado y ultra
> optimizado con la mejor reutilización de código posible? integrando dónde sea más conveniente"*.

Todo lo que sigue está **MEASURED** en el repo en esta fecha (fichero:línea) o marcado como
NOT MEASURED. Nada de lo que aquí se afirma procede de suposiciones.

---

## 1. The problem, in a sentence

El repo ya es **nativo** (Rust) en casi todo, pero **el runtime del móvil sigue siendo shell**:
25.517 líneas de shell que se reimplementan a mano lo que Rust ya sabe hacer, con el mismo
código de gestión de procesos **duplicado 4 veces** — y esa duplicación es exactamente la
que tumbó el móvil el 2026-11-30 (`tr` por PID, 849 forks por barrido, `load1 = 26`).

Y mientras el runtime sea shell, las dos palancas de "ultra optimizado" están bloqueadas:
no se puede adelgazar el binario (el shell no lo usa) ni eliminar los forks.

## 2. El terreno (MEASURED)

| Capa | MEASURED | Dónde |
|---|---|---|
| Rust del crate principal | **264.626 líneas**, 242 módulos, 30 binarios | `rust-core/src/` |
| Shell de despliegue | **11.599 líneas**, 34 scripts | `deploy/` |
| Shell de herramienta | **13.918 líneas** (`*.sh`) | `tools/` |
| **Shell del stack vivo** (lo que corre en el móvil) | **3.910 líneas** en 7 scripts | `deploy/{99,97,98,tunnel-watchdog,91,antigravity×2}` |
| **El bloque `pid_proc_info → matar_pid_barrido`** | **~230 líneas × 4 scripts = ~920 duplicadas** | `99-megadaemon.sh:311-549`, `97-megadaemon-keeper.sh:71-299`, `98-cloudflared.sh:106-334`, `tunnel-watchdog.sh:82-310` |
| `mddoctor.c` (C legacy, "forense") | **1.943 líneas** | `tools/mddoctor.c` |
| Binario móvil publicado | **36.571.384 B** (sha16 `48c4f1e00939c615`) | release `v6923ada…` |
| Features del crate | **`default = []`** + una sola opcional (`ssh`) ⇒ **todo** el suite RE dentro del binario móvil | `rust-core/Cargo.toml` |
| `trait Sistema` (abstracción testeable) | existe, con `procesos()`, `senal()`, `leer()`, `escribir()` | `rust-core/src/self_repair.rs:199` |
| `self_repair.rs` | 2.992 líneas: `diagnosticar()`, `restaurar()`, `verificar()`, `rol_de()`, `vivos_del_rol()` | `rust-core/src/self_repair.rs` |
| `stack.rs` | 1.214 líneas: `STACK` (7 scripts embebidos), `reconciliar()`, `estado_supervisores_en()`, `es_supervisor_canonico()` | `rust-core/src/stack.rs:91-157` |
| CI | **15-20 min/ciclo**; el crate real **no compila en local** (2 CPU, 3 GB sin swap ⇒ OOM) ⇒ **el CI es el único validador de tipos** | medido en este repo |

**Lo que ya está hecho y reutilizable** (esto es lo que hace el trabajo barato):
`stack.rs`, `supervisor.rs` (398), `self_repair.rs` (2.992), `doctor.rs` (208),
`diagnostics.rs` (781), `repair_environment.rs` (1.195), `cockpit_doctor.rs` (661),
`brightness.rs` (3.841, con `vigilante` ya implementado), `state_dir.rs`, `channel.rs`,
`telemetria.rs`, `google_auth.rs` (483), `drive_native.rs` (870), `drive_client.rs`, `drive_tube.rs`, `drive_vfs.rs`.

**El precedente medido del adelgazado**: `adbonly-arm64` pesa **0,84 MiB** frente a **3,8-6,5 MiB**
de las demás CLIs auxiliares ⇒ la eliminación de código muerto **por binario funciona**; lo que
infla el binario móvil es que `main.rs` despacha ~25 subcomandos y cada uno arrastra su suite.

## 3. El objetivo: nativización al 100 %, y cómo se mide

**Objetivo del jefe (2026-11-30):** *"maximizar la nativización al máximo posible,
al 100 %"*.

**Qué significa 100 %**: todo lo que **se instala y se ejecuta** (móvil, servidor, PC)
es nativo. Lo único que queda en shell es lo **irreducible**, y son tres cosas:

| Irreducible | Por qué no puede ser nativo |
|---|---|
| `deploy/megadaemon-oneliner.sh` (el portón) | es lo **primero** que corre en el móvil, cuando todavía no hay binario que instalar |
| el banco (`tools/test-oneliner*.sh`) | **falsifica** el móvil (su `grep` y su `kill` son de mentira): un banco en Rust no montaría el mismo escenario |
| la infra del CI (`ci-suite.sh`, `build-queue.sh`, `guardia-compilacion.sh`, …) | no se instala en ningún sitio |

**Cómo se mide y se exige** — `tools/check-nativo.sh` + `tools/nativo-allowlist.txt`,
cableados en `tools/check-sintaxis.sh` (job `sintaxis` del CI: **segundos**, no 20 min):

- **lista blanca cerrada**: todo `.sh` de `deploy/` y `tools/` tiene que estar declarado
  (si aparece uno nuevo sin declarar, el CI falla ⇒ el shell no se cuela);
- **ratchet**: un fichero de producto marcado `pendiente` **no puede crecer**; cada fase
  que lo nativiza baja su techo ⇒ el shell no vuelve;
- **medidor**: `nativización: NN% · shell por nativizar: X de Y líneas`.

**MEASURED (2026-11-30, tras crear el gate):** `nativización: 36%` — **16.279 líneas** de
shell de producto por convertir (**74 ficheros**) frente a **9.376** irreducibles
(portón + banco + infra). El objetivo es subir ese 36 % hasta el 100 % de lo desplegable.

## 3.bis El camino

**Un único runtime nativo en Rust para el móvil, el shell reducido a portón de entrada,
y todo el shell disperso reusando lo que Rust ya hace.**

Decisión del jefe (2026-11-30): **B y C a la vez** (runtime nativo del móvil **y**
tooling disperso unificado en nativo), priorizando **robustez, versatilidad, resiliencia,
resistencia y autoreparación automática**; y **sustitución directa**: cuando el nativo
esté verde en el CI, **toma el servicio y el shell se retira del `service.d`**.

Cómo se compatibilizan "sustitución directa" con "extremadamente robusto" sin depender
del móvil para probarlo:

1. **El shim de `service.d` es de 2 líneas y tiene plan B**:
   `exec …/megadaemon-movil supervise || exec …/legacy/99-megadaemon.sh`
   ⇒ si el nativo **falla al arrancar**, Magisk cae al shell legacy, que sigue **en disco**
   (aunque **fuera** del `service.d`). El móvil nunca se queda sin daemon.
2. **El propio nativo tiene su propio guardián** (el keeper nativo) y, si ambos mueren,
   el shim del `service.d` del keeper cae al legacy igual.
3. **El binario legacy NO se borra**: se retira del `service.d` (que es lo que pide el
   jefe) pero queda en `…/legacy/` como último recurso, invocable por el nativo.

Descartados, y por qué:

- **Reescribir el crate desde cero**: 264.626 líneas y 242 módulos que ya funcionan. El coste
  no está en escribir código nuevo, está en **dejar de escribir código viejo**.
- **Feature-gating masivo de los 242 módulos**: multiplicaría el tiempo de CI y el gate de
  higiene de módulos (`declared_modules.rs`) para un beneficio que el binario por separado ya
  da (§Fase 3). Se reserva para una fase posterior si los números lo justifican.
- **Fusionar el supervisor dentro del daemon**: sería un error. El 2026-11-23 se midió que si el
  supervisor muere, el móvil se queda **sin daemon para siempre** (`tools/mddoctor.c` existe
  precisamente para diagnosticar al daemon *cuando el daemon está roto*). El supervisor
  **tiene que** ser un proceso separado del daemon.

## 4. Las cinco fases

Orden dentro de la rama (decisión del jefe: **B y C a la vez**): la **Fase 1** es la base
común; de ahí sale **B** (Fases 2-3: el runtime nativo) y **C** (Fase 4: el tooling
unificado). Cada fase es un tramo de trabajo con su propio push.

### Fase 0 — Base limpia (en curso)
CI de `ae84c32` (auto-curación: el instalador mata solo los `tr` colgados) + release con el
stack arreglado. Banco del instalador: **159 escenarios, 0 fallos** (MEASURED local, exit=0).

### Fase 1 — `procs.rs`: la unidad nativa de proceso (base común de B y de C)
**Qué**: módulo Rust nuevo con **la fuente única** de lo que el stack hacía **4 veces** en
shell y lo que `SistemaReal` hacía por su cuenta:

- `procs::procesos()` — una sola pasada por `/proc`, **cero forks**, lectura **acotada a
  4.096 B** por `cmdline` (el tope que ya usa el shell con `head -c 4096`).
  `SistemaReal::procesos()` **delega** aquí ⇒ no quedan dos implementaciones del barrido.
- `procs::escanear(patron)` / `procs::escanear_con(f)` — el `grep` del shell y
  `stack::es_supervisor_canonico()` sobre **la misma** lista.
- `procs::lock_toma / lock_estado / lock_suelta` — el cerrojo del shell **con su MISMO
  formato de fichero** (`"<pid> <start_ticks>"`) y creación **atómica** (`O_CREAT|O_EXCL`,
  equivalente a `set -C`) ⇒ el nativo y el legacy **se respetan** durante la transición.
- `procs::pid_escribe / pid_lee / pid_borra` — los PID files del shell.
- `procs::matar_si(firma, patron)` — matar **sólo** si la firma del argv coincide (el
  patrón de `matar_tr_colgados`): auto-curación sin tocar un proceso ajeno.

**MEASURED**: barrido con 300 procesos ⇒ **0 forks**; cerrojo y PID file con test propio
(cada test **falla con el código viejo**).

**Riesgo**: bajo (módulo nuevo + una línea de delegación en `self_repair.rs`).

### Fase 2 (B) — `megadaemon-movil`: el runtime nativo
**Qué**: binario nuevo (`rust-core/src/bin/megadaemon-mobile.rs`) con subcomandos
`supervise`, `keeper`, `tunnel` y `doctor`. Magisk ejecuta `*.sh` ⇒ el `service.d` pasa a
ser un **shim de 2 líneas con plan B**:

```sh
#!/system/bin/sh
exec "$PREFIX/bin/megadaemon-movil" supervise || exec "$PREFIX/legacy/99-megadaemon.sh"
```

**Fusión de procesos**: 7 procesos de stack → **2** (`supervise` + `keeper`); el
`tunnel-watchdog` se integra en el supervisor (comparte lectura de `/proc` y `state_dir`);
`98-cloudflared.sh` pasa a ser gestión del supervisor; `91-adb-tcp.sh` igual.

**Reutilización**: `stack.rs` (STACK + `reconciliar`), `supervisor.rs` (`instalar`/`estado`),
`self_repair.rs` (`diagnosticar`/`restaurar`/`rol_de`/`ciclo`), `procs.rs` (Fase 1),
`state_dir.rs`, `channel.rs`, `telemetria.rs`, `brightness.rs::vigilante`.

**MEASURED**: 7 procesos → 2 · 0 forks por barrido · RSS objetivo < 8 MB por proceso · el
supervisor arranca el daemon con `cockpit` + `megadaemon.env` (invariante que ya comprueba
`supervisor.rs`).

**Cierre**: cuando el CI dé verde, el nativo **toma el servicio** y el shell **se retira del
`service.d`** (queda en `…/legacy/` como último recurso, invocable por el shim).

### Phase 3 — Runtime binary **without removing a single capability**
**Qué**: el runtime nativo se publica como **binario propio** (ligero) **junto** al daemon
(`megadaemon-core`), que **conserva todo lo que tiene hoy**: cockpit, MCP, suite RE,
backups, Drive, telemetría, canal, Antigravity, NPU… **No se suprime ninguna capacidad ni
característica**. El "adelgazado" es **eliminación de código muerto por binario** (el runtime
no arrastra el suite RE que no usa ⇒ el precedente medido de `adbonly`: 0,84 MiB frente a
3,8-6,5 MiB de las demás CLIs), **no** la supresión de funciones.

**MEASURED**: bytes del asset nuevo del runtime **vs 36.571.384 B** del daemon (que **no
cambia**); tiempo de `self-test`; y el binario forense C se mantiene como red (43.384 B,
gate de 100 KB en `build.yml:328`).

**GATE de no-regresión de capacidades** (obligatorio): un test compara la lista de
subcomandos de `megadaemon-core` antes y después ⇒ **no puede decrecer**. Igual para las
herramientas de `tools/` que pasan a nativo: el equivalente nativo debe **añadir** opciones,
nunca quitar ninguna.

**Extra medible**: `codegen-units=1` para el crate principal (el rustc pide ~2,0 GB: cabe en
un runner de CI, **no** en local) ⇒ dead-code real.

### Fase 4 (C) — El tooling disperso pasa a nativo
| Shell | Destino nativo | Reutiliza |
|---|---|---|
| `tools/mddoctor.c` (1.943 L) | `megadaemon-core doctor --movil` | `doctor.rs`, `diagnostics.rs`, `cockpit_doctor.rs`, `repair_environment.rs` |
| `tools/restaurar-movil.sh` (539 L) | `megadaemon-core autorreparar` | `self_repair.rs::restaurar()` |
| `tools/verificar-movil-dentro.sh` (523 L) | `megadaemon-core verificar` | `self_repair.rs::verificar()` + `stack.rs::estado_json()` |
| ~~`tools/renovar-drive.sh`~~ (429 L) | **HECHO (2026-12-07)**: crate `crates/drive-oauth` (binario `md-drive-oauth`) | `ureq` + `serde_json`; el daemon conserva su copia en `mobile/drive_renovar.rs` |
| `tools/megadaemon-movil.sh` (1.018 L, **GENERADO**) | deja de generarse: el binario nativo hace lo mismo | `stack.rs` |

**Clave**: `self_repair.rs` ya está escrito contra `trait Sistema` ⇒ **es testeable en
local, sin móvil**, con un `Sistema` falso. El banco del instalador puede crecer en
escenarios sin depender del Samsung.

**MEASURED**: líneas de shell de `deploy/` + `tools/`; nº de implementaciones por
responsabilidad (hoy "contar roles de proceso" está en 5 sitios; debe quedar en 1:
`autorreparacion::rol_de`).

**Riesgo**: bajo (no toca el móvil). `renovar-drive.sh` ya se retiró (2026-12-07):
lo sustituyó el crate `crates/drive-oauth` (binario `md-drive-oauth`), con su banco
propio en Rust (`crates/drive-oauth/tests/banco.rs`: 8 escenarios contra un Google
falso en localhost, sin red). Los 13 escenarios del banco de shell quedaron
cubiertos por 28 pruebas unitarias + las 8 del banco nativo.

### Fase 5 — El one-liner adelgazado
`deploy/megadaemon-oneliner.sh` (2.599 L) queda en: **descargar → verificar sha256 → instalar
→ arrancar**. Toda la lógica de barrido, auto-curación y reparación pasa al binario nativo.
Objetivo: **< 600 líneas**, con el banco de 159 escenarios **extendido** para cubrir el
camino nativo.

### 4.6 Robustness requirements (required by the boss)
Todo lo que sigue es un **requisito**, no una idea. Cada punto se cierra con un test.

| # | Requisito | Cómo se cumple | Test |
|---|---|---|---|
| R1 | **Autorreparación automática** | `autorreparacion::ciclo()` ya existe (`diagnosticar` → `restaurar`); el runtime nativo lo invoca en cada vuelta de su bucle, con `forzar` | `autorreparacion` (existente) + test del runtime |
| R2 | **Resiliencia con plan B** | shim `exec nativo \|\| exec legacy`; el legacy queda en disco | test del shim (bash) |
| R3 | **Cerrar el bucle** | el keeper nativo vigila al supervisor nativo (roles con `procs::rol_de`, no con `grep`) | test de roles |
| R4 | **Backoff real** | todo relanzamiento con espera creciente + jitter; nunca bucle cerrado | test del backoff |
| R5 | **Estado único y atómico** | `state_dir.rs` como única ruta; escrituras con `util_fs::write_atomic` | test de atomicidad |
| R6 | **Auto-rollback del binario** | `PREV_BIN` + `binario_malo.sha256` ya existentes; el nativo los respeta | test del auto-update |
| R7 | **No tocar procesos ajenos** | `procs::matar_si(firma, …)`: matar **sólo** con la firma verificada | test: `tr` real no se toca, `tr` colgado sí |
| R8 | **Idempotencia** | `stack::reconciliar()` dos veces = mismo estado; instalar dos veces = mismo resultado | `stack` (existente) + test |
| R9 | **Sin forks por PID** | un barrido = una lectura de `/proc`, cero procesos hijos | `caso_pf_07` (existente) |
| R10 | **Degradación elegante** | si una pieza falla, el resto del stack sigue; cada subsistema es independiente | test por subsistema |

## 5. Reuse map (the heart of the assignment)

| Responsabilidad | Implementación shell HOY | Destino único |
|---|---|---|
| Barrer `/proc` por patrón | 4 copias (`99`, `97`, `98`, `tunnel-watchdog`) | `procs.rs::scan()` |
| Bloqueo de exclusión | 4 copias de `lock_toma/lock_suelta` | `procs.rs` (flock) |
| PID file (escribir/estado) | 4 copias de `pid_escribe/pid_estado` | `procs.rs` |
| Clasificar el rol de un proceso | `autorreparacion::rol_de()` **y** `contar_roles` en `verificar-movil-dentro.sh` **y** `matar_duplicados` en el keeper **y** `es_supervisor_canonico` en `stack.rs` **y** el grep del one-liner | `autorreparacion::rol_de()` (1) |
| Instalar el stack | `stack.rs::reconciliar()` **y** `stack.rs` + `supervisor.rs` (dos listas) | `stack.rs::STACK` (1) |
| Estado/diagnóstico | `mddoctor.c` (1.943 L) **y** `doctor.rs` **y** `cockpit_doctor.rs` **y** `verificar-movil-dentro.sh` | `doctor.rs` + `diagnostics.rs` |
| Renovación de Drive | `renovar-drive.sh` (429 L, **BORRADO**) **y** `google_auth.rs` (483 L, con `start_device_flow()` **muerto**: nadie lo llama) | `google_auth.rs` + el crate `crates/drive-oauth` |
| Puente web / LLM / shell-serve | shell con `setsid nohup sh -c "while true; …"` | proceso nativo con reintento/backoff |

## 6. Métricas de aceptación

| Métrica | HOY (MEASURED) | OBJETIVO |
|---|---|---|
| **Nativización** (medidor del CI) | **36 %** | **100 % de lo desplegable** |
| **Shell de producto por convertir** | **16.279 líneas / 74 ficheros** | **0** |
| **Capacidades del daemon (`megadaemon-core`)** | 25 subcomandos | **25 — idénticos (prohibido reducirlas)** |
| **Herramientas de `tools/`** | conjunto actual | **superset** (el nativo añade, no quita) |
| Shell en `deploy/` + `tools/` | 25.517 líneas | **< 12.000** |
| Procesos de stack en el móvil | 7 | **2** |
| Forks por barrido de `/proc` | 849 (shell viejo) / 1 `grep` (shell arreglado) | **0** (nativo) |
| Copias del bloque PID-FILES | 4 | **1** |
| Implementaciones de "rol de proceso" | 5 | **1** |
| Binario del runtime móvil | — | **< 8 MiB** (vs 36.571.384 B del daemon) |
| `mddoctor.c` | 1.943 líneas | 0 (Rust) — **el binario C se queda hasta que el nativo lo iguale** |
| Banco del instalador | 159 escenarios / 0 fallos | 159 + casos del camino nativo |

## 7. Límites y supuestos

1. **El objetivo es el móvil.** El servidor y el PC ya usan el mismo crate; el plan no los
   cambia (salvo el tamaño del binario, que les afecta enDistribution).
2. **Sustitución cuando el CI dé verde** (decisión del jefe, 2026-11-30): el nativo **toma el
   servicio** y el shell **se retira del `service.d`**, pero **queda en `…/legacy/`** como
   último recurso — el shim `exec nativo || exec legacy` cae a él si el nativo no arranca.
   La validación en el móvil **sigue siendo necesaria** (el sandbox no llega al móvil: ADB
   bloqueado a nivel de `adbd`), pero **no bloquea** la sustitución.
3. **B y C a la vez** (decisión del jefe): las fases de B (runtime nativo) y de C (tooling
   unificado) se desarrollan en la misma rama y se empujan **por tramos**, porque el CI
   serializa (15-20 min por ciclo, y un push cancela el run *pendiente* anterior).
   Orden dentro de la rama: **1 → 2 → 3 → 4 → 5**, porque C necesita A (comparten
   `procs.rs`, `state_dir` y el `trait Sistema`).
4. **No se compila el crate real en local** ⇒ todo Rust se valida en CI (15-20 min/ciclo) y con
   crates aislados en `/tmp` (`#[path]` + stubs) para cazar errores de tipo antes.
5. **Un push por fase**: los pushes encadenados cancelan el run *pendiente* anterior.
6. **No tocar** `tools/bus_orden.py` ni `tools/movil-diag.sh` (untracked de otro agente).
7. Gates obligatorios antes de cada commit: `bash tools/check-sintaxis.sh` (0 errores) y
   `python3 tools/yaml_lint.py .github/workflows/*.yml`.

## 8. Already known traps (from this same session)

- **No forkear por PID al recorrer `/proc`** ⇒ ése fue el bug que tumbó el móvil.
- El `grep` y el `kill` del banco de tests son **falsos** (interceptan) ⇒ un test nuevo de
  procesos debe usar la abstracción `Sistema`, no el `/proc` real.
- **Todo diagnóstico que toque el disco pasa por `sis`** (mismo criterio que aplicó
  `self_repair.rs`).
- Un módulo nuevo versionado ⇒ **declararlo en `lib.rs` en el MISMO commit** (gate bloqueante
  `declared_modules.rs`).
- `tools/megadaemon-movil.sh` es **GENERADO** (`python3 tools/generar-movil.py`): nunca editar
  el generado.
- Los 4 scripts del stack comparten un bloque PID-FILES que hoy **debe** ser byte a byte
  idéntico (`caso_pf_05`): al pasar a Rust, ese test se **sustituye** por el de equivalencia
  de comportamiento, no se borra en silencio.

## 9. Cómo se verifica

1. **Banco local** (`tools/test-oneliner.sh`, el banco de `crates/drive-oauth`): verde antes de push.
2. **CI**: 8/8 jobs, incluidos `sintaxis` y `calidad` (suite completa).
3. **Crate aislado en `/tmp`** para el Rust nuevo: `#[path]` a los módulos reales + stubs,
   `cargo test --offline --lib` con `CARGO_TARGET_DIR`/`GOCACHE`/`TMPDIR` en `/tmp`
   (el workspace es NFS) y `flock /tmp/cargo.lock` (nunca dos `cargo` a la vez).
4. **Fidelidad**: cada test nuevo debe **fallar con el código viejo** (como `caso_pf_07` y
   `caso_h_08` ya hacen).
5. **Móvil**: cada fase necesita del jefe una ejecución + el log (el móvil **no** es medible
   desde el sandbox: ADB bloqueado a nivel de `adbd`).

## 10. Siguiente paso

**Fase 1** — `rust-core/src/procs.rs` (barrido sin forks con lectura acotada, cerrojo con el
formato del shell, PID files, kill con firma verificada), `SistemaReal::procesos()` delegando
en él, y el módulo **declarado en `lib.rs` en el mismo commit** (gate `declared_modules.rs`).
Tests en el crate aislado de `/tmp` (barrido, cerrojo, PID file, kill con firma) + push.

Después: **Fase 2 (B)** — el runtime nativo `megadaemon-movil` con `supervise`/`keeper`/
`tunnel`/`doctor`, el shim de `service.d` con plan B, y los 10 requisitos de robustez de §4.6
cerrados con test.

---

### Anexo — trazabilidad de las cifras

- 264.626 líneas / 242 módulos / 30 bins: `wc -l rust-core/src/*.rs`, `ls rust-core/src/bin`.
- 11.599 líneas `deploy/`: `wc -l deploy/*.sh`. 13.918 líneas `tools/*.sh`: `wc -l tools/*.sh`.
- Bloque PID-FILES: rangos de líneas de las funciones `pid_proc_info…matar_pid_barrido` en los
  4 scripts (verificadas con grep de cabeceras de función).
- 36.571.384 B: asset `megadaemon-core-android-arm64` de la release `v6923adaa…`.
- 0,84 MiB (`adbonly`) vs 3,8-6,5 MiB (CLIs auxiliares): mediciones del topic durable
  `megadaemon-ci-verde-tamano`.
- 43.384 B (`mddoctor-android-arm64`) y gate de 100 KB: `.github/workflows/build.yml:317-333`.
- 159 escenarios / 0 fallos: `MD_LAB_BASE=/tmp/md-lab-x bash tools/test-oneliner.sh`.
