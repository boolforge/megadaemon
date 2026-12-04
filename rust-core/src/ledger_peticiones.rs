//! MegaDaemon v13.4 — Ledger de peticiones en vuelo: reintentos idempotentes.
//!
//! QUÉ RESUELVE
//!
//! Cuando el daemon lanza una peticion por un socket (MCP, gateway, proxy) y
//! el socket se cae antes de la respuesta, la pregunta es: ¿se reintenta o se
//! pierde? Reintentar a ciegas puede **ejecutar dos veces** la misma
//! operacion (un cobro, un borrado, una escritura). Este modulo es el
//! ledger que hace el reintento seguro:
//!
//!   * cada peticion **con ledger** recibe un `command_id` minado una sola
//!     vez y estable; al reconectar se reenvia **con el mismo id**, asi que
//!     el host la ejecuta **como mucho una vez**;
//!   * cada peticion **sin ledger** que estaba en el cable cuando murio el
//!     socket se devuelve como **fallida** (no se reenvia): no hay forma de
//!     garantizar que no se ejecute dos veces;
//!   * el estado de cada peticion (`EnCola`, `Enviada`, `EnProgreso`) es
//!     explicito, y una peticion que el host da por `in_progress` se vuelve a
//!     preguntar pasado un intervalo, sin duplicarla.
//!
//! PARA QUÉ SIRVE EN MEGADAEMON
//!
//! El motor de delegacion (`delegate.rs`) manda trabajo a cuentas y
//! proveedores que pueden caerse en mitad del vuelo. Sin este ledger, una
//! reconexion puede repetir una tarea ya cobrada o ya escrita. Con el, la
//! garantia es de **exactamente una vez** para el trabajo con ledger y
//! **fallo honesto** para el que no lo tiene.
//!
//! ORIGEN
//!
//! Trasplantado de `gnoviawan/troupe`
//! (`apps/rune/crates/client/src/ledger.rs`, MIT) y adaptado: los tipos
//! `CallId`/`Config` del upstream se sustituyen por parametros genericos
//! (`I` para el identificador, `K` para el tipo de peticion, `P` para la
//! carga) para que el daemon lo use con sus propias colas, y el `Value` de
//! `serde_json` se cambia por un `&str` de receipt, que es lo unico que hace
//! falta para decidir si el host sigue con la primera ejecucion.

use std::collections::BTreeMap;

/// El canal por el que viaja la peticion. Un ledger es por canal: dos
/// canales no comparten ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Canal {
    /// Peticiones al servidor MCP.
    Mcp,
    /// Peticiones internas del daemon (proxy, gateway, herramientas).
    Interno,
}

impl Canal {
    /// La letra que distingue el canal dentro del `command_id`.
    #[must_use]
    pub const fn letra(&self) -> char {
        match self {
            Self::Mcp => 'm',
            Self::Interno => 'i',
        }
    }
}

/// Longitud maxima del `client_instance_id` que se usa tal cual en el id.
/// El id completo tiene que caber en el limite de 128 bytes del host.
pub const CLIENTE_PLAIN_MAX: usize = 64;

/// Cuanto se espera antes de volver a preguntar por una peticion que el host
/// dice que sigue en curso (`receipt: "in_progress"`).
pub const REINTENTO_EN_PROGRESO_S: f64 = 1.0;

/// En que punto esta una peticion.
#[derive(Clone, Debug, PartialEq)]
pub enum EstadoPeticion {
    /// En espera de un socket vivo.
    EnCola,
    /// En el cable con este id de peticion.
    Enviada {
        /// El identificador que lleva la peticion en el cable.
        peticion: String,
    },
    /// El host sigue con la primera ejecucion: preguntar de nuevo en
    /// `reintentar_en`.
    EnProgreso {
        /// Momento (monotonico, en segundos) en el que hay que volver a
        /// preguntar.
        reintentar_en: f64,
    },
}

/// Una peticion en el ledger.
#[derive(Clone, Debug, PartialEq)]
pub struct Llamada<K, P> {
    /// Orden de entrada: las peticiones salen en el orden en que se hicieron.
    orden: u64,
    /// Tipo de la peticion (lo que el daemon sepa hacer con ella).
    pub tipo: K,
    /// Carga de la peticion.
    pub carga: P,
    /// El `command_id` minado, si la peticion va con ledger.
    pub command_id: Option<String>,
    /// Estado actual.
    pub estado: EstadoPeticion,
}

