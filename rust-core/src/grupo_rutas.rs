//! Grupo de rutas: un **ID de modelo estable** que aponta a varios upstreams
//! con una politica de seleccion explicita, y **cada intento deja rastro**.
//!
//! PROBLEMA REAL: el cliente nunca deberia ver la URL ni la clave del
//! proveedor: ve un ID de modelo y una clave local. Pero si el "si el
//! proveedor A falla usa B" esta escrito en una tabla de `if` sueltos por el
//! gateway, nadie puede auditar a quien se le respondio, ni saber que camino
//! se agoto, ni reproducir el resultado.
//!
//! LA IDEA QUE SE TRASPLANTA (de `blueokanna/Crabforge`,
//! `crates/core/src/gateway.rs`, `router` y `Gateway`):
//!
//! 1. Un **grupo de rutas** publica un ID de modelo estable; detras hay
//!    varios destinos (upstreams), cada uno con su ID, su modelo upstream y
//!    su peso.
//! 2. La **politica de seleccion** es explicita y de una de cuatro clases:
//!    failover ordenado, rotacion, ponderada o manual.
//! 3. Un destino **no disponible** no se elige: el failover lo salta.
//! 4. **Cada intento se registra**: cliente, gateway, modelo upstream y estado
//!    HTTP. La observabilidad es por intento, no por peticion.
//! 5. En modo **manual** no se elige nada solo: si no hay eleccion explicita,
//!    no hay destino.
//!
//! QUE SE TRASPLANTA Y QUE NO
//!
//! - Se trasplantan la idea y el modelo de datos (`router`, `Gateway`,
//!   `Target`). El upstream es PolyForm (no OSI): **reimplementacion de la
//!   idea**, no copia.
//! - NO se trasplanta el servidor HTTP ni la catalogo de proveedores: en el
//!   daemon eso vive en `llm_gateway.rs` y `provider_catalog.rs`.
//! - Sin dependencias externas: solo `std`.
//!
//! PUERTO: blueokanna/Crabforge `crates/core/src/gateway.rs` (`router`,
//! `Gateway`, `Target`) — PolyForm Perimeter 1.0.0 (no OSI) =>
//! reimplementacion de la idea — 2026-12-04.

/// Como se elige el destino de una peticion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PoliticaSeleccion {
    /// Se prueban en orden y se salta el que no esta disponible.
    #[default]
    FailoverOrdenado,
    /// Se reparten por turnos: el mas usado de menos.
    Rotacion,
    /// Se reparten segun su peso.
    Ponderada,
    /// Solo el que elijio una persona; si nadie eligio, no hay destino.
    Manual,
}

/// Un destino (upstream) dentro del grupo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Destino {
    /// Identificador del destino.
    pub id: String,
    /// Modelo que se pide al upstream.
    pub modelo_upstream: String,
    /// Peso, para la politica ponderada.
    pub peso: u32,
    /// Si el destino esta disponible ahora mismo.
    pub disponible: bool,
}

impl Destino {
    /// Destino disponible con el peso indicado.
    pub fn nuevo(id: &str, modelo_upstream: &str, peso: u32) -> Self {
        Self {
            id: id.to_string(),
            modelo_upstream: modelo_upstream.to_string(),
            peso,
            disponible: true,
        }
    }
}

/// Como termino un intento.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultadoIntento {
    /// Se respondio desde ese destino.
    Atendido,
    /// No habia destino disponible.
    SinDestino,
    /// El destino fallo.
    Fallido,
}

/// Un intento que se deja registrado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Intento {
    /// Quien pidio (el cliente).
    pub cliente: String,
    /// Por que gateway entro la peticion.
    pub gateway: String,
    /// Modelo del upstream al que se intento (vacio si no habia destino).
    pub modelo_upstream: String,
    /// Estado HTTP de la respuesta.
    pub estado_http: u16,
    /// Como termino.
    pub resultado: ResultadoIntento,
}

/// Un grupo de rutas: un ID de modelo publicado y sus destinos.
#[derive(Debug, Clone, Default)]
pub struct GrupoRutas {
    /// ID de modelo que ven los clientes.
    pub modelo_publicado: String,
    /// Politica de seleccion.
    pub politica: PoliticaSeleccion,
    /// Destinos del grupo, en orden.
    pub destinos: Vec<Destino>,
    /// Intentos registrados.
    pub intentos: Vec<Intento>,
    /// Cursor de rotacion y de reparto ponderado.
    cursor: usize,
    /// Eleccion manual (politica manual).
    eleccion_manual: Option<String>,
}

