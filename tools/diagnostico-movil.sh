#!/system/bin/sh
# diagnostico-movil.sh — the mobile publishes its status in Drive.
#
# POR QUÉ EXISTE
# --------------
# MEASURED (2026-11-25): the phone was in a loop (started, died, the
# supervisor restarted it) and each diagnostic required the user to hit
# a block of text in the chat.  That is slow, it is lost and it is not
# reproducible.
#
# NOW: The daemon publishes its full state to Drive
# (`MegaDaemon/diagnostico/<nodo>/`) y el root lo lee desde el sandbox con
#   tools/leer-diagnostico.py
# without ADB, without tunnel and without anyone gluing anything.
#
# USAGE (from Termux, with root):
#   su -mm -c 'sh ~/storage/downloads/MiniMax/diagnostico.sh'
#
# Qué hace:
# 1. Upload the diagnostic to Drive with the daemon's own binary (which
# already have the Drive client and credentials) ⇒ it works though
#      el daemon NO esté corriendo.
# 2. If the upload fails, leave the report local and say so (so you can
#      pegarlo a mano como último recurso).

PREFIX=/data/adb/megadaemon
BIN="$PREFIX/megadaemon-core"
STATE="$PREFIX/state"

echo "== diagnostico: recogiendo estado"
if [ ! -x "$BIN" ]; then
    echo "ERROR: no hay binario en $BIN" >&2
    exit 1
fi

# 1) Intento de publicación (el binario sabe de Drive).
if "$BIN" diagnostico --publicar; then
    echo "OK: publicado en Drive (MegaDaemon/diagnostico/<nodo>/)"
    echo "   el root lo lee con: tools/leer-diagnostico.py"
    exit 0
fi

echo
echo "AVISO: la publicacion fallo: se deja el informe en local"
"$BIN" diagnostico 2>/dev/null || true
ls -la "$STATE/diagnostico" 2>/dev/null | tail -5
echo
echo "Para pasarlo a mano, copia el ultimo JSON:"
echo "  cat $STATE/diagnostico/ultimo.json 2>/dev/null | head -c 4000"
exit 1
