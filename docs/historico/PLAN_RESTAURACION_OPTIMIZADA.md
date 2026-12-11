# The total optimized restoration -- the plan and the panel

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the total optimized restoration plan.
> **Who should read it:** someone looking for what was true on 2026-12-06 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-12-06; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [PLAN.md](../PLAN.md).
> **Nothing was deleted:** the full text is below, unchanged.

**Prepared:** 2026-12-06
**Repository:** `boolforge/megadaemon` (`main`)
**Commander:** `md-diagconn4agent` (crate `crates/coronel`)

---

## 0. What this is

The restoration of the phone was spread over four shell scripts
(`tools/restaurar-movil.sh` 548 lines, `tools/megadaemon-movil.sh`
1,027 lines, `deploy/megadaemon-oneliner.sh` 2,671 lines,
`deploy/md-rescate.sh`) plus the forensic core in C
(`tools/mddoctor.c`, 2,108 lines). Every one of them could be run, and
each one produced its own verdict, and none of them knew what the others
had done.

This document is the **panel**: one order, one commander, one verdict, and
the measurement that says whether each phase worked.

---

## 1. The problem that the order solves

MEASURED (2026-11-28, Samsung S21 Ultra + Magisk): the "pastel" of
processes (4 supervisors, 4 watchdogs, 5 cloudflared, 6 daemons,
`load1=58`) is **not** a leftover: it is *relaunched*. The cause is in
`97-megadaemon-keeper.sh`: `[ -r "$_pp/cmdline" ] || continue` means
that a process whose cmdline cannot be read is counted as **dead**, so the
keeper relaunches a supervisor that is already alive.

Three rules follow, and they are the whole plan:

| rule | why | where it lives |
|---|---|---|
| stop the **keeper first** (it is the one that relaunches) | otherwise the stack comes back while it is being cleaned | `plan::restaurar`, phase 2 |
| read the **whole argv**, not `argv[0]` | a script run as `sh /data/adb/service.d/99-megadaemon.sh` has `argv[0] = sh` | `plan::censo` |
| start **exactly one** of each role and **verify** the count | the number of live processes IS the verdict | `plan::restaurar`, phase 5 |

---

## 2. The panel: the phases

| # | phase | what it does | who does the work | the gate of the phase |
|---|---|---|---|---|
| 1 | **diagnose** | the state of the system and of the daemon, classified OK / AVISO / CRITICO | `megadaemon-forense` (Rust) | the worst verdict |
| 2 | **stop** | SIGTERM then SIGKILL, keeper first | `megadaemon-forense` | the roles that were alive |
| 3 | **clean** | only what can be fixed without risk (stale temporaries, stale locks, the tunnel) | `megadaemon-forense` | the return code of the repair |
| 4 | **start** | one of each role | `megadaemon-forense` | the return code of the reconnection |
| 5 | **verify** | the census again: exactly one per role, and the tunnel | the colonel | **more than one of a role = CRITICO** |
| 6 | **report** | `diagconn4agent-<YYYYMMDD-HHMMSS>-formateado.txt`: the complete log, the parsed credentials, the diagnosis | the colonel | the file exists |

The commander does not reimplement any of it: phases 1 to 4 are calls to
the forensic core, phase 6 is a call to the report writer of
`megadaemon-herramientas`. **The reuse is the point**: the C core was
2,108 lines and the Rust core that replaces it is 5 KB.

---

## 3. How the report is produced (and why it is always there)

The owner had to ask, again and again, for the same thing: the credentials
of the phone and the logs that explain what happened. They were in 74
files whose names change with the hour.

Now:

* the one-liner **installs** `md-diagconn4agent` and **runs** it at the
  end of the installation: the report appears in the state dir and in the
  sdcard (to pull it without root);
* the binary **stays installed** in the prefix, so the report can be
  regenerated with one command, without asking anybody:
  `sh /data/adb/megadaemon/md-diagconn4agent informe`;
* the report carries the **complete log**, the **parsed credentials**
  (shape, file, line and value) and the **diagnosis**, with the date and
  the hour **in the name**, so two recoveries do not overwrite each other.

The shapes of a credential are the ones of the gate of the secrets
(`crates/gates/src/secretos.rs`): ONE policy for the gate and for the
report, because if they differed one of them would let through what the
other forbids.

---

## 4. The migration of the shell (the nativization ratchet)

The repository already has a gate that says the shell may only SHRINK
(`md-gates nativo`) and another that says the same about the Python. The
plan follows it:

| step | what | lines |
|---|---|---|
| done | the forensic core in Rust replaces the C one | -2,108 (C) + 229 (its bank) |
| done | the report for the agent, in Rust | new (`crates/coronel`) |
| next | the phases of `tools/restaurar-movil.sh` into `plan.rs` | -548 (shell) |
| next | the phases of `tools/megadaemon-movil.sh` into the colonel | -1,027 (shell) |
| later | the installer of `deploy/megadaemon-oneliner.sh` (it has the release logic) | -2,671 (shell) |

The rule of the migration: the Rust keeps the BEHAVIOR and the EXIT
CODES of the shell it replaces, so the callers do not change.

---

## 5. What is measured, and the budget

| magnitude | how it is measured | where |
|---|---|---|
| the processes of the stack | the census over the whole argv | phase 5 |
| the state of the system | the findings of the forensic core | phase 1 |
| the report | its size, the number of files and of credentials | the last line of the report |
| the minutes of the CI | the runs of `build.yml` | `presupuesto.yml` |
| the quality | the verdict of `md-calidad` and the revisores | `build.yml`, `bots.yml` |

The restoration is measured in **time to reachable** (the health-check of
the one-liner) and in **processes alive per role** (the census). A
restoration that ends with two supervisors is NOT a successful restoration,
even if the tunnel answers.

---

## 6. The backlog (what is NOT done yet)

1. **The C doctor is still what the CI publishes.** The Rust core
   (`crates/forense`) already replaces it and is 8x smaller, but it is
   only built for the host: the CI still compiles `tools/mddoctor.c` for
   ARM64. The change is mechanical (the NDK is already there) but it
   needs a device run before it replaces the C.
2. **The advisories of the restored dependencies.** The blind bump of
   majors was reverted (it broke the build), so the tree is back to the
   versions of the last green build, and GitHub reports 9 advisories on
   them (1 critical). The right fix is a dedicated migration PR per
   crate, not another group bump.
3. **The shell phases are not ported yet** (see the table of section 4).
4. **The report is not encrypted.** It carries credentials in clear on
   purpose (it lives on the device), so it must never be uploaded.

---

## 7. The commands

```text
md-diagconn4agent scan                 # only reading: diagnosis + census
md-diagconn4agent restaurar            # the plan (it says what it would do)
md-diagconn4agent restaurar --aplicar  # the plan, for real
md-diagconn4agent informe              # only the report
md-diagconn4agent todo --aplicar       # the three, with one verdict
```

On the phone, after the one-liner:

```text
sh /data/adb/megadaemon/md-diagconn4agent todo --aplicar
ls -l /data/adb/megadaemon/state/diagconn4agent-*.txt
```
