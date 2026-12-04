# Limites del gate de PI: que se puede documentar y que no

Documento de trabajo de la campana de ingenieria inversa de MegaDaemon. Fecha: 2026-12-04.

## 0. En una linea

El gate de propiedad intelectual protege **una sola cosa**: que ningun documento del proyecto contenga codigo de terceros. **No** es un bloqueo para leer, medir, comparar, documentar ideas ni portar con licencia. Por eso un dosier puede ser plenamente informativo: informar no es copiar.

**Y el entregable ya no es el dosier: es el codigo trasplantado.** El dosier dice *que* pieza y *a donde* va; el trabajo acaba cuando esa pieza esta dentro de `rust-core/src/`, adaptada y con su test. La seccion 3-bis de este documento es el modo de trabajo vigente desde el 2026-12-04.

## 1. Que protege el gate

- Que el texto de un tercero (codigo fuente) no acabe dentro de los `.md` de la campana, ni dentro del repo del daemon, ni pegado en un mensaje o transcript.
- El motivo es concreto: el repo de MegaDaemon es publico y se redistribuye; pegar codigo ajeno cambia la licencia del conjunto entero y no se puede deshacer con un commit.

## 2. Que NO protege (y por tanto es trabajo legitimo)

- **Leer** el upstream. Es la fase previa de todo.
- **Medirlo**: lineas, numero de ficheros, dependencias, benchmarks, estructura del arbol, cabecera del fichero LICENSE.
- **Describir el algoritmo en palabras propias**, con el vocabulario del dominio.
- **Citar**: rutas de fichero, nombres de funcion, de tipo o de constante, firmas Bias como descripcion textual, secciones del README.
- **Escribir tu propia implementacion** en Rust a partir de la idea.
- **Portar ficheros** cuando la licencia lo permite, con la atribucion en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`).

## 3. La linea frontera, por nivel

| Nivel | Permitido | Prohibido |
|---|---|---|
| Documento de campana (`.md` de `dossiers/`, manifiestos, informes) | ruta + simbolo + idea explicada + metricas + fragmentos identificativos minimos (nombre de una constante, cabecera de licencia) | cualquier bloque de codigo, una funcion completa, una transcripcion, el README entero pegado |
| Codigo del daemon (`rust-core/src/`, `crates/`) | codigo propio; portar con licencia permisiva + atribucion; reimplementar una idea de un repo sin licencia | pegar codigo de tercero sin licencia clara; enlazar copyleft fuerte sin decirlo en la licencia del daemon |
| Informe al jefe y mensajes entre sesiones | lo mismo que el nivel 1, mas numeros medidos | transcripciones de codigo, capturas de codigo, diffs con codigo ajeno |

Prueba practica de una linea: **si el texto se podria pegar tal cual en el `.md` y ejecutarse, es codigo y no entra**. Si al leerlo hay que entenderlo, es documentacion y entra.

## 3-bis. Modo vigente (2026-12-04): trasplantar, adaptar, integrar

El jefe fue explicito: los dosieres no son meramente informativos, sino que **toman las piezas relevantes del codigo y las trasplantan a MegaDaemon**, adaptandolas e integrandolas. El gate de PI no estorba para eso: protege el documento, no el repo.

Procedimiento por puerto:

1. **Bajar** el fichero upstream citado en el bloque `Puerto directo` (`raw.githubusercontent.com/<owner>/<repo>/HEAD/<ruta>`).
2. **Verificar** que el simbolo existe en ese fichero. Si no existe, la cita esta mal: se corrige antes de portar (es la trampa 4: el fichero y el simbolo tienen que existir de verdad).
3. **Trasplantar** al modulo destino. Si el destino es un modulo compartido (`tool_policy.rs`, `delegate.rs`, `quota_guard.rs`...), la pieza va a un **modulo nuevo propio** y se conecta desde el compartido: no se edita a lo bruto el fichero de otro agente.
4. **Adaptar**: convenciones de `rust-core/src/` (nombres y doc comments en castellano, sin panics, con test) y los tipos del daemon en lugar de los del upstream.
5. **Testear**: un test que falle antes del puerto y pase despues. Sin test, el puerto no esta hecho.

Reglas del repo compartido (medidas, no supuestas):

- `git add <fichero>` y `git commit -- <rutas exactas>`; nunca `git add -A`.
- Modulo nuevo => el `pub mod` y el fichero van en el **mismo commit**, o el crate no compila para nadie.
- Si `lib.rs` lo estan editando otros agentes: stages **solo tu linea** sobre `git show HEAD:rust-core/src/lib.rs` (`git hash-object -w` + `git update-index --cacheinfo`) y comprueba `git diff --cached --name-only` antes de commitear.
- **Nunca** compilar el crate real `rust-core` en el nodo (2 CPU, 3 GB sin swap => OOM y tumba el nodo). Se valida con `rustfmt --edition 2021 --check` y con un crate aislado que incluye el fichero por `#[path]`, con `flock` y `cargo test --offline --lib`. El crate real lo compila el root.
- Registro de lo ya aplicado: `campaign/PUERTOS-APLICADOS.md` (cada agente anade su fila con SHA, modulo destino, test y mecanismo).

