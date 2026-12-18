# Verificación adversarial del informe «revisión #2» (móvil SM-G998B)

**Base verificada**: `8e0f8914` (la build que el móvil tenía en servicio, según M5 del
informe) y `40c52899` (`origin/main`). Todo se comprobó con `git show <sha>:<ruta>`,
**sin tocar el móvil y sin compilar**.

## 0. El hallazgo que condiciona todo: el informe leyó la *lane*, no la build

El informe dice haber analizado `/workspace/scratch/wt-main/rust-core/src`. Ese
worktree estaba en la rama `lane/calidad-20261206` (HEAD `38825ece`), **no** en
`8e0f8914`. La diferencia entre esa lane y `8e0f8914` son **138 ficheros**
(`git diff --stat 8e0f8914..38825ece`), y el más relevante es la *lane de
traducción*, que **añade líneas**.

Consecuencia medida: el mensaje que el jefe ve está en
`rust-core/src/mobile/supervisor.rs:1883` en **las dos** builds (`8e0f8914` y
`40c52899`), y en **1890** en la lane. El informe cita **1890** ⇒ **todas sus
referencias de `supervisor.rs` están desplazadas +7** respecto de la build en
servicio. El resto de ficheros citados tiene derivas de -15 a +8 (tabla §2).

⇒ **Lo que el informe demuestra sobre el CÓDIGO sigue valiendo** (los bloques de
código son los mismos; lo que se mueve es el número de línea). **Lo que se cita
por número de línea hay que corregirlo**.

## 1. Veredicto por afirmación

