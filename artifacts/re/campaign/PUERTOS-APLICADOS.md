# Puertos ya aplicados (codigo dentro de MegaDaemon)

Registro de los puertos de la campana que ya estan **trasplantados, adaptados y testados** en el repo. Un puerto entra aqui cuando: (1) el codigo esta en `rust-core/src/` (o `crates/`), (2) tiene su test, y (3) hay un commit con SHA.

Cada agente anade su fila. El estado del repo es lo que manda: si un commit se revierte o se rehace, se actualiza la fila.

## Tabla de puertos aplicados

| Fecha | Repo upstream | Fichero upstream (simbolo) | Modulo destino | Commit | Test | Mecanica |
|---|---|---|---|---|---|---|
| 2026-12-04 | mateusz-szczyrzyca/team-agents | `crates/agent-core/src/plan/judge.rs` (`JudgementState`, `steps_to_judge`, `check_run`, `refuse_command`) | `rust-core/src/juzgo_pasos.rs` (nuevo) + `pub mod` en `rust-core/src/lib.rs` | `65539fe` | 15 tests en verde (crate aislado) | copia + atribucion (MIT) |

## Que se trasplanto en el puerto 65539fe

- Origen: `crates/agent-core/src/plan/judge.rs` (149 lineas, MIT) -> `rust-core/src/juzgo_pasos.rs` (391 lineas con tests).
- Se conserva: los tres veredictos (`Confirmado` / `Declarado` / `Discrepancia`), la seleccion de pasos a juzgar (nuevo, no terminado antes, sin veredicto, discrepancia previa o contenido cambiado) y la comparacion de comando rechazado **por palabras completas** (`git push` rechaza `git push --force` pero no `git pushx`).
- Se adapta: el upstream ata su logica a los tipos `Plan`/`Step`/`ItemId`/`Check` de su repo; aqui se define el trait `Paso` (`id`, `estado`, `huella`, `chequeo`) para que lo alimente cualquier plan de MegaDaemon (delegacion, tareas, skills). Los nombres y los comentarios van en castellano, como el resto de `rust-core/src/`.
- Se anade lo que MegaDaemon necesita y el upstream no tenia: `ejecucion_chequeo` decide que se hace con la comprobacion (en linea / rechazada / desactivada / ejecutar con limite), que es exactamente lo que el motor de delegacion (`delegate.rs`) necesita para no inflar la EWMA de calidad con pasos nunca comprobados.
- Validacion: `rustfmt --edition 2021 --check` limpio y 15/15 tests en verde en crate aislado (`/workspace/.iso-juzgo`, `flock /workspace/.cargo.lock`, `cargo test --offline --lib`). **El crate real `rust-core` no se ha compilado aqui**: el nodo tiene 2 CPU y 3 GB sin swap y compilarlo tumba el nodo por OOM; lo tiene que compilar el root.

## Reglas para anadir una fila

- Rutas exactas: `git add <fichero>` y `git commit -- <rutas exactas>`. Nada de `git add -A`.
- Modulo nuevo => el `pub mod` y el fichero van en el **mismo commit**, o el crate no compila para nadie.
- Si `lib.rs` lo estan editando otros agentes, stages **solo tu linea** sobre la version de HEAD (`git show HEAD:rust-core/src/lib.rs` + parche + `git hash-object` + `git update-index --cacheinfo`) y comprueba `git diff --cached --name-only` antes de commitear.
- Si el modulo destino es compartido, mete la pieza en un **modulo nuevo propio** y conectalo desde el compartido: no edites a lo bruto el fichero de otro.
- Test obligatorio: uno que falle antes del puerto y pase despues.