## 4. Que hacer en cada clase de licencia

| Clase | Mecanica de porteo | Que se escribe en el veredicto del dosier |
|---|---|---|
| MIT, Apache-2.0, BSD, MPL-2.0 | copiar el fichero o el simbolo | permiso de copia claro; puerto directo, con la cabecera NOTICE y la atribucion en el aviso de licencias del daemon (`docs/ACP_VENDOR_LICENSE.md`) |
| AGPL-3.0, GPL-3.0 | copiar solo como fichero aislado o enlazado asumiendo que el conjunto queda copyleft | el fichero se copia, pero el conjunto enlazado queda copyleft: hay que decirlo en la licencia del daemon |
| Source-available (FSL, BSL, PolyForm, CC-BY-SA) | no copiar sin leer el fichero antes: hay condiciones y plazos | uso con condiciones; no es puerto directo sin leer el fichero |
| Sin fichero LICENSE | **no hay cesion de derechos: no hay permiso de copiar** | el puerto practico es **reimplementar** la idea (200-400 lineas por idea), con el upstream como especificacion |
| Custom | leer el fichero: puede prohibiting la copia | condiciones exactas del fichero |

La licencia no bloquea el trabajo: **cambia el mecanismo**. Ese es el unico dato que hay que llevar al veredicto.

## 5. Como se escribe un bloque de idea que sea meramente informativo

Las tres ideas top de cada dosier se escriben con esta estructura y sin una sola linea de codigo:

- **La idea**: que hace, en dos o tres frases, con el vocabulario del dominio (no el del repositorio ajeno).
- **Por que es buena**: el problema real que resuelve, y por que la solucion aguanta.
- **Donde esta**: la ruta upstream y el simbolo. Es la unica cita tecnica: suficiente para que otro agente lo encuentre sin abrir el repo, insuficiente para trasplantarlo desde el documento.
- **Que gana MegaDaemon**: el modulo destino real y el nombre de la pieza que segana.
- **Mecanica**: copiar con atribucion, copiar con salvedad o reimplementar.

Ejemplo de forma correcta (las rutas son inventadas para el ejemplo):

- La idea. Un registro append-only con hash encadenado por entrada, de modo que cualquier alteracion del historico rompe la cadena y se detecta al verificar.
- Donde esta. `crates/ledger/src/append.rs` (`AppendOnlyLedger::try_append`) y `crates/ledger/src/verify.rs` (`verify_chain`).
- Mecanica. Sin fichero LICENSE en el arbol: no hay cesion de derechos, asi que el puerto es **reimplementar** (200-400 lineas) en `rust-core/src/delegate.rs`, con el upstream como especificacion.

