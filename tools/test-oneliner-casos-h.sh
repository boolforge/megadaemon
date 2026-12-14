#!/usr/bin/env bash
# ===========================================================================
# INSTALLER BENCH — H SERIES: the execution mechanism and self-containment
# ===========================================================================
# What this series proves: that the installer does NOT depend on the shell being able to
# execute a COMMAND IN A STRING (`eval` / `sh -c`), and that the self-contained
# package (the one that has everything inside) installs WITHOUT NETWORK.
#
# Why it matters: MEASURED (2026-11-29 and 2026-11-30, mobile) that on the
# phone NEITHER of the two mechanisms responded:
# * 2026-11-29: Commands passing through `sh -c` failed (empty `df`,
#   `cp` that didn't copy, `tar` that didn't extract);
# * 2026-11-30: those that passed through `eval` failed the same (the search for
#   the binary in the bundle returned empty => "the bundle does not contain the binary",
#   with the CORRECT bundle right in front: 13,643,622 B and sha256 OK);
# * but the DIRECT command did work (writing, `tar -xzf`, `cp`).
# => The installer must be able to install via the DIRECT path and MEASURE which
#    mechanism works, instead of assuming it.
#
# FIDELITY: every case in this series fails with the code from before the fix
# (the one that went all for `r`). That's what makes them useful.
#
# MEASURED/NOT MEASURED: MEASURED in the fake bank laboratory (2026-11-30).
# ===========================================================================

# --- H01 ---------------------------------------------------------------------
# What it tests: with the STRING mechanism broken (like on the phone, where neither
#            `eval` nor `sh -c` responded), the installer STILL INSTALLS
#            (because the binary search and copy go DIRECT).
# Why it matters: It's EXACTLY the boss's 6th turn glitch.
# ("the bundle does not include the binary" with the bundle in front).
# With the old code this case fails: the binary is NOT installed.
caso_h_01_eval_roto_el_binario_se_instala_igual() {
  R_ROTO=1
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  no_salida_mensaje "el instalador NO dice que el bundle no trae el binario" \
    'no trae el binario'
  comprobar "el binario quedo instalado en el prefijo" existe "$PRE/megadaemon-core"
  comprobar "el binario instalado es ejecutable" ejecutable "$PRE/megadaemon-core"
}

# --- H02 ---------------------------------------------------------------------
# What it tests: with BOTH mechanisms broken (the string one and `sh -c`),
#            the installer STILL INSTALLS.
# Why it matters: both mechanisms down at the same time CANNOT leave the
# phone without a daemon: the direct route is the one that decides.
caso_h_02_los_dos_mecanismos_roto_aun_instala() {
  R_ROTO=1
  ROMPER_SH=1
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  no_salida_mensaje "el instalador NO dice que no se pudo extraer el bundle" \
    'no se pudo extraer el bundle'
  no_salida_mensaje "el instalador NO dice que el bundle no trae el binario" \
    'no trae el binario'
  comprobar "el binario quedo instalado en el prefijo" existe "$PRE/megadaemon-core"
}

# --- H03 ---------------------------------------------------------------------
# What it tests: the installer MEASURES what execution mechanism it uses and TELLS it
# (does not swallow the error): the log has to say so.
# Why it matters: the boss asks to stop guessing: the log has to say
# the literal error of each attempt and what mechanism they end up using.
caso_h_03_el_instalador_dice_que_mecanismo_usa() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  salida_mensaje "el instalador dice que mecanismo usa" \
    'mecanismo de ejecucion: '
}

# --- H04 ---------------------------------------------------------------------
# What it tests: with `eval` broken, the installer does NOT ROLL BACK: it installs the
# new binary and does not undo it (previously, the check
#            "test -x" via `r` returned FALSE => ROLLBACK => the phone was
#            left with the OLD binary).
# Why it matters: rollback was the reason why, even when installing, the
#            phone did not change versions.
caso_h_04_no_hay_rollback_del_binario_nuevo() {
  R_ROTO=1
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  no_salida_mensaje "el instalador NO deshizo lo que instalo" \
    'binario anterior restaurado'
  no_salida_mensaje "el instalador NO dice que no quedo ejecutable" \
    'no quedó ejecutable'
  comprobar "el binario nuevo esta en su sitio" existe "$PRE/megadaemon-core"
}

