# oldmanlearncode/rust-practive

- URL: https://github.com/oldmanlearncode/rust-practive
- License: ninguna (sin fichero LICENSE en el arbol) | Language: Rust | Stars: 0 | Last push: 2026-11-27
- Size: 84 files

## Que es

Un cuaderno de ejercicios de Rust: "practicar Rust con ejercicios de ChatGPT". El repositorio es
una coleccion de carpetas semanales (`week-02-10-26`, `week-06-11-26`, ...), cada una
con su propio crate (con su `Cargo.toml`) y sus modulos por concepto.
No es un producto: es un diario de aprendizaje. El README no existe (404); todo lo que sigue
procede de la estructura del arbol y de la superficie publica del codigo.

## Stack

- Rust puro, un crate por semana (`solution/Cargo.toml`) con `src/main.rs` y
  modulos por tema (`basics.rs`, `validation.rs`, `measurement.rs`, ...).
- CI en `.github/workflows/rust-exercises.yml`.
- Sin dependencias externas visibles en el muestreo.

## Arquitectura

El patron se repite cada semana con la misma forma: un modulo por concepto con funciones
pequenas y puras, y los tipos de dominio del ejercicio.

- `week-02-10-26/solution/src/measurement.rs`: `Measurement`, `temperature()`,
  `last_valid()`.
- `week-02-10-26/solution/src/thermostat.rs`: `Mode`, `Command`,
  `Thermostat`.
- `week-06-11-26/solution/src/basics.rs`: `replace_scalar()`,
  `first_duplicate()`, `swap_checked()`; `src/player.rs`: `State`,
  `Player`.
- `week-09-10-26/solution/src/basics.rs`: `label_at()`, `take_label()`,
  `unicode_prefix()`, `word_counts()`, `add_stock()`;
  `src/validation.rs`: `non_blank()`; `src/support/mod.rs`.
- `week-13-11-26/solution/src/basics.rs`: `Event`, `LogError`,
  `split_record()`, `longest_failure_run()`, `index_labels()`;
  `src/book.rs`: `LogBook`.
- `week-16-10-26/solution/src/basics.rs`: `parse_amount()`, `borrow_name()`,
  `parse_batch()`, `read_note()`; `src/validation.rs`: `non_blank()`,
  `non_blank_value()`.
- `week-20-11-26/solution/src/basics.rs`: `RenameError`, `longest_title()`,
  `join_titles()`, `rename_page()`.
- `week-27-11-26/solution/src/session.rs`: `Question`, `PracticeSession`.

## Las tres mejores ideas

1. **Una medida que puede ser invalida, y el sistema que se queda con la ultima valida.**
   `week-02-10-26/solution/src/measurement.rs` define `Measurement`,
   `temperature()` y `last_valid()`: la ultima lectura **valida**.
   Por que es buena: es el patron exacto de un sensor real (el termometro, el sensor de
   bateria, la lectura de un fichero de estado). Un sistema de medida ingenuo usa la ultima
   lectura aunque sea invalida y falla en el peor momento. Separar "leer" de "usar la ultima
   valida" es la diferencia entre ser robusto y no serlo.
   Donde esta: `week-02-10-26/solution/src/measurement.rs`.

2. **Validacion como funcion reutilizable, no como comprobacion dispersa.**
   `non_blank()` (semana 09), `non_blank()` y `non_blank_value()` (semana 16),
   `swap_checked()` y `RenameError` (semana 20): cada invariante tiene su funcion,
   con su error tipado (`LogError`, `RenameError`).
   Por que es buena: centralizar la validacion en funciones con nombre hace que el error sea
   **identificable** (no un string) y que la regla se reutilice. Es la misma disciplina que
   pide el proyecto MegaDaemon: APIs publicas en `serde_json::Value`, tolerantes, con
   `ok:false` y el motivo.
   Donde esta: los modulos `validation.rs` y las funciones de `basics.rs`.

