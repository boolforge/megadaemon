// ! Agent permission with scope, expiration and message budget.
//!
// ! SOURCE (direct port): rainyflash/agent-room, file
// ! apps/control-plane/src/features/room_moderation_grants.rs, type GrantBody.
// ! Upstream license: MIT (LICENSE file in the root of the repo).
// ! Declared destination module: rust-core/src/delegate.rs (delegation engine).
//!
// ! The idea behind it: a boolean permission is not auditable. A permit with
// ! scope, expiration and budget is revocable, measurable and can appear in the
// ! board as a state instead of being hidden in a variable.
//!
// ! Daemon conventions: names and documentation in Spanish, without panics,
// ! and with unit testing.

use std::collections::BTreeSet;

// / Action that a permission can authorize.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AccionPermitida {
    // / Read files from the scope.
    Leer,
    // / Search the area.
    Buscar,
    // / Write in the field.
    Escribir,
    // / Run commands.
    Ejecutar,
    // / Send messages.
    Mensajear,
}

impl AccionPermitida {
    // / Stable name of the action (for logs and board).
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

// / Limited permission granted to an agent.
///
// / The scope says WHAT can be touched, the expiration date UNTIL WHEN and the
// / budget HOW MANY messages fit. All three things are necessary for
// / permission can be audited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermisoAgente {
    // /Permission identifier.
    pub id: String,
    // / Agent to whom it is granted.
    pub agente: String,
    // / Scope: what rules or what objective delimits the permission.
    pub ambito: String,
    // / Actions authorized within the scope.
    pub acciones: BTreeSet<AccionPermitida>,
    // / Creation instant (unix seconds).
    pub creado_unix: i64,
    // / Expiry time (unix seconds). None means no expiration.
    pub expira_unix: Option<i64>,
    // / Maximum budget for consumable messages.
    pub presupuesto_mensajes: u32,
    // / Messages already consumed.
    pub mensajes_enviados: u32,
}

impl PermisoAgente {
    // / Create a new permit with scope, expiration and budget.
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

    // / If the permission has expired at the given instant.
    pub fn ha_caducado(&self, ahora_unix: i64) -> bool {
        match self.expira_unix {
            Some(expira) => ahora_unix >= expira,
            None => false,
        }
    }

    // / If the permission authorizes that action (the scope is checked separately).
    pub fn permite(&self, accion: AccionPermitida) -> bool {
        self.acciones.contains(&accion)
    }

    // / If permission can spend one more message.
    pub fn puede_enviar(&self, ahora_unix: i64) -> bool {
        !self.ha_caducado(ahora_unix) && self.mensajes_enviados < self.presupuesto_mensajes
    }

    // / Consumes a budget message. Returns false if there was no permission.
    pub fn registra_envio(&mut self, ahora_unix: i64) -> bool {
        if !self.puede_enviar(ahora_unix) {
            return false;
        }
        self.mensajes_enviados = self.mensajes_enviados.saturating_add(1);
        true
    }

    // / Readable status for the board.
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

# [cfg(test)]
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

    # [test]
    fn el_permiso_caduca_a_su_hora() {
        let p = permiso();
        assert!(!p.ha_caducado(199));
        assert!(p.ha_caducado(200));
        assert_eq!(p.estado(200), "caducado");
    }

    # [test]
    fn el_ambito_de_acciones_se_respeta() {
        let p = permiso();
        assert!(p.permite(AccionPermitida::Leer));
        assert!(p.permite(AccionPermitida::Mensajear));
        assert!(!p.permite(AccionPermitida::Escribir));
        assert!(!p.permite(AccionPermitida::Ejecutar));
    }

    # [test]
    fn el_presupuesto_de_mensajes_es_finito() {
        let mut p = permiso();
        assert!(p.registra_envio(150));
        assert!(p.registra_envio(150));
        assert!(!p.registra_envio(150));
        assert_eq!(p.mensajes_enviados, 2);
        assert_eq!(p.estado(150), "presupuesto_agotado");
    }

    # [test]
    fn un_permiso_caducado_no_gasta_presupuesto() {
        let mut p = permiso();
        assert!(!p.registra_envio(300));
        assert_eq!(p.mensajes_enviados, 0);
    }

    # [test]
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
