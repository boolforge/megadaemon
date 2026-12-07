//! Durable shift log: what was being done when the process
//! se murio, para poder RETOMARLO en vez de repetirlo a ciegas.
//!
//! ORIGEN (campaña de ingenieria inversa, tanda 3):
//! `nanocodexyz/nanocode`, `crates/core/turnlog/src/fold.rs` —
//! `Checkpoint`, `Event`, `OpenCall`, `Segment`, y el `fold` que
//! Reconstructs the shift status from the log.
//! DESTINO: `rust-core/src/agent_loop.rs`.
//!
//! THE IDEA (what is transplanted): the durability of a turn is not a
//! "checkpoint" at the end: it is a LOG APPEND-ONLY where each call to the model
//! and each tool call is written. By folding that log we know:
//!
//! * which calls were OPEN (announced and never closed): they are the ones that
//!   el proceso no pudo terminar;
//! * if the log has JUMPS in the sequence (a process died in the middle of
//! writing, or the log was truncated): then the status is unreliable and cannot be
//!   reanuda solo;
//! * what was the LAST CHECKPOINT (revision + payload) that was saved, for
//!   devolver el motor a ese estado.
//!
//! Why it matters: today the daemon loses its turn. A process that dies
//! while the agent was running a tool the shift starts again, and a
//! herramienta con efecto (escribir, mandar, ejecutar) se aplica DOS veces.
//! With the log, the daemon knows that the call was in flight and that the
//! You have to CHECK before repeating it.
//!
//! ADAPTATION: the upstream saves the log in SQLite with sealed pages and
//! plegado con `serde_json`; aqui el log es un fichero de texto append-only
//! (one line per record) and the folding is in memory. The line format
//! es: `tipo campo... payload`, donde el payload es el resto de la linea
//! (a single line: whoever uses it can encode line breaks).
//!
//! ESTE MODULO NO EDITA `agent_loop.rs`: es pieza propia; el modulo
//! compartido la llama.

use std::fmt;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;

/// Effect class of a call: decides if it can be repeated without further ado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Efecto {
    /// Solo lee: repetirla es idempotente.
    Lectura,
    /// Writes to disk or state: repeating can duplicate.
    Escritura,
    /// Touch the net: repeating it can charge you twice.
    Red,
    /// Launch a process: repeating it can do the job twice.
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

    /// Read the effect from your text.
    pub fn desde_texto(texto: &str) -> Option<Efecto> {
        match texto {
            "lectura" => Some(Efecto::Lectura),
            "escritura" => Some(Efecto::Escritura),
            "red" => Some(Efecto::Red),
            "proceso" => Some(Efecto::Proceso),
            _ => None,
        }
    }

    /// Yes the call can be repeated as is.
    ///
    /// Only the readings: everything else, if repeated without checking, can
    /// do the job twice.
    pub fn repetible(self) -> bool {
        matches!(self, Efecto::Lectura)
    }
}

/// A logbook record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Registro {
    /// An event of the turn (what the model did, a warning, a phase change).
    Evento {
        /// Numero de secuencia (monotono).
        seq: u64,
        /// Time of the event (milliseconds from the epoch).
        at: u64,
        /// Turno al que pertenece, si se sabe.
        turno: Option<String>,
        /// Contenido del evento (texto opaco).
        payload: String,
    },
    /// Una llamada a herramienta ANUNCIADA: todavia no ha vuelto.
    Llamada {
        /// Numero de secuencia.
        seq: u64,
        /// Turno al que pertenece, si se sabe.
        turno: Option<String>,
        /// Nombre de la herramienta.
        herramienta: String,
        /// What effect does the call have?
        efecto: Efecto,
        /// Entrada de la llamada (texto opaco).
        payload: String,
    },
    /// Una llamada a herramienta CERRADA: repite el `seq` de la apertura.
    Cierre {
        /// Sequence number of the call that is closed.
        seq: u64,
        /// Turno al que pertenece, si se sabe.
        turno: Option<String>,
        /// Nombre de la herramienta.
        herramienta: String,
        /// Salida de la llamada (texto opaco).
        payload: String,
    },
    /// Engine status saved with a service.
    Checkpoint {
        /// Checkpoint review (grows with each save).
        revision: u64,
        /// Estado guardado (texto opaco).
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
/// Devuelve `None` si la linea esta vacia (se ignora). Devuelve error si la
/// line has a type or number that is not understood: a log that is not
/// entiende NO se puede reanudar.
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

/// Error de la bitacora.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// One line cannot be understood: the log is corrupted.
    LineaInvalida {
        /// The line that could not be read.
        numero: String,
        /// Because it couldn't be read.
        motivo: String,
    },
    /// Fallo de disco.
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

/// Un rango contiguo de numeros de secuencia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    /// Primer numero del rango.
    pub first: u64,
    /// Ultimo numero del rango.
    pub last: u64,
}

/// A call that was announced and never closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlamadaAbierta {
    /// Numero de secuencia de la llamada.
    pub seq: u64,
    /// Turno al que pertenece, si se sabe.
    pub turno: Option<String>,
    /// Nombre de la herramienta.
    pub herramienta: String,
    /// What effect does the call have?
    pub efecto: Efecto,
    /// Entrada de la llamada (texto opaco).
    pub entrada: String,
}

/// El ultimo checkpoint guardado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkpoint {
    /// Revision del checkpoint.
    pub revision: u64,
    /// Estado guardado (texto opaco).
    pub payload: String,
}

/// What state is the shift in after folding the logbook?
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estado {
    /// There is nothing in the log.
    SinTurno,
    /// The shift progresses normally.
    EnCurso,
    /// The shift can be resumed, but there is a call in flight that must be
    /// CHECK before repeating.
    Reanudable,
    /// El turno se cerro limpio.
    Terminado,
    /// The log has jumps: the status is unreliable and does not resume itself.
    Degradado,
}

/// The status of the shift that comes out of folding the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EstadoTurno {
    /// Ultimo numero de secuencia visto.
    pub ultimo_seq: u64,
    /// Rangos contiguos de secuencia.
    pub segmentos: Vec<Segment>,
    /// Missing ranges in the sequence (the log was short).
    pub huecos: Vec<Segment>,
    /// Llamadas que quedaron en vuelo.
    pub llamadas_abiertas: Vec<LlamadaAbierta>,
    /// Ultimo checkpoint guardado.
    pub ultimo_checkpoint: Option<Checkpoint>,
    /// Estado del turno.
    pub estado: Estado,
}

/// Folds the log records into the shift status.
///
/// Es la parte que se trasplanta del `fold` del upstream: reconstruye el
/// status from the log, without looking at anything else.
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
                // The closing repeats the seq of the opening: it closes by seq and,
                // si no coincide, por herramienta y turno.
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

/// Parte una lista de numeros en rangos contiguos y en huecos.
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

/// Adds a record to the log and downloads it to disk.
///
/// El `fsync` no es opcional: la utilidad de la bitacora es precisamente
/// that survives the death of the process, so a record that is not in
/// disco no cuenta.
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

/// Reads the log from a file and displays the shift status.
///
/// An illegible line makes the entire reading fail: a half log is
/// avisa, no se ignora.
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
