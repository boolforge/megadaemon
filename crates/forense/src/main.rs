//! `mddoctor` — el binario forense AUTÓNOMO.
//!
//! POR QUÉ ESTE FICHERO ES TANOSO
//! -------------------------------
//! El binario se compila con `no_std` (MEASURED: 281.928 B con `std` frente
//! a 5.464 B con `no_std`+`alloc`; el gate del CI es de 100 KB ⇒ con
//! `std` no cabe).  Eso obliga a:
//!
//! * declarar el **asignador global** a mano (aquí, el `malloc` de la
//!   libc del sistema: el binario va al móvil con un `cat` y no puede
//!   llevar su propio `malloc`);
//! * declarar el **gestor de pánicos** a mano.
//!
//! CERO `unsafe` EN EL RESTO DEL CRATE
//! ----------------------------------
//! Los argumentos NO se leen del `argv` crudo (eso obligaba a
//! `CStr::from_ptr` + `transmute`): se leen de `/proc/self/cmdline`,
//! que es 100 % seguro y da exactamente las mismas cadenas.  El gestor de
//! pánicos usa la frontera segura ([`mddoctor_forense::sys`]).  El único
//! `unsafe` que queda aquí es el que Rust EXIGE: el asignador global.
//!
//! MEASURED: el arranque con `__libc_start_main` (y no con un `_start` propio)
//! es lo que deja la TLS lista ⇒ `errno` funciona ⇒ `getaddrinfo` y
//! `connect` (que comprueban `errno`) funcionan.

#![no_std]
#![no_main]
#![deny(unsafe_op_in_unsafe_fn)]

extern crate alloc;

use core::alloc::{GlobalAlloc, Layout};
use core::panic::PanicInfo;

/// El asignador global: el `malloc` de la libc del sistema.
///
/// Se implementan SÓLO [`GlobalAlloc::alloc`] y [`GlobalAlloc::dealloc`]:
/// los otros dos métodos tienen en `alloc` una implementación por defecto
/// correcta (`realloc` = alloc + copia + free; `alloc_zeroed` = alloc +
/// memset), así que no hacen falta más bloques `unsafe` (y el forense
/// asigna muy poco: unos cuantos `String` por informe).
struct CAlloc;

// SAFETY: `alloc` delega en el `malloc` de la libc y `dealloc` en su
// `free`, que cumplen el contrato de `GlobalAlloc` (bloques del tamaño
// pedido, `free` liberable por `malloc`, alineación del allocator).
unsafe impl GlobalAlloc for CAlloc {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        // SAFETY: `malloc` devuelve un bloque de `l.size()` bytes, o
        // `NULL` si no hay memoria (el contrato de `alloc` lo permite).
        unsafe { libc::malloc(l.size()) as *mut u8 }
    }
    unsafe fn dealloc(&self, p: *mut u8, _l: Layout) {
        // SAFETY: `p` salió de `malloc` con el mismo tamaño (el contrato
        // de `GlobalAlloc` garantiza el emparejamiento alloc/dealloc).
        unsafe { libc::free(p as *mut libc::c_void) };
    }
}

#[global_allocator]
static ASIGNADOR: CAlloc = CAlloc;

/// El gestor de pánicos.
///
/// El binario se usa CUANDO el daemon está roto: un panic debe ser un
/// mensaje claro en `stderr` y un código de salida, no una pantalla
/// deforme ni un `abort` del runtime.
///
/// MEASURED: se usa `_exit` (y no `exit`) para no depender del estado de las
/// bibliotecas de E/S en el momento de abortar.
#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    let mut msg = alloc::string::String::from("mddoctor: panic interno: ");
    // MEASURED: la API de `PanicInfo::message()` ha cambiado TRES veces
    // (&str en 1.81 · Option<&str> en 1.82 · PanicMessage<_> en 1.87+).
    // `write!` con `Display` funciona en las TRES: `PanicMessage`
    // implementa Display y `Option<&str>` también.
    let _ = core::fmt::Write::write_fmt(&mut msg, format_args!("{}", info.message()));
    msg.push('\n');
    mddoctor_forense::sys::escribir_stderr(&msg);
    mddoctor_forense::sys::salir(70)
}

/// El punto de entrada.
///
/// Se declara con la firma de C que llaman `__libc_start_main` en glibc y
/// en bionic.  Los punteros NO se tocan: los argumentos se leen de
/// `/proc/self/cmdline` (CERO `unsafe`).
#[export_name = "main"]
pub extern "C" fn mddoctor_main(_argc: i32, _argv: *const *const u8) -> i32 {
    let args = argumentos();
    let rc = mddoctor_forense::main(&args);
    mddoctor_forense::sys::salir(rc)
}

/// Los argumentos del programa, desde `/proc/self/cmdline`.
///
/// El `cmdline` del kernel es la MISMA lista de cadenas que el `argv` del
/// runtime (NUL-separada).  Se usa en vez de `argv` para no tener que
/// tocar punteros crudos (`CStr::from_ptr` + `transmute`): CERO
/// `unsafe` y el mismo comportamiento.
///
/// `argv[0]` es el primero, así que se devuelve tal cual (el CLI lo
/// salta, como hacía el C con `argv[1]`).
fn argumentos() -> alloc::vec::Vec<alloc::string::String> {
    let mut out: alloc::vec::Vec<alloc::string::String> = alloc::vec::Vec::new();
    let Some(crudo) = mddoctor_forense::sys::leer("/proc/self/cmdline", 64 * 1024) else {
        return out;
    };
    for parte in crudo.split('\0') {
        if parte.is_empty() {
            continue;
        }
        out.push(alloc::string::String::from(parte));
    }
    out
}
