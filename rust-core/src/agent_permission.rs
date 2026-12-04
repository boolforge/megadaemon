//! Permiso de agente con ambito, caducidad y presupuesto de mensajes.
//!
//! ORIGEN (puerto directo): rainyflash/agent-room, fichero
//! apps/control-plane/src/features/room_moderation_grants.rs, tipo GrantBody.
//! Licencia del upstream: MIT (fichero LICENSE en la raiz del repo).
//! Modulo destino declarado: rust-core/src/delegate.rs (motor de delegacion).
//!
//! La idea que se porta: un permiso booleano no es auditable. Un permiso con
//! ambito, caducidad y presupuesto es revocable, medible y puede aparecer en el
//! board como estado en vez de quedar escondido en una variable.
//!
//! Convenciones del daemon: nombres y documentacion en espanol, sin panics,
//! y con test unitario.

use std::collections::BTreeSet;

/// Accion que un permiso puede autorizar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AccionPermitida {
    /// Leer ficheros del ambito.
    Leer,
    /// Buscar en el ambito.
    Buscar,
    /// Escribir en el ambito.
    Escribir,
    /// Ejecutar comandos.
    Ejecutar,
    /// Enviar mensajes.
    Mensajear,
}

impl AccionPermitida {
    /// Nombre estable de la accion (para logs y board).
    pub fn as_str(&self) -> &'static str {
        match self {
            AccionPermitida::Leer => "leer",
            AccionPermitida::Buscar => "buscar",
            AccionPermitida::Escribir => "escribir",
            AccionPermitida::Ejecutar => "ejecutar",
            AccionPermitida::Mensajear => "mensajear",
        }
    }
}

/// Permiso acotado que se concede a un agente.
///
/// El ambito dice QUE se puede tocar, la caducidad HASTA CUANDO y el
/// presupuesto CUANTOS mensajes caben. Las tres cosas son necesarias para que
/// el permiso se pueda auditar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermisoAgente {
    /// Identificador del permiso.
    pub id: String,
    /// Agente al que se concede.
    pub agente: String,
    /// Ambito: que reglas o que objetivo delimita el permiso.
    pub ambito: String,
    /// Acciones autorizadas dentro del ambito.
    pub acciones: BTreeSet<AccionPermitida>,
    /// Instante de creacion (segundos unix).
    pub creado_unix: i64,
    /// Instante de caducidad (segundos unix). None significa sin caducidad.
    pub expira_unix: Option<i64>,
    /// Presupuesto maximo de mensajes consumibles.
    pub presupuesto_mensajes: u32,
    /// Mensajes ya consumidos.
    pub mensajes_enviados: u32,
}

impl PermisoAgente {
    /// Crea un permiso nuevo con ambito, caducidad y presupuesto.
    pub fn nuevo(
        id: &str,
        agente: &str,
        ambito: &str,
        acciones: &[AccionPermitida],
        creado_unix: i64,
        expira_unix: Option<i64>,
        presupuesto_mensajes: u32,
    ) -> Self {
        PermisoAgente {
            id: id.to_string(),
            agente: agente.to_string(),
            ambito: ambito.to_string(),
            acciones: acciones.iter().copied().collect(),
            creado_unix,
            expira_unix,
            presupuesto_mensajes,
            mensajes_enviados: 0,
        }
    }

    /// Si el permiso ha caducado en el instante dado.
    pub fn ha_caducado(&self, ahora_unix: i64) -> bool {
        match self.expira_unix {
            Some(expira) => ahora_unix >= expira,
            None => false,
        }
    }

    /// Si el permiso autoriza esa accion (el ambito se comprueba aparte).
    pub fn permite(&self, accion: AccionPermitida) -> bool {
        self.acciones.contains(&accion)
    }

    /// Si el permiso puede gastar un mensaje mas.
    pub fn puede_enviar(&self, ahora_unix: i64) -> bool {
        !self.ha_caducado(ahora_unix) && self.mensajes_enviados < self.presupuesto_mensajes
    }

    /// Consume un mensaje del presupuesto. Devuelve false si no habia permiso.
    pub fn registra_envio(&mut self, ahora_unix: i64) -> bool {
        if !self.puede_enviar(ahora_unix) {
            return false;
        }
        self.mensajes_enviados = self.mensajes_enviados.saturating_add(1);
        true
    }

    /// Estado legible para el board.
    pub fn estado(&self, ahora_unix: i64) -> String {
        if self.ha_caducado(ahora_unix) {
            return "caducado".to_string();
        }
        if self.mensajes_enviados >= self.presupuesto_mensajes {
            return "presupuesto_agotado".to_string();
        }
        "activo".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn permiso() -> PermisoAgente {
        PermisoAgente::nuevo(
            "p-1",
            "agente-7",
            "solo el informe de /tmp/informe.md",
            &[AccionPermitida::Leer, AccionPermitida::Mensajear],
            100,
            Some(200),
            2,
        )
    }

    #[test]
    fn el_permiso_caduca_a_su_hora() {
        let p = permiso();
        assert!(!p.ha_caducado(199));
        assert!(p.ha_caducado(200));
        assert_eq!(p.estado(200), "caducado");
    }

    #[test]
    fn el_ambito_de_acciones_se_respeta() {
        let p = permiso();
        assert!(p.permite(AccionPermitida::Leer));
        assert!(p.permite(AccionPermitida::Mensajear));
        assert!(!p.permite(AccionPermitida::Escribir));
        assert!(!p.permite(AccionPermitida::Ejecutar));
    }

    #[test]
    fn el_presupuesto_de_mensajes_es_finito() {
        let mut p = permiso();
        assert!(p.registra_envio(150));
        assert!(p.registra_envio(150));
        assert!(!p.registra_envio(150));
        assert_eq!(p.mensajes_enviados, 2);
        assert_eq!(p.estado(150), "presupuesto_agotado");
    }

    #[test]
    fn un_permiso_caducado_no_gasta_presupuesto() {
        let mut p = permiso();
        assert!(!p.registra_envio(300));
        assert_eq!(p.mensajes_enviados, 0);
    }

    #[test]
    fn un_permiso_sin_caducidad_no_expira() {
        let mut p = PermisoAgente::nuevo(
            "p-2",
            "agente-8",
            "repo completo",
            &[AccionPermitida::Leer],
            0,
            None,
            5,
        );
        assert!(!p.ha_caducado(i64::MAX / 2));
        assert!(p.registra_envio(i64::MAX / 2));
        assert_eq!(p.estado(10), "activo");
    }
}
