#!/system/bin/sh
# ---------------------------------------------------------------------------
# ANTIGRAVITY RECURRENT TASK ONE-CYCLE RUNNER (S21 Ultra)
#
# Why does this file exist (measured on 2026-11-22 on mobile, by root):
#
#   * The task lives INSIDE the Antigravity app process (`com.agy`).
#     When that process dies, the backlog hangs forever:
#     it was verified that `tasks.json` still had the 2 tasks `enabled=true`
#     three days after the micro-daemon stopped writing (2026-11-19
#     10:21:33 -> 2026-11-22 01:00), and that the PID saved in `daemon.pid`
#     (6905) was already another process (`io.github.mekhontsev.magicdesk`).
#   * The command saved in `tasks.json` is
#     `python3 .../snatcher_megadaemon.py --once`, but **`python3` is NOT
#     in the system PATH**: measured `python3: inaccessible or not found`
#     (rc=127). It only exists in
#     `/data/user/0/com.agy/files/runtime/bin/python3` (wrapper to Python
#     3.14.10). This runner puts that directory in PATH => the command is
#     runnable from a root shell, not just from within the app.
#   * The task `interval` (300 s) is **shorter** than the actual cycle
#     duration (211 s the last one; up to 570 s in `megadaemon_state.json` history)
#     => two workers can overlap. Here there is an atomic lock (`mkdir`)
#     that prevents it.
#   * The daemon truncates output to ~1 KB (`last_output` = 1039 B) => the
#     swarm cannot read the result of the cycle. Here the full output
#     is saved in a DATED log and the status in a readable JSON.
#   * Without timeout, a hung cycle stays hanging forever (and with the
#     daemon dead, nobody is left to kill it). Here `timeout` bounds it.
#
# Guarantees of this runner (measurable from the outside):
#   1. Two cycles never overlap               (atomic lock with `mkdir`).
#   2. Never hangs                            (timeout with default value).
#   3. Each cycle leaves a dated log          (logs/cycle-YYYYMMDD-HHMMSS.log).
#   4. Each cycle leaves a readable status    (last_status.json).
#   5. If it can't start, it says so          (rc != 0 + reason in state).
#
# Usage:
#   antigravity-task-runner.sh [--once] [--status] [--selftest] [--help]
#
# Environment variables (all with default value):
#   ANTIGRAVITY_STATE_DIR     state root       (default /data/local/tmp/megadaemon/antigravity)
#   ANTIGRAVITY_TASK_CMD      command to run   (default: the one from tasks.json)
#   ANTIGRAVITY_MAX_RUNTIME   max cycle seconds (default 900)
#   ANTIGRAVITY_KEEP_LOGS     how many logs to keep (default 50)
# ---------------------------------------------------------------------------
set -u

AGY_ROOT="${AGY_ROOT:-/data/user/0/com.agy/files}"
RUNTIME_BIN="$AGY_ROOT/runtime/bin"
SNATCHER="$AGY_ROOT/scummvm/tools/re_pipeline/snatcher_megadaemon.py"

STATE_DIR="${ANTIGRAVITY_STATE_DIR:-/data/local/tmp/megadaemon/antigravity}"
LOG_DIR="$STATE_DIR/logs"
STATUS_FILE="$STATE_DIR/last_status.json"
# Atomic lock with `mkdir` (not `flock`): MEASURED on 2026-11-22 on this phone,
# `flock` is toybox 0.8.9-android and its syntax is `flock [-sxun] fd`
# (file descriptor only) => it supports neither `flock -n 9` on a shell-opened
# fd (`Bad file descriptor`) nor `flock -n file -c cmd`
# (`Unknown option 'c'`). `mkdir` is atomic on any POSIX => portable.
LOCK_DIR="$STATE_DIR/runner.lock.d"

MAX_RUNTIME="${ANTIGRAVITY_MAX_RUNTIME:-900}"
KEEP_LOGS="${ANTIGRAVITY_KEEP_LOGS:-50}"

DEFAULT_CMD="python3 $SNATCHER --once"
TASK_CMD="${ANTIGRAVITY_TASK_CMD:-$DEFAULT_CMD}"

# `python3` and `rish` live in the app runtime, not in the system PATH.
PATH="$RUNTIME_BIN:$PATH"
export PATH

RC_OK=0
RC_SKIP=75        # another cycle running (lock)
RC_PREFLIGHT=78   # missing prerequisite to start (preflight)
RC_TIMEOUT=124    # cycle exceeds MAX_RUNTIME
RC_FAILED=1       # cycle finished with error

