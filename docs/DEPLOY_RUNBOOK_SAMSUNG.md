# Runbook de despliegue en el Samsung (instancia maestra)


> **What this is:** The deployment runbook on the Samsung master instance: the order, the four traps that cost the deployment and the verification.
> **Who should read it:** whoever has to install, update, recover or reach the Galaxy S21 Ultra.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> Procedimiento verificado el 2026-11-19 durante el despliegue del binario
> ARM64 `4b27c1a3…` (v13.4.0). Escribido porque el despliegue **dejó la web
> caída** y el post-mortem estaba sólo en el chat, que se pierde.
>
> Regla de oro: **el móvil no puede quedarse sin supervisor.** Si el supervisor
> muere, nada relanza el daemon y la web queda muerta (ERR_CONNECTION_REFUSED)
> hasta que alguien mire el teléfono.

---

## 1. Identidad de la instancia

| Dato | Valor |
|---|---|
| Dispositivo | Samsung SM-G998B (S21 Ultra, Exynos 2100), Android 14 |
| Rol | `primary` (maestra) — decide, reparte y sincroniza |
| state_dir | `/data/local/tmp/megadaemon/state` (real: leído de `/proc/<pid>/environ`, `MEGADAEMON_STATE_DIR`) |
| Binario | `/data/local/tmp/megadaemon/megadaemon-core` (ARM64, 6.409.448 B) |
| Supervisor | `/data/adb/service.d/99-megadaemon.sh` (chmod 755) |
| Puente | `/data/local/tmp/megadaemon/web_bridge.py` (python3 de Termux) |
| Tablero | `/data/local/tmp/megadaemon/state/board.sqlite` (0600) |
| UI | `http://localhost:3000` (móvil) · `http://<IP_DEL_MOVIL>:3000` (LAN) |
| Túnel | `https://TUNEL.trycloudflare.com` |

---

## 2. Orden de despliegue (NO improvisar)

```
0) ANUNCIAR por `communicate` antes de tocar el móvil. Nadie reinicia
   supervisor/daemon/puente sin avisar.

1) PARAR:  detener el daemon, el supervisor viejo y el puente.
   Comprobar: `pidof megadaemon-core` vacío y ningún `web_bridge.py` vivo.

2) INSTALAR el binario nuevo (con .bak): verificar SHA-256 en destino ANTES
   de tocar el daemon. Si no cuadra, restaurar el .bak y parar.

3) INSTALAR el supervisor canónico desde el repo:
   deploy/99-megadaemon.sh → /data/adb/service.d/99-megadaemon.sh (755).

4) ARRANCAR EL SUPERVISOR CON `am broadcast` A TERMUX  ←  CLAVE
   El supervisor debe sobrevivir al cierre del root_exec que lo lanzó.
   Un root_exec suelto muere con la shell y deja el móvil SIN nada.
   Los dos cloudflared siguen vivos y el túnel da 502 si nadie escucha.

5) VERIFICAR (ver §4). Si algo falla, NO seguir: restaurar el .bak.

6) AVISAR por `communicate` de que la ventana está cerrada, con las medidas.
```

---

## 3. The four traps that cost the deployment

### 3.1 The banner LIES about the bind

El banner imprime SIEMPRE el literal `http://127.0.0.1:<p>`, aunque el bind
real sea `0.0.0.0` + `[::1]`. Además saca **una línea por listener** (IPv4 y
IPv6 del mismo puerto), así que "9090" aparece repetido y parece el único
puerto.

⇒ **No diagnostiques con el banner.** La verdad está en:
```sh
(ss -ltn || netstat -ltn) | grep -E ':(9090|3000|3030|8090|8080|80) '
curl -s http://127.0.0.1:9090/health        # trae "bind" y "ports_open"
```
Ya arreglado (commit `f089bd9`): el banner dice el bind real y un puerto por
línea, deduplicado.

### 3.2 The daemon and the bridge fight over ports

El daemon nuevo sirve 3000, 3030, 8090 y 9090. El puente histórico servía
también 3000, 3030, 8090, 8080 y 80. Con ambos vivos: `EADDRINUSE`, y el
puente **reintentaba cada 5 s** → 660 líneas de "reintento" en `bridge.log`.
Eso es un bucle de polling en un móvil que va JUSTO de RAM (10,2 GB de 10,5 GB
usados): prohibido.

