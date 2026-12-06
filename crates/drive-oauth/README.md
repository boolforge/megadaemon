# `megadaemon-drive-oauth` — la renovación de la credencial de Google Drive

Binario nativo que sustituye a `tools/renovar-drive.sh` (429 líneas de shell, borrado el
2026-12-07).  Renueva el `refresh_token` de la credencial de Drive **en el propio móvil**
(ADB está bloqueado: nadie puede empujar un fichero desde fuera), guiando al jefe por
el flujo OAuth.

## Por qué (el problema, verbatim del jefe)

> «El Google Drive falla dentro de megadaemon, al menos en el movil, me pide hacer el
> login puerco con 29 URLs que da que ninguna va»

El shell imprimía **5 urls de autorización** (una por `redirect_uri` candidata) porque
Google exige que el `redirect_uri` coincida EXACTAMENTE con uno registrado en la consola
de Cloud, y el móvil no tiene navegador de escritorio.  Este tool imprime **una sola**:
la que está registrada (`http://localhost`).

El cliente OAuth del proyecto es de tipo **WEB** (lleva `client_secret`), así que el
flujo `device_code` de Google **no puede funcionar** (`invalid_client`): no se ofrece.

## Comandos

| comando | qué hace |
|---|---|
| `md-drive-oauth verificar` | Comprueba si el `refresh_token` actual sirve: **OK**, **EXPIRED** o **REVOKED** (distingue el `invalid_grant` de los demás errores).  Del token sólo imprime su huella **sha16**. |
| `md-drive-oauth autorizar` | Imprime **UNA** url de autorización, **espera el código** (`stdin` o `--code=`), lo canjea, **valida** el token nuevo (refresh + `GET /drive/v3/about`) y lo guarda **0600** con escritura **atómica** (temporal + `rename`).  Si el canje falla, la credencial buena queda **intacta**.  Si el token actual funciona: «**NO HACE FALTA**» y sale 0 sin pedir nada. |
| `md-drive-oauth token <URL>` | Extrae el código (o el error) de una url de redirección. |

Opciones: `--state-dir` (por defecto `/data/adb/megadaemon/state`), `--credentials`,
`--client-id`, `--client-secret`, `--client-secret-file`, `--redirect-uri`, `--scope`,
`--code`, `--code-file`, `--timeout-s`, `--json`.

Los ficheros con secreto (`--client-secret-file`, `--code-file`) existen porque lo que va
en la línea de comandos queda en `/proc/*/cmdline`.

## Garantías

- El `refresh_token`, el `client_secret` y el token de acceso **nunca** se imprimen.
- Reintentos con backoff exponencial (1 → 2 → 4 s) y timeout por operación (30 s).
- Un error OAuth (4xx) **no** se reintenta: es determinista.
- Idempotente: con el token vivo no se pide nada.

## Pruebas

```sh
cd crates/drive-oauth && CARGO_TARGET_DIR=../../target cargo test --manifest-path Cargo.toml
```

- 28 pruebas unitarias (sin red: el transporte HTTP va inyectado).
- 8 escenarios de banco (`tests/banco.rs`) contra un **Google falso** en localhost.

## Dónde está en el repo

- El CI lo compila y lo prueba en el job `drive-oauth`, y publica el binario ARM64
  (`md-drive-oauth-arm64`) como asset de la release.
- El binario viaja **dentro del bundle** (`md-bundle`): el daemon lo instala en el
  prefijo del móvil (`/data/adb/megadaemon/md-drive-oauth`) sin que ningún script de
  shell crezca una línea (el ratchet de la nativización no tiene holgura).
- `deploy/md-rescate.sh` (paso 7) usa el tool nativo en vez del script.

MEASURED (2026-12-07): la credencial del móvil **no** estaba revocada ese día (el daemon
la renovó y la API de Drive respondió 200 a las 22:38:55Z); este tool existe para cuando
el token **sí** muere (`invalid_grant`), que es el caso que reportó el jefe.