# --- H05 ---------------------------------------------------------------------
# What it tests: if the installed version is NOT the release version, the installer
# UPDATES even if the tunnel responds (and without touching the tunnel).
# Why it matters: MEASURED (2026-11-30, mobile) the old idempotence shortcut
# (binary + live tunnel) PREVENTED the update: the phone stayed
# on the previous version forever. That's exactly what
# happened to the boss on the 6th lap (old binary, living tunnel).
# With the old code this case fails: the installer says "I don't touch anything".
caso_h_05_version_antigua_se_actualiza_aunque_el_tunel_responda() {
  preparar_lab
  correr_instalador --instalar --sin-telemetria
  URL1=$(cat "$ST/tunnel.url" 2>/dev/null)
  # The boss's mobile: the installed binary is from an OLD release (the
  # previous installation did not leave the version record).
  printf 'vrelease-vieja\n' > "$PRE/.release"
  correr_instalador --instalar --sin-telemetria
  no_salida_mensaje "el instalador NO se saltó la actualización" 'no toco nada'
  salida_mensaje "el instalador actualizó el binario" 'binario instalado'
  URL2=$(cat "$ST/tunnel.url" 2>/dev/null)
  comprobar "la URL del túnel NO cambió (no se relanzó cloudflared)" \
    [ -n "$URL1" ] && [ "$URL1" = "$URL2" ]
  comprobar "la versión instalada es ahora la del release" \
    [ "$(cat "$PRE/.release" 2>/dev/null | head -1)" = "vabc1234" ]
}

# --- H06 ---------------------------------------------------------------------
# What it tests: the SELF-CONTAINED one-liner (the package goes INSIDE, like the
# NVIDIA drivers .run installer) installs WITHOUT NETWORK.
# Why it matters: Normal installation is THREE network steps (the script,
# the bundle and its sha256). With any of the three down, the
# phone is left without a daemon. With self-contained: ONE download
#            and ZERO network afterwards.
# MEASURED/NOT MEASURED: MEASURED 2026-11-30 (fake bank laboratory).
caso_h_06_el_autocontenido_instala_sin_red() {
  local D="$L/h6"
  rm -rf "$D"; mkdir -p "$D"
  preparar_lab
  # The mobile routes -> those of the laboratory (the payload contains the
  # scripts, and in the laboratory the paths are different).
  printf 's#/data/adb/megadaemon#%s#g\ns#/data/adb/service.d#%s#g\ns#/data/data/com.termux/files/usr/bin#%s#g\n' \
    "$PRE" "$SVC" "$L/termux" > "$D/sed.txt"
  if ! "$RAIZ/crates/herramientas/target/release/md-movil-autocontenido" \
        "$L/bundle/mdo.tar.gz" "$D/auto.sh" "$D/sed.txt" > "$D/build.log" 2>&1; then
    mal "el autocontenido no se pudo construir"
    sed 's/^/    /' "$D/build.log" | head -5
    return 0
  fi
  ok "el autocontenido se construyo"
  # The package goes INSIDE: the file is larger than the header (i.e., there is
  # a payload appended behind it).
  _cab=$(wc -c < "$D/auto.sh" | tr -d ' ')
  _pb=$(grep -a '^#PAYLOAD_BYTES=' "$D/auto.sh" | cut -d= -f2 | tr -d ' \r')
  case "$_pb" in ''|*[!0-9]*) _pb=0 ;; esac
  if [ "$_pb" -gt 1000 ] && [ "$_cab" -gt "$_pb" ]; then
    ok "el paquete va DENTRO ($_pb B de $_cab B)"
  else
    mal "el paquete NO va dentro (cabecera=$_cab payload=$_pb)"
  fi
  # AND NOW the important thing: it runs WITHOUT NETWORK (MD_NET=down) and has to
  # install the binary from the local package.
  rm -f "$PRE/megadaemon-core"
  MD_NET=down MD_PROC="$L/proc-falso" MD_TMP="$D/tmp" \
    PATH="$SB:$TBR" HOME="$HOME" TMPDIR="$TMPDIR" MD_LOG="$LOG" \
    sh "$D/auto.sh" > "$D/salida.log" 2>&1
  _rc=$?
  # The final verdict of the laboratory is NOT that of a real cell phone (here
  # there is no daemon listening or real tunnel): what is verified is that the
  # INSTALLATION (phase 1/5) succeeded.
  if grep -q "binario instalado" "$D/salida.log"; then
    ok "la fase 1/5 instalo el binario"
  else
    mal "la fase 1/5 NO instalo el binario"
  fi
  if grep -q "la instalacion HA FALLADO" "$D/salida.log"; then
    mal "la fase 1/5 fallo (mira el log)"
  else
    ok "la fase 1/5 no fallo"
  fi
  if [ -x "$PRE/megadaemon-core" ]; then
    ok "el binario se instalo DESDE EL PAQUETE LOCAL (sin red)"
  else
    mal "el binario NO se instalo (el paquete local no llego)"
  fi
  if grep -q "paquete local" "$D/salida.log"; then
    ok "el instalador dice que uso el paquete local"
  else
    mal "el instalador NO dice que uso el paquete local"
  fi
  if grep -q "no se pudo resolver el release" "$D/salida.log"; then
    mal "el instalador intento resolver el release (deberia usar el paquete local)"
  else
    ok "el instalador NO intento resolver el release"
  fi
}