⇒ Arreglado (commit `a2b263f`): el puente **cede** el puerto que ya sirve otro
proceso y no reintenta. Reparto actual y correcto:

| Puerto | Quién lo sirve |
|---|---|
| 3000, 3030, 8090, 9090 | el daemon (IPv4 + IPv6) |
| 80, 8080 | el puente (IPv4 + IPv6) |

Cuando el binario definitivo sirva también 80 y 8080, **el puente puede
borrarse del todo** (y con él el keeper y el python extra). Hasta entonces, no.

### 3.3 The "everything died at once" was NOT OOM

El puente murió con **SIGTERM** ("Terminated"); el OOM es SIGKILL. Un OOM no
dice "Terminated". Fue un **kill de grupo de procesos** (el supervisor viejo
reiniciando, o el shell de Termux al caer). El daemon pesa 8,9 MB RSS / 4
hilos: no es el culpable. Para confirmarlo en el futuro:
`dmesg | tail` y `logcat -b crash` (buscar "lowmemorykiller" / "oom").

---

### 3.4 "ERROR: no existe megadaemon-core" NO significaba que no existiera (2026-07-20)

Incidente del 20-07-20: el bus instaló el binario nuevo (`a4290bd9…`) con `mv` y
reinició sólo el daemon. A las 02:54 el supervisor escribió, **cuatro veces**:

```
[02:54:39] megadaemon no está corriendo: relanzando (intento 0)
[02:54:39] ERROR: no existe /data/local/tmp/megadaemon/megadaemon-core
… (intentos 1, 2, 3) …
```

⇒ el móvil quedó **sin daemon y sin supervisor** y el enjambre perdió el canal
(el túnel daba 502 = origen caído, no túnel caído).

**La causa real NO era un binario ausente**: el `mv` había dejado el fichero
**sin permiso de ejecución** (644) y el check antiguo era
`[ -x "$BIN" ] || { log "ERROR: no existe $BIN"; return 1; }` ⇒ un fichero que
**existía pero no era ejecutable** se diagnosticaba como "no existe" ⇒ el
diagnóstico mandaba al sitio equivocado y el arreglo (buscar un binario que
volver a subir) era inútil: el binario nuevo **funcionaba perfectamente**
(era el que estaba corriendo al final, PID 21505).

**Y el supervisor tampoco era el culpable**: tras `MAX_FAST_FAILS=3` hacía
`exit 0` y se rendía para siempre ⇒ nadie volvía a lanzarlo.

**Reglas que quedan (ya en el supervisor v15, desplegado y vivo)**:
1. El binario debe llegar **con `chmod 755`** y el supervisor lo **auto-repara**
   (`AVISO: … no era ejecutable (permisos); chmod 755 aplicado`).
2. Tras 3 fallos de arranque, si hay `.prev`, **auto-rollback** a `megadaemon-core.prev`.
3. El supervisor **nunca se rinde**: espera 5 min y reintenta.

**Cómo lanzar el supervisor (crítico)**: un supervisor arrancado desde un
`root_exec` **muere con la shell** que lo lanzó (daemon fuera de servicio y
"escribiendo" el estado pero sin proceso). Hay que lanzarlo **desligado**:

```sh
am broadcast -a com.termux.RUN_COMMAND \
  --es com.termux.RUN_COMMAND_PATH /data/adb/service.d/99-megadaemon.sh \
  --ez com.termux.RUN_COMMAND_BACKGROUND true
```

⇒ queda con **PPID 1** (`ps -A -o PID,PPID,USER,ARGS | grep 99-megadaemon`).
Ojo: `ps -A` **sin** `-o ARGS` **no muestra la línea de comandos** ⇒ un
`grep 99-megadaemon` sobre la salida por defecto no encuentra nada y parece
que el proceso no existe (me costó dos rondas de diagnóstico).

## 4. Verification (the 9 routes + the tunnel)