/// El ledger de peticiones en vuelo de un cliente.
#[derive(Clone, Debug)]
pub struct Ledger<K, P, I> {
    llamadas: BTreeMap<I, Llamada<K, P>>,
    prefijo: String,
    anadidas: u64,
}

impl<K: Clone, P, I: Ord + Clone> Ledger<K, P, I> {
    /// Crea un ledger con el prefijo de ids que le corresponde.
    ///
    /// El prefijo se compone de cliente, canal y semilla: dos clientes nunca
    /// comparten id, y dos canales del mismo cliente tampoco.
    #[must_use]
    pub fn nuevo(prefijo: &str) -> Self {
        Self {
            llamadas: BTreeMap::new(),
            prefijo: prefijo.to_string(),
            anadidas: 0,
        }
    }

    /// El prefijo de ids de este ledger.
    #[must_use]
    pub fn prefijo(&self) -> &str {
        &self.prefijo
    }

    /// Encola una peticion. Si va con ledger recibe aqui su `command_id`.
    ///
    /// Devuelve `false` y **no** toca la peticion anterior si el id ya esta
    /// en uso.
    pub fn anadir(&mut self, id: I, tipo: K, carga: P, con_ledger: bool) -> bool {
        let minado = con_ledger.then(|| format!("{}-{}", self.prefijo, self.anadidas + 1));
        self.insertar(id, tipo, carga, minado)
    }

    /// Encola una peticion con el `command_id` que debe llevar (por ejemplo,
    /// el id de turno de un prompt).
    pub fn anadir_con_id(&mut self, id: I, tipo: K, carga: P, command_id: String) -> bool {
        self.insertar(id, tipo, carga, Some(command_id))
    }

    fn insertar(&mut self, id: I, tipo: K, carga: P, command_id: Option<String>) -> bool {
        if self.llamadas.contains_key(&id) {
            return false;
        }
        self.anadidas += 1;
        self.llamadas.insert(
            id,
            Llamada {
                orden: self.anadidas,
                tipo,
                carga,
                command_id,
                estado: EstadoPeticion::EnCola,
            },
        );
        true
    }

    /// Las peticiones que hay que poner en el cable ahora, en el orden en
    /// que se hicieron.
    ///
    /// `ahora` es un reloj monotono en segundos; las peticiones `EnProgreso`
    /// vuelven a salir cuando se cumple su `reintentar_en`.
    #[must_use]
    pub fn pendientes(&self, ahora: f64) -> Vec<I> {
        let mut pendientes: Vec<(u64, I)> = self
            .llamadas
            .iter()
            .filter(|(_, c)| match c.estado {
                EstadoPeticion::EnCola => true,
                EstadoPeticion::EnProgreso { reintentar_en } => ahora >= reintentar_en,
                EstadoPeticion::Enviada { .. } => false,
            })
            .map(|(id, c)| (c.orden, id.clone()))
            .collect();
        pendientes.sort_unstable();
        pendientes.into_iter().map(|(_, id)| id).collect()
    }

    /// La peticion `id`, si sigue en el ledger.
    #[must_use]
    pub fn obtener(&self, id: &I) -> Option<&Llamada<K, P>> {
        self.llamadas.get(id)
    }

    /// Marca la peticion como puesta en el cable.
    pub fn marcar_enviada(&mut self, id: &I, peticion: String) {
        if let Some(c) = self.llamadas.get_mut(id) {
            c.estado = EstadoPeticion::Enviada { peticion };
        }
    }

    /// El host dice que sigue con la primera ejecucion: devuelve el momento
    /// en el que hay que volver a preguntar.
    pub fn marcar_en_progreso(&mut self, id: &I, ahora: f64) -> f64 {
        let reintentar_en = ahora + REINTENTO_EN_PROGRESO_S;
        if let Some(c) = self.llamadas.get_mut(id) {
            c.estado = EstadoPeticion::EnProgreso { reintentar_en };
        }
        reintentar_en
    }

    /// Saca la peticion del ledger (o la devuelve si no estaba).
    pub fn tomar(&mut self, id: &I) -> Option<Llamada<K, P>> {
        self.llamadas.remove(id)
    }

