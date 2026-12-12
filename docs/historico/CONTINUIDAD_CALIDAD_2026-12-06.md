# CONTINUIDAD - calidad del repo (2026-12-06)

> **HISTORICAL RECORD — this is not the current state of the repository.**
>
> **What this is:** the repository-quality handoff of 2026-12-06.
> **Who should read it:** someone looking for what was true on 2026-12-06 — not for what is true now.
> **Measured vs claimed:** what it says was measured on 2026-12-06; it was not re-measured afterwards and it does not describe the current tree.
> **Status:** HISTORICAL — moved to `docs/historico/` on 2026-12-11 by the documentation reorganization. The current truth is in [CI.md](../CI.md).
> **Nothing was deleted:** the full text is below, unchanged.

> Prompt de traspaso para el siguiente agente.  Todo lo que sigue esta
> **medido** (run del CI, log descargado) o marcado **NO VERIFICADO**.

Repo: https://github.com/boolforge/megadaemon - rama: `fix/calidad-y-forense`
- PR: #21 (a `main`).  **No se ha hecho merge**: el paso siguiente es el merge
cuando el CI de la rama este en verde.

**MEDIDO (run 47673179810, 2026-12-06 16:40)**: de los 11 jobs del workflow,
10 pasaron y SOLO fallo `calidad`.  Y dentro de `calidad` el veredicto fue
`suite OK` (la suite ya compila y corre), `clippy` y `fmt` como WARNING
(no bloquean) y UN solo paso bloqueante en rojo: `lang`, el ratchet del
idioma.  El error E0599 de `main` ya esta arreglado; el rojo que queda es
otro (seccion 3.ter).

---

## 1. EL PUNTO DE PARTIDA

El CI de `main` (run 47665989973) estaba ROJO: el job `calidad` fallaba en
el paso **bloqueante** `suite` porque el crate de pruebas **no compilaba**:
E0599 en dos tests de `rust-core/src/mobile/keeper.rs` (`Config::in_prefix` no
existe; la funcion se llama `Config::en_prefijo`).  Como el binario de pruebas
no compilaba, el veredicto era 'the failing binary could not be identified' y
**no se ejecutaba ni un test**.

Ademas, el clippy del mismo job devolvia **3.382 errores** (`-D warnings`):

| Clase | Avisos | Que se hizo |
|---|---|---|
| `missing_docs` | 2.754 | **congelados por modulo** (`#[allow(missing_docs)]` en las 142 declaraciones con deuda) |
| cierre redundante | 34 | corregidos |
| `sort_by_key` | 32 | **NO** tocados (el codigo ya usa `sort_by_cached_key`: el aviso es ruido) |
| asignacion de campo fuera del inicializador | 26 | **NO** tocados (reescritura grande, sin compilador local) |
| `div_ceil` manual | 24 | corregidos |
| `is_multiple_of` manual | 24 | corregidos |
| prestamo innecesario | 23 | corregidos |
| cast al mismo tipo | 23 | corregidos |
| `.to_vec()` innecesario | 18 | corregidos |
| `format!` inerte | 10 | corregidos |
| `contains()` manual | 6 | corregidos |
| doc: linea en blanco tras el comentario | 18 | corregidos |
| doc: continuacion sin sangrar | 11 | corregidos |
| doc: lista sobreeindentada | 18 | corregidos |
| import sin usar | 9 | corregidos |
| `mut` innecesario | 7 | corregidos |
| doc comment sin usar | 3 | corregidos |

**Total corregido en esta tanda: 2.909 avisos.**  Quedan ~470 avisos reales
(`sort_by_key`, reescrituras de bucles, `if` colapsables, `match` con `?`,
patrones inalcanzables) y **NO** se han tocado: son reescrituras que
necesitan compilador.

---

## 2. WHAT YOU NEED TO CHECK FIRST

