#!/system/bin/sh
# Patch the cscfeature.xml of the current CSC to enable native recording
# of calls and creates the Magisk systemless module that mounts it.
#
#   sh deploy/patch_csc_recording.sh            # dry-run (no escribe nada)
#   sh deploy/patch_csc_recording.sh --apply    # escribe el modulo en el movil
#
# It runs ON the mobile (you need root and the original file in /optics).
# The paths come from the environment (MD_CSC_SRC, MD_CSC_MOD, MD_CSC_PY, MD_CSC_PATCH, MD_CSC_PATCHDIR): the defaults are the paths of the phone.
# The OMC algorithm (rotation + positional XOR + gzip) is in Rust (rust-core/src/rom_migration.rs) y en Python (tools/omc_codec.py).
set -e
CSC=AMO
FEAT=CscFeature_VoiceCall_ConfigRecording
VAL=RecordingAllowedByMenu,disclaimer_latin
SRC=${MD_CSC_SRC:-/optics/configs/carriers/single/$CSC/conf/system/cscfeature.xml}
DB=${MD_CSC_DB:-/prism/etc/carriers/single/$CSC/contents.db}
MOD=${MD_CSC_MOD:-/data/adb/modules/megadaemon_csc_recording}
PY=${MD_CSC_PY:-/data/data/com.termux/files/usr/bin/python3}; PATCH=${MD_CSC_PATCH:-/data/local/tmp/megadaemon/patch_csc.py}; PATCHDIR=${MD_CSC_PATCHDIR:-/data/local/tmp/megadaemon/csc_patch}
APPLY=0
[ "$1" = "--apply" ] && APPLY=1

echo "CSC=$CSC  fichero=$SRC"
[ -f "$SRC" ] || { echo "no existe el fichero original"; exit 1; }
echo "sha256 original: $(sha256sum $SRC | cut -d' ' -f1)"

if [ "$APPLY" = "1" ]; then
  $PY $PATCH
  mkdir -p $MOD
  cp $PATCHDIR/cscfeature.xml $MOD/cscfeature.xml
  cp $PATCHDIR/contents.db $MOD/contents.db
  cp $MOD/module.prop $MOD/module.prop 2>/dev/null || true
  chmod 0755 $MOD/post-fs-data.sh 2>/dev/null || true
  echo "modulo listo en $MOD (se activa en el siguiente reinicio)"
else
  echo "dry-run: no se escribe nada (usa --apply)"
fi