    /// El socket se ha caido.
    ///
    /// Las peticiones **con ledger** vuelven a la cola: se reenviaran con el
    /// mismo `command_id`, asi que el host las ejecutara como mucho una vez.
    /// Las peticiones **sin ledger** que estaban en el cable se devuelven como
    /// **fallidas**: reenviarlas podria ejecutarlas dos veces.
    pub fn abajo(&mut self) -> Vec<(I, Llamada<K, P>)> {
        let fallidas: Vec<I> = self
            .llamadas
            .iter()
            .filter(|(_, c)| {
                c.command_id.is_none() && matches!(c.estado, EstadoPeticion::Enviada { .. })
            })
            .map(|(id, _)| id.clone())
            .collect();
        for c in self.llamadas.values_mut() {
            c.estado = EstadoPeticion::EnCola;
        }
        fallidas
            .into_iter()
            .filter_map(|id| self.llamadas.remove(&id).map(|c| (id, c)))
            .collect()
    }
}

/// Construye el prefijo de ids de un cliente.
///
/// El `client_instance_id` se usa tal cual si es corto y plano (solo letras
/// y digitos ASCII y guiones); si no, se usa su hash FNV-1a. Asi dos
/// clientes nunca comparten `command_id`.
#[must_use]
pub fn prefijo_de_cliente(cliente: &str, canal: Canal, semilla: u64) -> String {
    let plano = !cliente.is_empty()
        && cliente.len() <= CLIENTE_PLAIN_MAX
        && cliente
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let id = if plano {
        cliente.to_string()
    } else {
        format!("_{:016x}", fnv1a(cliente.as_bytes()))
    };
    format!("{id}-{}{:x}", canal.letra(), semilla)
}