| # | Afirmación | Veredicto | Por qué (medido) | El dato que la cerraría |
|---|---|---|---|---|
| **A1** | El que relanza es el supervisor **Rust** (mensaje sin tilde y sin «intento N»), no el shell | **PARCIAL** | El texto Rust es `megadaemon no esta corriendo: relanzando` en `supervisor.rs:1883` (sin tilde, sin «intento») y el de shell en `deploy/99-megadaemon.sh:1817` («no está corriendo … (intento $i)») ⇒ **la forma del mensaje sí discrimina**. Pero la **línea citada (1890) es de la lane**; en la build en servicio es **1883**. Y la *forma* del mensaje **no puede decir qué build corre**: es idéntica en ambas | `ps -A -o args` filtrando supervisor/99-megadaemon en el móvil + `cat /data/adb/megadaemon/current` (el informe ya medió `versions/7b6517b → a5412c8/megadaemon-core`) y el mapeo `git log --oneline` del repo con `grep 7b6517b` |
| **A2** | El bucle lo produce el SIGKILL del supervisor tras 3 sondas fallidas, y la sonda sólo aguanta 8 s | **PARCIAL** | El mecanismo existe y está en `supervisor.rs:1927-1943` (no en 1938-1949): `unresponsive_streak >= 3` → `reiniciar_daemon` → `procs::senal(pid, SIGKILL)` (`supervisor.rs:2115` y `:2126`, no 2122/2133). La sonda es `http_get` (`mobile.rs:459`): `connect_timeout` **5 s** en `:472` y `set_read_timeout` **8 s** en `:475` (el informe cita «470-472», que sólo cubre el connect). **PERO**: si el puerto no escucha, el connect falla **al instante** ⇒ 3 fallos en 3 vueltas (~15 s), no 8 s cada uno; el timeout de 8 s sólo aplica si el daemon **acepta y se cuelga**. El addendum §9.1 del propio informe ya lo admite. Además la rama «Muerto» **no** relanza cada 5 s: hace `sleep(backoff(fast_fails))` (10→300 s) | `grep -n "no responde /health" /sdcard/megadaemon.log` y **los segundos entre líneas consecutivas**: 5 s ⇒ fallo rápido (puerto cerrado), 25-30 s ⇒ timeout de lectura (daemon colgado). Con `ss -ltn` sobre el puerto 9090 se separa el caso |
| **A3** | Los 207 zombies son hijos del supervisor; el reaper del daemon no puede recogerlos | **CONFIRMADA** | El comentario del código es **FALSO**: `supervisor.rs:177` dice «`setsid`: el daemon NO es hijo del supervisor» ⇒ **setsid() cambia sesión y grupo, NO la relación padre-hijo**. El daemon lo fork-ea el supervisor (`cmd.spawn()` en `:179-180`) y el `Child` se tira sin `wait()` ⇒ al morir queda zombi del supervisor. Y el reaper del daemon sólo recoge **sus** hijos: `sys/reaper.rs:55-61` (el `if ppid != yo` está en `:58`). Además el reaper sólo recoge mayores de 300 s (`presion.rs:683`). Matiz que el informe no dice: la relación sólo vale **mientras viva el supervisor**; al morir él, el daemon se reparenta a init | `ps -A -o pid,ppid,stat,comm` filtrando los que empiezan por Z, y agrupar por PPID: si el PPID mayoritario es el del supervisor, queda confirmada. **Ya está corregido** por el root en `4b143535` (§9.3 del informe) |
| **A4** | El motor local no arranca por la **CARGA**, no por la RAM | **PARCIAL** | El **orden** del informe es correcto: `presion::clasificar` (**está en `presion.rs:111`, no en 130-200**) comprueba ① RAM crítica ② swap mínimo ③ swap ≥ 85 % ④ swap ≥ 60 % ⑤ carga ≥ 30 ⑥ carga ≥ 12 ⑦ RAM de aviso ⇒ **la RAM y el swap mandan antes que la carga**. **PERO** la atribución a la carga es una **suposición sin marcar**: el informe **nunca midió `/proc/meminfo`**. El propio código anota que ese móvil estaba al **79 % de swap** (comentario MEASURED 2026-12-05) ⇒ con `swap_usado_aviso_pct` = 60 % el nivel sería Aviso **por el swap**, con el **mismo mensaje de error**. Lo único que prueba el mensaje del jefe es que el nivel era **Aviso** (no Crítico) — y Aviso tiene **tres** causas posibles (swap 60 %, carga 12, RAM ≤ 1.500.000 kB). Líneas: `arrancar_motor_local` en **1495** (no 1503), el knob en **1508** (no 1514), el error en **1511** (no 1517), el mensaje del jefe en **1462** (no 1466) | `grep -E "MemAvailable|SwapTotal|SwapFree" /proc/meminfo` o, mejor, el propio motivo que el guardián escribe: `presion::medir()` devuelve la razón («the swap is X % in use» vs «the load of one minute is X») y esa razón está en el log y en `state/` ⇒ **no hay que adivinar** |
| **A5** | El guardián puede arrancar el túnel, pero con un `tunel_binario` por defecto equivocado; y `asegurar_tunel` sólo se llama en la rama «daemon vivo» | **REFUTADA en la referencia, PARCIAL en la sustancia** | `asegurar_tunel` se llama en **TRES** sitios, no uno: **`:1864`** (ANTES del bucle, con el comentario «Los túneles se levantan ANTES de arrancar el daemon»), **`:1948`** (rama «daemon vivo») y **`:1973`** (el bucle suelto `correr_tunel`). La línea citada **1955** es un comentario, no una llamada ⇒ la frase «sólo se llama en la rama daemon vivo» es **falsa tal como está escrita**. Lo que sí sobrevive: **dentro** del bucle, las ramas «Muerto» (`:1882-1925`) e «Inconcluyente» **no** lo llaman ⇒ si cloudflared muere con el daemon muerto, el supervisor no lo relanza. El `tunel_binario` por defecto SÍ es el de Termux (`presion.rs:400-403`, `effective_config.rs:929` ✓), y `no_binario` está en **`presion.rs:443`** (no 430-436). **PERO** el guardián (`presion::tick`) se llama desde **`bus_ejecutor.rs:345`**, o sea **dentro del daemon** ⇒ si el daemon está muerto, el guardián tampoco corre | `grep -i tunel_binario /data/adb/megadaemon/state/config.json` + `ls -la /data/adb/megadaemon/cloudflared` + `grep -n no_binario /data/adb/megadaemon/megadaemon.log` |
| **A6** | El guardián barre /proc 9 veces por ciclo ⇒ ~80.000 lecturas ⇒ es la causa de load1=22 | **REFUTADA (la causalidad); las cifras de lecturas son correctas** | El código es el descrito: `presion::pids_de` (**`presion.rs:303`**, no 308-340) lee `comm` (`:313`) y **`cmdline` (`:318`)** de **cada** tarea, y se llama 7 veces en `proteger_control_plano` + 2 en `tunel` = **9** ✓; 8.834 × 9 ≈ **79.500** lecturas/min ✓. **PERO el coste medido no sostiene la causa**: en este sandbox, un barrido completo cuesta **47,5 µs por tarea** ⇒ 8.834 tareas = **0,42 s** por barrido ⇒ 9 barridos por minuto = **3,8 s de CPU por minuto = 6,3 % de UN núcleo = 0,8 % de los 8 núcleos**. Y es **un solo hilo** ⇒ puede aportar **como máximo 1** al contador de runnable de `/proc/loadavg`, **no 22**. Los 22 runnable son **22 hilos distintos despertando**: la causa está en las ~8.834 tareas, no en el barrido | `top -H` o `ps -eLo pid,tid,stat,pcpu,comm --sort=-pcpu` con head -30 ⇒ los 22 hilos runnable. El barrido no aparece (es 0,8 %) |
| **A7** | Nada poda la bóveda de adjuntos | **CONFIRMADA** | `podar_caches` (`supervisor.rs:464-487`) poda **sólo** `dex/` (7 días) y `sync_snap/` (14 días). `MAX_BYTES_POR_IMPORT` = 256 MB (`attachments_vault.rs:51`) y `MAX_POR_IMPORT` = 500 (`:54`) son **por importación**. Un `git grep` de TODO el repo por cualquier poda o limpieza del directorio de adjuntos **no devuelve nada** ⇒ el vault **crece de forma monótona** ✓ | `du -sk /data/adb/megadaemon/state/attachments` dos veces con 24 h de diferencia. La prueba de código ya es concluyente |

