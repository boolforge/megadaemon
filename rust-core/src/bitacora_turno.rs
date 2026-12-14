//! Durable turn log: what was being done when the process
//! died, so it can be RESUMED instead of blindly repeated.
//!
//! ORIGIN (reverse engineering campaign, batch 3):
//! `nanocodexyz/nanocode`, `crates/core/turnlog/src/fold.rs` —
//! `Checkpoint`, `Event`, `OpenCall`, `Segment`, and the `fold` that
//! reconstructs the turn state from the log.
//! TARGET: `rust-core/src/agent_loop.rs`.
//!
//! THE IDEA (what is transplanted): turn durability is not a
//! "checkpoint" at the end: it is an APPEND-ONLY LOG where every model call
//! and every tool call is written. By folding that log we know:
//!
//! * which calls were OPEN (announced and never closed): those are the ones
//!   the process could not finish;
//! * whether the log has GAPS in the sequence (a process died mid-write,
//!   or the log was truncated): then the state is unreliable and cannot
//!   auto-resume;
//! * what the LAST CHECKPOINT (revision + payload) saved was, to
//!   restore the engine to that state.
//!
//! Why it matters: today the daemon loses its turn. A process that dies
//! while the agent was running a tool restarts the turn, and a tool
//! with side effects (write, send, execute) is applied TWICE.
//! With the log, the daemon knows the call was in flight and
//! must CHECK before repeating it.
//!
//! ADAPTATION: upstream stores the log in SQLite with sealed pages and
//! folding via `serde_json`; here the log is an append-only text file
//! (one line per record) and folding happens in memory. The line format
//! is: `type field... payload`, where payload is the rest of the line
//! (a single line: callers can encode line breaks).
//!
//! THIS MODULE DOES NOT EDIT `agent_loop.rs`: it is a standalone piece; the
//! shared module calls it.

use std::fmt;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;

/// Effect class of a call: decides if it can be repeated without further ado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Efecto {
    /// Read-only: repeating it is idempotent.
    Lectura,
    /// Writes to disk or state: repeating can duplicate.
    Escritura,
    /// Touches the network: repeating it can charge twice.
    Red,
    /// Launches a process: repeating it can do the job twice.
    Proceso,
}

impl Efecto {
    /// Text with which it is written in the log.
    pub fn texto(self) -> &'static str {
        match self {
            Efecto::Lectura => "lectura",
            Efecto::Escritura => "escritura",
            Efecto::Red => "red",
            Efecto::Proceso => "proceso",
        }
    }

    /// Reads the effect from its text.
    pub fn desde_texto(texto: &str) -> Option<Efecto> {
        match texto {
            "lectura" => Some(Efecto::Lectura),
            "escritura" => Some(Efecto::Escritura),
            "red" => Some(Efecto::Red),
            "proceso" => Some(Efecto::Proceso),
            _ => None,
        }
    }

    /// Whether the call can be repeated as-is.
    ///
    /// Only reads: everything else, if repeated without checking, can
    /// do the job twice.
    pub fn repetible(self) -> bool {
        matches!(self, Efecto::Lectura)
    }
}

/// A logbook record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Registro {
    /// A turn event (what the model did, a warning, a phase change).
    Evento {
        /// Sequence number (monotonic).
        seq: u64,
        /// Event timestamp (milliseconds since epoch).
        at: u64,
        /// Turn it belongs to, if known.
        turno: Option<String>,
        /// Event content (opaque text).
        payload: String,
    },
    /// An ANNOUNCED tool call: it has not returned yet.
    Llamada {
        /// Sequence number.
        seq: u64,
        /// Turn it belongs to, if known.
        turno: Option<String>,
        /// Tool name.
        herramienta: String,
        /// What effect does the call have?
        efecto: Efecto,
        /// Call input (opaque text).
        payload: String,
    },
    /// A CLOSED tool call: repeats the opening `seq`.
    Cierre {
        /// Sequence number of the call being closed.
        seq: u64,
        /// Turn it belongs to, if known.
        turno: Option<String>,
        /// Tool name.
        herramienta: String,
        /// Call output (opaque text).
        payload: String,
    },
    /// Saved engine state with a revision.
    Checkpoint {
        /// Checkpoint revision (grows with each save).
        revision: u64,
        /// Saved state (opaque text).
        payload: String,
    },
}

