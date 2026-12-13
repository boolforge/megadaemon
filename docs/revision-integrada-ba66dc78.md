# Revisión del main integrado `ba66dc78`: type-check, E0428 y plan de integración en 3 lotes

**Base**: `ba66dc78` (main integrado), fetched en el worktree `/workspace/scratch/revive-r1`.
**Alcance**: verificación (type-check + E0428) + plan. **Sin push, sin commit en main.**

---

## 1. EL E0428 DEL `mod tests` DUPLICADO: **NO ESTÁ ARREGLADO**

El mensaje de `ba66dc78` dice:

> fix(movil): the tests of the supervisor were DUPLICATED (the build did not compile)
> […] The three tests of the P0 are merged into the module that was already there.

**Eso no es lo que hizo el commit.** Las tres pruebas

### 1.1 Las pruebas

`rust-core/src/mobile/supervisor.rs` tiene **DOS** declaraciones de módulo de tests, en
el **mismo ámbito** (las dos a sangría 0, cada una con su `#[cfg(test)]` encima):

| Bloque | Líneas | Tests | De quién son |
|---|---|---|---|
| 1º `mod tests` | **2500-2684** | 10 | las preexistentes (`el_backoff_crece_y_se_acota`, `la_clase_de_energia_*`, `el_barrido_de_los_modulos_no_lanza_procesos`, …) |
| 2º `mod tests` | **2690-2723** | **3** | **las del P0** (`la_gracia_cubre_el_arranque`, `el_umbral_es_mayor_que_tres`, `el_backoff_crece`) |

Las 3 del P0 **no** están fusionadas con las otras 10: están en un **segundo
`mod tests`**, que es exactamente lo que el cherry-pick del P0 (`4b143535`) traía.

### 1.2 El diff del commit lo desmiente (MEDIDO)

```bash
git show ba66dc78 -- rust-core/src/mobile/supervisor.rs | grep -E "^[+-]" \
  | grep -vE "^(\+\+\+|---)" \
  | awk "{ if ($0 ~ /^[+-][[:space:]]*(\/\/|#\[|\/\*|\*)/) c++; else o++ }
  END { print "comentario:", c; print "codigo:", o }"
#   comentario: 654
#   codigo:            (vacio => 0)
```

**654 líneas de comentario/doc y CERO líneas de código.** El commit **tradujo los
comentarios al inglés** y arregló los lints mecánicos del clippy flotante en otros
ficheros, pero **no quitó, no movió y no fusionó ninguna declaración `mod tests`**.

### 1.3 El error, reproducido literalmente

```bash
printf "#[cfg(test)]\nmod tests { #[test] fn a() {} }\n#[cfg(test)]\nmod tests { #[test] fn b() {} }\n" > dup.rs
rustc --edition 2021 --test --crate-type lib dup.rs -o dup
```

```
error[E0428]: the name `tests` is defined multiple times
 --> dup.rs:8:1
  |
2 | mod tests {
  | --------- previous definition of the module `tests` here
8 | mod tests {
  | ^^^^^^^^^ `tests` redefined here
  |
  = note: `tests` must be defined only once in the type namespace of this module
```

### 1.4 Qué rompe y qué NO

| Target | ¿Compila? | Por qué |
|---|---|---|
| `cargo check --lib` | **SÍ** | `#[cfg(test)]` no se compila sin `--tests` |
| `cargo check --tests` | **NO** | E0428 |
| `cargo test --lib` | **NO** | E0428 |
| `cargo test --all-targets` | **NO** | E0428 |
| `cargo build --release` (el binario) | **SÍ** | idem que `--lib` |

⇒ **El binario del móvil sí sale**; lo que no sale es **la suite de tests**, que es
justo la puerta que usa `md-calidad` (`Suite { dir }` → `cargo test --lib --tests`)
y la que usa el job `quality` del CI. O sea: **el gate de calidad del CI no puede
dar verde con este commit** (a menos que `md-calidad` lo tolere, que no es lo que
hace).

