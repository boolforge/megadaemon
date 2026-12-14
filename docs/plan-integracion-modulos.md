# Plan de integración de los 73 módulos resucitados (e10d2605) en TRES lotes

**Base**: el main integrado `ba66dc78` (no `origin/main`).
**Fuente**: la rama `feature/resucitar-modulos-vivos`, commit `e10d2605`
(`rust-core/src/modulos_vivos.rs` 1.757 líneas + 5 knobs + tool MCP + binario
`md-modulos` + 38 tests).

**Regla de oro del plan**: un lote **sólo entra si el gate del lote anterior estaba
VERDE EN EL CI** (nunca en local). Y cada lote es un commit con **rutas exactas**
(sin `git add -A`: el índice del repo es compartido).

---

## Lote 0 (PRERREQUISITO, bloqueante): el E0428 del `mod tests` duplicado

**El main integrado NO compila el target de tests**: `rust-core/src/mobile/supervisor.rs`
tiene **dos** `mod tests` al mismo nivel (`#[cfg(test)] mod tests` en `:2499-2500` y en
`:2689-2690`) ⇒ **E0428: the name `tests` is defined multiple times**. Lo trajo el
cherry-pick del P0 (`4b143535`, que añadió un segundo bloque con 3 tests) y **sigue
vivo en `ba66dc78`**: el diff de ese commit en `supervisor.rs` son 654 líneas de
**comentario** y **cero de código**.

**Qué rompe**: `cargo test --lib`, `cargo check --tests`, `cargo check --all-targets`.
**Qué NO rompe**: `cargo check --lib` (los `#[cfg(test)]` no se compilan).

**El arreglo mínimo** (5 líneas): borrar el `#[cfg(test)]` + `mod tests {` de
`:2689-2690` y su llave de cierre, y **mover los 3 tests del P0**
(`la_gracia_cubre_el_arranque`, `el_umbral_es_mayor_que_tres`, `el_backoff_crece`)
dentro del `mod tests` que ya existe (`:2500`). Ojo: `el_backoff_crece` (P0) y
`el_backoff_crece_y_se_acota` (pre-existente) **no chocan de nombre**.

**Gate del lote 0**: `cargo check --tests -j 1` en verde + `cargo test --lib` en verde
⇒ **sin este lote, ningún lote posterior puede dar el gate verde**.

---

## Lote 1 — ANDAMIAJE + 41 MÓDULOS AUTOCONTENIDOS (riesgo bajo)

**Qué entra**: el catálogo, la sección de knobs, la tool MCP, el binario y el
despachador **sólo con los 41 módulos que no dependen de nada** (ni de la librería
ni de otro crate).

| Fichero | Acción | Líneas |
|---|---|---|
| `rust-core/src/modulos_vivos.rs` | nuevo (catálogo + despacho de los 41) | ~1.100 |
| `rust-core/src/lib.rs` | +1 `pub mod modulos_vivos;` | +3 |
| `rust-core/src/effective_config.rs` | sección `modulos_vivos` (5 knobs) | +21 |
| `rust-core/src/knobs.rs` | +1 `v.extend(...KNOBS.iter())` | +2 |
| `rust-core/src/mcp_ext.rs` | +tool y +brazo del dispatch | +20 |
| `rust-core/src/bin/md-modulos.rs` | nuevo (la puerta de la CLI) | +73 |
| `rust-core/tests/modulos_vivos.rs` | nuevo (tests del catálogo y de la guardia) | +461 |

**Por qué este lote es de riesgo bajo**: **no cambia el comportamiento de ningún
módulo existente**: sólo añade una superficie nueva. Los 41 módulos que se conectan
están **declarados pero nunca llamados** ⇒ conectarlos no puede romper a nadie.

**Gates que deben quedar VERDES en el CI antes de integrar el lote siguiente**:

1. `md-gates sintaxis` (todo `.rs` parsea)
2. `md-gates modulos rust-core/src` (toda declaración resuelve)
3. `md-gates higiene rust-core/src` (nada declarado dos veces, nada sin declarar)
4. `md-gates knobs` (**1.074 → 1.079**, los 5 nuevos **leídos** y con su sección registrada)
5. `md-gates ui-textos` + `md-gates ui` + `md-gates self-test`
6. `md-calidad all` (fmt + clippy + suite) — **con el Lote 0 aplicado**, porque `fmt`/`clippy`)
7. `cargo test --lib` (el target de tests) y `cargo test --test modulos_vivos`
8. `cargo check --lib -j 1` (el type-check, que es lo que huntó E0308/E0596 antes)

