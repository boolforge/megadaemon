//! El CORONEL de MegaDaemon: el diagnostico, la restauracion total y el
//! informe que se lleva el otro agente.
//!
//! QUE ES
//! ------
//! Un binario pequeno que ORQUESTA lo que ya existe:
//!
//!   * el diagnostico: `megadaemon-forense` (el Rust que sustituyo al
//!     `mddoctor` en C): el estado del sistema, el del daemon, el censo de
//!     los procesos y la clasificacion de los hallazgos;
//!   * la restauracion: las fases en el ORDEN que el movil necesita (parar
//!     el keeper antes que nada, porque el keeper es el que relanza al
//!     supervisor: ese fue el bug del "pastel de procesos", con 4
//!     supervisores, 5 cloudflared y `load1=58`);
//!   * el informe: `diagconn4agent-<fecha><hora>-formateado.txt`, con el
//!     LOG COMPLETO, las CREDENCIALES PARSEADAS y el diagnostico.
//!
//! POR QUE NO SE REIMPLEMENTA NADA
//! -------------------------------
//! El nucleo forense ya sabe leer el `/proc`, contar los procesos, matarlos
//! con SIGTERM y luego SIGKILL, reparar lo que se puede reparar sin riesgo,
//! reconectar el stack y clasificar los hallazgos.  El gate de los secretos
//! ya sabe lo que es una credencial.  El coronel solo pone el ORDEN y el
//! VEREDICTO: una sola pasada, un solo codigo de salida.

pub mod informe;
pub mod plan;

pub use plan::{Fase, Opciones, Resultado};