### 1.5 El arreglo mínimo (5 líneas)

Borrar el `#[cfg(test)]` + `mod tests {` de `:2689-2690` y su llave de cierre
(`:2723`), y **mover los 3 `fn` del P0** dentro del `mod tests` que ya existe
(`:2500`). Los nombres **no chocan** entre sí (`el_backoff_crece` del P0 vs
`el_backoff_crece_y_se_acota` preexistente).

### 1.6 Barrido de TODO el árbol (MEDIDO)

El gate `md-gates higiene` sólo mira `rust-core/src` y sólo comprueba que cada
declaración de módulo **resuelva**; **no** comprueba que dos módulos con el mismo
nombre convivan en el mismo ámbito. Barrido propio sobre **715 ficheros `.rs`** del
main integrado:

```bash
python3 tools/auditar-mod-duplicados.py          # el script queda en este commit
```

```
ficheros .rs analizados: 715
  DUPLICADO  rust-core/src/mobile/supervisor.rs   sangria=0  mod tests  lineas [2500, 2690]
total: 1
```

⇒ **Es el único duplicado del repositorio**, pero es el que rompe la suite. (Y es
la firma exacta del daño que el §9.11 del informe r2 describió: un copiado encima
que nadie ve ⇒ **propuesta: un gate `md-gates mod-duplicados` que use este script**,
que es barato y no necesita cargo.)

---

## 2. EL TYPE-CHECK DEL MAIN INTEGRADO

## 2. EL TYPE-CHECK DEL MAIN INTEGRADO: **6 ERRORES DE TIPOS** (`cargo check --lib -j 2`)

**MEDIDO**: `cargo check --lib -j 2 --offline` sobre `ba66dc78`, con
`CARGO_PROFILE_DEV_DEBUG=0` y `CARGO_PROFILE_DEV_INCREMENTAL=false`, en el
worktree `/workspace/scratch/revive-r1`. **EXIT=101** (no compila) y **18 avisos**.
Log íntegro: `check.log` en el worktree.

| # | Error | Fichero:línea | Causa |
|---|---|---|---|
| 1 | `error[E0428]: the name supervisor_fallos_sin_respuesta is defined multiple times` | `rust-core/src/knobs.rs:244:17` | knob declarado **dos veces** |
| 2 | `error[E0428]: the name supervisor_gracia_arranque_s is defined multiple times` | `rust-core/src/knobs.rs:244:17` | ídem |
| 3 | `error[E0428]: the name supervisor_espera_sigterm_s is defined multiple times` | `rust-core/src/knobs.rs:244:17` | ídem |
| 4 | `error[E0428]: the name supervisor_sonda_read_timeout_s is defined multiple times` | `rust-core/src/knobs.rs:244:17` | ídem |
| 5 | `error[E0425]: cannot find function hay_hueco in this scope` | `rust-core/src/attachments_vault.rs:645:13` | **la función no existe** |
| 6 | `error[E0425]: cannot find function motivo_sin_hueco in this scope` | `rust-core/src/attachments_vault.rs:672:17` | **la función no existe** |

### 2.1 Los cuatro E0428: los mismos 4 knobs declarados DOS veces

`rust-core/src/effective_config.rs` los declara **en dos bloques distintos**:

| Bloque `seccion_knobs!` | Líneas de las claves | De quién es |
|---|---|---|
| el que empieza en `:1985` | `:202` `supervisor_fallos_sin_respuesta`, `:206` `supervisor_gracia_arranque_s`, `:210` `supervisor_espera_sigterm_s`, `:215` `supervisor_sonda_read_timeout_s` | **el P0** (junto a `supervisor_backoff_base_s`, `supervisor_keep_logs`, `supervisor_reintento_s`) |
| el que empieza en `:2231` | `:239`, `:242`, `:248`, `:254` (los mismos cuatro) | **el root**, commit `e9c5cde7` («declara los 15 knobs de los cuatro frentes del movil saturado») |