**Nota de vocabulario**: los 73 módulos viven en español; el gate `lang` mide
20.435 hallazgos de idioma y **no bloquea**, así que este lote **no** lo dispara.
Pero si el gate de idioma se conectara (§10.1(a) del informe r2), este lote
**empeoraría el número**: 73 módulos nuevos con comentarios en español. ⇒ si se
conecta el gatillo, este lote debe entrar **con los comentarios ya traducidos**.

---

## Lote 2 — 13 MÓDULOS CON DEPENDENCIA EXTERNA (riesgo medio)

**Qué entra**: los brazos del despachador de los 13 módulos que sólo dependen de
crates que el daemon **ya tiene** (`serde_json`, `serde`, `ring`, `sha2`):

`canonical_evidence` (ring+serde_json) · `chain_audit` (sha2) · `close_telemetry`
(serde_json) · `credential_fingerprint` (ring) · `diff_comparison` (serde_json) ·
`gobook` (serde+serde_json) · `guarded_read` (serde_json) · `key_admission` (serde) ·
`mcp_grant` (serde) · `quota_failover` (serde_json) · `quota_pool` (serde) ·
`quota_response` (serde_json) · `swift_v1` (serde_json).

| Fichero | Acción | Líneas |
|---|---|---|
| `rust-core/src/modulos_vivos.rs` | +13 brazos del despachador | ~+350 |
| `rust-core/tests/modulos_vivos.rs` | +casos por módulo | ~+250 |

**Riesgo**: **de tipos, no de dependencias** (ninguna dependencia nueva). Por eso el
type-check del CI es la puerta, no los gates.

**Gates**: los 8 del lote 1, **más** `cargo clippy --release --all-targets -- -D warnings`
sobre el crate entero (los arms nuevos son código nuevo y los lints nuevos rompen el
CI si el clippy pasa a ser bloqueante).

---

## Lote 3 — 19 MÓDULOS ACOPLADOS A LA LIBRERÍA (riesgo alto, en 3 sub-lotes)

Estos 19 dependen de módulos de la librería ⇒ **no se pueden probar en aislamiento**
(sin el crate de 435.636 líneas, que aquí no compila). Y cada uno puede obligar a
tocar el módulo del que depende ⇒ **el lote 3 va en tres sub-lotes**, del más
desacoplado al más atado:

| Sub-lote | Módulos | Dependencia interna | Riesgo |
|---|---|---|---|
| **3a** | `agent_debate`, `provider_dialect`, `rrf_fusion`, `protocol` | sólo `effective_config` | bajo: se puede **re-extraer** la lógica pura al crate (como se hizo con `canal-guard`) |
| **3b** | `durable_schema`, `reloj_inyectable`, `task_lease`, `agent_gaps`, `interrupted_close`, `route_origin`, `authorization_grants`, `swift_sba1_header`, `deobf` | `task_scheduler`, `acp_session_store`, `agent_motor`, `agent_digest`, `agent_mejora`, `lotes_credito`, `quota_guard`, `agent_core`, `delegate`, `path_jail`, `swift_archive`, `dex_decompile`, `re_deep`, `re_obf` | medium: the dependency is on **data**, not on a service -> keep the API and wire up the rest |
| **3c** | `data_db`, `daemon_socket`, `masked_key`, `agent_adapters`, `mcp_registry` | `cockpit_server`, `agent_loop`, `providers`, `service_bus`, `mcp_ext`, `tool_policy`, `secretos`, `api_key` | **alto**: `masked_key` depende de `cockpit_server` y `agent_adapters` de `agent_loop`+`providers`+`service_bus` ⇒ tocar estos módulos **es tocar el corazón del daemon** ⇒ **revisar el dueño de cada fichero antes de tocarlo** |

**Gates de cada sub-lote**: los 8 del lote 1 + `cargo test --lib` **completo** (no
filtrado) + los tests de integración de los módulos que se toquen + el gate de
`higiene` (un módulo nuevo declarado sin fichero rompe la librería para TODOS).

