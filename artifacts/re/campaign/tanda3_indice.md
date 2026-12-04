# Campaña de Ingeniería Inversa de MegaDaemon — TANDA 3 de 8 (rev. directive 2026-12-04, punto 3 aplicado)

42 dosieres en `dossiers/<owner>__<repo>.md`, todos con la plantilla obligatoria
(6 secciones + líneas URL/License/Size), **markdown pelado y sin bloques de código** (0 fences).
Cada dosier cierra "Qué podría tomar MegaDaemon" con líneas de **Puerto directo**.
Total: **180 líneas de puerto** (media 4,3 por dosier), formato
`upstream/ruta.ext` (`símbolo`) -> `rust-core/src/modulo.rs`.
Manifiesto de puerto por repo: `campaign/REUSE-MANIFEST-TANDA3.md`.

## Doctrina aplicada

1. **La licencia es dato, no veredicto.** La cabecera conserva el SPDX real y el bullet de
   "Riesgos" dice en una línea el veredicto de puerto.
2. **Veredicto por categoría** (punto 3 del directive):
   - permisiva (MIT / Apache-2.0 / BSD-3-Clause / doble) -> **puerto directo**, con la
     atribución en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`);
   - copyleft fuerte (AGPL-3.0) -> el fichero se copia, pero el conjunto enlazado queda
     copyleft y hay que decirlo en la licencia del daemon;
   - source-available (PolyForm) -> uso con condiciones: hay que leer el fichero antes de portar;
   - **sin fichero LICENSE** -> no hay cesión de derechos: **no hay permiso de copiar** y el
     puerto práctico es **reimplementar** (200-400 líneas por idea). En esos dosieres las
     líneas de Puerto directo llevan el marcador `(reimplementar la idea: 200-400 líneas;
     sin permiso de copiar)` para que la instrucción de trabajo no se contradiga.
3. **El dosier cita; la copia lleva el código.** Se citan rutas, símbolos y la idea explicada.
   El código se mueve del repo upstream a `rust-core/src/`, nunca al .md.
4. Donde el upstream no es Rust (Pearl en Python, chatgptProxyAPI en JS, gestor-de-skills en
   Python) el puerto es **semántico**: se traslada la lógica al módulo Rust indicado.

## Los 5 con las ideas más interesantes para MegaDaemon

1. **nanocodexyz/nanocode** — Code Mode + turnlog durable (`Checkpoint`/`Event`/`OpenCall`) +
   "hands". -> `rust-core/src/agent_coding.rs`, `agent_loop.rs`, `acp_sesion_store.rs`.
2. **dhkts1/tcr** — gastar primero la cuota que caduca antes + anclar la conversación a la cuenta
   con la caché caliente (97,6 % medido) + clasificar el 429. -> `delegate.rs`, `quota_guard.rs`.
3. **agent-of-empires/agent-of-empires** — emulador VT en proceso, reservas con dueño para
   operaciones destructivas, credenciales plegadas. -> `subagentes.rs`, `credenciales.rs`.
4. **ranjanj1/ai-bugs-by-language** — medir el fallo silencioso (`analysis/results.py`: `ci`,
   `diff_ci`) con corpus publicado y `TASKS.sha256`. -> `crates/gates/src/medir.rs`.
5. **hugrverk/riggverk** — instalar skills/agentes como transacción con reversión y preflight que
   rehúsa symlinks. -> `rust-core/src/skills.rs`, `state_dir.rs`.

Menciones: **Victor-Tau/cpr-jzjc** (verificar que el modelo que responde es el que se pidió) y
**nosliwhtes/ozark-wayfinder-mcp** (cita `path:line` + SHA-256 para el motor de auto-mejora).

## Licencias (dato de cabecera + veredicto de puerto)

Clasificación hecha leyendo la **cabecera** (400 chars) del fichero LICENSE de la **raíz** del
repo, no el cuerpo ni ficheros vendorizados de terceros.

| categoría | repos | veredicto de puerto |
|---|---|---|
| MIT | 24 | puerto directo con atribución |
| Apache-2.0 | 7 | puerto directo con NOTICE + cláusula de patentes |
| MIT o Apache-2.0 (doble en la raíz) | 3 | puerto directo eligiendo una |
| BSD-3-Clause | 1 | puerto directo con la cláusula de no-endosamiento |
| AGPL-3.0 | 2 (metrik, kokon) | el fichero se copia; el conjunto enlazado queda copyleft |
| PolyForm Noncommercial | 1 (tcr) | uso con condiciones: leer el fichero antes de portar |
| **sin fichero LICENSE** | **3** (gestor-de-skills, chatgpt-cli, ozark-wayfinder-mcp) | **no hay permiso de copiar; puerto = reimplementar** |
| **sin cesión verificable** | **1** (chatgpt-6-pro-client) | **no hay permiso de copiar; puerto = reimplementar** |

### Discrepancia con PERMISOS-COPY-PASTA.md

- `planetaryescape/chatgpt-cli` aparece ahí como Apache-2.0, pero **no hay LICENSE en la raíz**:
  la API de GitHub devuelve **404** en `/repos/planetaryescape/chatgpt-cli/license` y el único
  fichero de licencia del árbol es `third_party/impit/LICENSE.md` (Apache-2.0), que es de una
  dependencia vendorizada de terceros. Aplicada la regla del jefe (licencia de la raíz):
  **no hay permiso de copiar**, puerto = reimplementar.
- `MockingbirdQuay/chatgpt-6-pro-client`: el `license.md` es un banner de marketing que afirma
  "Distributed under the MIT License" y enlaza a un `LICENSE` **que no existe en el árbol**.
  Sin cesión de derechos verificable -> reimplementar (y el repo no aporta código portable:
  publica DLL y cargas cifradas).

## Verificación (trampas del jefe)

- **Trampa 1 (cabecera, no cuerpo)**: `AGPL-3.0` y `PolyForm` clasificados por los 400 primeros
  caracteres del LICENSE. Los 4 repos con licencia no OSI quedan fuera del "puerto directo".
- **Trampa 2 (fences)**: `grep -l` de fences sobre los 42 -> **0** ficheros.
- **Trampa 3 (recuento por tanda)**: todo el recuento se filtra por la lista exacta de los 42
  repos de la tanda (`_t3_repos.py`), nunca por `ls | wc -l` (el directorio tiene 335 ficheros).
- **Trampa 4 (las citas existen)**: las **180** líneas de Puerto directo se validaron contra el
  árbol real (`/git/trees/HEAD?recursive=1`) y contra los símbolos extraídos de los ficheros
  fuente descargados: **0 rutas inexistentes** y **0 símbolos inexistentes** (4 símbolos que el
  extractor automático no vio se verificaron a mano contra el fichero crudo: `RULES` en
  `auditoria_cambios.py`, `mockCommand` en `src/mock.ts`, y `ci`/`diff_ci`/`share`/`_agg`/`load`
  en `analysis/results.py`). Los 79 destinos citados existen en `campaign/RUST-CORE-MODULOS.md`
  o son `.rs` reales de `crates/*/src/`.

## Destinos más usados (para validar en el manifiesto del daemon)

- `rust-core/src/llm_gateway.rs` (10 líneas) · `rust-core/src/subagentes.rs` (9) ·
  `rust-core/src/delegate.rs` (8) · `rust-core/src/state_dir.rs` (7).

## Reproducibilidad

`_fetch_tanda3.py`, `_digest_tanda3.py`, `_pick2.py`, `_syms.py`, `_r2.py`, `_apply_ports_t3.py`,
`_verify2_t3.py`, `_fixlic_t3.py` (veredicto de licencia), `_fixdest_t3.py` (destinos),
`_portcheck_t3.py` (trampa 4), `_destcheck_t3.py` (destinos vs lista canónica),
`_audit_final_t3.py` (auditoría final), `_manifest_t3.py` (manifiesto), `_lic4_t3.py` (licencias
medidas contra el upstream). Datos crudos en `_cache/<owner>__<repo>/` (meta.json, README.md,
tree.json, paths.json, syms.json); los binarios descargados se borraron.
