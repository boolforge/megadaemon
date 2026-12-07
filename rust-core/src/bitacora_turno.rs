//! Bitacora durable del turno: lo que se estaba haciendo cuando el proceso
//! se murio, para poder RETOMARLO en vez de repetirlo a ciegas.
//!
//! ORIGEN (campaña de ingenieria inversa, tanda 3):
//! `nanocodexyz/nanocode`, `crates/core/turnlog/src/fold.rs` —
//! `Checkpoint`, `Event`, `OpenCall`, `Segment`, y el `fold` que
//! reconstruye el estado del turno a partir del log.
//! DESTINO: `rust-core/src/agent_loop.rs`.
//!
//! LA IDEA (lo que se trasplanta): la durabilidad de un turno no es un
//! "checkpoint" al final: es un LOG APPEND-ONLY donde cada llamada al modelo
//! y cada llamada a herramienta queda escrita. Al plegar ese log se sabe:
//!
//! * que llamadas estaban ABIERTAS (anunciadas y nunca cerradas): son las que
//!   el proceso no pudo terminar;
//! * si el log tiene SALTOS en la secuencia (un proceso murio a mitad de
//!   escritura, o el log se truncó): entonces el estado no es de fiar y no se
//!   reanuda solo;
//! * cual era el ULTIMO CHECKPOINT (revision + payload) que se guardo, para
//!   devolver el motor a ese estado.
//!
//! Por que importa: hoy el daemon pierde el turno. Un proceso que muere
//! mientras el agente corria una herramienta vuelve a empezar el turno, y una
//! herramienta con efecto (escribir, mandar, ejecutar) se aplica DOS veces.
//! Con la bitacora, el daemon sabe que la llamada estaba en vuelo y que la
//! tiene que COMPROBAR antes de repetirla.
//!
//! ADAPTACION: el upstream guarda el log en SQLite con paginas selladas y
//! plegado con `serde_json`; aqui el log es un fichero de texto append-only
//! (una linea por registro) y el plegado es en memoria. El formato de linea
//! es: `tipo campo... payload`, donde el payload es el resto de la linea
//! (una sola linea: quien lo usa puede codificar los saltos de linea).
//!
//! ESTE MODULO NO EDITA `agent_loop.rs`: es pieza propia; el modulo
//! compartido la llama.

use std::fmt;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;

/// Clase de efecto de una llamada: decide si se puede repetir sin mas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Efecto {
    /// Solo lee: repetirla es idempotente.
    Lectura,
    /// Escribe en disco o en el estado: repetirla puede duplicar.
    Escritura,
    /// Toca la red: repetirla puede cobrar dos veces.
    Red,
    /// Lanza un proceso: repetirla puede hacer el trabajo dos veces.
    Proceso,
}

impl Efecto {
    /// Texto con el que se escribe en la bitacora.
    pub fn texto(self) -> &'static str {
        match self {
            Efecto::Lectura => "lectura",
            Efecto::Escritura => "escritura",
            Efecto::Red => "red",
            Efecto::Proceso => "proceso",
        }
    }

    /// Lee el efecto desde su texto.
    pub fn desde_texto(texto: &str) -> Option<Efecto> {
        match texto {
            "lectura" => Some(Efecto::Lectura),
            "escritura" => Some(Efecto::Escritura),
            "red" => Some(Efecto::Red),
            "proceso" => Some(Efecto::Proceso),
            _ => None,
        }
    }

    /// Si la llamada se puede repetir tal cual.
    ///
    /// Solo las lecturas: todo lo demas, si se repite sin comprobar, puede
    /// hacer el trabajo dos veces.
    pub fn repetible(self) -> bool {
        matches!(self, Efecto::Lectura)
    }
}