3. **El ejercicio como maquina de estados con comandos explicitos.**
   `week-02-10-26/solution/src/thermostat.rs` (`Mode`, `Command`,
   `Thermostat`), `week-06-11-26/solution/src/player.rs` (`State`,
   `Player`) y `week-27-11-26/solution/src/session.rs` (`Question`,
   `PracticeSession`): un estado, unos comandos y un tipo que los aplica.
   Por que es buena: es el ejercicio mental mas transferable a un daemon: el estado del agente
   y del termostato se modelan igual. Y `week-13-11-26/solution/src/basics.rs`
   (`longest_failure_run()`) es, sin saberlo, el mismo problema que resuelve el motor de
   auto-mejora de MegaDaemon: encontrar la racha de fallos mas larga.
   Donde esta: `week-02-10-26/solution/src/thermostat.rs`,
   `week-13-11-26/solution/src/basics.rs`.

## Qué podría tomar MegaDaemon

- **Punto de integracion principal: `rust-core/src/power_policy.rs` y
  `rust-core/src/accelerator_policy.rs`.**
  La idea de la ultima lectura valida. Concreto: al leer el estado termico, la bateria o la
  frecuencia del movil, quedarse con la ultima lectura **valida** y descartar las corruptas,
  en vez de usar la ultima disponible. El proyecto ya declara que sysfs puede desaparecer en
  caliente y que todo debe degradar a un valor seguro: la "ultima valida" es la forma
  concreta de hacerlo sin inventar numeros.
  Ganancia: la politica energetica deja de degradarse con un dato roto.
- **Punto de integracion secundario: `rust-core/src/agent_mejora.rs`.**
  La idea de `longest_failure_run()`: no solo el error que mas se repite, sino la **racha**
  de fallos mas larga, que es la unidad de degradacion real de un sistema. Concreto: que la nota
  de aprendizaje diga "cinco tareas seguidas fallaron por lo mismo", que es informacion mucho mas
  accionable que "el error X salio 5 veces".
- **Tercero: `rust-core/src/agent_motor.rs`.**
  La idea del estado con comandos explicitos. Concreto: que el motor del agente exponga un enum
  de estado y un enum de comandos (no un setter de campos sueltos), de modo que las
  transiciones validas sean explicitas y verificables.
- **Alcance del puerto:** sin fichero LICENSE no hay cesion de derechos: el puerto es la REIMPLEMENTACION del comportamiento (200-400 lineas por idea) en los modulos destino del bloque de puerto; de las citas se toman la idea y los nombres, no el codigo.

**Puerto directo:**

Sin cesion de derechos: las lineas siguientes son el mapa de QUE reproducir y DONDE, no de fichero a copiar (reimplementacion de 200-400 lineas por idea).

- `week-02-10-26/solution/src/measurement.rs` (`Measurement, last_valid`) -> `rust-core/src/power_policy.rs`
- `week-13-11-26/solution/src/basics.rs` (`longest_failure_run`) -> `rust-core/src/agent_mejora.rs`
- `week-02-10-26/solution/src/thermostat.rs` (`Mode, Command, Thermostat`) -> `rust-core/src/agent_motor.rs`

## Riesgos

- **Sin fichero LICENSE en el arbol: no hay cesion de derechos, no hay permiso de copiar.** El puerto practico es reimplementar: 200-400 lineas por idea, tomando la idea y el comportamiento medido de los ficheros y simbolos citados.
- **Madurez:** 0 estrellas, 0 issues, creado el 2026-09-29. Cuaderno personal sin uso.
- **Riesgo de irrelevancia:** son ejercicios de Rust generados por ChatGPT. El codigo no es
  necesariamente correcto ni interesante; lo unico que se toma son tres **patrones de modelado**
  que, por casualidad, coinciden con problemas reales de un daemon.
- **Limites del analisis:** **el README no existe** (404), asi que la parte de "Que es" se ha
  deducido de la descripcion de GitHub y de la estructura del arbol. Se leyeron la superficie
  publica de 22 ficheros Rust de 84. No se leyeron las implementaciones ni los enunciados de
  los ejercicios (que estan en las carpetas, probablemente en README de cada semana). Todo lo
  que se afirma sobre el comportamiento es NO VERIFICADO.
