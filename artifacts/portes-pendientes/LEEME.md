# Puertos APARCADOS: piezas validadas que aun NO estan cableadas

Regla del root (2026-12-04): primero el CI verde, luego mas modulos. Despues
el root cambio de idea: "integra todos los modulos, pero con cuidado de no
saturar". Asi que esta carpeta se va vaciando a medida que sus piezas entran
en el crate.

## Estado

- `bitacora_turno.rs`: INTEGRADO en `rust-core/src/bitacora_turno.rs` con su
  `pub mod` en el mismo commit (commit 9778e58d -> el de integracion que
  sigue a este texto). Destino: `rust-core/src/agent_loop.rs`.
  Upstream: `nanocodexyz/nanocode`, `crates/core/turnlog/src/fold.rs`
  (`Checkpoint`, `Event`, `OpenCall`, `Segment`).
  Idea: el turno se registra en un log append-only. Al plegarlo se sabe que
  llamadas quedaron EN VOLO (y si tienen efecto, no se repiten a ciegas), si la
  secuencia tiene SALTOS el turno queda DEGRADADO y no se reanuda solo, y el
  ULTIMO CHECKPOINT (revision) es el estado al que se vuelve.
  Validacion: 13 tests propios en verde en el crate aislado, `rustfmt --edition
  2021 --check` limpio, `cargo clippy` sin avisos y 7/7 mutaciones detectadas.

## Como cablear una pieza aparcada

Mover el fichero a `rust-core/src/<modulo>.rs` y anadir `pub mod <modulo>;`
en `rust-core/src/lib.rs` EN EL MISMO COMMIT, con el indice temporal (la linea
propia sobre HEAD, nunca el lib.rs del arbol de trabajo).