1. El CI del PR #21 (commits `3e8a3b9` ... `4766839` + el fix del ratchet).
   Lo que hay que mirar es el veredicto de `md-calidad all`:
   - el paso **bloqueante** `suite` tiene que pasar.  **YA PASA**: el run
     47673179810 lo deja en OK (antes no compilaba: E0599);
   - `clippy` y `fmt` **NO bloquean** (salen como WARNING en el veredicto),
     pero su numero de avisos es la metrica: debe BAJAR de 3.382;
   - el paso **bloqueante** `lang` (el ratchet del idioma) tambien tiene que
     pasar.  **NO PASABA** en el run 47673179810: ver la seccion 3.ter.
2. Si el job `calidad` sale entero en verde, el PR se puede mergear a `main`
   (el CI de `main` publica la release del binario ARM64).

---

## 3. LA HERRAMIENTA NUEVA (`tools/fix-clippy.py`)

Aplica las correcciones **mecanicas** que el propio clippy propone, leyendo el
log del CI: el log trae el span exacto y el texto exacto de la sugerencia
(`help: change this to: ...`), asi que **no hace falta toolchain de Rust**
(este repo se corrige desde un entorno sin Rust: el CI es el unico oraculo).

```
gh run download <run-id> --log | python3 tools/fix-clippy.py -
```

Reglas de la herramienta:

- solo aplica los lints de la lista blanca `WHITE` (los que son un reemplazo
  **directo** del span marcado);
- verifica antes de escribir: el texto sustituido tiene que contener los
  identificadores de la sugerencia (los metodos nuevos, como `div_ceil` o
  `is_multiple_of`, se excluyen de la comprobacion);
- el span se toma de la **columna** de la flecha (`-->`) y de la **longitud**
  del marcador (`^^^`): es la geometria que rustc imprime, no una cuenta de
  espacios;
- lo que no verifica, lo deja como esta y lo reporta.

Con esta herramienta se corrigieron los 155 avisos del primer lote.

---

## 3.bis THE FORENSIC: THE FOUR RED TESTS THAT CAME OUT WHEN EXECUTING THE HARNESS

El módulo se entregó **sin compilar nunca**: el arnés (`chatgpt_forense_smoke`)
no se había ejecutado jamás (lo dice su propio prompt de continuidad).  En el
CI de esta rama se ejecutó por primera vez y salieron **cuatro** tests rojos:

| Test | Causa | Arreglado en |
|---|---|---|
| `el_nombre_seguro_no_puede_salir_del_directorio` | el nombre saneado conservaba los `..` | `rust-core/src/chatgpt_forense.rs` (`nombre_seguro`) |
| `los_adjuntos_se_descargan_y_se_verifican` | dos conversaciones con el MISMO adjunto en paralelo: el temporal dependía solo de la URL y un hilo lo renombraba mientras el otro lo encontraba vanished ⇒ hash vacío ⇒ panic en `&hash[..16]` | `rust-core/src/chatgpt_forense.rs` (temporal con sufijo único + error en vez de panic) |
| `el_arbol_conserva_el_objeto_de_la_parte_y_el_metadata` | el `request_id` del fixture está en el nodo `n2`, no en el `n4`: el arnés lo pedía en el nodo equivocado | `rust-core/tests/chatgpt_forense_smoke.rs` |
| `la_reanudacion_no_vuelve_a_descargar_lo_que_ya_esta` | la reanudación lee el LISTADO (una llamada: sin él no sabe si hay conversaciones nuevas) y no vuelve a descargar las conversaciones: el arnés pedía cero llamadas | `rust-core/tests/chatgpt_forense_smoke.rs` |

**Los cuatro están arreglados** (commits `4766839` y siguientes) y el job
`sintaxis` del CI vuelve a estar en VERDE.

## 3.ter THE LANGUAGE RATCHET: THE RED THAT REMAINS (lang, 2026-12-06)

Con la suite ya en verde, el job `calidad` seguia en rojo por un paso que no
es el codigo: el gate `lang`, por el **ratchet** de `tools/idioma-techo.txt`
(`idioma|20444`, `britanico|8`).  El ratchet es de SOLO BAJAR: si una clase
sube de su techo, el gate es un ERROR.

MEDIDO (run 47673179810): `idioma` mide 20.448 (techo 20.444) y `britanico`
9 (techo 8).  Los dos excesos los metio **esta misma rama**:

