#!/usr/bin/env bash
# guardia-compilacion.sh — GUARDIÁN DE COMPILACIÓN de MegaDaemon.
#
# WHY IT EXISTS (measured on 2026-11-23, 3 OOM in the sandbox):
# The working sandbox has ~3 GB of RAM.  The LINK of the crate (or
#   los tests) se come >1,5 GB.  Con varios actores compilando a la vez, sus
#   `rustc` (2,8 GB cada uno medido) provocan OOM: matan a los workers de
#   Ghidra (que estaban decompilando el 100 % del binario Go de Antigravity:
#   61.896 funciones) y al propio build.  MEASURED: 3 eventos de OOM en
#   `dmesg`, todos matando un `rustc`.
#
# That's why in MegaDaemon **compiles a single actor**: the root (the session
#   principal).  Los agentes entregan CÓDIGO (rama + commit + nota) y
#   comprueban la sintaxis con `tools/check-sintaxis.sh`, que no usa RAM.
#
# WHAT THIS GUARDIAN DOES (output 0 = can be computed, 1 = cannot):
# 1. Lock: if another build is already running, it is NOT compiled (expected).
# 2. RAM: if the available memory falls below the threshold, it is NOT compiled.
#   3. Actores: si hay otro `cargo`/`rustc` vivo, NO se compila.
#
# USO:
#   tools/guardia-compilacion.sh            # veredicto (0 se puede, 1 no)
# tools/guardia-compilacion.sh --wait # wait until possible
set -uo pipefail

# Free RAM threshold to start compiling (MB).  With 3 GB total, 2,000
# MB deja margen para el link con el perfil LIGERO (medido: `cargo test --lib`
# with debug 0 and -j 1 it comes in ~1.4 GB) without the OOM killer choosing a
MIN_LIBRE_MB="${MD_BUILD_MIN_LIBRE_MB:-2000}"
LOCK="${MD_BUILD_LOCK:-/workspace/.build-lock}"

mem_libre_mb() {
    # /proc/meminfo: MemAvailable es la mejor estimación (no cuenta la cache
    # reclamable).  Si no está, cae a MemFree.
    local kb
    kb=$(awk '/^MemAvailable:/ {print $2; exit}' /proc/meminfo 2>/dev/null)
    [ -n "$kb" ] || kb=$(awk '/^MemFree:/ {print $2; exit}' /proc/meminfo 2>/dev/null)
    echo $(( kb / 1024 ))
}

otros_actores() {
    # Live rustc/cargo account that is NOT from this process tree.
    #
    # MEASURED (2026-11-23): three real cases that made the guardian
    # He will count himself and always veto:
    #   1) el shell que invoca `tools/build.sh cargo test ...` tiene "cargo
    #      test" en su linea de comandos => se contaba como un actor MAS;
    # 2) ZOMBIES (Z state) have no RAM or CPU (they already died, almost
    #      siempre por el OOM) pero seguian contando => 15 `cargo` defunct
    # they blocked the compilation forever;
    # 3) the guardian himself appeared in his own account.
    # Excluded here: zombies, lines with "build.sh" or
    # "guard-compilation", and the ancestors of the current process.
    local ancestros="" p=$$
    while [ -n "$p" ] && [ "$p" -gt 1 ] 2>/dev/null; do
        ancestros="$ancestros $p"
        p=$(awk '{print $4}' "/proc/$p/stat" 2>/dev/null) || break
        [ -n "$p" ] || break
    done
    ps -A -o pid,stat,args 2>/dev/null \
        | grep -E "[r]ustc|[c]argo (build|check|test|clippy|bench)" \
        | grep -v "guardia-compilacion" \
        | grep -v "tools/build.sh" \
        | awk '$2 !~ /^Z/ {print $1}' \
        | while read -r pid; do
              case " $ancestros " in *" $pid "*) continue ;; esac
              echo "$pid"
          done | wc -l
}

veredicto() {
    local libre otros
    libre=$(mem_libre_mb)
    otros=$(otros_actores)
    if [ "${MD_BUILD_IGNORE_LOCK:-0}" != "1" ] && [ -d "$LOCK" ]; then
        echo "NO se puede compilar: hay un build en curso (lock $LOCK)."
        echo "   Espera a que termine (o usa tools/build.sh, que ya espera el lock)."
        return 1
    fi
    if [ "${otros:-0}" -gt 0 ]; then
        echo "NO se puede compilar: hay $otros proceso(s) cargo/rustc vivos."
        echo "   En MegaDaemon compila UN SOLO actor: el root."
        return 1
    fi
    if [ "${libre:-0}" -lt "$MIN_LIBRE_MB" ]; then
        echo "NO se puede compilar: memoria libre ${libre} MB < ${MIN_LIBRE_MB} MB."
        echo "   Con ~3 GB de RAM, un link en paralelo tumba el sandbox (3 OOM medidos)."
        echo "   Libera memoria o espera; para comprobar sintaxis sin RAM:"
        echo "     tools/check-sintaxis.sh"
        return 1
    fi
    echo "OK: se puede compilar (libre ${libre} MB, $otros actores, sin lock)."
    return 0
}

if [ "${1:-}" = "--esperar" ]; then
    t=0
    while ! veredicto >/dev/null 2>&1; do
        t=$((t+1))
        if [ "$t" -gt 300 ]; then
            veredicto
            exit 1
        fi
        sleep 5
    done
    veredicto
    exit 0
fi

veredicto
