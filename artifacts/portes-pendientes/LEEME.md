# Puertos APARCADOS: piezas validadas que aun NO estan cableadas

Regla del root (2026-12-04): primero el CI verde, luego mas modulos. Despues
el root cambio de idea ("integra todos los modulos, pero con cuidado de no
saturar") y despues明确了 el criterio de idioma del propio repo
(`crates/gates/src/lang.rs`: `IDIOMA_PROYECTO = "en"`): codigo, comentarios y
NOMBRES DE FICHERO en ingles, y el renombrado UNO POR PUSH, con el CI
verificado entre push y push.

Los ficheros de aqui NO se compilan (estan fuera del crate) y NO son un
problema para el gate `higiene`, que BLOQUEA cuando un .rs vive en
`rust-core/src` sin su `pub mod`.

## Estado

Ya integrados (con su `pub mod` en el MISMO commit):
- `rust-core/src/transactional_delete.rs` (antes `borrado_transaccional.rs`),
  destino `rust-core/src/subagentes.rs`. 6 tests.
- `rust-core/src/quota_retry.rs` (antes `cuota_reintento.rs`), destino
  `rust-core/src/delegate.rs`. 6 tests.

Traducidos a ingles y APARCADOS (listos para entrar en el crate cuando el CI
esté verde, uno por push):
- `account_regime.rs` (antes `regimen_cuenta.rs`), destino
  `rust-core/src/quota_guard.rs`. 7 tests.
- `citation_digest.rs` (antes `citas_digest.rs`), destino
  `rust-core/src/agent_mejora.rs`. 8 tests.

## Como cablear una pieza aparcada

Mover el fichero a `rust-core/src/<modulo>.rs` y anadir `pub mod <modulo>;`
en `rust-core/src/lib.rs` EN EL MISMO COMMIT, con el indice temporal (la linea
propia sobre HEAD, nunca el lib.rs del arbol de trabajo) y el renombrado EN SU
SITIO (la linea nueva ocupa el hueco de la vieja) para no pelear con el resto
de la flota.
