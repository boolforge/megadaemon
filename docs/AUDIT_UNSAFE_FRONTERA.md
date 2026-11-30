# La frontera de `unsafe` del crate Rust — auditoría y manual de migración

> MEDIDO el 2026-11-30 sobre `main` (0d74271) + la rama
> `rama/sys-boundary-2026-11-30` (b146986, el lexer) + este turno
> (`agent/inject-frontera-2026-11-30`).
> Todo lo de aquí son **cifras medidas sobre el código**, no opiniones.

---

## 1. La regla

> **Todo** el `unsafe` de cada crate vive en su frontera (`sys.rs` + `sys/`).
> Por encima de la frontera no hay ni un `unsafe fn` ni un puntero crudo que
> el llamante pueda usar mal.

Por qué un módulo y no `unsafe` disperso: un `unsafe` repartido por 107
ficheros es imposible de auditar. Concentrado en un directorio, la revisión
es de un directorio, y las invariantes quedan escritas **al lado** del código
que las necesita.

Los dos lints de raíz (ya en `rust-core/src/lib.rs`):

```rust
#![deny(unsafe_op_in_unsafe_fn)]   // dentro de un `unsafe fn`, bloque explícito
#![warn(missing_docs)]              // todo lo público documentado
```

---

## 2. El antes y el después (medido)

Las cifras de la derecha están medidas con `tools/unsafe_gate.py` (que cuenta
sobre **código**, sin comentarios ni cadenas — ver §5.1). Un "punto" = un
bloque `unsafe {}` + un `unsafe fn` + un `unsafe impl`.

| métrica | antes de la frontera | ahora (MEDIDO) |
|---|---|---|
| puntos de `unsafe` en `rust-core/src` | **121** | **64** (61 bloques + 3 `unsafe fn`) |
| bloques `unsafe {}` en `rust-core/src` | **81** | **61**, todos en fronteras |
| ficheros con `unsafe` en `rust-core/src` | **10** | **5**, **todos fronteras** ⇒ **0 fuera** |
| `transmute` reales (todo el repo) | **3** | **1** (`crates/injector-payload/src/lib.rs`) |
| `unsafe` en `sys/nnapi.rs` | **34 bloques** | **1 bloque** |
| `unsafe` en `inject.rs` | **4 bloques** | **0** |
| `unsafe` en `signing.rs` | **30 bloques** | **0** |
| `dlopen`/`dlsym` a mano | 2 sitios | 0 (`libloading`, en `sys/ffi.rs`) |

Inventario completo del repo (**13** ficheros con `unsafe`; **6** fuera de la
frontera; **27** puntos fuera):

| fichero | bloques | fn/impl | transm | puntos | frontera |
|---|---|---|---|---|---|
| `rust-core/src/sys.rs` | 46 | 0 | 0 | 46 | **SI** |
| `crates/forense/src/sys.rs` | 23 | 0 | 0 | 23 | **SI** |
| `rust-core/src/movil/sys.rs` | 6 | 1 | 0 | 7 | **SI** |
| `rust-core/src/sys/ficheros.rs` | 3 | 2 | 0 | 5 | **SI** |
| `rust-core/src/sys/ffi.rs` | 5 | 0 | 0 | 5 | **SI** |
| `rust-core/src/sys/nnapi.rs` | 1 | 0 | 0 | 1 | **SI** |
| `crates/hooks-payload/src/sys.rs` | 5 | 0 | 0 | 5 | **SI** |
| `crates/injector-payload/src/lib.rs` | 7 | 0 | 1 | 7 | no (7) |
| `crates/forense/src/main.rs` | 2 | 3 | 0 | 5 | no (5) |
| `crates/hooks-payload/src/hooks.rs` | 4 | 0 | 0 | 4 | no (4) |
| `crates/hooks-payload/src/sink.rs` | 4 | 0 | 0 | 4 | no (4) |
| `crates/injector-payload/src/log.rs` | 6 | 0 | 0 | 6 | no (6) |
| `crates/hooks-payload/src/lib.rs` | 0 | 1 | 0 | 1 | no (1) |
| `crates/injector-payload/src/log.rs` | 4 | 0 | 0 | 4 | no (4) |
| `crates/hooks-payload/src/lib.rs` | 0 | 1 | 0 | 1 | no (1) |
| `crates/forense/src/tests.rs` | 1 | 0 | 0 | 1 | no (1) |