/// Un registro de la bitacora.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Registro {
    /// Un evento del turno (lo que hizo el modelo, un aviso, un cambio de fase).
    Evento {
        /// Numero de secuencia (monotono).
        seq: u64,
        /// Momento del evento (milisegundos desde la epoca).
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
        /// Que efecto tiene la llamada.
        efecto: Efecto,
        /// Entrada de la llamada (texto opaco).
        payload: String,
    },
    /// Una llamada a herramienta CERRADA: repite el `seq` de la apertura.
    Cierre {
        /// Numero de secuencia de la llamada que se cierra.
        seq: u64,
        /// Turno al que pertenece, si se sabe.
        turno: Option<String>,
        /// Nombre de la herramienta.
        herramienta: String,
        /// Salida de la llamada (texto opaco).
        payload: String,
    },
    /// Estado del motor guardado con una revision.
    Checkpoint {
        /// Revision del checkpoint (crece con cada guardado).
        revision: u64,
        /// Estado guardado (texto opaco).
        payload: String,
    },
}

/// Como se escribe un registro en una linea.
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

/// Lee un registro de una linea.
///
/// Devuelve `None` si la linea esta vacia (se ignora). Devuelve error si la
/// linea tiene un tipo o un numero que no se entiende: una bitacora que no se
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
    /// Una linea no se puede entender: el log esta danado.
    LineaInvalida {
        /// La linea que no se pudo leer.
        numero: String,
        /// Por que no se pudo leer.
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

/// Una llamada que se anuncio y nunca se cerro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LlamadaAbierta {
    /// Numero de secuencia de la llamada.
    pub seq: u64,
    /// Turno al que pertenece, si se sabe.
    pub turno: Option<String>,
    /// Nombre de la herramienta.
    pub herramienta: String,
    /// Que efecto tiene la llamada.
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

/// En que estado queda el turno tras plegar la bitacora.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estado {
    /// No hay nada en la bitacora.
    SinTurno,
    /// El turno avanza con normalidad.
    EnCurso,
    /// El turno se puede retomar, pero hay una llamada en vuelo que hay que
    /// COMPROBAR antes de repetir.
    Reanudable,
    /// El turno se cerro limpio.
    Terminado,
    /// La bitacora tiene saltos: el estado no es de fiar y no se reanuda solo.
    Degradado,
}

/// El estado del turno que sale de plegar la bitacora.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EstadoTurno {
    /// Ultimo numero de secuencia visto.
    pub ultimo_seq: u64,
    /// Rangos contiguos de secuencia.
    pub segmentos: Vec<Segment>,
    /// Rangos que faltan en la secuencia (el log se corto).
    pub huecos: Vec<Segment>,
    /// Llamadas que quedaron en vuelo.
    pub llamadas_abiertas: Vec<LlamadaAbierta>,
    /// Ultimo checkpoint guardado.
    pub ultimo_checkpoint: Option<Checkpoint>,
    /// Estado del turno.
    pub estado: Estado,
}

/// Plega los registros de la bitacora en el estado del turno.
///
/// Es la parte que se trasplanta del `fold` del upstream: reconstruye el
/// estado a partir del log, sin mirar nada mas.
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
                // El cierre repite el seq de la apertura: se cierra por seq y,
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

/// Anade un registro a la bitacora y lo baja a disco.
///
/// El `fsync` no es opcional: la utilidad de la bitacora es precisamente
/// que sobreviva a la muerte del proceso, asi que un registro que no esta en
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

/// Lee la bitacora de un fichero y pliega el estado del turno.
///
/// Una linea ilegible hace fallar la lectura entera: una bitacora a medias se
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

/// Las llamadas que NO se pueden repetir sin comprobar antes.
///
/// Son las que tienen efecto: si el proceso murio con ellas en vuelo, el
/// daemon tiene que preguntar a la herramienta si ya se aplico.
pub fn llamadas_a_reanudar(estado: &EstadoTurno) -> Vec<&LlamadaAbierta> {
    estado
        .llamadas_abiertas
        .iter()
        .filter(|abierta| !abierta.efecto.repetible())
        .collect()
}

/// Si el turno se puede reanudar.
pub fn puede_reanudar(estado: &EstadoTurno) -> bool {
    matches!(estado.estado, Estado::EnCurso | Estado::Reanudable)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sufijo unico dentro de la corrida para los temporales.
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
        // El nombre lleva un nonce POR CORRIDA: con solo PID, dos procesos
        // del enjambre (que comparten el /tmp del nodo) acaban en el mismo
        // directorio y el test hereda los temporales de la otra corrida.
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
