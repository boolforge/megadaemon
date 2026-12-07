//! Auditoria encadenada por hash: se puede PROBAR que nadie ha editado la
//! historia, y el registro **no guarda el contenido** de lo auditado.
//!
//! PROBLEMA REAL: un registro de auditoria que guarda el contenido (el texto
//! de la peticion, el cuerpo del mensaje, la consulta) es un second copy de
//! los datos personales del usuario en un sitio que nadie audita. Y un
//! registro que se puede editar no prueba nada: el que lo escribe puede
//! cambiarlo.
//!
//! LA IDEA QUE SE TRASPLANTA (de `dominik-lenhart/dove`, `src/audit.rs`):
//!
//! 1. Cada entrada guarda el **hash de la anterior**: la cadena esta encadenada.
//! 2. `verificar()` **recalcula** la cadena y dice donde se rompio, si se
//!    rompio.
//! 3. El registro **no guarda contenido**: solo metadatos (actor, proyecto,
//!    herramienta, codigo de resultado, duracion) y, si hubo una consulta,
//!    su **longitud** y su **huella** (hash), nunca el texto.
//! 4. Podar deja un **limite**: el numero de secuencia del primer registro
//!    retenido menos uno, y el hash del registro anterior a ese. La cadena
//!    sigue verificandose desde ahi.
//!
//! QUE SE TRASPLANTA Y QUE NO
//!
//! - Se trasplanta el **nucleo de la cadena**: el hash canonico, el enlace
//!   con la entrada anterior, la verificacion y el poda con su limite.
//! - NO se trasplanta el almacenamiento en SQLite ni las consultas: eso lo
//!   aporta `rust-core/src/recordings.rs`, que ya tiene su base.
//! - La codificacion canonica es propia: se antepone la longitud de cada
//!   campo a sus bytes, de modo que dos campos nunca se confunden entre si
//!   (el upstream usa el JSON de una tupla).
//!
//! PUERTO: dominik-lenhart/dove `src/audit.rs` (`AuditRecord`,
//! `record_hash`, `verify`, `prune`) — Apache-2.0 — 2026-12-04.

use sha2::{Digest, Sha256};

/// Lo que se audita. **Solo metadatos**: no hay ningun campo de contenido.
///
/// Si una consulta se audita, se guarda su longitud y su huella, nunca el
/// texto: la huella permite correlacionar dos consultas iguales sin que el
/// registro contenga lo que se pregunto.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HechoAuditable {
    /// Identificador de la peticion (no su contenido).
    pub peticion: String,
    /// Quien la hizo.
    pub actor: String,
    /// Proyecto o carpeta afectada.
    pub proyecto: Option<String>,
    /// Herramienta invocada o accion ejecutada.
    pub herramienta_o_accion: String,
    /// Alias de la cuenta usada, si aplica.
    pub alias_cuenta: Option<String>,
    /// Codigo de resultado (no un mensaje libre con el detalle del fallo).
    pub codigo_resultado: String,
    /// Duracion en milisegundos.
    pub duracion_ms: i64,
    /// Longitud de la consulta, si la hubo.
    pub longitud_consulta: Option<i64>,
    /// Huella de la consulta, si la hubo.
    pub huella_consulta: Option<String>,
}

/// Una entrada de la cadena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entrada {
    /// Numero de secuencia, creciente y sin huecos.
    pub seq: i64,
    /// Momento de la entrada (segundos Unix).
    pub ts: i64,
    /// Hash de la entrada anterior.
    pub hash_anterior: [u8; 32],
    /// Hash de esta entrada.
    pub hash: [u8; 32],
    /// Lo auditado.
    pub hecho: HechoAuditable,
}

/// Donde se rompio la cadena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rotura {
    /// Secuencia de la entrada suspecta.
    pub seq: i64,
    /// Motivo: `hash_anterior` no encaja o el hash recalculado no coincide.
    pub motivo: &'static str,
}

/// Resultado de verificar la cadena.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Informe {
    /// Numero de entradas revisadas.
    pub entradas: usize,
    /// Donde se rompio, si se rompio.
    pub rotura: Option<Rotura>,
}

impl Informe {
    /// Si la cadena esta intacta.
    pub fn verificada(&self) -> bool {
        self.rotura.is_none()
    }
}

/// Cadena de auditoria encadenada por hash.
#[derive(Debug, Clone, Default)]
pub struct CadenaAuditoria {
    entradas: Vec<Entrada>,
    limite_seq: i64,
    limite_hash: [u8; 32],
}

impl CadenaAuditoria {
    /// Cadena vacia: el limite de poda esta en 0 y el hash del "anterior" es
    /// todo ceros.
    pub fn nueva() -> Self {
        Self::default()
    }