Ejemplo de forma incorrecta (esto no entra):

- El codigo del ledger es el siguiente, con sus tipos y su bucle de verificacion copiados tal cual del upstream.

## 6. Anatomia del bloque `Puerto directo`

- Va al final de la seccion `Qué podría tomar MegaDaemon`, **antes** de `## Riesgos`.
- Una linea por idea top, de 2 a 4 lineas en total.
- Formato: `- `ruta upstream` (`simbolo`) -> `rust-core/src/modulo_destino.rs`.`
- El destino es un modulo **real** de `rust-core/src/` (o `crates/gates/src/lib.rs`): si el modulo no existe, o se crea o se apunta al equivalente real.
- La linea **no lleva codigo**: es una direccion, no un traslado.
- Si el repo no tiene cesion de derechos, la linea sigue indicando donde va la idea, pero el mecanismo es reimplementar, y eso se dice en el veredicto de licencia y en la prosa que precede al bloque.

## 7. Checklist de cinco preguntas antes de escribir cualquier linea

1. ¿Es el texto de un tercero, literal? Si lo es, no entra en el `.md`.
2. ¿Puedo escribirlo con mis palabras? Si no puedo, es porque estoy copiando: reescribirlo.
3. ¿Lo estoy citando (ruta, simbolo) o copiando (contenido)? Solo citando.
4. ¿La linea apoya la idea o la sustituye? Si la sustituye, sobra.
5. ¿Lo que se porta va al documento o al repo? Al repo, si la licencia lo permite; si no, se reimplementa.

## 8. Casos limite ya resueltos (para no repetirlos)

- **¿Puedo copiar 10 lineas de un repo MIT?** En el `.md`, no hace falta: se cita el fichero y el simbolo. En el codigo del daemon, si, con la cabecera y la atribucion.
- **¿Puedo pegar el README entero?** No: es texto de tercero. Se cita la ruta del README y se resume la idea.
- **¿El repo no tiene licencia?** No hay cesion de derechos: no hay permiso de copiar. El trabajo sigue: reimplementar 200-400 lineas por idea.
- **¿La licencia me bloquea la campana?** No. Cambia el mecanismo, no la tarea.
- **¿El dosier es 'solo ideas'?** Si, y eso es lo que se le pide: que sea informativo. Un dosier puramente informativo es el entregable; el codigo va al repo.
- **¿Dos agentes cuentan los ficheros del directorio compartido?** No: cada uno cuenta los suyos, con su lista exacta de repos.
- **¿Como se sabe si un simbolo existe?** Bajando el arbol y el fichero, no de memoria: `git/trees/HEAD?recursive=1` mas una extraccion de nombres por regex sobre los ficheros fuente.

## 9. Donde queda el resultado de cada cosa

| Artefacto | Donde | Que contiene |
|---|---|---|
| Dosier por repositorio | `campaign/dossiers/<owner>__<repo>.md` | la idea, la arquitectura, las tres ideas top, el punto de integracion, el bloque `Puerto directo`, los riesgos y el veredicto de licencia |
| Recopilacion global de puertos | `campaign/PUERTOS-GLOBAL.md` + `campaign/puertos-global.json` | los puertos del corpus agrupados por modulo destino, los conflictos, la cola de reimplementacion y el plan por olas |
| Permisos de copia | `campaign/PERMISOS-COPY-PASTA.md` | la resolucion de las 63 licencias que la API devolvia como unknown, con el criterio de cabecera |
| Manifiesto por tanda | `campaign/REUSE-MANIFEST-TANDA<N>.md` | el recuento y el detalle de una tanda |
| Puertos aplicados | `campaign/PUERTOS-APLICADOS.md` | los trasplantos que ya estan en el repo, con SHA, modulo destino, test y mecanismo |
| Aviso de licencias del daemon | `docs/ACP_VENDOR_LICENSE.md` | donde se anota cada fichero portado y su atribucion |