**Total: 14 ficheros · 7 fuera de la frontera · 26 puntos fuera.**
`rust-core/src` tiene el **100 % de su `unsafe` dentro de fronteras**.

Lo que **NO** se ha hecho (y por qué):

* `crates/*`: cada crate satélite tiene su propia frontera
  (`crates/forense/src/sys.rs`, `crates/hooks-payload/src/sys.rs`, …), pero
  su código de aplicación sigue con `unsafe` ⇒ son los 26 puntos que quedan
  (§6).
* `mesh.rs` / `voice_runtime.rs`: `flock`; la frontera ya trae
  `bloquear_exclusivo` / `bloquear_exclusivo_no_bloqueante` / `desbloquear`.
  (Medido: hoy ya no tienen `unsafe`.)

---

## 3. Lo que cambió (NNAPI y el inyector)

### 3.1 El backend NNAPI (`rust-core/src/sys/nnapi.rs`)

Es FFI puro contra el driver NNAPI de Android. Antes de este turno tenía
**34 bloques `unsafe`** y su propio `dlopen`/`dlsym` (duplicando lo que
`sys/ffi.rs` ya hacía con `libloading`).

Tres cambios, en orden de valor:

1. **Los alias de firma pasan a ser SEGUROS**:
   `unsafe extern "C" fn(...)` → `extern "C" fn(...)`.
   Con un alias `unsafe extern`, **cada llamada** al driver necesita su
   bloque `unsafe {}`: eran 31 bloques que sólo existían por el tipo del
   puntero, no por la operación. Con un alias seguro, la llamada es Rust
   normal y la responsabilidad queda en el punto donde se resuelve el
   símbolo.
2. **La carga pasa a `crate::sys::DynLib`** (`libloading`): fuera el
   `dlopen`/`dlsym` a mano, fuera el `dlclose` manual (lo hace el `Drop` de
   `DynLib`) y fuera el `transmute` genérico.
3. **El trait sellado `Simbolo` se RETIRÓ** (decisión del root, MEDIDO):
   los alias `type FnX = extern "C" fn(...)` son **estructurales**, así que
   dos firmas idénticas son **el mismo tipo** ⇒ implementar el trait dos
   veces para la misma firma es **E0119** (error de compilación, no de
   estilo).  La comprobación de tamaño la hace `libloading`, que ya la
   rechaza si el símbolo no encaja.

Queda **1 bloque** en el fichero: el que inevitablemente queda (la
conversión que `libloading` no cubre).

### 3.2 El inyector (`rust-core/src/inject.rs`)

De **4 bloques `unsafe`** a **0**, sin crear un módulo nuevo: se usa la
frontera que ya existe (`crate::sys`).

| antes | ahora |
|---|---|
| `unsafe { libc::dlsym(RTLD_DEFAULT, …) }` en el test | `crate::sys::simbolo_global("dlopen")` (frontera) |
| dos bloques `unsafe` para `errno` (uno por plataforma) | `crate::sys::limpiar_errno()` (frontera) |
| `waitpid` a mano con una constante `WALL` local | `crate::sys::esperar_hijo(pid, true)` (frontera) |

Las dos primeras son Subscriber de la frontera (`sys.rs` gana
`limpiar_errno()` y `simbolo_global()`).

**El `WALL` local era una trampa**: `waitpid` con `__WALL` (0x40000000) es lo
que hace falta para ver el stop de un proceso al que se le ha hecho
`PTRACE_ATTACH` (que **no** es hijo del inyector).  Con un `WALL` mal
puesto, `waitpid` devolvía 0 sin más y el inyector acababa con
*"el proceso N no se ha parado en 15000 ms"* con el proceso **bien** parado.
La frontera usa `libc::__WALL` (no `libc::WALL`: el símbolo se llama así en
`libc` 0.2.191) y devuelve `Ok(None)` cuando el hijo todavía no ha parado, de
modo que el llamante distingue "todavía no" de "falló" y mantiene su plazo.

---

## 4. Recetas para los que quedan (copiar/pegar)

### 4.1 Cargar una librería del sistema

```rust
// ANTES (a mano, con `transmute`):
let h = unsafe { libc::dlopen(c_path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
let sym = unsafe { libc::dlsym(h, c_name.as_ptr()) };
let f: MiFirma = unsafe { std::mem::transmute(sym) };   // <- comprobación de tamaño NO compilada

// AHORA (la frontera):
let lib = crate::sys::DynLib::open(ruta).ok()?;
let f: MiFirma = lib.get("mi_simbolo").ok()?;   // `get` comprueba el TAMAÑO
```