    /// Anade una entrada y devuelve su numero de secuencia.
    ///
    /// El hash encadena con la entrada anterior (o con el limite de poda si la
    /// cadena ya fue podada).
    pub fn anadir(&mut self, ts: i64, hecho: HechoAuditable) -> i64 {
        let seq = self
            .entradas
            .last()
            .map(|e| e.seq)
            .unwrap_or(self.limite_seq)
            + 1;
        let anterior = self
            .entradas
            .last()
            .map(|e| e.hash)
            .unwrap_or(self.limite_hash);
        let hash = hash_hecho(&anterior, seq, ts, &hecho);
        self.entradas.push(Entrada {
            seq,
            ts,
            hash_anterior: anterior,
            hash,
            hecho,
        });
        seq
    }

    /// Recalcula la cadena y dice si esta intacta.
    pub fn verificar(&self) -> Informe {
        let mut anterior = self.limite_hash;
        for (indice, entrada) in self.entradas.iter().enumerate() {
            let esperado_seq = self.limite_seq + 1 + indice as i64;
            if entrada.seq != esperado_seq {
                return Informe {
                    entradas: self.entradas.len(),
                    rotura: Some(Rotura {
                        seq: entrada.seq,
                        motivo: "numero de secuencia fuera de orden",
                    }),
                };
            }
            if entrada.hash_anterior != anterior {
                return Informe {
                    entradas: self.entradas.len(),
                    rotura: Some(Rotura {
                        seq: entrada.seq,
                        motivo: "el hash anterior no encaja con la entrada previa",
                    }),
                };
            }
            let recalculado = hash_hecho(&anterior, entrada.seq, entrada.ts, &entrada.hecho);
            if recalculado != entrada.hash {
                return Informe {
                    entradas: self.entradas.len(),
                    rotura: Some(Rotura {
                        seq: entrada.seq,
                        motivo: "el contenido de la entrada no corresponde a su hash",
                    }),
                };
            }
            anterior = entrada.hash;
        }
        Informe {
            entradas: self.entradas.len(),
            rotura: None,
        }
    }

    /// Poda la cadena dejando las entradas con secuencia **mayor o igual** a
    /// `conservar_desde_seq`.
    ///
    /// El limite que queda (la secuencia del primer registro retenido menos
    /// uno, y el hash del registro anterior a ese) es lo que permite seguir
    /// verificando la cadena retenida.
    pub fn podar(&mut self, conservar_desde_seq: i64) -> i64 {
        let quedan = self
            .entradas
            .iter()
            .position(|e| e.seq >= conservar_desde_seq);
        let quitadas = match quedan {
            Some(0) => 0,
            Some(i) => i,
            None => self.entradas.len(),
        };
        if quitadas == 0 {
            return 0;
        }
        let ultimo = &self.entradas[quitadas - 1];
        self.limite_seq = ultimo.seq;
        self.limite_hash = ultimo.hash;
        self.entradas.drain(0..quitadas);
        quitadas as i64
    }

    /// Las entradas retenidas.
    pub fn entradas(&self) -> &[Entrada] {
        &self.entradas
    }

    /// El limite de poda actual (secuencia del ultimo registro eliminado).
    pub fn limite(&self) -> (i64, [u8; 32]) {
        (self.limite_seq, self.limite_hash)
    }
}

/// Hash canonico de una entrada.
///
/// El hash encadena con el anterior: cambiar una entrada cualquiera rompe
/// todas las que van despues.
pub fn hash_hecho(anterior: &[u8; 32], seq: i64, ts: i64, hecho: &HechoAuditable) -> [u8; 32] {
    let mut canonico: Vec<u8> = Vec::with_capacity(160);
    canonico.extend_from_slice(anterior);
    canonico.extend_from_slice(&seq.to_le_bytes());
    canonico.extend_from_slice(&ts.to_le_bytes());
    campo(&mut canonico, hecho.peticion.as_bytes());
    campo(&mut canonico, hecho.actor.as_bytes());
    campo_opcional(&mut canonico, hecho.proyecto.as_deref().map(str::as_bytes));
    campo(&mut canonico, hecho.herramienta_o_accion.as_bytes());
    campo_opcional(
        &mut canonico,
        hecho.alias_cuenta.as_deref().map(str::as_bytes),
    );
    campo(&mut canonico, hecho.codigo_resultado.as_bytes());
    canonico.extend_from_slice(&hecho.duracion_ms.to_le_bytes());
    canonico.extend_from_slice(&hecho.longitud_consulta.unwrap_or(-1).to_le_bytes());
    campo_opcional(
        &mut canonico,
        hecho.huella_consulta.as_deref().map(str::as_bytes),
    );

    let mut h = Sha256::new();
    h.update(&canonico);
    let salida = h.finalize();
    let mut hash = [0u8; 32];
    hash.copy_from_slice(&salida);
    hash
}

/// Campo con longitud por delante, para que los campos no se confundan.
fn campo(canonico: &mut Vec<u8>, bytes: &[u8]) {
    canonico.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    canonico.extend_from_slice(bytes);
}

