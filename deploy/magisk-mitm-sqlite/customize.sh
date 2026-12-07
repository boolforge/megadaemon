#!/system/bin/sh
# =====================================================================
# customize.sh — se ejecuta al INSTALAR el modulo.
#
# Copy the helper to the module directory (so that service.sh and
# uninstall.sh they can use) and leave the correct permissions.
#
# Magisk DOES NOT run customize.sh on default installation if the
# module is installed from the app; runs when the zip is flashed.
# In that case the helper already comes inside the zip (same directory).
# =====================================================================
MODDIR="${0%/customize.sh}"
UI="$MODDIR/mitm-sqlite.sh"

if [ -f "$UI" ]; then
  cp -f "$UI" "$MODDIR/mitm-sqlite.sh" 2>/dev/null
fi

chmod 755 "$MODDIR/mitm-sqlite.sh" 2>/dev/null
chmod 755 "$MODDIR/service.sh" 2>/dev/null
chmod 755 "$MODDIR/post-fs-data.sh" 2>/dev/null
chmod 755 "$MODDIR/uninstall.sh" 2>/dev/null
exit 0
