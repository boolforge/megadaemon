#!/system/bin/sh
# Adds native call recording to the current CSC (AMO) WITHOUT changing CSC.
#
# Magisk ejecuta post-fs-data.sh antes de que arranque zygote => el framework
# (com.samsung.android.feature.SemCscFeature, en framework.jar -> classes5.dex)
# read the ALREADY patched cscfeature.xml. The original file is not touched: this is
# un bind-mount => revertir = desactivar el modulo (touch .../disable) y reiniciar.
#
# The value is NOT "true": the 19 CSCs that bring the flag use
# "RecordingAllowed" (or "RecordingAllowedByMenu,disclaimer_latin").
MOD=/data/adb/modules/megadaemon_csc_recording
LOG=/data/local/tmp/megadaemon/csc_patch.log
TARGET=/optics/configs/carriers/single/AMO/conf/system/cscfeature.xml
DB_TARGET=/prism/etc/carriers/single/AMO/contents.db
echo "--- $(date) inicio" >> $LOG
[ -f "$TARGET" ] || { echo "no existe $TARGET: nada que hacer" >> $LOG; exit 0; }
if mount --bind "$MOD/cscfeature.xml" "$TARGET" 2>>$LOG; then
  echo "OK bind cscfeature.xml -> $TARGET" >> $LOG
else
  echo "FALLO bind cscfeature.xml" >> $LOG
fi
# contents.db saves the fileSize of each CSC file: if it is not updated,
# The CSC inventory does not match the patched file.
if [ -f "$MOD/contents.db" ]; then
  if mount --bind "$MOD/contents.db" "$DB_TARGET" 2>>$LOG; then
    echo "OK bind contents.db -> $DB_TARGET" >> $LOG
  else
    echo "FALLO bind contents.db" >> $LOG
  fi
fi