### Resumen

- **CONFIRMADA**: A3, A7.
- **PARCIAL** (la conclusión se sostiene; la línea o la atribución no): A1, A2, A4.
- **REFUTADA**: A5 (la referencia y la frase), A6 (la causalidad).
- **NO VERIFICABLE** desde el código: cuál de las tres rutas mató al daemon (SIGKILL
  del supervisor / OOM killer / panic). Lo decide `/proc/<pid>/stat` (campo 38 =
  exit_signal, 52 = exit_code) y `dmesg`, como ya dice el informe.

## 2. Referencias fichero:línea ERRÓNEAS (contra `8e0f8914`, la build en servicio)

| Cita en el informe | Real | Error | Nota |
|---|---|---|---|
| `mobile/supervisor.rs:1890` | **1883** | +7 | el mensaje del re-lanzamiento |
| `mobile/supervisor.rs:1938-1949` | **1927-1943** | +11/+6 | el bloque de los 3 fallos |
| `mobile/supervisor.rs:1955` | **1864 / 1948 / 1973** | — | 1955 es un comentario; hay 3 llamadas |
| `mobile/supervisor.rs:1503-1520` | **1495-1514** | +8/+6 | `arrancar_motor_local` |
| `mobile/supervisor.rs:1514` | **1508** | +6 | la lectura del knob |
| `mobile/supervisor.rs:1517` | **1511** | +6 | el texto del error de Aviso |
| `mobile/supervisor.rs:1466` | **1462** | +4 | el mensaje que ve el jefe |
| `mobile/supervisor.rs:2122` y `:2133` | **2115** y **2126** | +7 | los dos `SIGKILL` |
| `mobile/supervisor.rs:1290` | **1291** | +1 | el `spawn()` de cloudflared |
| `mobile/supervisor.rs:1873` | **1866** | +7 | el `loop` |
| `mobile.rs:470-472` | **472** (connect) y **475** (read) | — | el rango no incluye el timeout de lectura |
| `presion.rs:130-200` | **111-…** | +19 | `clasificar` |
| `presion.rs:308-340` | **303-324** | +5 | `pids_de` |
| `presion.rs:303` (la lectura del cmdline) | **318** | −15 | |
| `presion.rs:430-436` (`no_binario`) | **443** | −7 | |
| `presion.rs:398-406` | **400-403** | −2 | `tunel_binario` |
| `sys/reaper.rs:59` | **58** | +1 | el `if ppid != yo` |
| `mobile/sys.rs:60-75` | **62** (setsid) | +2 | |
| `stack.rs:505-513` | **512** (`h.wait()`) | ✓ | correcto |
| `sync.rs:258-291` | **255** | +3 | `load_store` |
| `sync.rs:534-536` | **531** | +3 | `stored_conversations` |
| `sync/conversation_hub.rs:381` | **382** | +1 | |
| `android.rs:303-316` | **301** | +2 | `audit` |
| `procs.rs:151-174` | **151** | ✓ | correcto |
| `attachments_vault.rs:810-842` | **814** | −4 | `limpia_temporales` |
| `knobs.rs:316-342` | **316** es un `assert!` de un test | — | no es `validar_cambios` |
| `main.rs:150-155` | **150** es un comentario | — | el auto-update está en otro sitio |
| `mobile/keeper.rs:170-175` | **170** es una llave | — | |
| `deploy/99-megadaemon.sh:1817` | **1817** | ✓ | correcto |
| `deploy/99-megadaemon.sh:1731` | comentario del auto-update | — | |
| `deploy/tunnel-watchdog.sh:24` | **24** | ✓ | correcto |
| `deploy/98-cloudflared.sh:89` | **89** | ✓ | correcto |
| `effective_config.rs:929` | **929** | ✓ | correcto |
| `attachments_vault.rs:51` y `:54` | **51** y **54** | ✓ | correctos |
| `supervisor.rs:464` (`podar_caches`) | **464** | ✓ | correcto |
| `mobile.rs:654` (`CODIGO_PANIC`) | **654** | ✓ | correcto |
| `mobile.rs:213` (`interval_vigila`) | **213** | ✓ | correcto |