# --- H07 ---------------------------------------------------------------------
# What it tests: the mechanism probe measures the EXACT FORM used by `r` (one
# command with its redirection, inside a function with output
# redirected). If it measured another way, it would pick a mechanism that
# later doesn't work and the phone would be left without data (tunnel, report).
# Why it matters: MEASURED (2026-11-30, mobile) the previous probe said
# "eval works" (because of the `&& cat` form) while `r`
# (single command form) did NOT work: the chosen mechanism was the
#            wrong one. Here we simulate that exact `sh`.
# With the old code this case fails: the installer remains uninstalled.
caso_h_07_la_sonda_mide_la_forma_que_usa_r() {
  PREFIX_0700=1
  ROMPER_SU_FORMA=1
  preparar_lab
  if [ "$USUARIO_DISPONIBLE" != "1" ]; then
    omitir "este entorno no permite escalada (ni root con cc, ni usuario de pruebas)"
    return
  fi
  correr_instalador_como_usuario --instalar --sin-telemetria
  # The fake escalation (`su`) only supports the "cmd && cat" form (that of
  # the OLD probe). The new probe, which measures the EXACT form of `r`, must
  # report that it does NOT work (with the literal error) instead of accepting it.
  salida_mensaje "la sonda dice que la escalada NO sirve (la sonda mide la forma exacta)" \
    'no soporta la forma de una sola orden'
  no_salida_mensaje "la sonda NO dice que la escalada funciona" \
    'mecanismo de ejecucion: as_root'
}