/// How to write a record on one line.
fn linea(registro: &Registro) -> String {
    match registro {
        Registro::Evento {
            seq,
            at,
            turno,
            payload,
        } => format!(
            "evento {} {} {} {}",
            seq,
            at,
            turno.as_deref().unwrap_or("-"),
            payload
        ),
        Registro::Llamada {
            seq,
            turno,
            herramienta,
            efecto,
            payload,
        } => format!(
            "llamada {} {} {} {} {}",
            seq,
            turno.as_deref().unwrap_or("-"),
            herramienta,
            efecto.texto(),
            payload
        ),
        Registro::Cierre {
            seq,
            turno,
            herramienta,
            payload,
        } => format!(
            "cierre {} {} {} {}",
            seq,
            turno.as_deref().unwrap_or("-"),
            herramienta,
            payload
        ),
        Registro::Checkpoint { revision, payload } => {
            format!("checkpoint {} {}", revision, payload)
        }
    }
}

/// Read a one-line record.
///
/// Returns `None` if the line is empty (ignored). Returns an error if the
/// line has an unrecognized type or number: a log that cannot be
/// understood CANNOT be resumed.
fn leer_linea(texto: &str) -> Result<Option<Registro>, Error> {
    let texto = texto.trim_end_matches(['\r', '\n']);
    if texto.trim().is_empty() {
        return Ok(None);
    }
    let (tipo, resto) = match texto.split_once(' ') {
        Some((tipo, resto)) => (tipo, resto),
        None => (texto, ""),
    };
    let campos: Vec<&str> = resto.splitn(6, ' ').collect();
    let error_num = |que: &str| Error::LineaInvalida {
        numero: texto.to_string(),
        motivo: format!("{que} cannot be read"),
    };
    match tipo {
        "evento" => {
            if campos.len() < 4 {
                return Err(error_num("the event"));
            }
            let seq = campos[0]
                .parse::<u64>()
                .map_err(|_| error_num("el evento"))?;
            let at = campos[1]
                .parse::<u64>()
                .map_err(|_| error_num("el evento"))?;
            let turno = if campos[2] == "-" {
                None
            } else {
                Some(campos[2].to_string())
            };
            let payload = campos[3..].join(" ");
            Ok(Some(Registro::Evento {
                seq,
                at,
                turno,
                payload,
            }))
        }
        "llamada" => {
            if campos.len() < 5 {
                return Err(error_num("the call"));
            }
            let seq = campos[0]
                .parse::<u64>()
                .map_err(|_| error_num("la llamada"))?;
            let turno = if campos[1] == "-" {
                None
            } else {
                Some(campos[1].to_string())
            };
            let efecto = Efecto::desde_texto(campos[3]).ok_or_else(|| error_num("el efecto"))?;
            let payload = campos[4..].join(" ");
            Ok(Some(Registro::Llamada {
                seq,
                turno,
                herramienta: campos[2].to_string(),
                efecto,
                payload,
            }))
        }
        "cierre" => {
            if campos.len() < 4 {
                return Err(error_num("the close"));
            }
            let seq = campos[0]
                .parse::<u64>()
                .map_err(|_| error_num("el cierre"))?;
            let turno = if campos[1] == "-" {
                None
            } else {
                Some(campos[1].to_string())
            };
            let payload = campos[3..].join(" ");
            Ok(Some(Registro::Cierre {
                seq,
                turno,
                herramienta: campos[2].to_string(),
                payload,
            }))
        }
        "checkpoint" => {
            if campos.len() < 2 {
                return Err(error_num("the checkpoint"));
            }
            let revision = campos[0]
                .parse::<u64>()
                .map_err(|_| error_num("el checkpoint"))?;
            let payload = campos[1..].join(" ");
            Ok(Some(Registro::Checkpoint { revision, payload }))
        }
        _ => Err(Error::LineaInvalida {
            numero: texto.to_string(),
            motivo: "unknown record type".to_string(),
        }),
    }
}