**El orden que se propone**: **3a → 3b → 3c**, y sólo si el CI de 3a está verde.

---

## Por qué tres lotes y no uno

1. **El type-check es la única puerta real**: los 2 errores de tipos de la rama
   integrada (E0308/E0596) los encontró `cargo check --lib`, **no** ningún gate. Un
   lote de 2.337 líneas con 73 módulos nuevos de golpe habría dado **un** error y
   **ninguna** pista de qué lote lo causó.
2. **El coste de un rollback**: el lote 1 son 7 ficheros **nuevos** + 3 de una línea
   ⇒ revertirlo es `git revert` de un commit. El lote 3c toca el corazón ⇒ revertirlo
   es otra historia.
3. **La cuota del repo**: con la cuota al 89 %, un solo lote grande que falle =
   un ciclo entero perdido. Tres lotes con puerta verde en cada uno convierten un
   fallo en **un lote** fallido, no en la entrega entera.
4. **La regla del enjambre**: *«un frente no puede llamar a una función que otro
   frente introduce en el mismo cambio»*. Con lotes secuenciales, cada commit ve
   sólo lo que ya está en el main ⇒ la regla se cumple por construcción.

## Qué NO hay que hacer (y está medido)

- **No** integrar los 73 de golpe: el diff sería de ~2.300 líneas y **un** error de
  tipos sin culprits.
- **No** integrar el lote 3c sin el Lote 0: sin el target de tests verde no hay
  forma de saber si un brazo nuevo rompió algo.
- **No** tocar `effective_config.rs` en el lote 3c sin el dueño delante: es el
  fichero de un solo dueño que declaraba el root en el informe r2 (§9.10).
- **No** esperar a la traducción: si el gate de idioma se conecta, el lote 1
  entra con los comentarios en inglés (o no entra).

---

## Correcciones al plan (2026-12-07, a petición del root)

### C1. El type-check es una MEDIDA LOCAL, no una puerta

El root midió que su `cargo check` local **da OOM** en el sandbox; el mío con
`--offline` aguanta (EXIT=101 con los 6 errores de `ba66dc78`, 19 min, log en
`check.log`). ⇒ **el type-check local es una MEDIDA (la más útil que hay: ningún
gate ve los errores de tipos ni el E0428 de los `mod tests`), pero la PUERTA es el
CI**.

| | Qué es | Dónde |
|---|---|---|
| **Puerta** | los 8 gates del §1 del plan + el CI verde del lote | **CI** (nunca local) |
| **Medida local** | `cargo check --lib -j 2 --offline` (con `CARGO_PROFILE_DEV_DEBUG=0`, `INCREMENTAL=false`) | worktree propio, target dir propio, `nice -n 19` |

El cambio de un lote sigue exigiendo **gate verde EN EL CI**; el type-check local
sirve para no gastar un ciclo del CI descubriendo un error de tipos.

### C2. El Lote 3c NO modifica `cockpit_server.rs` ni `agent_loop.rs`

Medido en el código de `ba66dc78`:

| Módulo acoplado | Lo que importa | Lo que necesita MI brazo |
|---|---|---|
| `masked_key` | **sólo `serde_json`** (`masked_key.rs:21`) | `mask_api_key(&str) -> String`, `api_key_hint`, `mask_account_id`, `is_placeholder_key`, `redacted_key_json` |
| `agent_adapters` | `crate::agent_loop::{ChatBackend, ChatOutcome, ProviderRef, Router}` y `crate::service_bus::{ServiceBus, TaskType}` (`agent_adapters.rs:16-18`) | `task_type_of(&str) -> TaskType` (para serializarlo: `service_bus::TaskType::as_str`) |

⇒ **el diff del Lote 3c es sólo `rust-core/src/modulos_vivos.rs` (+ sus tests)**:
llama a la API pública de `cockpit_server`/`agent_loop` **sin modificarlos**. El
acoplamiento es **de llamada, no de edición** ⇒:

* **no hay conflicto de merge** con el PR de la UI (OAuth), en ningún orden;
* el riesgo del Lote 3c es **semántico**, no textual: si el PR de OAuth cambia la
  semántica de `api_key`/`secretos`/`agent_loop` (la autenticación y el
  enrutado del modelo), mis brazos tienen que **re-verificarse contra la API
  final**, y eso lo hago yo mejor que el autor del PR de OAuth (que tendría que
  revisar un diff que no conoce).