`DynLib::get_opaco` devuelve la dirección **sin convertir** (para el caso de
que la tabla de firmas viva en otro crate).  `libloading` exige **NUL final**
en el nombre: por eso la frontera normaliza la cadena (MEDIDO: sin el NUL,
`get`/`has_symbol`/`get_opaco` no encontraban **ningún** símbolo y el fallo
era silencioso).

### 4.2 `flock` sin espera infinita

```rust
// ANTES: bloqueante y SIN PLAZO (si otro nodo moría con el lock, la
// escritura se quedaba colgada para siempre).
let rc = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) };

// AHORA: la frontera, con plazo:
crate::sys::bloquear_exclusivo(&f)?;            // espera acotada por la frontera
crate::sys::bloquear_exclusivo_no_bloqueante(&f)?; // Ok(false) = ya hay otro
crate::sys::desbloquear(&f);
```

### 4.3 Abrir un fichero sin seguir enlaces

```rust
// ANTES: `fs::OpenOptions` (sigue enlaces simbólicos).
// AHORA: la frontera, con O_NOFOLLOW|O_CLOEXEC y el diagnóstico unificado
// (`Error::Inseguro`, sea EEXIST al crear o ELOOP al abrir).
crate::sys::ficheros::crear_exclusivo(ruta)?;   // O_CREAT|O_EXCL|O_CLOEXEC, 0600
crate::sys::ficheros::abrir_sin_seguir_enlaces(ruta)?;
```

### 4.4 `ioctl`

```rust
// AHORA: sin punteros crudos en la API (`datos: Option<&mut [u8]>`).
match crate::sys::ioctl_errno(fd, codigo, None) {
    Ok(v) => { /* v >= 0 */ }
    Err(errno) => { /* el driver no existe o no responde */ }
}
```

### 4.5 Esperar a un hijo sin espera infinita

```rust
// AHORA: la frontera decide el `__WALL` y el `EINTR`:
match crate::sys::esperar_hijo(pid, true) {       // true = no bloqueante
    Ok(Some((_pid, status))) => { /* parado */ }
    Ok(None) => { /* todavía no */ }
    Err(e) => { /* errno real en `e.causa()` */ }
}
```

---

## 5. El gate: `tools/unsafe_gate.py`

```
bash tools/check-unsafe.sh              # el gate (sale 1 si el ratchet falla)
bash tools/check-unsafe.sh --print      # sólo el inventario
bash tools/check-unsafe.sh --update     # reescribe el techo medido
```

* **RATCHET**: ningún fichero fuera de su frontera puede *crecer*. El techo
  de cada excepción está en `tools/unsafe-ceiling.tsv`.
* **Sin excepciones ocultas**: todo fichero con `unsafe` fuera de la frontera
  tiene que estar en el techo.
* **Avisos**: `transmute`, `unsafe fn` y `unsafe impl` fuera de la frontera
  se imprimen con una pista de a quién pertenece.

No necesita `cargo`: es un chequeo estático sobre el texto, en 4 segundos
(como el gate de tipos `tools/banco-tipos.sh` del root). Vive en el job
`sintaxis` del CI, junto con los otros cuatro ratchets.

### 5.1 El bug del `strip_comments` (MEDIDO 2026-11-30) — el ratchet era más flojo de lo que parecía

El gate eliminaba los comentarios con el patrón `//.*$` **sin `re.M`**.
Sin `re.M`, `.*$` sólo puede casar en la **última línea** del fichero ⇒
**no se quitaba ni un comentario de línea**. Consecuencia medida:

* las menciones a `unsafe` dentro de comentarios contaban como código (p.ej.
  `rust-core/src/lib.rs` con "6 puntos" que eran las seis líneas del
  comentario de la directiva);
* el techo quedaba **inflado** ⇒ el ratchet era **más flojo de lo que
  parecía**: `signing.rs` podía volver a 14 puntos sin que nadie se enterara;
* y el ratchet salía **ROJO** en `main` (`lib.rs` con 6 puntos contra un
  techo de 3).

**El arreglo "obvio" con `re.M` es PEOR que el bug**: borra el `//` que hay
**dentro de una cadena** y con él se va el resto de la línea
(`let url = "http://x"; Self::comprobar(url);` ⇒ se come el `Self::comprobar`)
⇒ produce falsos **negativos**: código real que no se cuenta.