/// 64-bit FNV-1a: estable en cualquier objetivo y suficiente para que dos
/// clientes no se pisen.
#[must_use]
pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Si la respuesta del host dice que la primera ejecucion sigue en curso.
///
/// El daemon pasa aqui el campo `receipt` de la respuesta; el upstream
/// comparaba el `Value` entero, aqui solo hace falta la cadena.
#[must_use]
pub fn es_receipt_en_progreso(receipt: Option<&str>) -> bool {
    receipt == Some("in_progress")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ledger() -> Ledger<u8, String, u32> {
        Ledger::nuevo("cliente-m1234")
    }

    #[test]
    fn una_peticion_con_ledger_recibe_command_id() {
        let mut l = ledger();
        assert!(l.anadir(1, 7, "carga".to_string(), true));
        let llamada = l.obtener(&1).expect("la peticion esta");
        assert_eq!(llamada.command_id.as_deref(), Some("cliente-m1234-1"));
        assert_eq!(llamada.estado, EstadoPeticion::EnCola);
    }

    #[test]
    fn una_peticion_sin_ledger_no_recibe_command_id() {
        let mut l = ledger();
        assert!(l.anadir(1, 7, "carga".to_string(), false));
        assert!(l
            .obtener(&1)
            .expect("la peticion esta")
            .command_id
            .is_none());
    }

    #[test]
    fn los_command_id_se_numeran_y_no_se_repiten() {
        let mut l = ledger();
        assert!(l.anadir(1, 7, "a".to_string(), true));
        assert!(l.anadir(2, 7, "b".to_string(), true));
        assert_eq!(
            l.obtener(&1).expect("p").command_id.as_deref(),
            Some("cliente-m1234-1")
        );
        assert_eq!(
            l.obtener(&2).expect("p").command_id.as_deref(),
            Some("cliente-m1234-2")
        );
    }

    #[test]
    fn un_id_repetido_no_pisa_la_peticion_anterior() {
        let mut l = ledger();
        assert!(l.anadir(1, 7, "primera".to_string(), true));
        assert!(!l.anadir(1, 7, "segunda".to_string(), true));
        assert_eq!(l.obtener(&1).expect("p").carga, "primera");
    }

    #[test]
    fn las_pendientes_siguen_el_orden_de_entrada() {
        let mut l = ledger();
        assert!(l.anadir(3, 7, "c".to_string(), true));
        assert!(l.anadir(1, 7, "a".to_string(), true));
        assert!(l.anadir(2, 7, "b".to_string(), true));
        assert_eq!(l.pendientes(0.0), vec![3, 1, 2]);
    }

    #[test]
    fn una_peticion_enviada_no_sale_hasta_que_se_tome() {
        let mut l = ledger();
        assert!(l.anadir(1, 7, "c".to_string(), true));
        l.marcar_enviada(&1, "req-1".to_string());
        assert!(l.pendientes(0.0).is_empty());
        assert_eq!(
            l.obtener(&1).expect("p").estado,
            EstadoPeticion::Enviada {
                peticion: "req-1".to_string()
            }
        );
    }

    #[test]
    fn una_peticion_en_progreso_vuelve_a_salir_al_vencerse() {
        let mut l = ledger();
        assert!(l.anadir(1, 7, "c".to_string(), true));
        let reintentar = l.marcar_en_progreso(&1, 100.0);
        assert_eq!(reintentar, 100.0 + REINTENTO_EN_PROGRESO_S);
        assert!(l.pendientes(100.5).is_empty());
        assert_eq!(l.pendientes(101.5), vec![1]);
    }

    #[test]
    fn al_caer_el_socket_la_peticion_con_ledger_vuelve_a_la_cola() {
        let mut l = ledger();
        assert!(l.anadir(1, 7, "c".to_string(), true));
        l.marcar_enviada(&1, "req-1".to_string());
        let fallidas = l.abajo();
        assert!(fallidas.is_empty(), "una peticion con ledger no se pierde");
        assert_eq!(l.pendientes(0.0), vec![1]);
        assert_eq!(
            l.obtener(&1).expect("p").command_id.as_deref(),
            Some("cliente-m1234-1"),
            "el command_id se conserva: el host la ejecutara una sola vez"
        );
    }

    #[test]
    fn al_caer_el_socket_la_peticion_sin_ledger_falla() {
        let mut l = ledger();
        assert!(l.anadir(1, 7, "c".to_string(), false));
        l.marcar_enviada(&1, "req-1".to_string());
        let fallidas = l.abajo();
        assert_eq!(fallidas.len(), 1);
        assert_eq!(fallidas[0].0, 1);
        assert!(l.obtener(&1).is_none(), "la fallida sale del ledger");
    }

    #[test]
    fn al_caer_el_socket_lo_que_esperaba_no_falla() {
        let mut l = ledger();
        assert!(l.anadir(1, 7, "c".to_string(), false));
        let fallidas = l.abajo();
        assert!(
            fallidas.is_empty(),
            "no estaba en el cable: no se puede haber ejecutado dos veces"
        );
        assert_eq!(l.pendientes(0.0), vec![1]);
    }

    #[test]
    fn tomar_saca_la_peticion_del_ledger() {
        let mut l = ledger();
        assert!(l.anadir(1, 7, "c".to_string(), true));
        let llamada = l.tomar(&1).expect("la peticion estaba");
        assert_eq!(llamada.tipo, 7);
        assert!(l.obtener(&1).is_none());
    }

    #[test]
    fn dos_clientes_distintos_no_comparten_prefijo() {
        let a = prefijo_de_cliente("cliente-a", Canal::Mcp, 1);
        let b = prefijo_de_cliente("cliente-b", Canal::Mcp, 1);
        assert_ne!(a, b);
    }

    #[test]
    fn dos_canales_del_mismo_cliente_no_comparten_prefijo() {
        let a = prefijo_de_cliente("cliente-a", Canal::Mcp, 1);
        let b = prefijo_de_cliente("cliente-a", Canal::Interno, 1);
        assert_ne!(a, b);
    }

    #[test]
    fn un_cliente_largo_o_raro_se_hashea() {
        let p = prefijo_de_cliente("cliente con espacios y 100 caracteres", Canal::Mcp, 7);
        assert!(p.starts_with('_'), "un id no plano se hashea: {p}");
        let hash = &p[1..17];
        assert_eq!(hash.len(), 16, "el hash ocupa 16 digitos hex: {p}");
        assert!(
            hash.chars().all(|c| c.is_ascii_hexdigit()),
            "el hash es hexadecimal: {p}"
        );
        assert!(p.ends_with("-m7"));
    }

    #[test]
    fn el_receipt_en_progreso_se_reconoce() {
        assert!(es_receipt_en_progreso(Some("in_progress")));
        assert!(!es_receipt_en_progreso(Some("done")));
        assert!(!es_receipt_en_progreso(None));
    }
}