### C3. Orden de integración del Lote 3c frente al PR de la UI (OAuth)

**Preferencia: primero el PR de la UI (OAuth) sobre `main`, y después el Lote 3c
re-apoyado encima.** Tres razones, en orden de peso:

1. **Quien entra último es quien resuelve.** El PR de OAuth toca
   `cockpit_server.rs` (las rutas y el middleware de autenticación) y quizá
   `agent_loop` (la resolución de modelo): su autor conoce su diff y la intención
   de la UI. Mi Lote 3c es **mecánico** (unos brazos más en `modulos_vivos.rs`) ⇒
   si soy el último, resuelvo yo un conflicto que es mío y él no tiene que
   re-verificar nada mío.
2. **El Lote 3c lee justo el territorio que el OAuth cambia**: los brazos de
   `masked_key` y de `agent_adapters` leen `api_key`, `secretos` y el enrutado
   del modelo. Escribirlos contra la API **final** (OAuth ya dentro) evita que un
   cambio de semántica de la autenticación invalide un brazo que yo ya probé.
3. **La UI del jefe tiene que estar viva**: con el OAuth **encima** de un `main`
   donde el Lote 3c ya está verde en el CI, una regresión de la UI es
   evidentemente del cambio de OAuth (el último que entró), y el Lote 3c ya está
   probado. Al revés, el PR de OAuth se apoyaría sobre un `main` cuyo Lote 3c
   acaba de tocar el enrutado y la autenticación.

**Corolario operativo**: el Lote 3c entra **después** de que el PR de OAuth esté
en `main` **y** el CI verde; y su type-check local se corre **contra esa base**
(no contra `ba66dc78`).

### C4. Ficheros protegidos: qué necesita de verdad mi Lote 1

El root reservó `rust-core/src/effective_config.rs`, `rust-core/src/mobile/supervisor.rs`
y `rust-core/src/attachments_vault.rs`.

| Fichero | ¿Lo toca mi Lote 1? | Detalle |
|---|---|---|
| `rust-core/src/effective_config.rs` | **SÍ, sólo para la sección de knobs** (5 knobs, 21 líneas) | **El gate de knobs sólo lee ese fichero** (`crates/gates/src/knobs.rs:63,157`) ⇒ la sección tiene que estar ahí; no hay alternativa (una sección en otro fichero no se ve) |
| `rust-core/src/mobile/supervisor.rs` | **NO** | el Lote 1 no lo toca |
| `rust-core/src/attachments_vault.rs` | **NO** | el Lote 1 no lo toca |

**Propuesta al root (para no pisarnos)**: que **aplique él** el bloque de la sección
(de 21 líneas) cuando cierre su ciclo del CI, o que me dé **la base exacta** y lo
aplique yo después. El bloque es exactamente este (del commit `e10d2605`):

```rust
// The knobs of the resurrected modules.
//
// MEASURED (2026-12-06): the 73 modules that the daemon declared and never
// used are now reachable (modulos_vivos). These knobs are what makes them
// SAFE to reach: the engine can switch them off, cap what they return, cap
// what they read and forbid the ones that write.
crate::seccion_knobs! {
    seccion_modulos_vivos, mod modulos_vivos {
        /// Master switch of the resurrected modules.
        habilitado: bool = true, por ambos;
        /// Maximum number of elements that a module returns in one answer.
        max_elementos: u64 = 200, rango 1..=10000, por ambos;
        /// Ceiling of the bytes of the input of a module.
        max_bytes_entrada: u64 = 1048576, rango 1024..=16777216, por ambos;
        /// Declared timeout of one operation of a module.
        timeout_ms: u64 = 2000, rango 100..=60000, por ambos;
        /// Whether the modules that WRITE may run (by default: NO).
        permitir_escrituras: bool = false, por ambos;
    }
}
```

Y el registro de la sección en `rust-core/src/knobs.rs` (función `todas()`), que
**no** está reservado y es mío:

```rust
    // MEASURED (2026-12-06): the knobs of the resurrected modules.
    v.extend(crate::effective_config::modulos_vivos::KNOBS.iter());
```

