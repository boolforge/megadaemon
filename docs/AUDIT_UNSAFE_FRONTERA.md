# La frontera de `unsafe` del crate Rust — auditoría y manual de migración

> MEDIDO el 2026-11-30 sobre la rama `rama/sys-boundary-2026-11-30`
> (`5797e32`) + la migración del backend NNAPI de este turno.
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

| métrica | antes de la frontera | ahora |
|---|---|---|
| ocurrencias de `unsafe` en `rust-core/src` | **121** | 72 (44 en la frontera + 28 en fronteras satélite) |
| bloques `unsafe {}` en `rust-core/src` | **81** | 44 en `src/sys/` |
| ficheros con `unsafe` en `rust-core/src` | **10** | 7 (4 fronteras + 3 excepciones registradas) |
| `transmute` reales | **3** | 1 (`signing.rs`, dueño "Firma Rust") |
| `unsafe` en `npu_nnapi.rs` / `sys/nnapi.rs` | **34 bloques** | **3** (el trait sellado + el helper de CStr) |
| `dlopen`/`dlsym` a mano | 2 sitios | 0 (`libloading`, en `sys/ffi.rs`) |

Lo que **NO** se ha hecho (y por qué):

* `signing.rs` (30 bloques): es del dueño "Firma Rust". No se toca.
* `mesh.rs` / `voice_runtime.rs`: `flock`; la frontera ya trae
  `bloquear_exclusivo` / `bloquear_exclusivo_no_bloqueante` / `desbloquear`.
* `crates/*`: cada crate satélite tiene su propia frontera
  (`crates/forense/src/sys.rs`, `crates/hooks-payload/src/sys.rs`, …).

---

## 3. Lo que cambió en esta rama (el NNAPI)

`rust-core/src/sys/nnapi.rs` es FFI puro contra el driver NNAPI de Android.
Antes de este turno tenía 34 bloques `unsafe` y su propio `dlopen`/`dlsym`
(duplicando lo que `sys/ffi.rs` ya hacía con `libloading`).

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
3. **El trait sellado `Simbolo` se conserva**: la conversión de "puntero
   opaco" a "puntero a función" la hace una implementación por firma
   concreta, con `transmute` **comprobado en compilación** (mismo tamaño),
   no con un `transmute` genérico que cualquiera podía invocar con un tipo
   de otro tamaño (UB silencioso).

Lo que queda en el fichero (3 bloques) es exactamente lo que debe quedar:
la declaración del trait, su implementación y el helper que copia la cadena
C que devuelve el driver.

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
let f: MiFirma = lib.get_opaco("mi_simbolo").map(sym_as).unwrap_or(None);
```

`DynLib::get_opaco` devuelve la dirección **sin convertir**: la conversión la
hace el módulo que tiene la tabla de firmas (con el trait sellado), y así el
compilador comprueba el tamaño en la conversión.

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

---

## 5. El gate: `tools/unsafe_gate.py`

```
python3 tools/unsafe_gate.py            # código 1 si el ratchet falla
python3 tools/unsafe_gate.py --print    # inventario
python3 tools/unsafe_gate.py --update   # reescribe el techo
```

* **RATCHET**: ningún fichero fuera de su frontera puede *crecer*. El techo
  de cada excepción está en `tools/unsafe-ceiling.tsv`.
* **Sin excepciones ocultas**: todo fichero con `unsafe` fuera de la frontera
  tiene que estar en el techo.
* **Avisos**: `transmute`, `unsafe fn` y `unsafe impl` fuera de la frontera
  se imprimen con una pista de a quién pertenece.

No necesita `cargo`: es un chequeo estático sobre el texto, en 4 segundos
(como el gate de tipos `tools/banco-tipos.sh` del root). Se puede soltar en
el job `sintaxis` del CI.

---

## 6. Lo que falta (para quien lo coja)

| # | Qué | Fichero | Puntos | Nota |
|---|---|---|---|---|
| 1 | PKCS#11 (`dlopen`/`dlsym`/PKCS#11 calls) | `rust-core/src/signing.rs` | 30 | dueño "Firma Rust". La receta 4.1 aplica tal cual: `DynLib` + trait sellado |
| 2 | `inject` (inyección de procesos) | `rust-core/src/inject.rs` | 4 | 후보 a `sys::inject` |
| 3 | `crates/injector-payload` | `crates/injector-payload/src/{lib,log}.rs` | 13 | un `transmute` fuera de la frontera |
| 4 | `crates/hooks-payload` | `crates/hooks-payload/src/{hooks,sink,lib}.rs` | 10 | |
| 5 | `crates/forense` | `crates/forense/src/{lib,main,tests}.rs` | 8 | |

Cuando uno se migra: se baja su línea del techo y el ratchet sigue valiendo.
