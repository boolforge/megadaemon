#!/data/user/0/com.agy/files/usr/bin/bash
# megadaemon_git_sync.sh — Continuous, fail-closed bidirectional git sync for boolforge/megadaemon.
#
# Designed to run periodically via agy-daemon (e.g. every 5m) with zero secret leaks:
#   1. Single-instance lock (no overlapping runs).
#   2. Never runs during an active rebase/merge or detached HEAD.
#   3. Optional auto-commit (AUTO_COMMIT=1 by default) ONLY for allowlisted source/doc paths
#      (docs/, tools/, crates/, rust-core/, web/, deploy/, versions/, .gitignore) — NEVER state/ or bin/.
#   4. Secret-pattern gate on staged diff; aborts and alerts via agy-notify on any match.
#   5. Pulls with --rebase --autostash; aborts cleanly on conflict (zero lost work).
#   6. Pushes to origin/main whenever local HEAD is ahead.

set -euo pipefail

REPO_DIR="${MEGADAEMON_REPO_DIR:-$(cd "$(dirname "$0")/.." && pwd)}"
BRANCH="${MEGADAEMON_SYNC_BRANCH:-main}"
REMOTE="${MEGADAEMON_SYNC_REMOTE:-origin}"
AUTO_COMMIT="${MEGADAEMON_AUTO_COMMIT:-1}"
LOG_DIR="${HOME}/.gemini/logs"
LOG_FILE="${LOG_DIR}/megadaemon-git-sync.log"
LOCK_DIR="${LOG_DIR}/.megadaemon-git-sync.lock"

mkdir -p "$LOG_DIR"

ts() { date -u +"%Y-%m-%dT%H:%M:%SZ"; }
log() { echo "[$(ts)] $*" >> "$LOG_FILE"; }
notify() {
    if command -v agy-notify >/dev/null 2>&1; then
        agy-notify post -t "$1" -m "$2" >/dev/null 2>&1 || true
    fi
}

# Rotate log if > 512 KB
if [ -f "$LOG_FILE" ] && [ "$(stat -c %s "$LOG_FILE" 2>/dev/null || echo 0)" -gt 524288 ]; then
    mv -f "$LOG_FILE" "${LOG_FILE}.1"
fi

# Atomic mkdir lock with stale-PID recovery (>15 min)
if ! mkdir "$LOCK_DIR" 2>/dev/null; then
    if [ -f "$LOCK_DIR/pid" ]; then
        OLD_PID="$(cat "$LOCK_DIR/pid" 2>/dev/null || true)"
        if [ -n "$OLD_PID" ] && ! kill -0 "$OLD_PID" 2>/dev/null; then
            rm -rf "$LOCK_DIR"
            mkdir "$LOCK_DIR" 2>/dev/null || exit 0
        else
            log "SKIP: sync already running (pid=${OLD_PID:-unknown})"
            exit 0
        fi
    else
        exit 0
    fi
fi
echo $$ > "$LOCK_DIR/pid"
trap 'rm -rf "$LOCK_DIR"' EXIT

export GIT_CONFIG_NOSYSTEM=1
cd "$REPO_DIR"

# Ensure we are on the expected branch and no rebase/merge is in progress
if [ -d .git/rebase-merge ] || [ -d .git/rebase-apply ] || [ -f .git/MERGE_HEAD ]; then
    log "ABORT: git rebase/merge already in progress"
    notify "MegaDaemon Sync Paused" "Rebase/merge en curso en megadaemon; resuelve manualmente."
    exit 1
fi

CUR_BRANCH="$(git symbolic-ref --short HEAD 2>/dev/null || true)"
if [ "$CUR_BRANCH" != "$BRANCH" ]; then
    log "SKIP: current branch is '${CUR_BRANCH:-DETACHED}', expected '$BRANCH'"
    exit 0
fi

# 1. Stage allowlisted changes only (never state/, bin/, or root scratch files)
if [ "$AUTO_COMMIT" = "1" ]; then
    SAFE_PATHS=()
    for p in docs tools crates rust-core web deploy versions .gitignore; do
        [ -e "$p" ] && SAFE_PATHS+=("$p")
    done
    if [ "${#SAFE_PATHS[@]}" -gt 0 ]; then
        git add -A -- "${SAFE_PATHS[@]}"
    fi

    # Fail-closed secret scan on staged diff
    if ! git diff --cached --quiet; then
        SECRET_REGEX='(AIza[0-9A-Za-z_-]{35}|ghp_[0-9A-Za-z]{20,}|github_pat_[0-9A-Za-z_]{20,}|sk-[0-9A-Za-z]{20,}|-----BEGIN [A-Z ]*PRIVATE KEY-----|"refresh_token"[[:space:]]*:[[:space:]]*"[^"]{12,}|"client_secret"[[:space:]]*:[[:space:]]*"[^"]{12,})'
        if git diff --cached -U0 | grep -E '^\+' | grep -Ev '^\+\+\+' | grep -Eq "$SECRET_REGEX"; then
            git reset -q HEAD
            log "BLOCKED: potential secret detected in staged diff; unstaged everything"
            notify "MegaDaemon Sync BLOCKED" "Posible secreto detectado en diff; commit abortado."
            exit 2
        fi
        SUMMARY="$(git diff --cached --stat | tail -n 1 | xargs)"
        git commit -q -m "chore(sync): auto-sync $(ts) (${SUMMARY})"
        log "COMMITTED: $(git rev-parse --short HEAD) (${SUMMARY})"
    fi
fi

# 2. Fetch remote
if ! git fetch -q "$REMOTE" "$BRANCH" 2>>"$LOG_FILE"; then
    log "WARN: git fetch failed (offline or network error)"
    exit 0
fi

BEHIND="$(git rev-list --count "HEAD..${REMOTE}/${BRANCH}")"
AHEAD="$(git rev-list --count "${REMOTE}/${BRANCH}..HEAD")"

# 3. Pull with rebase if behind
if [ "$BEHIND" -gt 0 ]; then
    if ! git pull --rebase --autostash -q "$REMOTE" "$BRANCH" 2>>"$LOG_FILE"; then
        git rebase --abort >/dev/null 2>&1 || true
        log "ERROR: rebase conflict pulling ${BEHIND} commit(s) from ${REMOTE}/${BRANCH}; aborted cleanly"
        notify "MegaDaemon Sync Conflict" "Conflicto al sincronizar con origin/main; rebase abortado sin pérdida."
        exit 1
    fi
    log "PULLED: +${BEHIND} commit(s) -> HEAD=$(git rev-parse --short HEAD)"
    AHEAD="$(git rev-list --count "${REMOTE}/${BRANCH}..HEAD")"
fi

# 4. Push if ahead
if [ "$AHEAD" -gt 0 ]; then
    if ! git push -q "$REMOTE" "$BRANCH" 2>>"$LOG_FILE"; then
        log "WARN: git push failed (${AHEAD} commit(s) still local)"
        exit 1
    fi
    log "PUSHED: +${AHEAD} commit(s) -> ${REMOTE}/${BRANCH} @ $(git rev-parse --short HEAD)"
else
    log "OK: up-to-date @ $(git rev-parse --short HEAD)"
fi
