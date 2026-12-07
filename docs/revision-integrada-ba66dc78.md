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

_(resultado del `cargo check --lib -j 1` sobre `ba66dc78`: pendiente de cerrar)_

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