```sh
# en el móvil (python3 de Termux; NO hay curl ni toybox wget)
for u in http://127.0.0.1:3000/ http://[::1]:3000/ http://<IP_DEL_MOVIL>:3000/ \
         http://127.0.0.1:3030/ http://127.0.0.1:8090/ http://127.0.0.1:8080/ \
         http://127.0.0.1:80/ http://localhost/ http://127.0.0.1:9090/ ; do
  python3 -c "import urllib.request,sys; r=urllib.request.urlopen(sys.argv[1],timeout=8); print(sys.argv[1],r.status,len(r.read()))" "$u"
done
```
Todas deben dar **200** con la UI real (~89.680 B). Y:
```sh
grep -c rate_limited /sdcard/megadaemon.log      # 0 nuevos
grep -c "puerto alias" /sdcard/megadaemon.log     # 0 ⇒ ningún EADDRINUSE
grep -c "reintento"  /data/local/tmp/megadaemon/bridge.log  # congelado
ps -A -o pid,etime,args | grep -E "megadaemon-core|web_bridge|99-megadaemon"
```

Desde fuera (túnel):
```sh
curl -s -o /dev/null -w "%{http_code}\n" https://<tunel>/            # 200 (UI, exento del gate)
curl -s -o /dev/null -w "%{http_code}\n" https://<tunel>/health      # 200 (sonda)
curl -s -o /dev/null -w "%{http_code}\n" https://<tunel>/api/status  # 401 sin API key
```

**El HTML público NO debe llevar credenciales incrustadas** (si las lleva, el
túnel es un RCE root). Comprobación:
```sh
curl -s https://<tunel>/ | grep -c "$MEGADAEMON_COCKPIT_TOKEN"   # debe ser 0
```

---

## 5. Receta de compilación ARM64 (medida)

```sh
export NDK=/workspace/ndk/android-ndk-r26c/toolchains/llvm/prebuilt/linux-x86_64
export CARGO_HOME=/run/agent-runtime/md/cargo2           # registro LOCAL (fuera del NFS)
export CARGO_TARGET_DIR=/run/agent-runtime/md/target-arm # artefactos LOCALES (ext4)
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$NDK/bin/aarch64-linux-android26-clang
export CC_aarch64_linux_android=$NDK/bin/aarch64-linux-android26-clang
export AR_aarch64_linux_android=$NDK/bin/llvm-ar        # el NDK r26c NO trae aarch64-linux-android-ar
export CARGO_PROFILE_RELEASE_DEBUG=0
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
cargo build --release --target aarch64-linux-android -j 1
```

Por qué: `/workspace` está en **NFS v3 (nolock, hard)** → compilar ahí tarda
8+ min y falla con "database is locked" / "failed to open object file". Con
target y registro en disco local, el mismo build baja a minutos. Y la caja tiene
**3 GB de RAM**: release+LTO+codegen-units=1 muere por SIGKILL ⇒ `-j 1` +
`debug=0` + `codegen-units=16`.

Ver el binario antes de subirlo:
```sh
strings megadaemon-core | grep -E "puerto alias|loopback IPv6"   # si aparece, trae alias y dual-stack
sha256sum megadaemon-core
```

---

## 6. `/sdcard/megadaemon.url`

Lo escribe el `write_url` del supervisor con los puertos que funcionan:
`80/3000/3030/8090/8080` + HEALTH. Mientras el daemon NO sirva 80 y 8080, esa
lista es la correcta (el puente los cubre). Si el próximo binario los sirve
también, hay que ajustar la lista a los alias reales (3000/3030/8090) y borrar
el puente.

---

*Runbook del agente de coordinación y dispositivo. Medido, no supuesto: cada
punto tiene su comando de comprobación.*

> **Nota de privacidad (B-03/B-04, 2026-07-20)**: este repositorio es **público** ⇒ la IP del móvil, la URL del túnel y la ruta del cofre de la key **no se publican aquí** (sustituidos por `<IP_DEL_MOVIL>`, `TUNEL.trycloudflare.com` y `<STATE_DIR>`). Los valores reales están **fuera del repo**: `/workspace/md-secrets/instance.env` (0600) y, en el móvil, `<STATE_DIR>/megadaemon_api.key` y `<STATE_DIR>/tunnel.url` ⇒ **nunca pegues la key ni la URL viva en un commit**.