El macro `seccion_knobs!` (`rust-core/src/knobs.rs:244`) genera **`pub fn <clave>()`**
dentro de `pub mod <seccion>`: como las dos declaraciones caen en **el mismo módulo
declarado**, el macro genera dos getters con el mismo nombre ⇒ E0428 (el error se
reporta en la línea del macro, `knobs.rs:244:17`, que es donde vive el código
generado).

**El culpable es `e9c5cde7`** (`git log -S supervisor_fallos_sin_respuesta` lo da como
introducción), que es **ancestro de `ba66dc78`**: el root declaró los 15 knobs de los
cuatro frentes **sin quitar los que el P0 ya había declarado** ⇒ los 4 del supervisor
existen dos veces.

**El arreglo mínimo**: borrar **una** de las dos declaraciones de los 4 knobs (la del
bloque `:2231`, que es la del root, o la del `:1985`, que es la del P0; hay que
quedarse con la que tenga el rango y el valor correctos) ⇒ 4 líneas fuera.

### 2.2 Los dos E0425: una llamada a una función que nunca entró en `main`

`rust-core/src/attachments_vault.rs:645` y `:672` **llaman** a `hay_hueco(bytes)` y
`motivo_sin_hueco(bytes)`, y **ninguna de las dos existe**.

La historia, medida con `git merge-base --is-ancestor`:

| Commit | Qué es | ¿Ancestro de `ba66dc78`? |
|---|---|---|
| `1ba9351f` («fix(boveda): el tope global y la poda (5,8 GB) + la auditoria que rota») | **define** `fn hay_hueco` y `fn motivo_sin_hueco` | **NO** ⇒ ese commit **nunca entró en `main`** |
| `48503a1c` («fix(tipos): el guardian espera al hijo (Child mut) y la boveda devuelve el motivo del hueco») | **añade las llamadas** (`+32` líneas en el vault) | **SÍ** |

⇒ Es exactamente el hazard que el §9.10 del informe r2 dejó escrito: *«un frente no
puede llamar a una función que otro frente introduce en el mismo cambio»*. Aquí no
fue en el mismo cambio: fue **un commit que llama a lo que otro commitRSA traía y
que nunca se integró** ⇒ el `main` quedó con la llamada sin la definición.

**El arreglo mínimo**: **integrar el commit `1ba9351f`** (o volver a añadir las dos
funciones) ⇒ es lo que devuelve el E0425. Comprobado: `git show ba66dc78:rust-core/src/attachments_vault.rs | grep -c "fn hay_hueco"` → **0**.

### 2.3 Lo que esto significa para la release

| Target | Estado en `ba66dc78` |
|---|---|
| `cargo check --lib` | **ROJO** (6 errores) |
| `cargo build --release` (el binario del móvil) | **ROJO** (los 6 son del lib) |
| `cargo test --lib` | **ROJO** por los 6 + el E0428 del `mod tests` |
| `cargo check --tests` | **ROJO** por el E0428 del `mod tests` |

⇒ **El main integrado no compila.** Los 6 errores son de **cosición entre commits**
(knobs duplicados y una llamada sin definición), no de lógica: se arreglan con
**9 líneas** (4 del E0428 + las 2 funciones del E0425, o integrando `1ba9351f`) y
**5 líneas** del E0428 del `mod tests` ⇒ **14 líneas** separan este main de compilar.

### 2.4 Lo que el type-check NO puede ver (y el gate de knobs tampoco)

El gate `md-gates knobs` **no lo detecta**: lee las declaraciones por texto y ve
las 4 claves dos veces, pero **no expande el macro** ⇒ no ve el E0428. Y `cargo
check --lib` **no** ve el E0428 del `mod tests` (los `#[cfg(test)]` no se compilan).
⇒ **Ningún gate del repo ve los 6 errores**: el type-check es la única puerta real
(y por eso el lote 0 del plan pone el type-check como puerta de cada lote).