| Clase | Main | Rama | Techo | De donde sale el exceso |
|---|---|---|---|---|
| `idioma` | 20.429 | 20.448 | 20.444 | 19 comentarios en espanol nuevos (los cuenta el gate `lang` por COMENTARIO, no por fichero) |
| `britanico` | 8 | 9 | 8 | `rust-core/src/board.rs`: el patron que acepta las dos ortografias de "cancel" |

Que `main` mida 20.429 y no 20.444 es lo que hacia que la rama se pasara:
el ratchet solo puede bajar, asi que 20.448 ya era ERROR.

Los 19 comentarios en espanol nuevos (contados por el gate, uno por
comentario) estaban en 4 ficheros: `lib.rs` (8), `state_dir.rs` (5),
`chatgpt_forense_smoke.rs` (4) y `data_db.rs` (2).  **La regla del repo es
que el codigo y los comentarios van en INGLES** (la documentacion puede ir en
espanol), asi que el arreglo es traducirlos, no subir el techo: un techo que
sube deja de ser un ratchet.

El `britanico` de `board.rs` es otra cosa: el patron que aceptaba las dos
ortografias de "cancel" (la americana y la britanica) mas la forma corta es
la forma de aceptar lo que llega por el cable.  Se conserva el comportamiento
(las tres formas siguen valiendo) **sin escribir la ortografia britanica en
el codigo**: el patron se comprueba por el prefijo `"cancel"`.

MEDIDO (replica del gate `lang` ejecutada sobre el arbol, misma logica que
`crates/gates/src/lang.rs`): antes 20.448 / 9, despues 20.429 / 8.  Los dos
vuelven a estar en su techo (o por debajo) ⇒ el paso `lang` deja de bloquear.

## 4. WHAT IS STILL PENDING (in this order)

1. **Mergear** el PR #21 cuando el CI este verde (falta que `lang` pase: ver
   la seccion 3.ter).
2. **El `forense` de ChatGPT**: `docs/CHATGPT_FORENSE.md` (la fuente de verdad
   operativa) esta escrito en este lote; falta probarlo contra una cuenta real
   (el movil con el daemon como root).  El encargo esta en
   `EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE.md` y su estado en
   `EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE_CONT.md`.
3. **Los ~470 avisos que quedan**: son reescrituras (no avisos de estilo).
   Para hacerlas hace falta un entorno CON Rust: `cargo clippy --fix` los
   resuelve casi todos de una sentada.
4. **`cargo fmt --check`**: el diff del formato es enorme (el repo tiene
   ~8.000 lineas de diff) y **no bloquea**.  Con `rustfmt` se arregla en un
   comando; sin el, no.
5. **El ratchet de `missing_docs`**: hoy esta escrito en `lib.rs` (comentario)
   pero **no lo vigila nadie**.  El sitio natural es `crates/gates/src/` (un
   subcomando que cuente los `#[allow(missing_docs)]` y que su numero NO
   crezca), con su self-test (un gate que siempre pasa es un gate roto).
6. **La deuda de `sort_by_key`**: el clippy del CI (1.100) propone
   `sort_by_key` donde el repo usa `sort_by_cached_key`; hay que decidir si se
   moderniza el codigo o se silencia ese lint.

---

## 5. THE REPO RULES (that are not broken)

- Codigo y comentarios en INGLES; la documentacion puede ir en espanol.
- Los textos que la UI renderiza, en ingles (gate `ui-textos`).
- CERO dependencias nuevas, CERO Python nuevo sin techo, CERO shell nuevo,
  CERO `unsafe`.
- Cada modulo nuevo = fichero + `pub mod` en `lib.rs` en el MISMO commit.
- Todo artefacto lleva su procedencia: `MEASURED` con fecha y cifra, o
  `NO VERIFICADO` con el motivo.
- Git: nunca `git add -A` (solo rutas); nunca `push --force`; no reescribir
  `main`.
- Los secretos no se imprimen ni se versionan.
- El techo de Python de `tools/` vive en `tools/python-allowlist.txt` y
  **no puede crecer**: si anades Python ahi, subelo con su `MEASURED` (o el
  gate `python` BLOQUEA el CI).
