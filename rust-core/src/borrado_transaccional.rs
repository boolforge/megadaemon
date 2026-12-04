//! Borrado transaccional: una operacion destructiva solo se.commit si, en
//! el momento de confirmar, la fila sigue siendo la que se pidio borrar.
//!
//! ORIGEN (campaña de ingeniería inversa, tanda 3):
//! `agent-of-empires/agent-of-empires`, `src/session/deletion.rs` —
//! `PurgeTransaction`, `CommittedPurge`, `CompletionGate`, `reserve`.
//! DESTINO: `rust-core/src/subagentes.rs`.
//!
//! LA IDEA (lo que se trasplanta): antes de borrar, el daemon RESERVA la
//! fila con una generacion. Al confirmar, una PUERTA DE FINALIZACION vuelve
//! a mirar la fila guardada y decide:
//!
//! * `Proceder`: la fila es la misma que se pidio -> se borra;
//! * `YaNoEsta`: la fila ya no existe -> no hay nada que hacer;
//! * `Restaurada`: la fila se restauro (estaba en la papelera y ya no) -> se
//!   RESPETA la restauracion, no se borra;
//! * `Superada`: la fila cambio de estructura, de ciclo de papelera, o la
//!   reserva ya no es nuestra -> no se toca.
//!
//! Si la puerta no es `Proceder`, la reserva se suelta (para que otro pueda
//! intentarlo) y NO se borra nada.
//!
//! Por que importa: el daemon borra sesiones, artefactos y trabajo de
//! subagentes. Sin esta puerta, un borrado puedemjucar con una fila que
//! otro acaba de restaurar, y el trabajo del usuario desaparece.
//!
//! ESTE MODULO NO EDITA `subagentes.rs`: es pieza propia; el modulo
//! compartido la llama.

/// Resultado de la puerta de finalizacion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Puerta {
    /// La fila es la misma que se pidio: se puede confirmar el borrado.
    Proceder,
    /// La fila ya no esta: no hay nada que borrar.
    YaNoEsta,
    /// La fila se restauro: se respeta la restauracion.
    Restaurada,
    /// La fila cambio o la reserva ya no es nuestra: no se toca.
    Superada,
}

/// La fila tal y como esta guardada ahora mismo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilaAlmacenada {
    /// Identificador de la fila.
    pub id: String,
    /// Generacion con la que se reservo la operacion.
    pub generacion: u64,
    /// Si la fila esta en la papelera.
    pub en_papelera: bool,
    /// Si la fila tiene estructura (arbol) que el borrado respeta.
    pub con_estructura: bool,
    /// Ciclo de papelera: si cambia, la fila es otra.
    pub ciclo_papelera: u64,
    /// Generacion que tiene la reserva sobre la fila, si alguna.
    pub reserva: Option<u64>,
    /// Perfil (cuenta) al que pertenece la fila.
    pub perfil: String,
}

/// Lo que se pide borrar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeticionBorrado {
    /// Identificador de la fila a borrar.
    pub id: String,
    /// Generacion de la reserva que se esta usando.
    pub generacion: u64,
    /// Perfil (cuenta) desde el que se pide el borrado.
    pub perfil: String,
    /// Si lo que se pide es vaciar la papelera.
    pub a_papelera: bool,
    /// Si la fila se considera con estructura.
    pub con_estructura: bool,
    /// Ciclo de papelera que se espera encontrar.
    pub ciclo_papelera: u64,
}

/// Por que no se ha borrado (o si se ha borrado).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motivo {
    /// La fila ya no esta: nada que hacer.
    YaNoEsta,
    /// La fila se restauro: se respeta la restauracion.
    Restaurada,
    /// La fila cambio o la reserva no es nuestra.
    Superada,
}

/// La puerta de finalizacion: decide si el borrado puede seguir.
///
/// Si la puerta NO es `Proceder` y la reserva es nuestra, la suelta: la fila
/// vuelve a estar libre para otro intento.
pub fn puerta(fila: &mut FilaAlmacenada, peticion: &PeticionBorrado) -> Puerta {
    if fila.id != peticion.id {
        return Puerta::Superada;
    }
    let resultado = if peticion.a_papelera && !fila.en_papelera {
        Puerta::Restaurada
    } else if fila.con_estructura != peticion.con_estructura
        || (peticion.a_papelera && fila.ciclo_papelera != peticion.ciclo_papelera)
        || fila.reserva != Some(peticion.generacion)
        || fila.perfil != peticion.perfil
    {
        Puerta::Superada
    } else {
        Puerta::Proceder
    };
    if resultado != Puerta::Proceder && fila.reserva == Some(peticion.generacion) {
        fila.reserva = None;
    }
    resultado
}

/// Confirma el borrado: solo si la puerta lo permite.
///
/// Devuelve `Ok(())` cuando el borrado procede. Si la puerta no lo permite,
/// devuelve el motivo y NO borra nada.
pub fn confirmar(fila: &mut FilaAlmacenada, peticion: &PeticionBorrado) -> Result<(), Motivo> {
    match puerta(fila, peticion) {
        Puerta::Proceder => Ok(()),
        Puerta::YaNoEsta => Err(Motivo::YaNoEsta),
        Puerta::Restaurada => Err(Motivo::Restaurada),
        Puerta::Superada => Err(Motivo::Superada),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fila() -> FilaAlmacenada {
        FilaAlmacenada {
            id: "fila-1".to_string(),
            generacion: 7,
            en_papelera: true,
            con_estructura: true,
            ciclo_papelera: 3,
            reserva: Some(7),
            perfil: "cuenta-a".to_string(),
        }
    }

    fn peticion() -> PeticionBorrado {
        PeticionBorrado {
            id: "fila-1".to_string(),
            generacion: 7,
            perfil: "cuenta-a".to_string(),
            a_papelera: true,
            con_estructura: true,
            ciclo_papelera: 3,
        }
    }

    #[test]
    fn la_fila_igual_se_borra() {
        let mut fila = fila();
        assert_eq!(puerta(&mut fila, &peticion()), Puerta::Proceder);
        assert_eq!(confirmar(&mut fila, &peticion()), Ok(()));
    }

    #[test]
    fn una_fila_restaurada_no_se_borra() {
        let mut fila = fila();
        fila.en_papelera = false;
        assert_eq!(puerta(&mut fila, &peticion()), Puerta::Restaurada);
        assert_eq!(confirmar(&mut fila, &peticion()), Err(Motivo::Restaurada));
    }

    #[test]
    fn una_reserva_ajena_no_puede_borrar() {
        let mut fila = fila();
        fila.reserva = Some(9);
        assert_eq!(puerta(&mut fila, &peticion()), Puerta::Superada);
        assert_eq!(fila.reserva, Some(9), "no se suelta la reserva ajena");
    }

    #[test]
    fn si_no_procede_se_suelta_la_reserva_propia() {
        let mut fila = fila();
        fila.ciclo_papelera = 4;
        assert_eq!(puerta(&mut fila, &peticion()), Puerta::Superada);
        assert_eq!(fila.reserva, None);
    }

    #[test]
    fn otra_cuenta_no_toca_la_fila() {
        let mut fila = fila();
        let mut otra = peticion();
        otra.perfil = "cuenta-b".to_string();
        assert_eq!(puerta(&mut fila, &otra), Puerta::Superada);
    }

    #[test]
    fn si_la_estructura_cambio_no_se_toca() {
        let mut fila = fila();
        fila.con_estructura = false;
        assert_eq!(puerta(&mut fila, &peticion()), Puerta::Superada);
    }
}
