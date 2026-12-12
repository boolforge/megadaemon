# Respaldo integral y consolidación (2026-12-03)

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the record of the full backup upload of 2026-12-03.
> **Who should read it:** someone looking for what was true on 2026-12-03 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-12-03; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [MOVIL.md](../MOVIL.md).
> **Nothing was deleted:** the full text is below, unchanged.

## Google Drive

- Carpeta privada: [MEGADAEMON_FULL_2026-12-03](https://drive.google.com/drive/folders/1Nke_IvOz1zzI1HrZIvivnPFDjjniPvyU)
- Archivo: `MEGADAEMON_FULL_2026-12-03.tar.gz` (incluye el árbol de trabajo y `.git`, con historial y refs locales).
- ID de Drive: `1KAkJclkzjdSlRdN3YppqLPqug-ovxab4`.
- Tamaño: `499767760` bytes. SHA-256 local: `b46eff2ff234b3baa18fa25e61f85e6463de0664ed3b657c29eda63f47046167`.
- MD5 local/remoto: `9b45fa45a755bf1357190d1d8c793439`; tamaño e identificador confirmados mediante Drive API.
- Snapshot de origen: `e5d39bb8` en `ci/cancel-stale-pr-builds`, tras integrar localmente la rama de continuidad y `fix/http-dashboard-query-crash`.
- El cliente de subida usó carga reanudable en streaming; no usó OpenRouter.

El código y esta documentación posteriores al snapshot se acompañan de `MEGADAEMON_POST_BACKUP_UPDATE.bundle` en la misma carpeta. ID de Drive `1bSh4YmxX_RDF2rSMTVsfKQ6m0akWKI6p`, tamaño `2948` bytes, SHA-256 `e4eeae3597afd454ff43bff45711665a0b192de2fd3693c0720e6e61b03e3f99`; la subida reanudable verificó MD5 y tamaño remoto.

## Consolidación y CI

- Integradas localmente `docs/continuidad-auditoria-20261203` y `fix/http-dashboard-query-crash` en `ci/cancel-stale-pr-builds`; la optimización de concurrencia CI ya estaba en esa rama.
- GitHub Actions run `47122576250` pasó builds Android/Linux, calidad y sintaxis. Falló solo el job UI al enviar `/api/v2/dashboard?x=%00%ff`; el servidor cerró esa conexión sin respuesta y el fuzz no pudo completar.
- Se añadió en `cockpit_server.rs` un rechazo HTTP 400 para bytes de control codificados en el request-target, antes de analizar rutas o parámetros, y una prueba unitaria para `%00`, `%7f`, `%ff` y percent-encoding inválido.
- En este entorno no están instalados Cargo ni rustfmt; el nuevo código necesita un run remoto de CI. No declarar resuelto el job UI hasta que ese run pase.
- No se ha llamado a OpenRouter para preservar la cuota restante indicada por el usuario.

## Cierre remoto

`main` se publicó en GitHub como `77303fc927acd3a2a77ca88335d6704f32c6ea64`. Push CI #47133111952 está en curso: [ver GitHub Actions](https://github.com/boolforge/megadaemon/actions/runs/47133111952). El código actualizado rechaza `%00` antes del parser y el test adversarial sigue siendo el gate de aceptación; hasta que el run termine verde, el arreglo queda publicado pero sin verificación CI final.
