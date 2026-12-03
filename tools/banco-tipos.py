#!/usr/bin/env python3
"""banco-tipos.py — el banco de TIPOS de la frontera (sin cargo, sin enlazar).

QUÉ ES
------
Un chequeo estático de TIPOS: compila ficheros **reales** del repo con
`rustc --emit=metadata` (sin `cargo`, sin enlazar, sin los 3 GB del crate:
protocolo §0, compila el root).

POR QUÉ EXISTE
--------------
`tools/verificar-commit.sh` comprueba **formato** y **geometria de módulos**,
pero NO los tipos: un error de tipo (un `transmute` con el tipo cambiado, un
`libc::WALL` que no existe, una firma que ya no encaja) sólo lo ve el
compilador del crate entero, que tarda 10-15 min y mata el proceso por OOM.

MEASURED (2026-11-30): así se cazaron 3 errores que `main` tenía (`libc::ptrace`
con `c_int` donde glibc quiere `c_uint`, `libc::WALL` que no existe en libc
0.2.191, y un `clasificar`/`clasificar` mío) y se verificó la migración de
`inject.rs` a la frontera (sus 4 bloques `unsafe` a cero).

HAY DOS BANCOS
--------------
1. `tools/banco-tipos/banco.rs`: replica el API de `rust-core/src/sys.rs` y
   compila `sys/proc.rs` + `sys/ficheros.rs` contra él.
2. (generado en un árbol temporal) compila el `rust-core/src/sys.rs` **real**
   —con sus submodulos `sys/`— y el `rust-core/src/inject.rs` **real**.

El segundo usa STUBS para las dependencias externas que aquí no hay
compiladas (`libloading`, `serde`): sólo se comprueban TIPOS, no se ejecuta
nada.

NECESITA un `.rlib` de `libc` ya compilado (lo produce cualquier `cargo` del
repo).  Si no lo encuentra, NO falla: avisa y sale 0 (el CI es el validador
de verdad; esto es el filete rápido).

USO
    python3 tools/banco-tipos.py
"""
from __future__ import annotations

import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

RAIZ = pathlib.Path(__file__).resolve().parent.parent
BANCO = RAIZ / "tools" / "banco-tipos"

# Dónde se busca un `.rlib` de libc ya compilado (los agentes compilan en
# worktrees hermanos).
RUTAS_RLIB = [
    "rust-core/target", "target", "../f1check/target", "../*/target",
    "/workspace/*/target", "/workspace/.*-target",
]


def rlib_libc() -> str | None:
    ent = os.environ.get("MD_LIBC_RLIB", "")
    if ent and pathlib.Path(ent).exists():
        return ent
    import glob
    for patron in RUTAS_RLIB:
        for d in sorted(glob.glob(str(RAIZ / patron))):
            r = sorted(pathlib.Path(d).rglob("liblibc-*.rlib"))
            if r:
                return str(r[0])
    return None


def rustc(args: list, cwd: pathlib.Path | None = None) -> tuple[int, str]:
    p = subprocess.run(
        ["rustc", "--edition", "2021"] + args,
        cwd=str(cwd) if cwd else None,
        capture_output=True, text=True)
    return p.returncode, (p.stdout or "") + (p.stderr or "")


def compilar_stubs(tmp: pathlib.Path) -> bool:
    """Compila los stubs de `libloading` y `serde`."""
    ok = True
    pasos = [
        # (crate-type, crate-name, fichero, externs)
        ("lib", "libloading", "libloading_stub.rs", []),
        ("proc-macro", "serde_derive_stub", "serde_derive_stub.rs", []),
        ("lib", "serde", "serde_stub.rs",
         ["--extern", "serde_derive_stub=" + str(tmp / "libserde_derive_stub.so")]),
    ]
    for tipo, nombre, fichero, extra in pasos:
        rc, out = rustc(["--crate-type", tipo, "--crate-name", nombre,
                         "--emit", "metadata,link", "--out-dir", str(tmp)]
                        + extra + [str(BANCO / fichero)])
        if rc != 0:
            print("banco-tipos: el stub de %s no compila" % nombre)
            print(out)
            ok = False
    return ok


def banco_replica(rlib: str) -> bool:
    rc, out = rustc(["--crate-type", "lib", "--emit", "metadata",
                     "--extern", "libc=" + rlib,
                     str(BANCO / "banco.rs"), "-o", "/dev/null"])
    if rc != 0:
        print("banco-tipos (sys/proc.rs + sys/ficheros.rs): ERRORES DE TIPO")
        print(out)
        return False
    print("banco-tipos: OK (sys/proc.rs + sys/ficheros.rs, 0 errores de tipo)")
    return True


def banco_frontera_real(rlib: str, tmp: pathlib.Path) -> bool:
    """Compila el `sys.rs` y el `inject.rs` REALES.

    Rust pone los hijos de `sys.rs` en `sys/`; con `#[path]` no, así que se
    copia el árbol a una forma idéntica a la del crate y se compila desde ahí.
    """
    arbol = tmp / "arbol"
    (arbol / "sys").mkdir(parents=True, exist_ok=True)
    shutil.copy2(RAIZ / "rust-core" / "src" / "sys.rs", arbol / "sys.rs")
    for f in (RAIZ / "rust-core" / "src" / "sys").glob("*.rs"):
        shutil.copy2(f, arbol / "sys" / f.name)
    shutil.copy2(RAIZ / "rust-core" / "src" / "inject.rs", arbol / "inject.rs")
    (arbol / "banco.rs").write_text(
        "//! Banco generado: el `sys.rs` y el `inject.rs` REALES.\n"
        "pub mod sys;\n"
        "pub mod inject;\n"
        "\n"
        "/// La frontera debe seguir exponiendo esto (lo usa `inject.rs`).\n"
        "pub fn comprobacion_de_api() {\n"
        "    let _ = sys::errno_actual();\n"
        "    sys::limpiar_errno();\n"
        "    let _ = sys::dlsym_por_defecto(\"dlopen\");\n"
        "    let _ = sys::esperar_hijo(0, true);\n"
        "    let _ = sys::ptrace_con_errno(0, 0, 0, 0);\n"
        "}\n", encoding="utf-8")

    rc, out = rustc(["--crate-type", "lib", "--emit", "metadata",
                     "--extern", "libc=" + rlib,
                     "-L", str(tmp), "--extern", "libloading", "--extern", "serde",
                     str(arbol / "banco.rs"), "-o", "/dev/null"])
    if rc != 0:
        print("banco-tipos (sys.rs + inject.rs REALES): ERRORES DE TIPO")
        print(out)
        return False
    print("banco-tipos: OK (sys.rs + sys/ + inject.rs reales, 0 errores de tipo)")
    for linea in out.splitlines():
        if linea.startswith("warning"):
            print("  " + linea)
    return True


def main() -> int:
    rlib = rlib_libc()
    if not rlib:
        print("banco-tipos: no hay rlib de libc; se omite (el CI valida de verdad)")
        return 0
    with tempfile.TemporaryDirectory() as td:
        tmp = pathlib.Path(td)
        fallos = 0
        if not compilar_stubs(tmp):
            fallos += 1
        if not banco_replica(rlib):
            fallos += 1
        if not banco_frontera_real(rlib, tmp):
            fallos += 1
    return 1 if fallos else 0


if __name__ == "__main__":
    sys.exit(main())