⇒ Con eso, el Lote 1 **no toca ningún fichero reservado**: los 5 knobs los declara
el root y yo sólo **los leo** desde `modulos_vivos.rs` (que es lo que el gate
mide: declarados = leídos).

### C5. Lote 0: RESUELTO por el root (no lo repito)

El root lo hizo (no es mio): 

| Commit | Qué arregla |
|---|---|
| `05efc240` | **E0425 de la boveda**: resucita `1ba9351f` entero (el tope global, la poda por edad con candado y la auditoría que rota) ⇒ `hay_hueco`/`motivo_sin_hueco` vuelven a existir |
| `cd8c33bb` | **E0428 de los `mod tests`: UN solo bloque** (los 13 tests juntos) |
| `152a1b00` | **la llave que faltaba**: al fusionar los dos bloques se comió el cierre y el fichero parseaba con `unclosed delimiter` ⇒ por eso caía el build ARM64. **+1 línea** |

**HEAD de referencia para las medidas: `152a1b00`** (no `ba66dc78`).

⇒ **El Lote 0 del plan queda CERRADO y no lo ejecuto.** Lo que sí hago es el
**Lote 1** (que ya no depende del Lote 0) y el **Lote 2**, y el **Lote 3c** con la
base del PR de OAuth encima.

### C6. Ficheros reservados: se suma `android.rs`

Reservados por el root (**no los toco**): 

* `rust-core/src/effective_config.rs`
* `rust-core/src/mobile/supervisor.rs`
* `rust-core/src/attachments_vault.rs`
* `rust-core/src/android.rs` *(nuevo en esta reserva)*

Míos: `crates/gates/src/knobs.rs` (el registro en `todas()`, +2 líneas) y lo que
añada el Lote 1.

**El bloque de los 5 knobs lo pone el root** (sección C4) ⇒ mi Lote 1 **no toca
ningún fichero reservado**: los knobs los declara él y yo **sólo los leo** desde
`modulos_vivos.rs` (que es lo que mide el gate: declarados = leídos).

### C7. El baseline del Lote 3c: el type-check ANTES del parche de OAuth

Procedimiento que pide el root, y que queda escrito para que el diagnóstico sea
de una vez:

1. **ANTES** de aplicar el parche de OAuth: `cargo check --lib -j 2 --offline`
   contra la base **sin** OAuth ⇒ **medida base** (con los tres fixes ya dentro:
   152a1b00).
2. Aplicar el parche de OAuth.
3. **DESPUÉS**: el mismo type-check.
4. Si el resultado **cambia**, el cambio lo causó el OAuth (y no mi Lote 3c): el
   diff del type-check es la lista exacta de lo que hay que re-adaptar.

⇒ Por eso el Lote 3c **nunca se aplica sobre una base sin medir**: la medida
base se toma **siempre** antes, y el Lote 3c se aplica encima de OAuth **con las
dos medidas** en la mano.

### C8. Lote 1: MEDIDO y LISTO (2026-12-07)

| Commit | Qué | Ficheros |
|---|---|---|
| \`222968ba\` | el parche de OAuth (aplicado con \`git apply\`, aplica limpio) | 4 (los del front de la UI) |
| \`9ee5a843\` | el Lote 1 (54 modulos + el despachador + la tool + la CLI + los tests) | 6 |

Base \`05b3a7eb\`. **Las dos medidas dan EXIT=0 y 0 errores** (OAuth sin Lote 1:
0 errores; OAuth con Lote 1: 0 errores) => el OAuth no cambia el type-check y el
Lote 1 entra. Gates locales: sintaxis OK (727), modulos OK (449, 0 sin resolver),
higiene OK, knobs OK (1.097 declarados, 1.097 leidos), idioma 0 hallazgos y 0
britanismos en mis 3 ficheros, 456 tests en verde.

**El Lote 2** (los 13 con dependencia externa) entra encima del Lote 1, con la
puerta verde. **El Lote 3** (los 19 acoplados) va ENCIMA del PR de OAuth, como
acordado.

**Hallazgo colateral**: el techo del idioma (18.457) ya estaba 93 por debajo del
recuento real de la base (18.550) => la puerta del idioma no bloquea y por eso
nadie lo ve. No lo toco (es de otro), pero queda dicho.