**El auditor reproducible (`crates/herramientas/target/release/md-auditar-referencia`) da 15 desajustes contra `8e0f8914`
y sube a 30 contra la lane `38825ece`: esa es la prueba de que el informe leyó la
lane. De las 47 referencias auditadas, 14 están desplazadas o apuntan a la línea
equivocada; ninguna cambia la conclusión del hallazgo** (el bloque de código es el
mismo), pero **ninguna sirve para navegar por el móvil** tal como está.

## 3. El cambio mínimo con más impacto por línea tocada

| Cambio | Líneas | Impacto | Por qué es el mínimo |
|---|---|---|---|
| `mobile/supervisor.rs`: **esperar al `Child`** (hilo con `hijo.wait()`), el patrón que el repo ya usa en `stack.rs:512` y `self_repair.rs:1965` | **+3** | Elimina los 207 zombies y el `SIGKILL` encadenado | Sin zombies, el reaper puede recogerlos; además el supervisor deja de acumular un hijo zombi por cada defunción del daemon |
| `presion.rs`: **cachear el barrido de `/proc` 5-10 s** | **+6** | 9 barridos → 1-2 por minuto | **Medido**: el barrido cuesta 0,42 s con 8.834 tareas (47,5 µs por tarea). El ahorro es real pero **NO explica load1=22** (0,8 % de la CPU): el beneficio de verdad es que el guardián no se añade 0,42 s de latencia a su propia vuelta |
| `effective_config.rs`: **declarar los 5 knobs de presión** (`presion_carga_aviso` 12, `presion_carga_critico` 30, `presion_parar_motor_aviso` true, `presion_swap_usado_aviso_pct` 60, `presion_swap_usado_critico_pct` 85) en la sección `movil` | **+15** | Los knobs dejan de ser invisibles (hoy no aparecen en el catálogo de la UI ni tienen rango validado) | Es lo que hace que el ajuste sea *configuración* y no *cambio de código*: sin declararlos, escribir en `config.json` funciona pero no se ve ni se valida |
| `effective_config.rs`: **el valor por defecto de `movil.tunel_binario`** → el prefijo (`/data/adb/megadaemon/cloudflared`) con **fallback** al de Termux si no existe | **+4** | El guardián vuelve a poder levantar el túnel | Hoy el defecto apunta a un binario que **no existe** en el móvil ⇒ `no_binario` siempre (`presion.rs:443`) |
| `mobile/supervisor.rs`: **sacar `asegurar_tunel` de la rama «daemon vivo»** (llamarlo en cada vuelta, o una vez por vuelta antes del `match`) | **+1** (mover la línea) | El túnel se asegura aunque el daemon esté muerto | Corrige de una línea lo que el informe plantea como P1.2 y refuerza lo que ya hace la llamada de `:1864` |
| `attachments_vault.rs`: **tope global del vault** (no sólo por importación) | **+8** | Acota los 5,8 GB | El tope por importación (256 MB) permite 5,8 GB en 23 importaciones; el global corta el crecimiento monótono |
| `mobile.rs`: **timeout de lectura de la sonda por knob** | **0** | — | Ya está hecho por el frente P0 (`red.supervisor_sonda_read_timeout_s`, defecto 25); el informe sólo lo menciona en su addendum §9.8(c) |

