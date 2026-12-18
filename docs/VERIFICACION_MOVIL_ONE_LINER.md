# Check the one-liner on the mobile (checklist for the boss)


> **What this is:** The verification of the one-liner on the phone: the checklist for the owner and what each check proves.
> **Who should read it:** whoever has to install, update, recover or reach the Galaxy S21 Ultra.
> **Measured vs claimed:** MEASURED: the figures it carries were measured when it was written (they were not re-measured afterwards). CLAIM: the items it marks as NOT VERIFIED or PENDIENTE are still open - read them as open, not as done.
> **Status:** CURRENT · **Language:** Spanish - **PENDING TRANSLATION** (the standing order of the owner, 2026-12-07, is 100 % American English; this document is still open)

> Los **7 bugs** del instalador se han arreglado y **verificado en local**
> con el banco de 134 escenarios (`docs/BANCO_INSTALADOR.md`).  Lo que **no**
> se puede verificar en local es el resultado en **el móvil real**: por eso
> esta lista.
>
> El móvil destapó además **4 bugs más** (`d0b7fd2`): todos estaban en el
> mismo fichero y **todos son de permisos** (leer como usuario normal lo que
> es de root).  Se comprueban en la **§3**.
>
> MEASURED 2026-11-28.  Todos los comandos son de **lectura**: no borran nada.
> Rutas medidas en `deploy/megadaemon-oneliner.sh`:
> `PREFIX=/data/adb/megadaemon`, `STATE=$PREFIX/state`,
> `DAEMON=$PREFIX/megadaemon-core`.
>
> **Ojo**: `/data/adb` es `0700` de root ⇒ **todos** los comandos que leen
> el estado (telemetría, `cmdline`, el token, el canal) hay que lanzarlos
> **como root**: `su -mm -c "…"` desde Termux, o directamente en un shell de
> root.  Leídos como usuario normal dan **falsos negativos** (que es
> exactamente lo que pasaba antes del fix).

## 1. Ejecutar

En el móvil (Termux, Magisk o el shell admin de Android):

```sh
sh -c 'curl -fsSL --retry 3 https://raw.githubusercontent.com/boolforge/megadaemon/main/deploy/megadaemon-oneliner.sh | sh'
```

> MEASURED (2026-11-28, móvil): la variante que **guardaba** el fichero
> (`-o /data/local/tmp/mdo.sh`) falla con `curl: (23) client returned ERROR on
> write` ⇒ **la descarga va bien, la ESCRITURA no**: `/data/local/tmp` es de
> otra app (o está lleno, o el fichero quedó de root).  Por eso la forma
> **oficial es la de la tubería**: no escribe nada.
>
> El script **no lee de `stdin`** (MEASURED: cero `read` en el fichero) ⇒
> `curl | sh` es seguro: `sh` no se come el resto del script.
>
> Si aun así quieres el fichero en disco, guárdalo en `$HOME` (siempre
> escribible por Termux):
>
> ```sh
> sh -c 'curl -fsSL --retry 3 https://raw.githubusercontent.com/boolforge/megadaemon/main/deploy/megadaemon-oneliner.sh -o "$HOME/mdo.sh" && sh "$HOME/mdo.sh"'
> ```
>
> Y para saber **por qué** falló la escritura (importa: un `/data/local/tmp`
> lleno explica más problemas del móvil):
>
> ```sh
> ls -l /data/local/tmp/mdo.sh; df -h /data/local/tmp | tail -1; du -sh /data/local/tmp 2>/dev/null
> ```

## 2. What has to come out (7 checks)

### 2.1 The installer **finishes without errors**

Lo último que imprime es el resumen del instalador.  Si se para con un
error, **eso es un fallo nuevo**: pásame la salida **entera**.

### 2.2 El daemon **vive** (bug de "daemon NO CORRE")

```sh
ps -A | grep megadaemon-core
```

⇒ tiene que haber **un** proceso.  Antes el instalador se quedaba sin
daemon (la función devolvía la palabra "cmdline" en vez del PID) ⇒ era
imposible matarlo y reiniciarlo.

### 2.3 La **autorreparación** existe (typo `autoreparar`)

```sh
ls -l /data/adb/megadaemon/
```

⇒ tiene que estar `/data/adb/megadaemon/megadaemon-core`, y el comando de
reparación **existe**:

```sh
/data/adb/megadaemon/megadaemon-core reparar --diagnostico 2>&1 | head -20
```

⇒ antes salía `sh: autoreparar: not found` (el mensaje tenía una `r` de
menos que la función).  Si sale `not found`, el typo sigue ahí.

### 2.4 El **informe JSON** es JSON (bug del `{,`)

```sh
/data/adb/megadaemon/megadaemon-core reparar --json 2>&1 | head -5
```

⇒ la primera línea tiene que **parsear** como JSON.  El bug anterior
scribía `{,` al principio y el informe entero era inservible.

### 2.5 **watchdog** does not relaunch a live daemon

```sh
ps -A | grep -c megadaemon-core
```

⇒ **1** proceso, no 2.  Antes el watchdog relanzaba el daemon aunque
estuviera vivo (duplicaba procesos y peleaban por el mismo puerto).

### 2.6 El **hash** cuadra (bug del `tr -d ' '`)

El instalador descarga el **bundle** `megadaemon-movil.tar.gz` y su
`.sha256`, y compara **sólo el primer token** del `.sha256` (el fichero del
CI lleva la ruta del job pegada).

**a) En la salida del instalador** no debe aparecer "NO cuadra" ni un error
de sha256.  (El bundle y su `.sha256` se descargan a un directorio temporal
que se **borra al terminar**, así que no se pueden comprobar a mano después:
por eso el veredicto es el de la salida.)

**b) El hash nativo del daemon** (el mismo camino que usa el instalador en
un móvil sin `sha256sum`):

```sh
/data/adb/megadaemon/megadaemon-core hash /data/adb/megadaemon/megadaemon-core
```

⇒ tiene que imprimir `<hash>  <ruta>`: un hash de 64 caracteres hexadecimales
seguido de la ruta.  El bug anterior (`tr -d ' '` pegaba el hash con la
ruta) hacía que **esta** comparación **nunca** cuadrara y que el instalador
muriera siempre con "el sha256 NO cuadra".

> En un móvil **sin** `sha256sum` (el shell de Android no lo trae) el
> instalador **no debe morir**: verifica más tarde, con el daemon ya
> extraído (`megadaemon-core hash <fichero>`), y si tampoco cuadra,
> **aborta**.  Si tu móvil no tiene `sha256sum`, dime sólo si el instalador
> **termina**.

### 2.7 The **tunnel** rises and its **URL** is on the site

```sh
ls -l /data/adb/megadaemon/state/tunnel.url /data/adb/megadaemon/state/tunnel.log
cat /data/adb/megadaemon/state/tunnel.url
tail -5 /data/adb/megadaemon/state/tunnel.log
```

⇒ `tunnel.url` tiene que existir y `tunnel.log` **no** puede estar vacío.
Antes los dos se escribían fuera del estado persistente ⇒ se perdían al
reiniciar.

## 3. Los 4 bugs que destapó el móvil (`d0b7fd2`)

> MEASURED 2026-11-27 en el SM-G998B.  Los cuatro eran **lecturas hechas como
> usuario normal** de cosas que son de **root** (`/data/adb` es `0700`), así
> que el síntoma era siempre "no hay daemon" / "no hay token" **con el daemon
> vivo**.  Se comprueban mirando **la salida del instalador** y con cuatro
> comandos de lectura **como root**.

### 3.1 La telemetría se publica (bug de `[ ! -x "$DAEMON" ]`)

El instalador, en el paso `=== 7/8 telemetría a Google Drive ===`, **no**
puede decir:

```
  no hay daemon: no hay nada que publicar
```

⇒ si lo dice, el `test -x` se sigue haciendo **como usuario normal**.

Y **debajo** tienen que aparecer las líneas de la telemetría real (van
sangradas con 4 espacios, son la salida de `megadaemon-core telemetria
publicar`):

```
  publicando telemetría, conexión, informe y diagnóstico en Drive…
```

Comprobación independiente (como root):

```sh
su -mm -c "test -x /data/adb/megadaemon/megadaemon-core && echo EJECUTABLE_OK"
```

⇒ `EJECUTABLE_OK`.  Como usuario normal esto **falla** (y por eso el bug
no se veía en local).

### 3.2 El diagnóstico enseña la línea de comandos (bug de `/proc/<pid>/cmdline`)

En el bloque de diagnóstico tiene que salir la **línea de comandos**, no
sólo el PID:

```
  proceso: PID 25007 (/data/adb/megadaemon/megadaemon-core cockpit …)
```

⇒ si sale `proceso: PID 25007 ()` **vacío**, el `cmdline` se sigue leyendo
como usuario normal (`cannot open /proc/25007/cmdline`).

Comprobación independiente (como root):

```sh
su -mm -c "tr '\0' ' ' < /proc/\$(ls /proc | grep -E '^[0-9]+\$' | head -1)/cmdline"
```

o, mejor, sobre el PID real que reporte el diagnóstico:

```sh
su -mm -c "cat /proc/<PID>/cmdline | tr '\0' ' '"
```

⇒ tiene que devolver la ruta del daemon.

### 3.3 The channel is published in the repo (bug of the 4 token routes)

El bucle de publicación buscaba el token del canal en **4** rutas y la
función `token_github_ruta` en **5** ⇒ con el token en
`$HOME/.mavis/github.token` el diagnóstico decía "hay token" pero el canal
**no** iba al repo.

En la salida del instalador tiene que aparecer:

```
  canal publicado en el repo (state/channel.json)
```

Comprobación independiente (como root):

```sh
su -mm -c "cat /data/adb/megadaemon/state/channel.json"
```

⇒ **tiene que existir y no estar vacío**.  Y la 5ª ruta (la que faltaba),
si es donde está tu token:

```sh
su -mm -c "ls -l \$HOME/.mavis/github.token"
```

### 3.4 No quedan daemons duplicados (bug de `pgrep -f`)

`pgrep` **no existe** en toybox (el shell de Android) ⇒ la limpieza
**no mataba nada** y el móvil se quedó con **6 daemons, 6 cloudflared y 5
watchdogs** (load 58 ⇒ el túnel no podía arrancar).

Comprobación (como root) — la misma lista de PIDs que usa ahora el
instalador:

```sh
su -mm -c "grep -lsa 'megadaemon-core cockpit' /proc/[0-9]*/cmdline 2>/dev/null" | sed 's#^.*/##; s#/cmdline$##'
```

⇒ tiene que devolver **un solo PID**, y ese PID **no** puede ser un
envoltorio `sh -c` (el `cmdline` de un envoltorio contiene `sh -c`; si
fuera un envoltorio, el instalador habría matado el daemon bueno).

Los tres recuentos tienen que ser **1**:

```sh
su -mm -c "grep -lsa 'megadaemon-core cockpit' /proc/[0-9]*/cmdline 2>/dev/null" | wc -l
su -mm -c "grep -lsa cloudflared /proc/[0-9]*/cmdline 2>/dev/null" | wc -l
su -mm -c "grep -lsa tunnel-watchdog /proc/[0-9]*/cmdline 2>/dev/null" | wc -l
cat /proc/loadavg
```

⇒ `1`, `1`, `1` y una **load baja** (antes: 58).

> Si al ejecutar el instalador **no** se limpió, es que el móvil ya venía
> con duplicados de antes del fix: se pueden matar a mano con los PIDs de
> la primera lista (`kill -9 <PID>`), pero **con cuidado** de no matar el
> envoltorio `sh -c` del daemon bueno.

### 3.5 No queda un **supervisor duplicado** en `service.d` (2026-11-28)

MEASURED (2026-11-28, telemetria del movil): el tunel `mcp-legacy`
(`127.0.0.1:8765`) se relanzaba **en bucle** (12 reinicios/15 min, load 20,
1 GB de datos, 26 reinicios/dia) y **nadie escuchaba en el 8765**.

La causa raiz esta en el movil: `/data/adb/service.d/99-megadaemon.sh.bak-50k`
era una **copia VIEJA** del supervisor, y **Magisk ejecuta todo lo ejecutable
de `service.d/`** => era un **segundo supervisor** (sin el gate
`mcp_legacy_enabled` y con `pgrep -f`, que en toybox no es fiable) =>
relanzaba el cloudflared del 8765 cada vuelta, mientras el supervisor
canonico lo mataba cada vez (los dos se peleaban: 70 s / 133 s alternados).

Comprobaciones (como root; `busybox` no tiene `pgrep`):

```sh
# 1) Los ficheros de service.d: SOLO el canonico (99-megadaemon.sh).
su -mm -c "ls -l /data/adb/service.d/ | grep -i megadaemon"

# 2) Los procesos: SOLO el supervisor canonico (ningun .bak).
su -mm -c "for p in /proc/[0-9]*; do c=\$(tr '\\0' ' ' < \$p/cmdline 2>/dev/null); case \"\$c\" in *99-megadaemon.sh*) echo \"\${p##*/} \$c\";; esac; done"

# 3) El 8765 NO tiene que tener listener (8765 = 0x2235): salida vacia.
su -mm -c "grep -i ':2235 ' /proc/net/tcp /proc/net/tcp6"

# 4) El log del supervisor no debe anunciar el tunel legacy (0 apariciones).
su -mm -c "grep -c 'mcp-legacy caido' /sdcard/megadaemon.log"

# 5) La carga (antes: load 20) y el consumo de datos.
cat /proc/loadavg
```

=> (1) solo `99-megadaemon.sh`; (2) un solo PID y su cmdline **no** puede
contener `.bak`; (3) **vacio**; (4) `0`; (5) load baja.

Si (1) enseña un `.bak*`, se borra a mano (el instalador ya lo hace desde el
2026-11-28, pero si el fichero quedo de una instalacion anterior hay que
quitarlo):

```sh
su -mm -c "rm -f /data/adb/service.d/99-megadaemon.sh.bak*"
```

Y para el proceso viejo (borrar el fichero no mata el proceso ya arrancado):

```sh
su -mm -c "for p in /proc/[0-9]*; do c=\$(tr '\\0' ' ' < \$p/cmdline 2>/dev/null); case \"\$c\" in *99-megadaemon.sh.bak*) kill -9 \${p##*/};; esac; done"
```

## 4. Si algo falla

Pásame:

1. La salida **completa** del instalador (no un trozo).
2. El resultado de los comandos de la §2 que falló.

Con eso se acota: el banco tiene 134 escenarios y cada bug tiene su
escenario, así que se reproduce en local sin tocar el móvil.

## 5. Antigravity: el hooking y el modelo (2026-11-28)

Estas 5 comprobaciones son **nuevas**: cubren los fallos que el jefe
mandó en capturas el 2026-11-27 (`ERR_LLM_UNREACHABLE:127.0.0.1:8080`,
hooking inutilizable, proveedores en pausa sin explicación).  El detalle
de cada una está en `docs/ANTIGRAVITY_HOOKING.md`.

El shell de Android **no tiene `curl`/`wget`/`pgrep`/`sha256sum`**: las
comprobaciones van por el MCP del móvil, por la Web UI o por `busybox`.

