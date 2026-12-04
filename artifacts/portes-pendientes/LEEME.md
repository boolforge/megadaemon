# Puertos APARCADOS: piezas validadas que aun NO estan cableadas

Regla del root (2026-12-04): no anadir mas modulos a `rust-core` hasta que
el CI este verde. Aqui se guardan las piezas que ya estan escritas, probadas y
con la mutacion comprobada, pero que todavia NO entran en el crate.

## bitacora_turno.rs (destino: `rust-core/src/agent_loop.rs`)

- Upstream: `nanocodexyz/nanocode`, `crates/core/turnlog/src/fold.rs`
  (`Checkpoint`, `Event`, `OpenCall`, `Segment`).
- Idea: el turno se registra en un log append-only. Al plegarlo se sabe que
  llamadas quedaron EN VOLO (y si tienen efecto, no se repiten a ciegas), si la
  secuencia tiene SALTOS el turno queda DEGRADADO y no se reanuda solo, y el
  ULTIMO CHECKPOINT (revision) es el estado al que se vuelve.
- Formato: una linea por registro (`tipo campo... payload`), `fsync` en cada
  anexion, plegado en memoria. Sin dependencias nuevas (solo `std`).
- Validacion: 13 tests propios en verde en el crate aislado, `rustfmt --edition
  2021 --check` limpio, `cargo clippy` sin avisos y 7/7 mutaciones detectadas
  (cada una hace caer su test).
- Como cablearlo cuando el root lo pida: mover el fichero a
  `rust-core/src/bitacora_turno.rs` y anadir `pub mod bitacora_turno;` en
  `rust-core/src/lib.rs` EN EL MISMO COMMIT, con el indice temporal (la linea
  propia sobre HEAD, nunca el lib.rs del arbol de trabajo).