mkdir -p "$LOG_DIR" 2>/dev/null || exit "$RC_PREFLIGHT"

now_iso()  { date '+%Y-%m-%dT%H:%M:%S%z'; }
stamp()    { date '+%Y%m%d-%H%M%S'; }
say()      { echo "[$(now_iso)] [antigravity-runner] $*"; }

usage() {
  sed -n '2,60p' "$0" | sed 's/^# \{0,1\}//'
}

# --- state ----------------------------------------------------------------
# State readable by the swarm. It is written atomically (tmp + mv).
write_status() {
  # $1 rc, $2 duration (s), $3 log, $4 cycle, $5 reason
  _rc="$1"; _dur="$2"; _log="$3"; _cyc="$4"; _why="$5"
  _tmp="$STATUS_FILE.tmp.$$"
  {
    echo "{"
    echo "  \"ts\": \"$(now_iso)\","
    echo "  \"ok\": $([ "$_rc" = "$RC_OK" ] && echo true || echo false),"
    echo "  \"rc\": $_rc,"
    echo "  \"duration_s\": $_dur,"
    echo "  \"cycle\": \"$_cyc\","
    echo "  \"reason\": \"$_why\","
    echo "  \"log\": \"$_log\","
    echo "  \"max_runtime_s\": $MAX_RUNTIME,"
    echo "  \"task_cmd_digest\": \"$(cmd_digest "$TASK_CMD")\","
    echo "  \"task_cmd_len\": ${#TASK_CMD}"
    echo "}"
  } > "$_tmp" 2>/dev/null && mv -f "$_tmp" "$STATUS_FILE"
}

detect_cycle() {
  # Last "STARTING RECURSIVE CYCLE #N" of the log (if the cycle prints it).
  grep -o 'STARTING RECURSIVE CYCLE #[0-9]*' "$1" 2>/dev/null | tail -1 | tr -d '\r'
}

cmd_digest() {
  # Short, reproducible identifier of the command (NOT the secrets value).
  printf '%s' "$1" | cksum 2>/dev/null | awk '{print $1"-"$2}'
}

selftest() {
  # Self-test without running the actual loop: validate preflight, lock,
  # log with date and status JSON. It is what runs on mobile for
  # Test starting without launching a 200+ second cycle.
  say "selftest: state_dir=$STATE_DIR"
  command -v timeout >/dev/null 2>&1 || { say "selftest: FALTA timeout"; return "$RC_PREFLIGHT"; }
  command -v python3 >/dev/null 2>&1 || { say "selftest: FALTA python3 en el PATH"; return "$RC_PREFLIGHT"; }
  say "selftest: python3 -> $(python3 -V 2>&1)"
  [ -f "$SNATCHER" ] && say "selftest: script presente ($SNATCHER)" \
                    || say "selftest: AVISO, no existe $SNATCHER"
  # Lock: is taken, a second attempt is skipped, and upon release it can be repeated.
  if acquire_lock; then
    if acquire_lock; then
      say "selftest: FALLO, el lock se puede tomar dos veces"
      release_lock
      return "$RC_PREFLIGHT"
    fi
    say "selftest: lock ok (el segundo intento se salta)"
    release_lock
  else
    say "selftest: FALLO, no se pudo tomar el lock"
    return "$RC_PREFLIGHT"
  fi
  _t0=$(date +%s)
  _log="$LOG_DIR/selftest-$(stamp).log"
  { echo "=== selftest $(now_iso) ==="; echo "cmd: $TASK_CMD"; echo "digest: $(cmd_digest "$TASK_CMD")"; } > "$_log"
  say "selftest: log escrito -> $_log"
  write_status 0 $(( $(date +%s) - _t0 )) "$_log" "selftest" "selftest-ok"
  say "selftest: estado escrito -> $STATUS_FILE"
  return 0
}

show_status() {
  [ -f "$STATUS_FILE" ] || { say "sin estado en $STATUS_FILE"; return 1; }
  cat "$STATUS_FILE"
}

# --- lock -----------------------------------------------------------------
LOCKED=0

release_lock() {
  [ "$LOCKED" = "1" ] && rm -rf "$LOCK_DIR" 2>/dev/null
  LOCKED=0
}