/// Campo opcional: una marca de presencia y, si la hay, su contenido.
fn campo_opcional(canonico: &mut Vec<u8>, bytes: Option<&[u8]>) {
    match bytes {
        None => canonico.push(0),
        Some(b) => {
            canonico.push(1);
            campo(canonico, b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hecho(codigo: &str) -> HechoAuditable {
        HechoAuditable {
            peticion: "peticion-1".to_string(),
            actor: "agente-7".to_string(),
            proyecto: Some("megadaemon".to_string()),
            herramienta_o_accion: "shell".to_string(),
            alias_cuenta: None,
            codigo_resultado: codigo.to_string(),
            duracion_ms: 12,
            longitud_consulta: Some(140),
            huella_consulta: Some("huella-abc".to_string()),
        }
    }

    /// La cadena intacta verifica.
    #[test]
    fn la_cadena_verifica_cuando_no_se_toca_nada() {
        let mut c = CadenaAuditoria::nueva();
        c.anadir(1_000, hecho("ok"));
        c.anadir(2_000, hecho("ok"));
        let informe = c.verificar();
        assert!(
            informe.verificada(),
            "una cadena sin tocar verifica: {informe:?}"
        );
        assert_eq!(informe.entradas, 2);
    }

    /// Si alguien edita una entrada, la cadena se rompe y se dice donde.
    #[test]
    fn una_entrada_editada_rompe_la_cadena() {
        let mut c = CadenaAuditoria::nueva();
        c.anadir(1_000, hecho("ok"));
        c.anadir(2_000, hecho("error"));
        c.entradas[0].hecho.codigo_resultado = "ok-pero-cambiado".to_string();
        let informe = c.verificar();
        assert!(
            !informe.verificada(),
            "una entrada editada tiene que romper la cadena"
        );
        let rotura = informe.rotura.expect("debe decir donde se rompio");
        assert_eq!(rotura.seq, 1);
    }

    /// El hash encadena: cada entrada apunta a la anterior, y anadir una
    /// entrada nueva no altera las ya escritas.
    #[test]
    fn el_hash_encadena_con_la_anterior() {
        let mut c = CadenaAuditoria::nueva();
        c.anadir(1_000, hecho("ok"));
        c.anadir(2_000, hecho("ok"));
        let hash_primera = c.entradas[0].hash;
        let hash_segunda = c.entradas[1].hash;
        assert_eq!(c.entradas[1].hash_anterior, hash_primera);
        c.anadir(3_000, hecho("ok"));
        assert_eq!(
            c.entradas[1].hash, hash_segunda,
            "anadir no altera lo escrito"
        );
        assert_eq!(c.entradas[2].hash_anterior, hash_segunda);
        assert_ne!(c.entradas[2].hash, hash_segunda);
    }

    /// Podar deja el limite y la cadena retenida sigue verificando.
    #[test]
    fn el_poda_deja_el_limite_y_la_cadena_sigue_verificando() {
        let mut c = CadenaAuditoria::nueva();
        for seq in 1..=5 {
            c.anadir(1_000 * seq, hecho("ok"));
        }
        let quitadas = c.podar(4);
        assert_eq!(quitadas, 3);
        assert_eq!(c.entradas().len(), 2);
        assert_eq!(c.entradas()[0].seq, 4);
        let (limite_seq, limite_hash) = c.limite();
        assert_eq!(limite_seq, 3);
        assert_eq!(limite_hash, c.entradas()[0].hash_anterior);
        let informe = c.verificar();
        assert!(
            informe.verificada(),
            "la cadena podada tiene que seguir verificando desde su limite: {informe:?}"
        );
    }

    /// Cualquier cambio de metadato cambia el hash.
    #[test]
    fn el_hash_cambia_si_cambia_cualquier_campo() {
        let base = hash_hecho(&[0u8; 32], 1, 100, &hecho("ok"));
        let mut otro = hecho("ok");
        otro.duracion_ms = 13;
        assert_ne!(base, hash_hecho(&[0u8; 32], 1, 100, &otro));
        let mut otro = hecho("ok");
        otro.huella_consulta = Some("otra".to_string());
        assert_ne!(base, hash_hecho(&[0u8; 32], 1, 100, &otro));
        assert_ne!(base, hash_hecho(&[0u8; 32], 2, 100, &hecho("ok")));
        assert_ne!(base, hash_hecho(&[1u8; 32], 1, 100, &hecho("ok")));
    }

    /// El hecho auditado **no tiene ningun campo de contenido**: la
    /// desestructuracion sin `..` deja de compilar si alguien anade uno.
    #[test]
    fn el_hecho_auditable_no_tiene_campos_de_contenido() {
        let h = hecho("ok");
        let HechoAuditable {
            peticion,
            actor,
            proyecto,
            herramienta_o_accion,
            alias_cuenta,
            codigo_resultado,
            duracion_ms,
            longitud_consulta,
            huella_consulta,
        } = h.clone();
        assert_eq!(peticion, "peticion-1");
        assert_eq!(actor, "agente-7");
        assert_eq!(proyecto.as_deref(), Some("megadaemon"));
        assert_eq!(herramienta_o_accion, "shell");
        assert_eq!(alias_cuenta, None);
        assert_eq!(codigo_resultado, "ok");
        assert_eq!(duracion_ms, 12);
        assert_eq!(longitud_consulta, Some(140));
        assert_eq!(huella_consulta.as_deref(), Some("huella-abc"));
    }
}