impl GrupoRutas {
    /// Grupo vacio.
    pub fn nuevo(
        modelo_publicado: &str,
        politica: PoliticaSeleccion,
        destinos: Vec<Destino>,
    ) -> Self {
        Self {
            modelo_publicado: modelo_publicado.to_string(),
            politica,
            destinos,
            intentos: Vec::new(),
            cursor: 0,
            eleccion_manual: None,
        }
    }

    /// Elige destino para un cliente y **deja el intento registrado**.
    ///
    /// Devuelve el destino elegido. Si no hay ninguno, se registra el intento
    /// con el resultado `SinDestino`: tambien eso hay que poder auditar.
    pub fn seleccionar(&mut self, cliente: &str, gateway: &str) -> Option<Destino> {
        let elegido = self.elegir_destino();
        let (modelo, estado, resultado) = match &elegido {
            Some(d) => (
                d.modelo_upstream.clone(),
                200u16,
                ResultadoIntento::Atendido,
            ),
            None => (String::new(), 503u16, ResultadoIntento::SinDestino),
        };
        self.intentos.push(Intento {
            cliente: cliente.to_string(),
            gateway: gateway.to_string(),
            modelo_upstream: modelo,
            estado_http: estado,
            resultado,
        });
        elegido
    }

    /// Registra que un destino fallo (y por tanto deja de estar disponible).
    pub fn registrar_fallo(&mut self, id: &str) {
        if let Some(d) = self.destinos.iter_mut().find(|d| d.id == id) {
            d.disponible = false;
        }
        if let Some(ultimo) = self.intentos.last_mut() {
            if ultimo.modelo_upstream.is_empty() {
                ultimo.estado_http = 503;
                ultimo.resultado = ResultadoIntento::SinDestino;
            } else {
                ultimo.estado_http = 502;
                ultimo.resultado = ResultadoIntento::Fallido;
            }
        }
    }

    /// Fija la eleccion manual (politica manual).
    pub fn elegir_manual(&mut self, id: &str) {
        self.eleccion_manual = Some(id.to_string());
    }

    /// Los intentos registrados.
    pub fn intentos(&self) -> &[Intento] {
        &self.intentos
    }

