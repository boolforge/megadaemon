# CONTINUIDAD - calidad del repo (2026-12-06)

> Prompt de traspaso para el siguiente agente.  Todo lo que sigue esta
> **medido** (run del CI, log descargado) o marcado **NO VERIFICADO**.

Repo: https://github.com/boolforge/megadaemon - rama: `fix/calidad-y-forense`
- PR: #21 (a `main`).  **No se ha hecho merge**: el paso siguiente es el merge
cuando el CI de la rama este en verde.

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

## 2. LO QUE HAY QUE VERIFICAR PRIMERO

1. El CI del PR #21 (commits `3e8a3b9` ... `3dd12ac2`).  Lo que hay que
   mirar es el veredicto de `md-calidad all`:
   - el paso **bloqueante** `suite` tiene que pasar (antes no compilaba);
   - `clippy` y `fmt` **NO bloquean** (salen como WARNING en el veredicto),
     pero su numero de avisos es la metrica: debe BAJAR de 3.382.
2. Si `suite` sale verde, el PR se puede mergear a `main` (el CI de `main`
   publica la release del binario ARM64).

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

## 4. LO QUE SIGUE PENDIENTE (en este orden)

1. **Mergear** el PR #21 cuando el CI este verde.
2. **El `forense` de ChatGPT**: `docs/CHATGPT_FORENSE.md` (la fuente de verdad
   operativa) esta escrito en este lote; falta probarlo contra una cuenta real
   (el movil con el daemon como root).  El encargo esta en
   `docs/EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE.md` y su estado en
   `docs/EXTERNAL_AGENT_PROMPT_CHATGPT_FORENSE_CONT.md`.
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

## 5. LAS REGLAS DEL REPO (que no se rompen)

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