/// Log error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// A line cannot be understood: the log is corrupted.
    LineaInvalida {
        /// The line that could not be read.
        numero: String,
        /// Why it could not be read.
        motivo: String,
    },
    /// Disk failure.
    Sistema(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::LineaInvalida { numero, motivo } => {
                write!(f, "linea ilegible ({motivo}): {numero}")
            }
            Error::Sistema(causa) => write!(f, "fallo de la bitacora: {causa}"),
        }
    }
}

impl std::error::Error for Error {}

/// A contiguous range of sequence numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    /// First number in the range.
    pub first: u64,
    /// Last number in the range.
    pub last: u64,
}

/// A call that was announced and never closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlamadaAbierta {
    /// Sequence number of the call.
    pub seq: u64,
    /// Turn it belongs to, if known.
    pub turno: Option<String>,
    /// Tool name.
    pub herramienta: String,
    /// What effect does the call have?
    pub efecto: Efecto,
    /// Call input (opaque text).
    pub entrada: String,
}

/// The last saved checkpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkpoint {
    /// Checkpoint revision.
    pub revision: u64,
    /// Saved state (opaque text).
    pub payload: String,
}

/// What state is the turn in after folding the log?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estado {
    /// There is nothing in the log.
    SinTurno,
    /// The turn is progressing normally.
    EnCurso,
    /// The turn can be resumed, but there is an in-flight call that must be
    /// CHECKED before repeating.
    Reanudable,
    /// The turn closed cleanly.
    Terminado,
    /// The log has gaps: the state is unreliable and will not auto-resume.
    Degradado,
}

/// The turn state produced by folding the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EstadoTurno {
    /// Last sequence number seen.
    pub ultimo_seq: u64,
    /// Contiguous sequence ranges.
    pub segmentos: Vec<Segment>,
    /// Missing ranges in the sequence (the log was truncated).
    pub huecos: Vec<Segment>,
    /// Calls that remained in flight.
    pub llamadas_abiertas: Vec<LlamadaAbierta>,
    /// Last saved checkpoint.
    pub ultimo_checkpoint: Option<Checkpoint>,
    /// Turn state.
    pub estado: Estado,
}