    /// Elige destino segun la politica, sin registrar nada.
    fn elegir_destino(&mut self) -> Option<Destino> {
        match self.politica {
            PoliticaSeleccion::FailoverOrdenado => {
                self.destinos.iter().find(|d| d.disponible).cloned()
            }
            PoliticaSeleccion::Rotacion => {
                let total = self.destinos.len();
                if total == 0 {
                    return None;
                }
                for salto in 0..total {
                    let idx = (self.cursor + salto) % total;
                    if self.destinos[idx].disponible {
                        self.cursor = (idx + 1) % total;
                        return Some(self.destinos[idx].clone());
                    }
                }
                None
            }
            PoliticaSeleccion::Ponderada => {
                let total: u32 = self
                    .destinos
                    .iter()
                    .filter(|d| d.disponible)
                    .map(|d| d.peso)
                    .sum();
                if total == 0 {
                    return None;
                }
                let mut ticket = (self.cursor as u32) % total;
                self.cursor += 1;
                for d in self.destinos.iter().filter(|d| d.disponible) {
                    if ticket < d.peso {
                        return Some(d.clone());
                    }
                    ticket -= d.peso;
                }
                None
            }
            PoliticaSeleccion::Manual => {
                let elegido = self.eleccion_manual.clone()?;
                self.destinos
                    .iter()
                    .find(|d| d.id == elegido && d.disponible)
                    .cloned()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grupo(politica: PoliticaSeleccion) -> GrupoRutas {
        GrupoRutas::nuevo(
            "modelo-estable",
            politica,
            vec![
                Destino::nuevo("a", "up-a", 1),
                Destino::nuevo("b", "up-b", 1),
                Destino::nuevo("c", "up-c", 1),
            ],
        )
    }

    /// El failover toma el primer destino disponible.
    #[test]
    fn el_failover_toma_el_primer_destino_disponible() {
        let mut g = grupo(PoliticaSeleccion::FailoverOrdenado);
        let d = g.seleccionar("cliente-1", "gw").expect("hay destino");
        assert_eq!(d.id, "a");
    }

    /// El failover salta el destino que no esta disponible.
    #[test]
    fn el_failover_salta_un_destino_no_disponible() {
        let mut g = grupo(PoliticaSeleccion::FailoverOrdenado);
        g.registrar_fallo("a");
        let d = g.seleccionar("cliente-1", "gw").expect("hay destino");
        assert_eq!(d.id, "b", "el destino caido no se elige");
    }

    /// La rotacion reparte y vuelve a empezar.
    #[test]
    fn la_rotacion_avanza_y_vuelve_a_empezar() {
        let mut g = grupo(PoliticaSeleccion::Rotacion);
        let primero = g.seleccionar("c", "gw").expect("destino").id;
        let segundo = g.seleccionar("c", "gw").expect("destino").id;
        let tercero = g.seleccionar("c", "gw").expect("destino").id;
        let cuarto = g.seleccionar("c", "gw").expect("destino").id;
        assert_eq!(primero, "a");
        assert_eq!(segundo, "b");
        assert_eq!(tercero, "c");
        assert_eq!(cuarto, "a", "la rotacion vuelve al principio");
    }

    /// La ponderada reparte segun los pesos.
    #[test]
    fn la_ponderada_reparte_segun_los_pesos() {
        let mut g = GrupoRutas::nuevo(
            "modelo-estable",
            PoliticaSeleccion::Ponderada,
            vec![
                Destino::nuevo("gordo", "up-a", 3),
                Destino::nuevo("flaco", "up-b", 1),
            ],
        );
        let mut gordo = 0;
        let mut flaco = 0;
        for _ in 0..8 {
            let d = g.seleccionar("c", "gw").expect("destino");
            if d.id == "gordo" {
                gordo += 1;
            } else {
                flaco += 1;
            }
        }
        assert_eq!(gordo, 6);
        assert_eq!(flaco, 2);
    }

    /// En modo manual no se elige nada solo.
    #[test]
    fn la_politica_manual_no_elige_solo() {
        let mut g = grupo(PoliticaSeleccion::Manual);
        assert!(
            g.seleccionar("c", "gw").is_none(),
            "sin eleccion explicita no hay destino"
        );
        g.elegir_manual("b");
        let d = g.seleccionar("c", "gw").expect("destino elegido a mano");
        assert_eq!(d.id, "b");
    }

    /// Cada intento deja rastro observable.
    #[test]
    fn cada_intento_deja_rastro_observable() {
        let mut g = grupo(PoliticaSeleccion::FailoverOrdenado);
        g.seleccionar("cliente-9", "gateway-local");
        let i = &g.intentos()[0];
        assert_eq!(i.cliente, "cliente-9");
        assert_eq!(i.gateway, "gateway-local");
        assert_eq!(i.modelo_upstream, "up-a");
        assert_eq!(i.estado_http, 200);
        assert_eq!(i.resultado, ResultadoIntento::Atendido);
    }

    /// Un intento sin destino tambien queda registrado.
    #[test]
    fn un_intento_sin_destino_tambien_queda_registrado() {
        let mut g = GrupoRutas::nuevo("modelo-estable", PoliticaSeleccion::Manual, vec![]);
        assert!(g.seleccionar("c", "gw").is_none());
        let i = &g.intentos()[0];
        assert_eq!(i.resultado, ResultadoIntento::SinDestino);
        assert_eq!(i.estado_http, 503);
    }

    /// Un fallo marca el destino como no disponible y se refleja en el
    /// intento.
    #[test]
    fn un_fallo_deja_el_destino_no_disponible() {
        let mut g = grupo(PoliticaSeleccion::FailoverOrdenado);
        g.seleccionar("c", "gw");
        g.registrar_fallo("a");
        assert!(!g.destinos[0].disponible);
        assert_eq!(g.intentos()[0].resultado, ResultadoIntento::Fallido);
        assert_eq!(g.intentos()[0].estado_http, 502);
    }
}