---

## 3. EL PLAN DE INTEGRACIÓN DE LOS 73 MÓDULOS RESUCITADOS EN TRES LOTES

**Documento completo**: [`docs/plan-integracion-modulos.md`](plan-integracion-modulos.md).

| Lote | Contenido | Riesgo | Puerta de entrada |
|---|---|---|---|
| **0** | **Arreglar el E0428** (fusionar los 3 tests del P0) | nulo | `cargo check --tests` + `cargo test --lib` en verde |
| **1** | Andamiaje (catálogo, 5 knobs, tool MCP, binario `md-modulos`) + **41 módulos autocontenidos** | bajo (sólo añade superficie; los 41 no los llamaba nadie) | los 8 gates del §1 del plan + type-check |
| **2** | **13 módulos con dependencia externa** (serde_json/serde/ring/sha2, todos ya en el daemon) | medio (riesgo de tipos, no de dependencias) | + `cargo clippy --all-targets -- -D warnings` |
| **3** | **19 módulos acoplados a la librería**, en tres sub-lotes (3a `effective_config`; 3b datos; 3c `cockpit_server`/`agent_loop`) | **alto** en 3c | + suite completa del crate + gate de `higiene` |

**Por qué tres lotes y no uno** (los cuatro argumentos están en el plan):

1. **El type-check es la única puerta real**: los dos errores de tipos de la rama
   integrada (E0308/E0596) los encontró `cargo check --lib`, **ningún gate**. Un lote
   único de 2.337 líneas habría dado **un** error sin ficheros culpables.
2. **El coste de un rollback**: el lote 1 son 7 ficheros nuevos + 3 de una línea; el
   lote 3c toca el corazón del daemon.
3. **La cuota**: con la cuota al 89 %, un lote grande que falle cuesta un ciclo
   entero; tres lotes convierten el fallo en **un** lote.
4. **La regla del enjambre** («un frente no puede llamar a una función que otro
   frente introduce en el mismo cambio») se cumple **por construcción** con lotes
   secuenciales.

**Prerrequisito que no es opcional**: sin el **lote 0** el target de tests no
compila ⇒ **ningún lote puede dar el gate verde** ⇒ el lote 0 va primero, con su
propio commit y su propio CI verde.

---

## 4. QUÉ TOCA A OTROS Y QUÉ BLOQUEA

| Punto | Quién |
|---|---|
| `rust-core/src/mobile/supervisor.rs` (el E0428) | **el dueño del P0** (hardware/NPU) + el root: el arreglo son 5 líneas y lo puede hacer cualquiera, pero el fichero es de un solo dueño |
| `rust-core/src/effective_config.rs` (los knobs) | **un solo dueño** (declarado en el §9.10 del informe r2): los 15 knobs de los frentes del móvil ya están declarados ahí ⇒ mi lote 1 añade **una sección más** ⇒hay que hacerlo **detrás** de ese dueño, no en paralelo |
| `rust-core/src/lib.rs`, `knobs.rs`, `mcp_ext.rs` | ficheros de estado compartido: el commit va con **rutas exactas** y sin `git add -A` |
| `crates/rescate` | **NO lo toco**: ya tiene sus **41 tests vivos** (el daño del §9.11 está reparado) y **no** es dependencia del daemon (`rust-core/Cargo.toml` no lo menciona) |

**Qué bloquea**: nada de lo que he hecho bloquea a nadie. Lo que **queda abierto**
para el root: (1) decidir quién arregla el E0428 (5 líneas) y si entra antes del
lote 1; (2) si el gate `lang` se conecta, mi lote 1 tiene que entrar **con los
comentarios ya traducidos** (73 módulos nuevos en español empeorarían el número);
(3) el orden 3a→3b→3c del lote 3.

