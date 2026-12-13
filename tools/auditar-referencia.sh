#!/usr/bin/env bash
# Audita las referencias fichero:linea de un informe contra una build concreta.
#
# USO:  tools/auditar-referencia.sh [SHA]      (por defecto: origin/main)
#
# MEDIDO (2026-12-06): la revision #2 del movil cito sus lineas sobre la LANE
# (lane/calidad-20261206), no sobre la build que el movil tenia en servicio
# (8e0f8914): todas sus referencias de supervisor.rs quedaron desplazadas +7.
# Este script comprueba las 47 referencias contra el SHA que se le pase.
set -u
SHA="${1:-origin/main}"
FALLOS=0

linea() {  # linea <fichero> <n> <aguja>  -> imprime OK/NO con la linea real
  local f="$1" n="$2" aguja="$3" real
  real=$(git show "$SHA:$f" 2>/dev/null | grep -n -- "$aguja" | head -1 | cut -d: -f1)
  if [ -z "$real" ]; then
    printf "  %-46s :%-5s NO ENCONTRADO (%s)\n" "$f" "$n" "$aguja"
    FALLOS=$((FALLOS+1))
  elif [ "$real" = "$n" ]; then
    printf "  %-46s :%-5s OK\n" "$f" "$n"
  else
    printf "  %-46s :%-5s DESPLAZADO -> real %s  (%s)\n" "$f" "$n" "$real" "$aguja"
    FALLOS=$((FALLOS+1))
  fi
}

echo "=== referencias de la revision #2 contra $SHA ==="
linea rust-core/src/mobile/supervisor.rs 1883 "megadaemon no esta corriendo: relanzando"
linea rust-core/src/mobile/supervisor.rs 1932 "no responde /health"
linea rust-core/src/mobile/supervisor.rs 1940 "VIVO pero NO responde"
linea rust-core/src/mobile/supervisor.rs 2132 "daemon reiniciado"
linea rust-core/src/mobile/supervisor.rs 2115 "SIGKILL"
linea rust-core/src/mobile/supervisor.rs 2126 "SIGKILL"
linea rust-core/src/mobile/supervisor.rs 179 "p.id() as i32"
linea rust-core/src/mobile/supervisor.rs 1291 ".spawn()"
linea rust-core/src/mobile/supervisor.rs 1462 "local engine did not start"
linea rust-core/src/mobile/supervisor.rs 1495 "fn arrancar_motor_local"
linea rust-core/src/mobile/supervisor.rs 1508 "presion_parar_motor_aviso"
linea rust-core/src/mobile/supervisor.rs 1511 "the memory pressure is at the warning level"
linea rust-core/src/mobile/supervisor.rs 464 "fn podar_caches"
linea rust-core/src/mobile/supervisor.rs 1050 "pub fn asegurar_tunel"
linea rust-core/src/mobile/supervisor.rs 1258 "fn arrancar_cloudflared"
linea rust-core/src/mobile/supervisor.rs 1864 "asegurar_tunel("
linea rust-core/src/mobile/supervisor.rs 1948 "asegurar_tunel("
linea rust-core/src/mobile/supervisor.rs 1973 "asegurar_tunel("
linea rust-core/src/mobile/supervisor.rs 177 "setsid"
linea rust-core/src/mobile.rs 213 "interval_vigila"
linea rust-core/src/mobile.rs 472 "connect_timeout"
linea rust-core/src/mobile.rs 475 "set_read_timeout"
linea rust-core/src/mobile.rs 654 "CODIGO_PANIC"
linea rust-core/src/presion.rs 103 "presion_carga_aviso"
linea rust-core/src/presion.rs 111 "pub fn clasificar"
linea rust-core/src/presion.rs 303 "pub fn pids_de"
linea rust-core/src/presion.rs 318 "cmdline"
linea rust-core/src/presion.rs 401 "tunel_binario"
linea rust-core/src/presion.rs 443 "no_binario"
linea rust-core/src/presion.rs 490 "pub fn tunel"
linea rust-core/src/presion.rs 693 "presion_parar_motor_aviso"
linea rust-core/src/effective_config.rs 929 "tunel_binario"
linea rust-core/src/sys/reaper.rs 58 "ppid"
linea rust-core/src/mobile/sys.rs 62 "setsid"
linea rust-core/src/mobile/keeper.rs 382 "spawn"
linea rust-core/src/mobile/keeper.rs 399 "spawn"
linea rust-core/src/stack.rs 512 "h.wait()"
linea rust-core/src/attachments_vault.rs 51 "MAX_BYTES_POR_IMPORT"
linea rust-core/src/attachments_vault.rs 54 "MAX_POR_IMPORT"
linea rust-core/src/attachments_vault.rs 814 "limpia_temporales"
linea rust-core/src/sync.rs 255 "fn load_store"
linea rust-core/src/sync.rs 531 "stored_conversations"
linea rust-core/src/sync/conversation_hub.rs 382 "stored_conversations"
linea rust-core/src/android.rs 300 "fn audit"
linea rust-core/src/procs.rs 148 "fn procesos"
linea rust-core/src/bus_ejecutor.rs 345 "presion::tick"
linea deploy/99-megadaemon.sh 1817 "no está corriendo"
linea deploy/tunnel-watchdog.sh 21 "MAX_LOAD="
linea deploy/98-cloudflared.sh 89 "MAX_LOAD="

echo "desajustes: $FALLOS"
exit 0
