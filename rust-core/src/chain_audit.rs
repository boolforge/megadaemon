// ! Chained hash audit: you can PROVE that no one has edited the
// ! history, and the registry **does not save the content** of what was audited.
//!
// ! REAL PROBLEM: an audit log that saves the content (the text
// ! of the request, the body of the message, the query) is a second copy of
// ! the user's personal data on a site that no one audits. and a
// ! record that can be edited proves nothing: the one who writes it can
// ! change it.
//!
//! LA IDEA QUE SE TRASPLANTA (de `dominik-lenhart/dove`, `src/audit.rs`):
//!
// ! 1. Each entry saves the **hash of the previous one**: the chain is chained.
//! 2. `verificar()` **recalcula** la cadena y dice donde se rompio, si se
//!    rompio.
// ! 3. The registry **does not save content**: only metadata (actor, project,
// !    tool, result code, duration) and, if there was a query,
// !    its **length** and its **footprint** (hash), never the text.
// ! 4. Pruning leaves a **limit**: the sequence number of the first record
// !    retained minus one, and the hash of the record before that. The chain
// !    It continues to be verified from there.
//!
// ! WHAT IS TRANSPLANT AND WHAT IS NOT
//!
// ! - The **core of the chain** is transplanted: the canonical hash, the link
// !   with the previous entry, the verification and the pruning with its limit.
// ! - SQLite storage and queries are NOT transplanted: that's what
//!   aporta `rust-core/src/recordings.rs`, que ya tiene su base.
// ! - The canonical encoding is its own: the length of each is prefixed
// !   field to its bytes, so that two fields are never confused with each other
// !   (the upstream uses the JSON of a tuple).
//!
//! PUERTO: dominik-lenhart/dove `src/audit.rs` (`AuditRecord`,
//! `record_hash`, `verify`, `prune`) — Apache-2.0 — 2026-12-04.

use sha2::{Digest, Sha256};

// / What is audited. **Metadata only**: there is no content field.
///
// / If a query is audited, its length and footprint are saved, never the
// / text: the fingerprint allows two identical queries to be correlated without the
// /record contains what was asked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HechoAuditable {
    // / Request identifier (not its content).
    pub peticion: String,
    // / Who made it.
    pub actor: String,
    // / Project or affected folder.
    pub proyecto: Option<String>,
    // / Tool invoked or action executed.
    pub herramienta_o_accion: String,
    // / Alias ​​of the account used, if applicable.
    pub alias_cuenta: Option<String>,
    // / Result code (not a free message with the details of the failure).
    pub codigo_resultado: String,
    /// Duracion en milisegundos.
    pub duracion_ms: i64,
    // / Length of the query, if any.
    pub longitud_consulta: Option<i64>,
    // / Trace of the query, if there was one.
    pub huella_consulta: Option<String>,
}

// / An entry in the chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entrada {
    // / Sequence number, increasing and without gaps.
    pub seq: i64,
    // / Time of entry (Unix seconds).
    pub ts: i64,
    // /Hash of the previous entry.
    pub hash_anterior: [u8; 32],
    // /Hash of this entry.
    pub hash: [u8; 32],
    /// Lo auditado.
    pub hecho: HechoAuditable,
}

// / Where the chain broke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rotura {
    // / Sequence of the suspected entry.
    pub seq: i64,
    /// Motivo: `hash_anterior` no encaja o el hash recalculado no coincide.
    pub motivo: &'static str,
}

// /Result of checking the string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Informe {
    // / Number of entries reviewed.
    pub entradas: usize,
    // / Where it broke, if it broke.
    pub rotura: Option<Rotura>,
}

impl Informe {
    // / If the chain is intact.
    pub fn verificada(&self) -> bool {
        self.rotura.is_none()
    }
}

// / Hash chained audit chain.
#[derive(Debug, Clone, Default)]
pub struct CadenaAuditoria {
    entradas: Vec<Entrada>,
    limite_seq: i64,
    limite_hash: [u8; 32],
}

impl CadenaAuditoria {
    // / Empty string: the pruning limit is 0 and the hash of the "previous" is
    // / all zeros.
    pub fn nueva() -> Self {
        Self::default()
    }

    // / Adds an entry and returns its sequence number.
    ///
    // / The hash chains with the previous entry (or with the pruning limit if the
    // /string was already pruned).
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

    // / Recalculates the string and says if it is intact.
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

    // / Prune the string leaving the entries with sequence **greater than or equal** to
    /// `conservar_desde_seq`.
    ///
    // / The remaining limit (the sequence of the first retained record minus
    // /one, and the hash of the record before that) is what allows us to continue
    // / checking the retained string.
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

    // / Entries withheld.
    pub fn entradas(&self) -> &[Entrada] {
        &self.entradas
    }

    // / The current pruning limit (sequence of the last deleted record).
    pub fn limite(&self) -> (i64, [u8; 32]) {
        (self.limite_seq, self.limite_hash)
    }
}

// / Canonical hash of an entry.
///
// / The hash chains with the previous one: changing any entry breaks
// / all those that come after.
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

// / Field with length in front, so that the fields are not confused.
fn campo(canonico: &mut Vec<u8>, bytes: &[u8]) {
    canonico.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    canonico.extend_from_slice(bytes);
}

// / Optional field: a presence mark and, if any, its content.
fn campo_opcional(canonico: &mut Vec<u8>, bytes: Option<&[u8]>) {
    match bytes {
        None => canonico.push(0),
        Some(b) => {
            canonico.push(1);
            campo(canonico, b);
        }
    }
}

# [cfg(test)]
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

    // / The intact chain checks.
    # [test]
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

    // / If someone edits an entry, the chain is broken and it is said where.
    # [test]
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

    // / The hash chains: each entry points to the previous one, and add a
    // / new entry does not alter those already written.
    # [test]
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

    // / Prune leaves the limit and the retained chain continues checking.
    # [test]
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

    // / Any metadata change changes the hash.
    # [test]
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

    // / The audited fact **does not have any content field**: the
    /// desestructuracion sin `..` deja de compilar si alguien anade uno.
    # [test]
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