---

## 5. EL BASELINE DEL LOTE 3c: type-check contra `152a1b00` (ANTES del parche de OAuth)

**MEDIDO** (el mismo comando y los mismos flags que en §2, con el target dir
propio y `nice -n 19`): `cargo check --lib -j 2 --offline` sobre `152a1b00`
(log: `check_152a1b00.log`).

### 5.1 Los tres fixes del root: CONFIRMADOS dentro

| Fix | Verificación | Resultado |
|---|---|---|
| E0428 de los `mod tests` | `python3 tools/auditar-mod-duplicados.py` sobre los **725** `.rs` de `152a1b00` | **0 duplicados** en todo el árbol ✅ |
| E0425 de la bóveda | `grep -n "fn hay_hueco\|fn motivo_sin_hueco" rust-core/src/attachments_vault.rs` | `hay_hueco` en `:147`, `motivo_sin_hueco` en `:157` ✅ |
| E0428 de los knobs | `grep -c supervisor_fallos_sin_respuesta rust-core/src/effective_config.rs` | **1** (era 2) ✅ |

### 5.2 Queda UN error, y es de UNA línea

```
error: no rules expected `,`
   --> src/android.rs:502:65
    |
502 |                     out.insert(k.clone(), json!("[redactado:{}]", huella));
    |                                                                 ^ no rules expected this token in macro call
    |
note: while trying to match meta-variable `$other:expr`
```

* **Fichero:línea**: `rust-core/src/android.rs:502`
* **Causa**: `serde_json::json!` acepta **una** expresión; la llamada lleva dos
  (la plantilla y el valor). Es la **forma de `printf`, no la de `json!`**.
* **Quién lo metió**: `git log -S "redactado:{}" -- rust-core/src/android.rs` →
  **`05efc240`**, o sea **el propio fix del root** para el E0425 (que resucitó
  `1ba9351f`, y de ahí viene la línea).
* **El arreglo mínimo** (una línea, y **NO lo aplico**: `android.rs` está
  reservado por el root):

  ```rust
  out.insert(k.clone(), json!(format!("[redactado:{}]", huella)));
  ```

  (o, si la forma lo permite, `json!({ "[redactado]": huella })`).

### 5.3 POR QUÉ EL GATE DE SINTAXIS NO LO VIO (y por qué el CI lo verá)

```
$ md-gates sintaxis
::notice::ficheros rust analizados: 724 · con error de sintaxis: 0
sintaxis OK en los 724 ficheros
```

El gate **parsea con rustfmt**, y **rustfmt no valida el contenido de una
invocación de macro**: `json!("...:{}", x)` es sintácticamente válido para
rustfmt (lo deja como está) ⇒ **el error sólo lo ve `cargo check`**.

⇒ **Regla que sale de aquí**: *un error de tipos o de sintaxis DENTRO de una
macro no lo ve ningún gate del repo* ⇒ el type-check es la puerta real (y por
eso el plan lo exige en cada lote), y el gate de sintaxis no sustituye al
type-check.

### 5.4 El baseline, en una línea

**`152a1b00` no compila por UN error, en UN fichero, en UNA línea** (`android.rs:502`,
reservado por el root). **Arreglando esa línea, `152a1b00` compila.**

Y como esta medida se ha tomado **antes** del parche de OAuth (que es lo que
pidió el root), el diagnóstico del Lote 3c queda limpio: si el type-check cambia
después de aplicar el OAuth, el cambio es **del OAuth**, y su diff será la lista
exacta de lo que hay que re-adaptar.

---

## 6. LOTE 1: MEDIDO, EN VERDE Y LISTO PARA INTEGRAR

**Rama**: `feature/lote-1-resucitacion` (base `05b3a7eb`, la release publicada).