**El cambio con más impacto por línea tocada es, en orden**: (1) `supervisor.rs`
esperar al `Child` (+3 líneas, mata los 207 zombies), (2) `effective_config.rs`
declarar los 5 knobs (+15 líneas, devuelve el control al agente), (3)
`effective_config.rs` el defecto de `tunel_binario` (+4 líneas, devuelve la puerta
de entrada).

**Lo que NO hay que tocar** (y el informe lo propone): subir `MAX_LOAD` en el
shell (`deploy/tunnel-watchdog.sh:21` y `deploy/98-cloudflared.sh:89`) es
correcto, pero **no es el mínimo**: el frente P1 ya lo ha arreglado con una crate
nativa (§9.6 del informe) y el shell es sólo el respaldo.

## 4. Suposiciones sin respaldo que el informe no marcó

1. **«el motor local no arranca por la CARGA»** (§5.2): no se midió `/proc/meminfo`.
   Con el 79 % de swap anotado por el propio código, el swap basta para explicar
   el mismo nivel de Aviso. **Hay que medirlo, no deducirlo**.
2. **«la sonda es el cuello de botella»** (A2): el caso rápido (puerto cerrado ⇒
   fallo instantáneo) es **más probable** que el caso lento (read timeout). Lo
   distinguen los segundos entre líneas del log.
3. **«9 barridos ⇒ realimentación positiva ⇒ la causa del load»** (A6): la
   aritmética de las lecturas es correcta, la del coste **no** (6,3 % de un
   núcleo, un solo hilo ⇒ +1 runnable como mucho).
4. **«la forma del mensaje identifica la build»** (A1): la forma **no**; sólo el
   sha16 del binario en servicio (`reinicios.log` / `current`) identifica la build.
5. **«el guardián puede arrancar el túnel él mismo»** (A5): el guardián corre
   **dentro** del daemon (`bus_ejecutor.rs:345`) ⇒ si el daemon está muerto, el
   guardián no corre: no es una segunda vía de entrada, es la misma.