# --- H08 ---------------------------------------------------------------------
# What it tests: the installer KILLS the HUNG `tr` processes left behind by
#            older versions of the stack.
# Why it matters: MEASURED (2026-11-30, mobile): those versions read the
# cmdline of ALL 849 processes with one `tr` PER PROCESS, and 4 scripts did it
# every 60 s => the `tr` queue piled up (2 processes with 3 h of CPU each)
# => load1=26 and the daemon did NOT start (the verifier returned 5 FAIL).
# With the old stack, reinstalling did NOT fix it: the `tr` processes were still there.
# With this code, the installer kills them (argv signature: tr, "\0", " ").
caso_h_08_mata_los_tr_colgados() {
  preparar_lab
  # A `tr` with the old stack signature (argv: tr, "\0", " ").
  tr '\0' ' ' < /dev/zero > /dev/null 2>&1 &
  sleep 0.5
  # The actual PID of the `tr` (the shell may have created a subshell before).
  _real=""
  for _p in /proc/[0-9]*; do
    case "$(readlink "$_p/exe" 2>/dev/null)" in */tr) _real=${_p##*/}; break ;; esac
  done
  if [ -z "$_real" ]; then
    omitir "el sandbox no deja crear un tr de prueba"
    return 0
  fi
  # The lab's `grep` is fake: it intercepts any search in
  # /proc/*/cmdline and returns the FAKE list set by the scenario (the key
  # is the pattern with non-alphanumeric characters changed to "_": the
  # pattern "\0" => "_0"). The REAL PID of the `tr` is recorded.
  mkdir -p "$LAB_PROC"
  printf '%s\n' "$_real" > "$LAB_PROC/_0.pids"
  correr_instalador --instalar --sin-telemetria
  sleep 0.4
  if grep -q "kill $_real" "$MD_KILLS" 2>/dev/null; then
    ok "el instalador mato el tr COLGADO (el movil deja de ir con load 26)"
  else
    mal "el instalador NO mato el tr COLGADO (el movil se queda con load 26)"
  fi
  if grep -q "COLGADO" "$OUT" 2>/dev/null; then
    ok "el instalador dice en el log que mato un tr COLGADO"
  else
    mal "el instalador no dice que mato un tr COLGADO"
  fi
  kill -9 "$_real" 2>/dev/null
}

# --- H09 ---------------------------------------------------------------------
# What it tests: the daemon diagnostic is NEVER passed by argv to an external
# command: it ALWAYS goes through a file.
# Why it matters: MEASURED (2026-11-30, mobile) that `printf '%s' "$_djson"`
# returned "Argument list too long" (E2BIG: that phone's ARG_MAX
#            is ~64 KB and the diagnostic weighs ~61 KB) => ALL THREE diagnostic
# checks came out "without data" and the verdict lied.
# ⚠️ In the lab `printf` is the bash BUILTIN (builtins
# don't execve => there is no E2BIG here), so the dynamic bug
# cannot be reproduced on the bench: that is why the case
# checks the STRUCTURE (the blob is per file) and, furthermore, that
# the installer continues to extract the data well with a giant
#            diagnostic (~192 KB).
# With the old code this case fails: the blob went through argv.
caso_h_09_el_diagnostico_no_pasa_por_argv() {
  preparar_lab
  if grep -qF "printf '%s' \"\$_djson\"" "$RAIZ/deploy/megadaemon-oneliner.sh"; then
    mal "el diagnostico se pasa por argv (E2BIG en el movil)"
  else
    ok "el diagnostico NO se pasa por argv"
  fi
  if grep -qF '_dfile=' "$RAIZ/deploy/megadaemon-oneliner.sh"; then
    ok "el diagnostico se lee de un fichero"
  else
    mal "el diagnostico NO se lee de un fichero"
  fi
  # And with a giant diagnostic (~192 KB) the data continues to be extracted.
  MD_DIAG_GRANDE=1
  export MD_DIAG_GRANDE
  correr_instalador --instalar --sin-telemetria
  unset MD_DIAG_GRANDE
  if grep -q "supervisores: sin datos" "$OUT" 2>/dev/null; then
    mal "con un diagnostico gigante no se extrajeron los datos"
  else
    ok "con un diagnostico gigante se extrajeron los datos"
  fi
  if grep -q "Argument list too long" "$OUT" 2>/dev/null; then
    mal "el instalador complains de E2BIG (argv)"
  else
    ok "el instalador no complains de E2BIG"
  fi
}