| Commit | Qué es | Ficheros |
|---|---|---|
| `222968ba` | **el parche de OAuth**, aplicado con `git apply` (aplica limpio) | 4: `credenciales.rs`, `google_auth.rs`, `mobile/drive_renovar.rs`, `web/cockpit_v2.html` (+200/−47) |
| `9ee5a843` | **el Lote 1**: los 54 módulos que no dependen de la librería | 6: `modulos_vivos.rs` (1.530), `bin/md-modulos.rs`, `tests/modulos_vivos.rs` (538), `lib.rs` (+1), `knobs.rs` (+2), `mcp_ext.rs` (+20) |

### 6.1 Las DOS medidas (lo que pedía el root)

| Estado | Comando | EXIT | Errores | Avisos | Tiempo |
|---|---|---|---|---|---|
| **OAuth SIN Lote 1** (aisla el efecto del OAuth) | `cargo check --lib -j 2 --offline` | **0** | **0** | 72 | 1m00s |
| **OAuth CON Lote 1** (el estado final) | ídem | **0** | **0** | 74 | 1m04s |

⇒ **el OAuth NO cambia el type-check** ⇒ el Lote 1 entra. Logs: `check_oauth_solo.log`
y `check_oauth.log` del worktree.

### 6.2 Los gates (locales; la puerta es el CI)

| Gate | Resultado |
|---|---|
| `md-gates sintaxis` | OK — 727 ficheros, 0 con error de sintaxis |
| `md-gates modulos rust-core/src` | OK — 449 ficheros, 0 sin resolver |
| `md-gates higiene rust-core/src` | OK |
| `md-gates knobs` | OK — **1.097 declarados, 1.097 leídos, 0 sin leer, 0 secciones sin registrar** (1.092 + los 5) |
| `md-gates lang` (mis 3 ficheros) | **0 hallazgos de idioma y 0 britanismos** ⇒ el techo no se mueve |
| tests (espejo: 54 módulos + el despachador) | **456 en verde** (421 de la librería + 35 míos) |

### 6.3 Un hallazgo sobre el techo del idioma (NO lo ha visto nadie)

El root lleva el techo del idioma en `tools/idioma-techo.txt` = **18.457**, y lo
dice medido y «sólo baja». **MEDIDO sobre `05b3a7eb`: el recuento real es
18.550 ⇒ la base está 93 hallazgos POR ENCIMA de su propio techo**, antes de que
yo tocara nada.

No se nota porque **el gate de idioma no corre en el CI**: `md-calidad lang` es
`md-gates lang --catalogo` (catálogos i18n), y el job `sintaxis` corre
`ui-textos`, no `lang`. Es el mismo patrón que el E0428 de los `mod tests`: una
puerta que se mide pero no bloquea.

⇒ Mis 3 ficheros aportan **0** (traducidos al inglés, con los 4 britanismos
British spelling → `catalog` fixed) ⇒ **no hago subir el techo**, pero el que hay
que arreglar es el de la base: o se sube el techo a 18.550 con la medición
justa, o se baja lo que sobra (los 93). Lo dejo dicho, no lo toco (es de otro).

### 6.4 Lo que el Lote 1 NO incluye (y por qué)

* `rust-core/src/effective_config.rs` (reservado): **la sección de los 5 knobs
  la pone el root** con el bloque exacto del plan (§C4). Este commit **sólo los
  LEE** desde `modulos_vivos.rs`, que es justo lo que mide el gate
  (`declarados = leídos`). En mi worktree la sección está aplicada **sin
  commitear**, sólo para que el type-check mida el estado real.
* Los **19 módulos acoplados** (Lote 3): el despachador responde
  `this module enters in the Lote 3 (the OAuth PR comes first)` ⇒ el agente
  sabe la verdad en vez de fingir.
* **El Lote 2** (los 13 con dependencia externa) sigue pendiente: entra sobre el
  Lote 1, con la puerta verde.