**La solución que se quedó** (`tools/lex_rust.py`, rama
`rama/sys-boundary-2026-11-30` @ b146986): un **escáner de estados** que
recorre el fichero entero y sabe dónde está cada cosa —comentarios de línea
y de bloque **anidados**, cadenas normales y **crudas** (`r#"…"#`), cadenas
que **continúan de línea** con `\`, literales de carácter frente a
**lifetimes** (`'a`, `'static`)— y sustituye comentarios y cadenas por
**espacios**, conservando los saltos de línea (los números de línea no
cambian).

Lo usa **todo el mundo**: `tools/unsafe_gate.py`, `tools/measure_unsafe.py` y
`tools/measure_prod_risk.py` importan `sin_comentarios` de ahí ⇒ **una sola
definición de "qué es código"** en el repo.  Con tests:
`tools/test_lex_rust.py` (20 casos + el invariante de los 351 ficheros del
repo: el balance de llaves del código limpio tiene que ser 0).

Efecto medido (sobre el mismo árbol): ficheros con `unsafe` **18 → 14**,
fuera de la frontera **11 → 7**, puntos fuera **42 → 31**, y **5 ficheros a
CERO `unsafe` real** (su `unsafe` era texto de comentario): `lib.rs`,
`signing.rs`, `binwalk_die.rs`, `forense/src/lib.rs`, `forense/src/tests.rs`.

> Nota: el lexer también cuenta los `unsafe` que mi versión con regex perdía
> al comerse cadenas ⇒ el inventario de `crates/injector-payload/src/log.rs`
> es **6**, no 4.

---

## 6. Lo que falta (para quien lo coja)

Los **27** puntos que quedan fuera de la frontera, con su dueño:

| # | Qué | Fichero | Puntos | Nota |
|---|---|---|---|---|
| 1 | inyector del payload | `crates/injector-payload/src/lib.rs` | 7 | el único `transmute` real que queda |
| 2 | `forense` (aplicación) | `crates/forense/src/main.rs` | 5 | 2 `unsafe fn` + 1 `unsafe impl` fuera de la frontera |
| 3 | `hooks-payload` (gancho) | `crates/hooks-payload/src/hooks.rs` | 4 | |
| 4 | `hooks-payload` (sumidero) | `crates/hooks-payload/src/sink.rs` | 4 | |
| 5 | `injector-payload` (log) | `crates/injector-payload/src/log.rs` | 6 | |
| 6 | `hooks-payload` (lib) | `crates/hooks-payload/src/lib.rs` | 1 | 1 `unsafe impl` |

(`crates/forense/src/tests.rs` ya no está: su `unsafe` era texto de
comentario ⇒ 0 real.)

Cada uno tiene ya su frontera (`crates/<crate>/src/sys.rs`): la receta es
la de §4 (mover el `unsafe` a `sys.rs` y bajar su línea del techo).  El
techo está en `tools/unsafe-ceiling.tsv`; cuando uno se migra, se baja su
línea y el ratchet sigue valiendo.

Además, fuera del alcance de la frontera pero pendiente de la directiva:

| # | Qué | Dónde | MEDIDO |
|---|---|---|---|
| 7 | `unwrap()` en producción | `rust-core/src` | **126** (los otros 1983 son de tests) |

`tools/measure_prod_risk.py` los cuenta fichero a fichero (producción vs
tests) para poder atacarlos por orden de riesgo.  MEDIDO 2026-11-30:

* Detecta el test por **atributo** (`#[cfg(test)]`, `#[test]`, `#[tokio::test]`)
  y por **ruta** (un fichero bajo `tests/` o llamado `tests.rs` es test
  entero: los tests de integración no llevan `#[cfg(test)]` y sus
  `unwrap()` contaban como producción).
* TOP de producción (orden de ataque):

| fichero | `unwrap` en producción |
|---|---|
| `rust-core/src/signing.rs` | 81 (dueño "Firma Rust" ⇒ anunciar, no tocar) |
| `rust-core/src/main.rs` | 35 |
| `rust-core/src/cockpit_server.rs` | 24 |
| `rust-core/src/llm_gateway.rs` | 20 |
| `rust-core/src/service_bus.rs` | 18 |
| `rust-core/src/shm.rs` | 16 |
| `rust-core/src/github_connector.rs` | 15 |
| `rust-core/src/channel.rs` | 14 |

En todo el repo (con `crates/`): **146 `unwrap` en producción** y 2671 en
tests.  `expect`: 26 de producción en `rust-core/src`.