### 5.1 The daemon serves 8080 (the port used by the app)

Por el MCP: tool `antigravity_endpoint`, acción `estado` ⇒
`puertos_con_listener` tiene que incluir **8080** y **9090**.

O en el shell como root:

```sh
busybox netstat -ltn | grep -E ':(8080|9090)[[:space:]]'
```

⇒ los dos en `LISTEN`.  Si el 8080 no sale, el móvil corre un binario
**viejo**: re-ejecuta el one-liner (§1) y comprueba `build.desfasado`.

### 5.2 Hooking is active **and** on a port with a listener

Por el MCP: `antigravity_endpoint` acción `estado` ⇒

* `parcheado`: **true**,
* `url_en_disco`: la URL con el puerto que tiene listener.

Si `parcheado` es false, aplícalo: desde la **Web UI** (tarjeta "Hooking
del endpoint" → botón **Aplicar**, puerto 8080 o 9090) o por el MCP con
`accion: aplicar`, `puerto`, `confirm: true`.

El daemon **rechaza** parchear a un puerto sin listener (`puerto_usable`):
si lo intentas, dice `puerto_muerto` y **no toca el binario**.

### 5.3 La app ya no da `ERR_LLM_UNREACHABLE`

Haz una pregunta en la app de Antigravity.  Si sale
`ERR_LLM_UNREACHABLE: LLM_UNREACHABLE:127.0.0.1:8080: Connection refused`,
el LS sigue apuntando a un puerto sin listener ⇒ vuelve a 5.2 (el estado
dice si hay listener) y comprueba 5.1.

### 5.4 The paused quota says WHY and UNTIL WHEN

La línea de estado del cockpit (nivel **cuota**) ahora trae el motivo de
cada proveedor:

```
5 proveedor(es) en pausa por cuota: minimax-m3 (Token Plan usage limit
reached (HTTP 429); vuelve en 14 min), pollinations-free (…)
```

En JSON, `cuota.por_proveedor[]` trae `proveedor`, `detalle` y
`vuelve_en_s`.

### 5.5 The trace tells what happened with the prompt and the tools

En la traza del gateway (Web UI → logs, o el log del daemon):

* `tools recortadas: N fuera (presupuesto …)` ⇒ el LS mandó más
  `functionDeclarations` de las que caben en el límite del proveedor
  (esto ya no da HTTP 413).
* `gemini nativo: …` ⇒ el proveedor es `google-ai-studio` y la
  conversación se ha reconstruido con la estructura que exige Gemini.

## 6. What the bank already guarantees (no need to repeat on your mobile)
Los 134 escenarios pasan en local:

```sh
MD_LAB_BASE=/tmp/md-lab-v MD_PAR=6 bash tools/test-oneliner.sh
```

⇒ 134/134.  El banco comprueba, entre otras cosas: detección de entorno,
escalado a root, descarga, instalación atómica con rollback, idempotencia,
el stack (3 capas), el túnel, el informe, el doctor, la autoreparación y la
seguridad (permisos 0700, sin secretos en la salida).

Lo que el banco **no** puede comprobar es lo que depende del **dispositivo**:
root real de Samsung, el túnel de Cloudflare con la red del móvil y el
arranque tras un reinicio.

## 7. What's new in this section (2026-11-28): the bus, the real MCP and the scheme

Tres cosas que se pueden mirar **en el móvil** y que antes no se veían.

### 7.1 The bus already knows the daemon's own capabilities

Por el MCP: tool `service_bus` (o `/api/service_bus` del cockpit) ⇒ tiene
que haber **una** entrada con `id` = `capacidades` y de tipo `local_tool`, y
sus `capabilities` tienen que ser las familias: `cola`, `contexto`,
`modelos`, `revert`, `subagente`.

Antes (MEASURED) el bus sólo conocía los modelos, los peers y el cliente MCP ⇒
las capacidades propias no aparecían por ninguna parte.

### 7.2 Los servidores MCP **reales** salen del `mcp_config.json`

Por el MCP: tool `mcp_control`, acción `listar` ⇒ la respuesta tiene que
traer los servidores declarados en
`/data/user/0/com.agy/files/.gemini/config/mcp_config.json` (el que usa
Antigravity), con su `url` o su `command`, y `enabled` a `true` salvo que
estén apagados.

* Si la respuesta dice que **no se pudo leer**, el fichero no está o el
  daemon no tiene permiso: es información, no un fallo del producto.
* La tool está en el **catálogo** MCP (`tools/list` ⇒ `mcp_control`).

### 7.3 The instance base carries the **measured schema**

La instancia tiene **una** base SQLite: `<state_dir>/board.sqlite`.  En ella
conviven las tablas del tablón y las **10 tablas medidas** de las sesiones
(`sessions`, `messages`, `message_nodes`, `subagent_heads`,
`tool_call_state`, `prompt_history`, `rendered_commits`, `live_row_times`,
`session_window_tools`, `app_state`).

Como el shell de Android no trae `sqlite3`, míralo por el daemon: crea una
sesión ACP (tool `acp_sesion`, acción `nueva`) y luego comprueba que el
fichero ha crecido:

```sh
ls -l /data/adb/megadaemon/state/board.sqlite
```

Si el fichero **no** existe tras arrancar el daemon, el binario del móvil es
**viejo**: re-ejecuta el one-liner (§1) y mira `build.desfasado`.

## 8. What the one-liner **checks alone** (2026-11-28)

Desde este tramo el instalador **no dice "terminado" sin comprobar**: al
final (paso 8/8) hace **8 comprobaciones** sobre lo que se puede mirar en el
móvil, las deja en el informe JSON (`instalacion.json`, campo `pasos`) y las
resume en la salida:

| # | Qué comprueba | Cómo lo ve el jefe |
|---|---------------|--------------------|
| 1 | `service.d` tiene **sólo** los 4 canónicos | `service.d: solo los canonicos` |
| 2 | hay **un** supervisor vivo | `supervisores: 1 (el canonico)` |
| 3 | el **8765** (legacy) NO tiene listener | `8765 (tunel legacy): sin listener (correcto)` |
| 4 | el **8080** (app) y el **9090** (daemon) sí | `puertos: 8080 y 9090 con listener` |
| 5 | el túnel legacy está **apagado** (URL vacía) | `tunel legacy (8765): apagado (sin URL)` |
| 6 | el túnel web ha publicado **URL** | `tunel web: URL viva` |
| 7 | existe la **base** de la instancia | `base de la instancia: .../board.sqlite` |
| 8 | el **stack** está en línea con el binario | `el stack esta en linea con el binario` |

La última línea de esa sección dice:

```sh
  verificaciones: 7/8
```

* `7/8` ⇒ una comprobación falló: el veredicto pasa a **`ok_con_avisos`** y
  el informe lo dice (`"resultado": "ok_con_avisos"`).
* `(N sin datos: el daemon no las informa)` ⇒ el daemon **no da** esa clave
  (binario viejo): **no es un fallo**, es información.

Además, el instalador ahora:

* **borra las copias** de `service.d` (`99-megadaemon.sh.bak-50k`): Magisk
  ejecuta todo lo ejecutable de ahí ⇒ la copia era un supervisor más;
* **mata el supervisor NO canónico** comparando el argv **elemento a
  elemento** (la copia tiene la ruta canónica como *prefijo*, así que un
  `case` sobre el texto unido la daba por buena ⇒ se quedaba el malo);
* **deja UN daemon** (antes `pgrep -f`/`pkill -f` no existen en toybox ⇒ la
  limpieza no mataba nada).

> MEASURED (2026-11-28, banco): `kill` es un **builtin** de `sh`/dash ⇒ tapa al
> binario; por eso el instalador mata con `env kill` (al binario de verdad).
> Y el `sed` que extrae el PID de `/proc/<pid>/cmdline` va en este orden:
> primero `s#/cmdline$##` y **después** `s#.*/##` (al revés, el voraz se
> comía el PID y devolvía `cmdline` ⇒ `kill -9 cmdline` no mataba nada).

## 9. What the mobile phone uncovered (2026-11-28, afternoon)

El jefe ejecutó el one-liner en el móvil (Samsung + Magisk, build `4a51e82`)
**dos veces**. Lo que salió:

### Lo que quedó PROBADO (bien)
* La limpieza de duplicados **mata de verdad** (2 daemons, 4 supervisores,
  3 keepers, 3 watchdogs, 2 cloudflared) ⇒ confirma que los bugs del `sed`
  voraz y del `kill` builtin estaban también en el móvil.
* `verificaciones: 7/8` · `service.d: solo los canonicos` · `8765 sin
  listener` · `8080 y 9090 con listener` · **`board.sqlite` presente** ·
  `stack en linea` · `/health` 200 con el build correcto.

### The 4 remaining errors (and their cause)
1. **`tunnel.url = https://api.trycloudflare.com`** (la URL de la API, NO un
   túnel) ⇒ la sonda falla ⇒ veredicto `ko` **con el túnel VIVO**. Causa: el
   regex `https://[a-z0-9-]+\.trycloudflare\.com` **también casa `api.`**.
   Arreglado en: `magisk_module.rs`, el one-liner, el supervisor empaquetado,
   `phone-recover.sh` y `phone_finalize.sh`.
2. **La telemetría se publicaba sin root** ⇒ `Permission denied`
   (`/data/adb` es `0700` root). Arreglado: las tres llamadas van por `r`.
3. **El estado converge al MISMO equilibrio** (supervisor=4 watchdog=4
   cloudflared=5 daemons=6, `load1=58`) en las dos ejecuciones, con PIDs
   distintos ⇒ es un **relanzamiento mutuo**, no un residuo. Causa:
   `97-megadaemon-keeper.sh:49` (`[ -r "$_pp/cmdline" ] || continue`): si el
   cmdline no es legible, el proceso cuenta como **muerto** ⇒ el keeper
   relanza al supervisor detrás del vivo. Arreglo en curso: ficheros de PID
   + `kill -0` (no depender de leer cmdlines).
4. **El daemon contaba 0 supervisores y el shell 4** ⇒ los dos contadores
   identificaban por subcadena y **se contaban a sí mismos**. Arreglado con
   `EstadoSupervisores` (`total`, `hay_canonico`, `fiable`) y comparación
   del argv **elemento a elemento**.

### The restorer (without reboot)
```sh
curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/restaurar-movil.sh -o $HOME/restaurar.sh
su -mm -c "sh $HOME/restaurar.sh"
```
Instala/actualiza → **para todo** el stack (keeper primero: es el que
relanza) → limpia (copias `.bak*` y URLs) → **arranca uno de cada** →
verifica. Ojo: como root el PATH no tiene `curl` (lo tiene Termux) ⇒ el
script lo busca en `/data/data/com.termux/files/usr/bin`.

> **VUELVE A DESCARGARLO** (2026-11-28, tarde): la versión que había
> publicada era **ciega** (ver §11): no veía ni un supervisor ⇒ no paraba
> los duplicados y no dejaba uno de cada.

## 10. One pass: the verifier INSIDE the mobile

Hay **dos** verificadores y no se confunden:

| Script | Dónde corre | Para qué |
|---|---|---|
| `crates/herramientas/target/release/md-verificar-movil` | **desde el PC**, contra la URL del túnel | ¿volvió el móvil tras el reinicio? ¿qué build trae? |
| `tools/verificar-movil-dentro.sh` | **dentro del móvil**, como root | ¿está el móvil sano AHORA? (duplicados, puertos, túnel, esquema, build) |

El de dentro se descarga y ejecuta así:

```sh
curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/verificar-movil-dentro.sh -o $HOME/verificar.sh
su -mm -c "sh $HOME/verificar.sh"
```

Imprime **20 comprobaciones** (19 si el `board.sqlite` no existe: entonces
sólo se puede comprobar que falta) con `[PASA]` / `[FALLA]` / `[SIN DATOS]` y un
veredicto con contadores. Es **de sólo lectura**: no mata, no reinicia, no
descarga. Para arreglar lo que falle, `tools/restaurar-movil.sh`.

Qué mira (todo lo que estaba repartido por las §2, §3.5, §5 y §7):

* `service.d`: sólo los canónicos (sin copias `.bak*`).
* **Un** proceso de cada rol: supervisor, keeper, watchdog, cloudflared y
  daemon. Y que el supervisor vivo sea **el canónico** (elemento a elemento:
  la copia `.bak-50k` tiene la ruta canónica como prefijo y colaría).
* Puertos: `8765` **sin** listener (el túnel legacy sobra), `8080` y `9090`
  **con** listener (la app y la Web UI).
* `tunnel.url`: host `*.trycloudflare.com` que **no** sea `api.` ni
  `developers.` (el bug del §9.1).
* El log del supervisor: **0** apariciones de `mcp-legacy caido`.
* `board.sqlite`: existe y tiene las **10 tablas medidas** (§7.3).
* El binario en servicio: existe, es ejecutable y el daemon dice **0 builds
  desfasados** (§7.1).
* `/api/health` → 200, carga (`load1`) y memoria disponible.

MEASURED (2026-11-28): el shell de Android **no** trae `curl`, `wget`, `pgrep`
ni `sqlite3`; este script no usa ninguno de los cuatro (los puertos se leen
de `/proc/net/tcp` con `awk`, los procesos de `/proc/<pid>/cmdline` y las
tablas del binario SQLite con `grep`).

## 11. What the BANK revealed on 2026-11-28 (afternoon): the restaurateur was blind

El restaurador se publicó sin que nadie lo ejecutara en el móvil. Al meterlo
en el banco (series E: `tools/test-oneliner-casos-e.sh`) se vio que **no
detectaba NINGÚN proceso**, y **sin decir error**.

**Causa** (`tools/restaurar-movil.sh`, `argv_acaba_en`):

```sh
argv_de "$1" | grep -q "$2\$"      # el patrón resultante es 99-megadaemon\.sh$$
```

`"$2\$"` = el sufijo del rol **más un `$` de más** ⇒ el patrón lleva **DOS
anclas de fin**. GNU grep trata el `$` interior como un **literal** ⇒ no
casa con NADA y **no se queja** (MEASURED: `printf 'sh\n' | grep -q 'sh$$'` →
`rc=1`, sin error).

**Consecuencia**: el restaurador paraba **0** procesos, no dejaba uno de
cada y la verificación final reportaba `vivos (...): 0` para **todos** los
roles: habría parecido un restaurador que funciona y no toca nada.

**Arreglo**: ERE con **un** solo ancla (`grep -qE "$2"`), que casa con el
canónico y **no** con la copia `.bak-50k`. El banco lo blinda:

* `caso_e_01` ⇒ cada rol se detecta por su argv y la copia `.bak-50k` no se
  confunde con el canónico;
* `caso_e_02` ⇒ el "pastel" del móvil (4 supervisores, 3 watchdogs, 3
  cloudflared, 3 daemons, 3 keepers) se cuenta **completo**.

MEASURED (banco): con el bug reintroducido **12 aserciones fallan**; con el
arreglo **0**. El restaurador carga en *modo biblioteca* (`MD_LIB_ONLY=1` ⇒
sólo define funciones, no ejecuta las fases) contra un `/proc` falso
(`MD_PROC`), así que se puede probar sin root y sin matar nada.


## 12. The 3rd pass: install REALLY (2026-11-28, night)

### 12.0 What was fixed before this pass

En la 2ª pasada la instalación **no ocurrió**, y el restaurador **no lo dijo**.
La causa era doble y las dos están arregladas:

| Qué | Por qué rompía | Arreglo | Dónde |
|---|---|---|---|
| `r()` fusionaba stderr con stdout | el ruido del shell (`fc: history functions not available`) quedaba como última línea ⇒ `tail -1` leía *"history"* ⇒ `df` daba **0 MB falsos** | `r()` ya no fusiona; `df` se parsea **por la línea** (último campo = punto de montaje) | `b7d7595`, `36fb112` |
| el one-liner se pasaba por **tubería** a `sh -s` | si la descarga fallaba, `sh -s` recibía la entrada **vacía** y salía con **rc=0 sin hacer nada** ⇒ el móvil se quedaba con el binario viejo, **en silencio** | se descarga a un **fichero**, se comprueba (tamaño + que sea el one-liner) y se mira su **rc** | este tramo |

Lo segundo lo blinda `caso_e_06` del banco (9 aserciones): descarga rota ⇒
error visible; descarga que no es el one-liner ⇒ error visible; descarga
buena ⇒ el one-liner se ejecuta y se ve su salida.

### 12.1 Commands (from Termux, on mobile)

```sh
curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/restaurar-movil.sh -o $HOME/restaurar.sh
su -mm -c "sh $HOME/restaurar.sh" 2>&1 | tee $HOME/md-restaurar.txt
curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/verificar-movil-dentro.sh -o $HOME/verificar.sh
su -mm -c "sh $HOME/verificar.sh" 2>&1 | tee $HOME/md-verificar.txt
```

MEASURED (2026-11-28): los 4 scripts de `raw` son **byte a byte idénticos** a
los de `main` (SHA-256), así que lo que se descarga es lo que hay aquí.

El `tee` deja el log en `$HOME` (Termux) para poder pegarlo: el `tee` va
FUERA del `su`, así que captura también el stderr del proceso root.

### 12.2 What to see at the restorer output

1. `=== 0/5 espacio` con **~26.000 MB libres** (MEASURED: había 26.522 MB) y
   **sin podar** (nada de `dex/`, `sync_snap/`, `.prev`).
2. `=== 1/5` → **instalando de verdad**: `one-liner descargado (… bytes)`,
   la salida del one-liner (release, sha256, extracción del bundle) y
   **`instalacion OK (rc=0)`**.  Si sale `FALLO al descargar el one-liner` o
   `la instalacion HA FALLADO (rc=N)`, **eso es el bug a arreglar**: ya no
   pasa desapercibido.
3. `vivos (…): 1` en los **5** roles (supervisor, keeper, watchdog,
   cloudflared, daemon).
4. La **URL del túnel** buena (no `api.trycloudflare.com`) y el binario con
   el tamaño de la release (**36.571.384 B**).

### 12.3 What to see in the verifier output

* la línea final `=== VEREDICTO: N PASA / M FALLA / K SIN DATOS (de T) ===`
  ⇒ se busca **0 FALLA** (o sólo el de carga, si el móvil sigue saturado);
* el bloque `procesos del stack` con **PID** y **% de CPU real** (media
  calculada con `utime+stime` sobre el tiempo de vida, no el `top` de un
  solo instante);
* el desglose de `$STATE` (los 8 mayores): dice **de quién** son los 434 MB
  que ocupaba el `state_dir`.

## 13. El script ÚNICO y el comando one-liner (2026-11-29)

### 13.0 What the 3rd pass uncovered

El jefe ejecutó los scripts de **`407f494`** (los de **antes** de los
arreglos) ⇒ dos síntomas que ya no existen en `main`:

| Síntoma | Causa en `407f494` | Arreglo (ya en `main`) |
|---|---|---|
| `AVISO: quedan 0 MB libres` ⇒ `ERROR: no hay sitio para instalar` | el one-liner fusionaba stderr con stdout (`r()`) y leía `df` con `tail -1` ⇒ leía la línea de ruido | `r()` no fusiona + `df` por la **línea** (`b7d7595`, `36fb112`, `8f529ef`) |
| `supervisor: pid=32365853985 MUERTO` | el PID se leía con **todos** los dígitos del fichero ⇒ `32365` + `853985` | el PID es el **primer campo** (`8f529ef`) |

Lo que **sí** funcionó en esa pasada (y hay que mantenerlo): el restaurador
paró **1 de cada rol**, dejó **1 de cada rol** vivo, la URL del túnel fue
buena (`den-conclusions-realm-configuration.trycloudflare.com`) y el binario
en servicio medía 36.571.384 B.

El único `[FALLA]` del verificador era **la carga** (`load1 = 23.38`), y era
una **atribución falsa**: el mayor consumidor era `com.sec.android.app.myfiles`
(Samsung) al 133 %, y nuestro daemon marcaba "106 %" en `top` (artefacto de
un **solo instante**; el % real medido con `utime+stime` era ~13 %).
**MEASURED (2026-11-29)**: ahora la carga se **atribuye**: si nuestro stack va
tranquilo, la carga es de otro y **no** es FALLA del stack.

### 13.1 `tools/megadaemon-movil.sh`: UN script para TODO

Espacio → instalar → parar → limpiar → arrancar → verificar, con **un
veredicto** y **código de salida** (0 = todo PASA · 1 = hay FALLAs · 2 = no
se pudo instalar).

```sh
# EL COMANDO ÚNICO (desde Termux):
curl -fsSL https://raw.githubusercontent.com/boolforge/megadaemon/main/tools/megadaemon-movil.sh -o $HOME/md.sh && [ -s $HOME/md.sh ] && su -mm -c "sh $HOME/md.sh"
```

El `[ -s ... ]` es importante: si la descarga falla, `curl -f` no deja un
fichero vacío que `sh` ejecutaría sin hacer nada (el agujero negro del
"falla en silencio").

Variantes:

```sh
# sólo verificar (SÓLO LECTURA: no para ni arranca nada)
su -mm -c "sh $HOME/md.sh --solo=verificar"

# restaurar sin tocar la release
su -mm -c "sh $HOME/md.sh --solo=restaurar"
```

**El script único no es una copia a mano**: se **ensambla** con las piezas ya
probadas de `tools/restaurar-movil.sh` y `tools/verificar-movil-dentro.sh`
(`tools/generar-movil.py`), y el banco (`caso_g_09`) comprueba que el fichero
del repo está **al día** ⇒ no puede quedar viejo por accidente.

### 13.2 What the bank shields from the single script

| Caso | Qué blinda |
|---|---|
| `caso_g_01` | los roles se detectan por el argv; los envoltorios NO son el rol |
| `caso_g_02` | el PID se lee del **primer** campo del fichero de PID |
| `caso_g_03` | **regresión**: con ruido de shell al final del `df`, dice 78 MB y **no** "0 MB libres" |
| `caso_g_04` | `--solo=verificar` no para ni arranca nada |
| `caso_g_05` | el veredicto cuadra (PASA+FALLA+SIN DATOS = TOTAL) y el código de salida es 1 si hay FALLAs |
| `caso_g_06` | carga alta con el stack tranquilo ⇒ **no** es FALLA del stack |
| `caso_g_07` | carga alta **con** el stack cargando ⇒ sí es FALLA (no se oculta) |
| `caso_g_08` | la instalación **no puede fallar en silencio** (descarga a fichero + rc) |
| `caso_g_09` | el script único está al día con sus fuentes |

## 14. The 4th round: why the one-liner said "0 MB" with 32 GB actually

El jefe ejecutó el **script único** (`tools/megadaemon-movil.sh`, `9bfc0be`) y
todo el mechanisms funcionó: descargó el one-liner (87.492 B), lo validó, lo
ejecutó y **volvió a decir la verdad** cuando la instalación falló
(`la instalacion HA FALLADO (rc=1)`) — el "falla en silencio" de `af200df`
quedó atrás. Pero la instalación **sigue sin ocurrir**, y el culpable es otro:

```
[21:00:50] one-liner descargado (87492 bytes); instalando...
[21:00:53] AVISO: quedan 0 MB libres en /data/adb/megadaemon: ...
[21:00:54] ERROR: no hay sitio para instalar (hacen falta 50 MB)
```

Y el **restaurador, en la misma línea de tiempo, medía 32.681 MB**. Dos
medidas del mismo disco, en el mismo segundo, con resultados opuestos.

### 14.1 La causa (MEASURED 2026-11-29)

El shell de Android (mksh) escribe **`fc: history functions not available`**
en **stderr** al salir de cada subshell. En el log del jefe aparece con el
nombre del script y el número de línea:

```
/data/adb/megadaemon/state/.oneliner.8043[1984]: fc: history functions not available
```

El one-liner medía el disco así (`espacio_libre_mb`):

```sh
_out=$(r "df -k '$PREFIX' 2>/dev/null")
e_kb=$(printf '%s\n' "$_out" | awk ... 'NR > 1 && NF >= 4 {print $4}' | tail -1)
```

`tail -1` cogía **la última línea**, y la última línea podía ser el **ruido**
(o nada, si el `df` no devolvía nada). De ahí el **"0 MB" con 32 GB de
verdad**, y de ahí el `die` que abortaba la instalación.

### 14.2 The three arrangements (this round)

1. **La medida ya no usa "la última línea"**: se toma la **primera línea de
   DATOS** de `df` (6 campos, el 5º con `%` y el 6º una ruta) ⇒ el ruido no
   puede pasar por ella, va antes o después. Aplicado al one-liner, al
   restaurador y al verificador.
2. **"No se pudo medir" ≠ "0 MB"**: `espacio_libre_mb` devuelve **vacío** si no
   puede leer el `df`, y 0 sólo si el disco está **de verdad** lleno. El
   diagnóstico lo dice (`? MB`) y el JSON sigue siendo válido.
3. **Una medida no fiable NO bloquea la instalación**: si no se puede medir,
   el instalador **avisa y sigue**; que sea el `tar` (que dice la verdad) el
   que avise si el disco está lleno. Antes, una medida falsa impedía
   instalar y el móvil se quedaba con el binario viejo **sin avisar**.

### 14.3 What the bank protects (MEASURED 2026-11-29)

| Caso | Qué blinda | Con el código viejo |
|---|---|---|
| `caso_b_38` | el `df` con ruido **no** produce "no hay sitio" | **falla** (2 aserciones) |
| `caso_b_39` | si no se puede medir, **se instala igual** | **falla** (2 aserciones) |
| `caso_g_03` | el verificador lee la línea de datos con el ruido delante y detrás | **falla** |

Los tres se comprobaron **reintroduciendo el bug**: con el código viejo
fallan exactamente con el síntoma del jefe ("no hay sitio para instalar").

## 15. La 5ª vuelta: el eslabón roto era el hijo `sh -c` (2026-11-30)

Con el script único, la 5ª vuelta pasó de "no hay sitio" a "no se pudo
extraer":

```
[06:25:11] AVISO:   (no se pudo MEDIR el espacio de /data/adb/megadaemon; df dio: )
[06:25:12] bundle: 13643912 B
[06:25:13] sha256: VERIFICADO por valor
[06:25:15] ERROR: no se pudo extraer el bundle (tar) => no instalo nada
```

Tres datos que lo dicen todo:

| Qué | Resultado | Qué dice |
|---|---|---|
| `df` (vía `sh -c`) | **vacío** | el hijo `sh -c` no ejecutó el `df` |
| `sha256sum` (**directo**) | **verificado** | las llamadas directas del script sí funcionan |
| `cp` del respaldo (vía `sh -c`) | **no hice nada** (no salió su línea) | otra orden vía `sh -c` |

⇒ **El eslabón roto era el hijo `sh -c`**, no el disco, no la red y no el
bundle (el sha256 cuadró). En el móvil, `r()` → `sh -c "…"` no ejecutaba la
orden; las llamadas **directas** del propio script (curl, sha256sum,
mktemp, wc) sí.

**Arreglo**: si ya somos root, `r()` ejecuta la orden **en este shell**
(`eval`), sin hijo de por medio; si no, sigue usando `su`.

### 15.1 What the bank protects

| Caso | Qué blinda | Con el código viejo |
|---|---|---|
| `caso_b_40` | el instalador funciona aunque `sh -c` esté roto (el banco mete un `sh` simulado que falla en `-c`) | **falla** con el síntoma EXACTO del móvil: "no se pudo extraer el bundle" |

Con el `r()` viejo, `caso_b_40` falla con las 2 aserciones; con el arreglo,
0.

## 16. La 6ª vuelta: de adivinar a MEDIR (2026-11-30)

El jefe repitió el comando único y la instalación volvió a fallar **igual**,
aunque el one-liner ya era el nuevo (89.778 B). El log del jefe:

```
[06:38:23] AVISO:   (no se pudo MEDIR el espacio de /data/adb/megadaemon; df dio: )
[06:38:27] bundle: 13643912 B
[06:38:29] sha256: VERIFICADO por valor
[06:38:31] ERROR: no se pudo extraer el bundle (tar) => no instalo nada
```

Tres cosas que JUNTAS cuentan la historia:

| Qué | Cómo se ejecuta | Resultado |
|---|---|---|
| `df` de `/data/adb/megadaemon` | dentro de `r()` | **vacío** (y sin decir por qué) |
| `sha256sum` | **directo** | **verificado** |
| `tar -xzf` | dentro de `r()` | **falla sin decir nada** |

Y el dato que faltaba: **el restaurador, en el mismo segundo, mide 28.612 MB
con un `df` DIRECTO sobre el mismo path**.

⇒ Todo lo que pasa por `r()` falla; lo que va directo funciona. Pero el
`df` directo del restaurador y el `df` directo del one-liner deberían ser lo
mismo... salvo que **el entorno del one-liner no es el mismo** (PATH, uid,
namespace).

### 16.1 What is done now (MEASURED 2026-11-30)

1. **Se deja de adivinar**: el one-liner **DICE** su entorno y su capacidad
   antes de instalar:
   * `(prueba) escribir en $PREFIX: directo=si|NO · via r=si|NO · uid=0`
   * `(prueba) PATH=…`
   * `(prueba) df=… · tar=… · cp=… · gzip=…`
2. **Los errores ya no se tragan**: el `df` se pide con su stderr, y si no
   se puede medir se imprime **literalmente lo que devolvió** (con su
   error); la extracción imprime **el error real de cada intento**.
3. **Cadena de estrategias** (la que el restaurador demuestra que funciona
   va primera):
   * `df`: **directo** → vía `r` → `df -k` sin ruta.
   * `tar`: **directo** → vía `r` → `/system/bin/tar` → `busybox tar` →
     `gzip -dc | tar -x`.
   * El respaldo del binario: `cp` directo → vía `r` → aviso (no es fatal).
4. **El PATH** lleva `/system/bin` **primero** (las herramientas de Android),
   por si el shell root venía sin él y usaba las de Termux.

### 16.2 Por qué importa

Tres vueltas seguidas fallando "igual" significan que **faltaba el
diagnóstico**, no el arreglo: sin ver el error real no se puede saber si es
el path, el uid, el binario o el namespace. Con la prueba de escritura y el
PATH impresos, la próxima vuelta trae **datos**, no conjeturas.

## 17. The 7th round: the mechanism is MEASURED and the DIRECT route rules (2026-11-30)

La 6ª vuelta trajo el dato que faltaba (MEASURED, en el móvil):

```
(prueba) escribir en /data/adb/megadaemon: directo=si · via r=NO · uid=0
(prueba) PATH=/data/data/com.termux/files/usr/bin:…:/system/bin:…
(prueba) df=…/termux/bin/df · tar=…/termux/bin/tar · cp=…/termux/bin/cp · gzip=…/termux/bin/gzip
espacio: 33581 MB
bundle extraido (directo)
ERROR: el bundle no trae el binario (esperado: bin/megadaemon-core)
```

Traducción: **la orden DIRECTA funciona; la que pasa por `r()` no**. Y `r()`
es, para todo lo que no es el PATH, una orden **en una cadena** (`eval` si ya
somos root, `sh -c` si no). Las dos han fallado en el móvil, una tras otra
(2026-11-29 el `sh -c`, 2026-11-30 el `eval`).

El último error es la prueba: el bundle **sí** traía `bin/megadaemon-core`
(13.643.622 B, sha256 OK, MEASURED en el release), pero la búsqueda del binario
iba por `r()` → vacío → "el bundle no trae el binario".

### 17.1 What to do now (MEASURED 2026-11-30, bank)

1. **El mecanismo de ejecución se MIDE en el propio teléfono.** Al arrancar, el
   instalador escribe un fichero y lo lee de vuelta por cada mecanismo
   (`eval`, `sh -c`, y la escalada `su` si no somos root) y **usa el primero
   que funciona**. El log dice cuál:

   ```
   mecanismo 'eval': NO funciona -> <error literal>
   mecanismo de ejecucion: sh
   ```

   Y si no funciona ninguno, lo dice y sigue con el mejor intento.

2. **Lo que decide si la instalación sigue adelante va DIRECTO** (orden con
   argumentos reales, sin cadena y sin hijo), porque es lo MEASURED que funciona
   en el móvil:

   | Paso | Antes | Ahora |
   |---|---|---|
   | buscar el binario en el bundle | `r "find …"` | `find …` directo |
   | comprobar que es ejecutable | `r "test -x …"` | `[ -x … ]` directo |
   | instalarlo (`cp`/`chmod`/`mv`) | `r "…"` | directo (respaldo por `r`) |
   | copiar el stack a `service.d` | `r "…"` | directo |
   | arrancar daemon/cloudflared/watchdog | `r "setsid nohup … &"` | directo (con `env` para el entorno) |
   | contar y matar procesos | `r "grep -lsa /proc/…"` | directo (`grep_proc`) |
   | borrar el stage | `r "rm -rf …"` | directo |

   `r()` **no desaparece**: sigue siendo la vía para escalar con `su` cuando no
   somos root, y para lo que solo informa.

3. **Un fallo ya no se traga**: `r()` avisa de cada fallo real (rc ∉ {0,1}; el
   1 es el "falso" normal de un `test`) y con `MD_TRACE=1` se ve cada llamada.

4. **Un error de redirección ya no mata el instalador.** MEASURED (2026-11-30,
   banco): con `: >>fichero`, una redirección fallida de un builtin *especial*
   es un error FATAL en POSIX → el shell muere en silencio. El toque del
   fichero de prueba va en un subshell.

### 17.2 idempotence shortcut now knows VERSION (MEASURED 2026-11-30)

El atajo viejo ("si hay binario y el túnel responde, no toco nada") **era un
bloqueo de la actualización**: el móvil del jefe tenía el binario VIEJO y el
túnel vivo ⇒ el instalador contestaba "no toco nada" y se quedaba en la
versión anterior para siempre (el bug más caro del script era el contrario:
reinstalar y cambiar el hostname en cada reejecución).

Ahora la versión instalada se deja escrita en `$PREFIX/.release` y el atajo
compara **esa versión con la del release que se va a instalar**:

* misma versión + túnel vivo ⇒ "no toco nada" (idempotencia real, el hostname
  no se toca);
* versión distinta ⇒ **actualiza**, y el túnel NO se relanza (cloudflared vivo
  ⇒ se respeta su hostname).

### 17.3 La sonda medía la forma EQUIVOCADA (MEASURED 2026-11-30)

El log del móvil resolvió el enredo que quedaba: la sonda decía
`mecanismo de ejecucion: eval` y, dos líneas después, `via r=NO`. **Las dos
cosas no pueden ser verdad a la vez**, y el culpable era la propia sonda:

* la sonda probaba `eval "printf ok > F && cat F"` (una orden **y** una
  lectura);
* `r()` usa `eval "una orden > F"` (una sola orden).

⇒ La sonda daba por bueno un mecanismo que `r` **no** puede usar. En el móvil
eso significaba: el mecanismo elegido era el que no funcionaba, y por eso el
informe salía con huecos (`proceso: PID 5364 ()` — sin línea de comandos, sin
URL del túnel, sin tamaños).

**El arreglo** (MEASURED 2026-11-30, banco):

1. la sonda mide **la forma exacta de `r`**: una función con la redirección en
   la llamada y una orden con su redirección dentro (`_mini_r` es una copia
   exacta de `r`), y el **efecto se comprueba desde fuera** (el fichero y su
   contenido), nunca desde dentro del propio mecanismo;
2. `r()` tiene **cadena de estrategias**: si el mecanismo elegido estalla
   (rc ≥ 2; el 1 es el "falso" legítimo de un `test`), prueba el siguiente y
   **lo dice** (`el mecanismo 'eval' falló (rc=127); ahora uso 'sh'`).

El banco lo ata con `caso_h_07`: un `su` de mentira que solo admite la forma
`orden && cat` (la de la sonda vieja) ⇒ la sonda nueva tiene que decir que
**no** sirve, con el error literal. Con la sonda vieja, ese caso falla.

### 17.4 El banco lo demuestra (MEASURED 2026-11-30)

Serie nueva `caso_h_*` (`tools/test-oneliner-casos-h.sh`), con dos knobs que
rompen el mecanismo a propósito:

| Caso | Qué rompe | Qué exige |
|---|---|---|
| `caso_h_01` | el mecanismo por cadena (`MD_R_ROTO=1`) | el binario **se instala** |
| `caso_h_02` | el por cadena **y** el `sh -c` | el binario **se instala** |
| `caso_h_03` | — | el log dice **qué mecanismo** usa |
| `caso_h_04` | el por cadena | **no hay rollback** del binario nuevo |
| `caso_h_05` | una versión vieja instalada | **actualiza** aunque el túnel responda (y no cambia la URL) |
| `caso_h_06` | sin red | el **autocontenido** instala desde el paquete de dentro |
| `caso_h_07` | una escalada que solo admite otra forma | la sonda dice la verdad (y con el error literal) |

Con el código de antes, `caso_h_01` falla exactamente como el móvil: "el
bundle no trae el binario" con el bundle delante.

## 18. El one-liner AUTOCONTENIDO (2026-11-30)

Lo que faltaba era el último salto: **una sola descarga**. La instalación
normal son TRES pasos de red (el script del `raw`, el bundle y su sha256), y
con cualquiera de los tres caído el móvil se queda sin daemon. La 7ª vuelta
del jefe lo demostró: el móvil acabó **BIEN** (20 PASA / 0 FALLA / 1 SIN
DATOS) pero tardó 12 minutos y pasó por tres descargas.

### 18.1 Qué es (MEASURED 2026-11-30)

Un **único fichero** que lleva el paquete **dentro, comprimido** (la idea del
instalador `.run` de los drivers de NVIDIA o de las apps proprietarias de
Linux: te bajas UN fichero y se descomprime solo):

```
megadaemon-movil-autocontenido.sh   (13,7 MB: cabecera POSIX-sh + payload tar.gz)
```

* **cabecera**: se saca a sí mismo el payload (`tail -c +N`), comprueba su
  **sha256** (el que va escrito dentro) y llama al instalador de verdad con
  `--local`: **no resuelve ningún release y no descarga nada**;
* **payload**: `pkg/` (el daemon ARM64, el núcleo forense y el stack de
  Magisk) + `md/` (el instalador y el script del móvil).

Comando (desde Termux):

```sh
curl -fsSL https://github.com/boolforge/megadaemon/releases/latest/download/megadaemon-movil-autocontenido.sh -o $HOME/md.sh && [ -s $HOME/md.sh ] && su -mm -c "sh $HOME/md.sh"
```

### 18.2 Qué aporta

| | normal | autocontenido |
|---|---|---|
| descargas de red | 3 (script, bundle, sha256) | **1** |
| si la red se cae a mitad | el móvil se queda sin daemon | no importa: el paquete ya está dentro |
| contenido instalado | el de la release | el **mismo** (el sha256 va dentro y se comprueba) |
| tamaño | 107 KB + 13,6 MB | 13,7 MB (un solo fichero) |

### 18.3 What was added to be able to do it

* el instalador acepta `--bundle-dir=<dir>`: no resuelve release, no descarga
  nada y usa el paquete tal cual (`deploy/megadaemon-oneliner.sh`);
* el script del móvil acepta `--local=<dir>`: usa el instalador y el paquete
  que vienen dentro (`tools/restaurar-movil.sh`);
* `tools/crear-movil-autocontenido.sh` arma el fichero (cabecera + payload) y
  `tools/megadaemon-movil-autocontenido.sh.in` es su cabecera;
* el CI lo construye y lo publica como asset de la release, y **verifica**
  que el payload va dentro y que su sha256 cuadra.

### 18.4 The bank proves it (MEASURED 2026-11-30)

`caso_h_06_el_autocontenido_instala_sin_red`: construye el autocontenido con
el paquete de mentira del laboratorio y lo ejecuta **sin red**
(`MD_NET=down`): el binario se instala **desde el paquete local**, el
instalador dice "paquete local" y **no intenta resolver ningún release**.

### 18.5 What the boss's log uncovered (and is now fixed)

* el mensaje "informe de instalación subido a Drive" **mentía**: el token de
  Drive está revocado (`invalid_grant`) y la subida fallaba. Ahora se mira el
  resultado de verdad (`"ok":true`) y si no, se avisa;
* el ruido `fc: history functions not available` (el shell de Android al salir
  de cada subshell) manchaba el log: ahora se filtra en la tubería del
  instalador;
* en el prefijo había **dos binarios viejos** (`.bad-*`, 72 MB) que nadie
  borraba: la fase 3/5 los limpia;
* el atajo de idempotencia era **ciego a la versión** (§17.2): con el túnel
  vivo el móvil se quedaba en la versión anterior para siempre.

## 19. RENEW the Drive token ON YOUR MOBILE (2026-11-30)

### 19.1 El problema (MEASURED 2026-11-30)

El `refresh_token` de Drive está **revocado en los dos lados**:

* el del móvil (`$STATE/gdrive_credentials.json`),
* el de `/workspace/md-secrets/gdrive_credentials.json`.

Contra `oauth2.googleapis.com/token` responde:

```
HTTP 400 error=invalid_grant | Token has been expired or revoked.
```

Y como **ADB está bloqueado a nivel de `adbd`**, el jefe no puede empujar
un fichero nuevo al móvil desde fuera ⇒ hacía falta un camino que se cerrara
**dentro** del teléfono.

### 19.2 What does NOT work (and is measured, not assumed)

* **device code** (el automático de Google): con NUESTRO cliente da
  `invalid_client` / "Invalid client type." — el cliente OAuth de este
  proyecto es de tipo **WEB**, y Google no admite ese flujo con clientes web.
* `start_device_flow()` existe en `rust-core/src/google_auth.rs:395` pero
  **nadie lo llama**: es código muerto (el flujo tampoco valdría con este
  cliente).

Por eso el script tiene **dos modos** y el `pega` es el que vale aquí.

### 19.3 El binario nativo

`md-drive-oauth` (crate `crates/drive-oauth`; Rust puro: sin `curl`, sin `sed`,
sin `jq`, sin `python3`).  MEASURED (2026-12-07): sustituye a
`tools/renovar-drive.sh` (429 líneas de shell, **borrado**):

```sh
md-drive-oauth verificar          # OK / EXPIRED / REVOKED
md-drive-oauth autorizar          # imprime UNA url, espera el código, canjea
```

Hace, en este orden:

1. **Busca** la credencial en los sitios canónicos (`$STATE_DIR`, la ruta
   legada de `/data/local/tmp` —volátil— y la de `com.agy`); si no está en
   ninguno, **dice dónde la espera**.
2. Lee el `client_id` (y el `client_secret`) del propio fichero ⇒ se
   reutiliza la misma app que ya usa el móvil.
3. Imprime **UNA URL de autorización** (la `redirect_uri` registrada, por
   defecto `http://localhost`): el jefe la abre y approves.  Ya **no** se
   imprimen las 5 candidatas (localhost:8080, localhost:3000, 127.0.0.1:8765,
   127.0.0.1): era lo que el jefe llamaba «29 URLs que no van».  Con
   `--redirect-uri=` se puede pasar otra.
4. El jefe **pega el `code`** (o la URL entera). Si pega la URL, el
   `redirect_uri` del intercambio **se deduce de ella** ⇒ el intercambio
   usa exactamente la misma URI que el authorize (Google exige que
   coincidan, puerto incluido).
5. **Comprueba el token NUEVO antes de tocar el fichero**: si el refresh
   nuevo no sirve, el fichero viejo **sigue intacto** (el móvil no queda
   peor que antes).
6. Escribe la credencial (0600, temporal + `mv`) y **verifica** que Drive
   responde. Si hay credenciales en **otro** sitio canónico, avisa (con la
   ruta y la orden para renewarla): renovar una y dejar la otra con el
   token muerto haría que el daemon siguiera sin acceso.

El `refresh_token`, el `client_secret` y el token de acceso **no se
imprimen nunca**: del token de acceso sólo se imprime su huella (sha16).

### 19.4 El banco

`crates/drive-oauth/tests/banco.rs` (RUST, MEASURED 2026-12-07): **8
escenarios** contra un **Google falso** en localhost (sin red, sin `curl`, sin
python). Comprueba las ramas —sin credencial, token revocado (`REVOKED`),
token bueno (`OK`), el canje del código con la validación contra Drive y la
guarda 0600, el canje fallido (el fichero **intacto**), que **ningún secreto**
se imprime, que se imprime **una sola** url y que es **idempotente**— y que
**ningún secreto se filtra** a la salida.

> El banco con dobles daba verde, pero contra el **servicio real** y el
> **fichero real** aparecieron dos fallos (el JSON real va pretty-printed y
> el `redirect_uri` por defecto podía no ser el autorizado). Por eso el
> script se probó también contra la API de verdad: lee el `client_id` real,
> obtiene el `invalid_client` real, monta la URL real y **no toca** el
> fichero de credenciales.

### 19.5 What the boss has to do

1. Mirar en la **consola de Google Cloud** los *URIs de redirección
   autorizados* del cliente OAuth (si no hay ninguno `localhost`, añadir
   `http://localhost`).
2. Ejecutar el script de arriba y aprobar en el navegador.
3. Comprobar que el verificador dice `Drive: credenciales presentes (...) B`.