/// Folds the log records into the turn state.
///
/// This is the part transplanted from upstream's `fold`: it reconstructs the
/// state from the log, without looking at anything else.
pub fn plegar(registros: &[Registro]) -> EstadoTurno {
    let mut seqs: Vec<u64> = Vec::new();
    let mut abiertas: Vec<LlamadaAbierta> = Vec::new();
    let mut checkpoint: Option<Checkpoint> = None;

    for registro in registros {
        match registro {
            Registro::Evento { seq, .. } => seqs.push(*seq),
            Registro::Llamada {
                seq,
                turno,
                herramienta,
                efecto,
                payload,
            } => {
                seqs.push(*seq);
                abiertas.push(LlamadaAbierta {
                    seq: *seq,
                    turno: turno.clone(),
                    herramienta: herramienta.clone(),
                    efecto: *efecto,
                    entrada: payload.clone(),
                });
            }
            Registro::Cierre {
                seq,
                turno,
                herramienta,
                ..
            } => {
                seqs.push(*seq);
                // The close repeats the opening seq: it closes by seq and,
                // if it does not match, by tool and turn.
                if let Some(pos) = abiertas.iter().position(|abierta| abierta.seq == *seq) {
                    abiertas.remove(pos);
                } else if let Some(pos) = abiertas.iter().position(|abierta| {
                    abierta.herramienta == *herramienta && abierta.turno == *turno
                }) {
                    abiertas.remove(pos);
                }
            }
            Registro::Checkpoint { revision, payload } => {
                let nuevo = Checkpoint {
                    revision: *revision,
                    payload: payload.clone(),
                };
                let manda = match &checkpoint {
                    Some(actual) => nuevo.revision > actual.revision,
                    None => true,
                };
                if manda {
                    checkpoint = Some(nuevo);
                }
            }
        }
    }

    seqs.sort_unstable();
    seqs.dedup();
    let (segmentos, huecos) = cortar(&seqs);
    let ultimo_seq = seqs.last().copied().unwrap_or(0);

    let hay_efecto = abiertas.iter().any(|abierta| !abierta.efecto.repetible());
    let estado = if registros.is_empty() {
        Estado::SinTurno
    } else if !huecos.is_empty() {
        Estado::Degradado
    } else if hay_efecto {
        Estado::Reanudable
    } else if !abiertas.is_empty() {
        Estado::EnCurso
    } else {
        Estado::Terminado
    };

    EstadoTurno {
        ultimo_seq,
        segmentos,
        huecos,
        llamadas_abiertas: abiertas,
        ultimo_checkpoint: checkpoint,
        estado,
    }
}

/// Splits a list of numbers into contiguous ranges and gaps.
fn cortar(seqs: &[u64]) -> (Vec<Segment>, Vec<Segment>) {
    let mut segmentos = Vec::new();
    let mut huecos = Vec::new();
    let mut primero: Option<u64> = None;
    let mut anterior: Option<u64> = None;
    for seq in seqs {
        match (primero, anterior) {
            (None, _) => primero = Some(*seq),
            (Some(inicio), Some(prev)) => {
                if *seq != prev + 1 {
                    segmentos.push(Segment {
                        first: inicio,
                        last: prev,
                    });
                    huecos.push(Segment {
                        first: prev + 1,
                        last: *seq - 1,
                    });
                    primero = Some(*seq);
                }
            }
            (Some(_), None) => {}
        }
        anterior = Some(*seq);
    }
    if let (Some(inicio), Some(fin)) = (primero, anterior) {
        segmentos.push(Segment {
            first: inicio,
            last: fin,
        });
    }
    (segmentos, huecos)
}

/// Appends a record to the log and flushes it to disk.
///
/// `fsync` is not optional: the whole point of the log is precisely
/// that it survives process death, so a record that is not on
/// disk does not count.
pub fn anadir(fichero: &mut File, registro: &Registro) -> Result<(), Error> {
    let texto = format!("{}\n", linea(registro));
    fichero
        .write_all(texto.as_bytes())
        .map_err(|error| Error::Sistema(error.to_string()))?;
    fichero
        .flush()
        .map_err(|error| Error::Sistema(error.to_string()))?;
    fichero
        .sync_all()
        .map_err(|error| Error::Sistema(error.to_string()))?;
    Ok(())
}

/// Reads the log from a file and returns the turn state.
///
/// An unreadable line makes the entire read fail: a half-written log is
/// reported, not ignored.
pub fn leer(ruta: &Path) -> Result<EstadoTurno, Error> {
    let fichero = File::open(ruta).map_err(|error| Error::Sistema(error.to_string()))?;
    let lector = BufReader::new(fichero);
    let mut registros = Vec::new();
    for (indice, linea_texto) in lector.lines().enumerate() {
        let linea_texto = linea_texto.map_err(|error| Error::Sistema(error.to_string()))?;
        match leer_linea(&linea_texto) {
            Ok(None) => {}
            Ok(Some(registro)) => registros.push(registro),
            Err(Error::LineaInvalida { motivo, .. }) => {
                return Err(Error::LineaInvalida {
                    numero: format!("linea {}", indice + 1),
                    motivo,
                })
            }
            Err(error) => return Err(error),
        }
    }
    Ok(plegar(&registros))
}