acquire_lock() {
  # 1) normal attempt
  if mkdir "$LOCK_DIR" 2>/dev/null; then
    echo "$$" > "$LOCK_DIR/pid" 2>/dev/null
    LOCKED=1
    return 0
  fi
  # 2) orphan lock? (process died without releasing) -> break it if it is stale.
  _st="$(stat -c %Y "$LOCK_DIR" 2>/dev/null)"
  _now="$(date +%s)"
  if [ -n "$_st" ] && [ $(( _now - _st )) -gt $(( MAX_RUNTIME * 2 + 60 )) ]; then
    say "lock huérfano (antigüedad $(( _now - _st ))s) -> lo rompo"
    rm -rf "$LOCK_DIR" 2>/dev/null
    if mkdir "$LOCK_DIR" 2>/dev/null; then
      echo "$$" > "$LOCK_DIR/pid" 2>/dev/null
      LOCKED=1
      return 0
    fi
  fi
  return 1
}

# --- body -----------------------------------------------------------------
MODE=once
case "${1:-}" in
  --selftest) MODE=selftest ;;
  --status)   MODE=status ;;
  --help|-h)  usage; exit 0 ;;
  --once)     MODE=once ;;
  "")         MODE=once ;;
  *) echo "opción desconocida: $1" >&2; usage >&2; exit 2 ;;
esac

[ "$MODE" = status ]   && { show_status; exit $?; }
[ "$MODE" = selftest ] && { selftest; exit $?; }

# 1) Lock: two cycles of the same backlog never at the same time.
if ! acquire_lock; then
  say "hay otro ciclo en marcha (lock=$LOCK_DIR) -> me salgo sin tocar nada"
  write_status "$RC_SKIP" 0 "" "" "otro-ciclo-en-marcha"
  exit "$RC_SKIP"
fi
trap 'release_lock' EXIT INT TERM

# 2) Preflight: if what is essential is missing, say so and leave (do not hang).
if ! command -v python3 >/dev/null 2>&1; then
  say "preflight: NO hay python3 en el PATH (lo busco en $RUNTIME_BIN)"
  write_status "$RC_PREFLIGHT" 0 "" "" "sin-python3-en-el-path"
  exit "$RC_PREFLIGHT"
fi
if [ -z "${ANTIGRAVITY_TASK_CMD:-}" ] && [ ! -f "$SNATCHER" ]; then
  say "preflight: NO existe el script $SNATCHER"
  write_status "$RC_PREFLIGHT" 0 "" "" "falta-el-script-del-ciclo"
  exit "$RC_PREFLIGHT"
fi

# 3) Cycle: dated log + hard timeout.
LOG_FILE="$LOG_DIR/cycle-$(stamp).log"
T0=$(date +%s)
say "arranco ciclo -> $LOG_FILE (timeout ${MAX_RUNTIME}s)"
say "comando: $TASK_CMD (digest $(cmd_digest "$TASK_CMD"))"

# `timeout` returns 124 if it expires; the log keeps whatever was output up to that point.
timeout -k 10 "$MAX_RUNTIME" sh -c "$TASK_CMD" >> "$LOG_FILE" 2>&1
RC=$?
DUR=$(( $(date +%s) - T0 ))

CYCLE="$(detect_cycle "$LOG_FILE")"
case "$CYCLE" in
  *"#"*) CYCLE="${CYCLE##*#}" ;;
  *)     CYCLE="desconocido" ;;
esac

case "$RC" in
  0)   WHY="ok";                        say "ciclo OK en ${DUR}s (ciclo=$CYCLE)" ;;
  124) WHY="timeout-max-runtime";       say "TIMEOUT tras ${MAX_RUNTIME}s (ciclo=$CYCLE)"; \
       RC="$RC_TIMEOUT" ;;
  125) WHY="timeout-no-lanzado";        say "el timeout no pudo lanzar el comando"; \
       RC="$RC_FAILED" ;;
  *)   WHY="ciclo-con-error";            say "el ciclo falló con rc=$RC tras ${DUR}s" ;;
esac

write_status "$RC" "$DUR" "$LOG_FILE" "$CYCLE" "$WHY"

# 4) Rotation: the mobile does not have extra RAM; the old logs are gone.
ls -1t "$LOG_DIR"/cycle-*.log 2>/dev/null | tail -n +"$((KEEP_LOGS + 1))" | while read -r old; do
  rm -f "$old" 2>/dev/null
done

say "estado -> $STATUS_FILE"
exit "$RC"