/// Calls that CANNOT be repeated without checking first.
///
/// They are the ones that have an effect: if the process died with them in flight, the
/// daemon has to ask the tool if it has already been applied.
pub fn llamadas_a_reanudar(estado: &EstadoTurno) -> Vec<&LlamadaAbierta> {
    estado
        .llamadas_abiertas
        .iter()
        .filter(|abierta| !abierta.efecto.repetible())
        .collect()
}

/// If the shift can be resumed.
pub fn puede_reanudar(estado: &EstadoTurno) -> bool {
    matches!(estado.estado, Estado::EnCurso | Estado::Reanudable)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unique suffix within the run for temporary ones.
    fn sufijo() -> String {
        static CONTADOR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = CONTADOR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        format!("{}_{}", std::process::id(), n)
    }

    fn evento(seq: u64) -> Registro {
        Registro::Evento {
            seq,
            at: 1700000000,
            turno: Some("t1".to_string()),
            payload: "el modelo responde".to_string(),
        }
    }

    fn llamada(seq: u64, efecto: Efecto) -> Registro {
        Registro::Llamada {
            seq,
            turno: Some("t1".to_string()),
            herramienta: "read_file".to_string(),
            efecto,
            payload: "ruta: estado.json".to_string(),
        }
    }

    fn cierre(seq: u64) -> Registro {
        Registro::Cierre {
            seq,
            turno: Some("t1".to_string()),
            herramienta: "read_file".to_string(),
            payload: "contenido".to_string(),
        }
    }

    #[test]
    fn un_evento_marca_el_ultimo_seq() {
        let estado = plegar(&[evento(1), evento(2)]);
        assert_eq!(estado.ultimo_seq, 2);
        assert_eq!(estado.segmentos, vec![Segment { first: 1, last: 2 }]);
        assert!(estado.huecos.is_empty());
    }

    #[test]
    fn una_llamada_anunciada_y_no_cerrada_queda_abierta() {
        let estado = plegar(&[evento(1), llamada(2, Efecto::Lectura)]);
        assert_eq!(estado.llamadas_abiertas.len(), 1);
        assert_eq!(estado.llamadas_abiertas[0].herramienta, "read_file");
        assert_eq!(estado.estado, Estado::EnCurso);
    }

    #[test]
    fn una_llamada_cerrada_no_queda_abierta() {
        let estado = plegar(&[evento(1), llamada(2, Efecto::Lectura), cierre(2)]);
        assert!(estado.llamadas_abiertas.is_empty());
        assert_eq!(estado.estado, Estado::Terminado);
    }

    #[test]
    fn una_llamada_con_efecto_hace_el_turno_reanudable() {
        let estado = plegar(&[evento(1), llamada(2, Efecto::Escritura)]);
        assert_eq!(estado.estado, Estado::Reanudable);
        assert!(puede_reanudar(&estado));
        assert_eq!(llamadas_a_reanudar(&estado).len(), 1);
    }

    #[test]
    fn una_llamada_solo_lectura_se_puede_repetir() {
        let estado = plegar(&[evento(1), llamada(2, Efecto::Lectura)]);
        assert!(llamadas_a_reanudar(&estado).is_empty());
        assert_eq!(estado.estado, Estado::EnCurso);
    }

    #[test]
    fn un_hueco_en_la_secuencia_degrada_el_turno() {
        let estado = plegar(&[evento(1), evento(4)]);
        assert_eq!(estado.huecos, vec![Segment { first: 2, last: 3 }]);
        assert_eq!(estado.estado, Estado::Degradado);
        assert!(
            !puede_reanudar(&estado),
            "con la bitacora a medias no se reanuda solo"
        );
    }

    #[test]
    fn el_ultimo_checkpoint_manda() {
        let estado = plegar(&[
            Registro::Checkpoint {
                revision: 3,
                payload: "viejo".to_string(),
            },
            Registro::Checkpoint {
                revision: 7,
                payload: "nuevo".to_string(),
            },
        ]);
        let checkpoint = estado.ultimo_checkpoint.expect("hay checkpoint");
        assert_eq!(checkpoint.revision, 7);
        assert_eq!(checkpoint.payload, "nuevo");
    }

    #[test]
    fn un_checkpoint_mas_viejo_no_toma_el_mando() {
        let estado = plegar(&[
            Registro::Checkpoint {
                revision: 9,
                payload: "nuevo".to_string(),
            },
            Registro::Checkpoint {
                revision: 2,
                payload: "viejo".to_string(),
            },
        ]);
        let checkpoint = estado.ultimo_checkpoint.expect("hay checkpoint");
        assert_eq!(checkpoint.revision, 9);
    }

    #[test]
    fn una_bitacora_vacia_no_tiene_turno() {
        let estado = plegar(&[]);
        assert_eq!(estado.estado, Estado::SinTurno);
        assert!(!puede_reanudar(&estado));
    }

    #[test]
    fn la_bitacora_se_lee_de_un_fichero() {
        // The name takes a nonce PER RUN: with only PID, two processes
        // of the swarm (which share the /tmp of the node) end up on the same
        // directory and the test inherits the temporaries from the other run.
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let ruta =
            std::env::temp_dir().join(format!("md_bitacora_{}_{}_{}", nonce, sufijo(), "ok"));
        {
            let mut fichero = File::create(&ruta).expect("crea");
            anadir(&mut fichero, &evento(1)).expect("evento");
            anadir(&mut fichero, &llamada(2, Efecto::Escritura)).expect("llamada");
            anadir(&mut fichero, &cierre(2)).expect("cierre");
            anadir(&mut fichero, &evento(3)).expect("evento");
        }
        let estado = leer(&ruta).expect("lee");
        assert_eq!(estado.ultimo_seq, 3);
        assert!(estado.llamadas_abiertas.is_empty());
        assert_eq!(estado.estado, Estado::Terminado);
        let _ = std::fs::remove_file(&ruta);
    }

    #[test]
    fn una_linea_corrupta_se_rechaza() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let ruta = std::env::temp_dir().join(format!(
            "md_bitacora_mala_{}_{}_{}",
            nonce,
            sufijo(),
            "mala"
        ));
        std::fs::write(&ruta, "evento 1 2 t1 texto\nlinea sin tipo\n").expect("escribe");
        let resultado = leer(&ruta);
        assert!(
            matches!(resultado, Err(Error::LineaInvalida { .. })),
            "una bitacora ilegible se avisa, no se ignora"
        );
        let _ = std::fs::remove_file(&ruta);
    }

    #[test]
    fn el_registro_sobrevive_a_una_vuelta_por_el_texto() {
        let original = Registro::Llamada {
            seq: 7,
            turno: Some("t2".to_string()),
            herramienta: "shell".to_string(),
            efecto: Efecto::Proceso,
            payload: "ls -la /data".to_string(),
        };
        let texto = linea(&original);
        let leido = leer_linea(&texto).expect("lee").expect("hay registro");
        assert_eq!(leido, original);
    }

    #[test]
    fn el_cierre_puede_llegar_sin_seq_coincidente() {
        let estado = plegar(&[
            llamada(2, Efecto::Lectura),
            Registro::Cierre {
                seq: 99,
                turno: Some("t1".to_string()),
                herramienta: "read_file".to_string(),
                payload: "contenido".to_string(),
            },
        ]);
        assert!(
            estado.llamadas_abiertas.is_empty(),
            "el cierre se empareja por herramienta y turno si el seq no coincide"
        );
    }
}
