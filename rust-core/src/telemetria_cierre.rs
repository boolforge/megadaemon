//! Como se CIERRA una peticion: el veredicto y el uso, sin inventar datos.
//!
//! # ORIGEN (puerto directo, MIT)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `Joey-Kot/Codex-Pass` | `src/proxy/audit.rs` | `Audit` / `terminal_outcome` / `capture_usage` / `observe_usage` / `accumulate_usage` |
//!
//! La atribucion esta en `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
//! # QUE SE TRASPLANTA (la idea, no el fichero)
//!
//! 1. El final de una peticion tiene TRES veredictos (exito, cancelado, fallo)
//!    y el fallo tiene su MOTIVO, que no es el mismo:
//!    * `canceled` / `cancelled` -> la cancelo el upstream;
//!    * el cliente cancelo -> `client_canceled`;
//!    * una respuesta que no es un objeto -> `invalid_completed_response`;
//!    * un tipo de evento terminal que no es `response.completed` ->
//!      `upstream_terminal`;
//!    * `completed` -> exito;
//!    * cualquier otro estado -> `upstream_non_completed`.
//! 2. Un uso que NO viene NO es un uso de cero: se distinguen `ausente`,
//!    `null`, `invalido` y `con valor`. Sumar ceros inventa una medida.
//! 3. Hay dos formas de recoger el uso: OBSERVAR (el valor reportado sustituye
//!    al anterior) y ACUMULAR (se suma), porque un evento convertido puede
//!    producir varios trozos y el uso del upstream hay que conservarlo.
//! 4. El primer token se mide una vez: el tiempo hasta el primer trozo con
//!    salida.
//!
//! # ADAPTACIONES (por que no es una copia)
//!
//! * Sin axum, sin sqlite, sin chrono: aqui solo el veredicto, el uso y el
//!   reloj.
//! * `serde_json::Value` se queda (el daemon ya lo tiene) para leer el cuerpo
//!   de la respuesta.
//! * Los nombres van en español.

use serde_json::Value;

/// El veredicto de una peticion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resultado {
    /// Se completo.
    Exito,
    /// Se cancelo (por el cliente o por el upstream).
    Cancelado,
    /// Fallo.
    Fallo,
}

impl Resultado {
    /// El nombre corto.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exito => "success",
            Self::Cancelado => "canceled",
            Self::Fallo => "failure",
        }
    }
}

/// Por que fallo (o se cancelo) una peticion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motivo {
    /// La respuesta no era un objeto.
    RespuestaInvalida,
    /// El upstream cancelo.
    UpstreamCancelado,
    /// Llego un evento terminal que no es el de completitud.
    UpstreamTerminado,
    /// El upstream respondio con un estado que no es de completitud.
    NoCompletado,
    /// El cliente cancelo.
    ClienteCancelo,
}

impl Motivo {
    /// El nombre corto.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RespuestaInvalida => "invalid_completed_response",
            Self::UpstreamCancelado => "upstream_canceled",
            Self::UpstreamTerminado => "upstream_terminal",
            Self::NoCompletado => "upstream_non_completed",
            Self::ClienteCancelo => "client_canceled",
        }
    }
}

/// Los tipos de evento que SI son de completitud.
const TIPOS_TERMINALES: [&str; 4] = [
    "",
    "response.completed",
    "image_generation.completed",
    "image_edit.completed",
];

/// El veredicto de una peticion a partir de la respuesta y del tipo de evento.
///
/// Devuelve el veredicto y el motivo (el motivo es `None` si fue un exito).
#[must_use]
pub fn clasifica_fin(respuesta: &Value, tipo: &str) -> (Resultado, Option<Motivo>) {
    if !respuesta.is_object() {
        return (Resultado::Fallo, Some(Motivo::RespuestaInvalida));
    }
    let estado = respuesta["status"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if estado == "canceled" || estado == "cancelled" {
        return (Resultado::Cancelado, Some(Motivo::UpstreamCancelado));
    }
    if !TIPOS_TERMINALES.contains(&tipo) {
        return (Resultado::Fallo, Some(Motivo::UpstreamTerminado));
    }
    if estado.is_empty() || estado == "completed" {
        return (Resultado::Exito, None);
    }
    (Resultado::Fallo, Some(Motivo::NoCompletado))
}

/// El estado de un campo de uso: ausente, nulo, invalido o con valor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoUso {
    /// El campo no viene.
    Ausente,
    /// El campo viene en `null`.
    Nulo,
    /// El campo viene pero no es un numero usable.
    Invalido,
    /// El campo tiene valor.
    Valor(i64),
}

/// El estado de un campo de uso del cuerpo de la respuesta.
///
/// Un dato que no llega NO es un cero: se distingue para que la telemetria no
/// invente medidas.
#[must_use]
pub fn estado_uso(campo: Option<&Value>) -> EstadoUso {
    match campo {
        None => EstadoUso::Ausente,
        Some(Value::Null) => EstadoUso::Nulo,
        Some(v) => match v.as_i64() {
            Some(n) if n >= 0 => EstadoUso::Valor(n),
            _ => EstadoUso::Invalido,
        },
    }
}

/// El uso de una peticion, en tokens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Uso {
    /// Tokens de entrada.
    pub entrada: Option<i64>,
    /// Tokens de salida.
    pub salida: Option<i64>,
    /// Tokens leidos de la cache.
    pub lectura_cache: Option<i64>,
    /// Tokens escritos en la cache.
    pub escritura_cache: Option<i64>,
    /// Tokens de razonamiento.
    pub razonamiento: Option<i64>,
}

impl Uso {
    /// El uso Reported (sustituye lo anterior).
    #[must_use]
    pub fn observado(cuerpo: &Value) -> Self {
        let uso = cuerpo.get("usage");
        let entrada = uso.and_then(|u| u.get("input_tokens"));
        let salida = uso.and_then(|u| u.get("output_tokens"));
        let detalle_entrada = uso
            .and_then(|u| u.get("input_tokens_details"))
            .or_else(|| uso.and_then(|u| u.get("input_token_details")));
        let detalle_salida = uso
            .and_then(|u| u.get("output_tokens_details"))
            .or_else(|| uso.and_then(|u| u.get("output_token_details")));
        Self {
            entrada: numero(entrada),
            salida: numero(salida),
            lectura_cache: detalle_entrada.and_then(|d| numero(d.get("cached_tokens"))),
            escritura_cache: detalle_entrada.and_then(|d| numero(d.get("cache_write_tokens"))),
            razonamiento: detalle_salida.and_then(|d| numero(d.get("reasoning_tokens"))),
        }
    }

    /// El uso ACUMULADO: el reported sustituye, y lo que no viene se queda.
    ///
    /// Un evento convertido puede producir varios trozos y el uso del upstream
    /// hay que conservarlo; lo que no llega no se inventa.
    #[must_use]
    pub fn acumulado(anterior: &Uso, cuerpo: &Value) -> Self {
        let nuevo = Self::observado(cuerpo);
        Self {
            entrada: combina(anterior.entrada, nuevo.entrada),
            salida: combina(anterior.salida, nuevo.salida),
            lectura_cache: combina(anterior.lectura_cache, nuevo.lectura_cache),
            escritura_cache: combina(anterior.escritura_cache, nuevo.escritura_cache),
            razonamiento: combina(anterior.razonamiento, nuevo.razonamiento),
        }
    }
}

fn numero(campo: Option<&Value>) -> Option<i64> {
    match estado_uso(campo) {
        EstadoUso::Valor(n) => Some(n),
        _ => None,
    }
}

fn combina(anterior: Option<i64>, nuevo: Option<i64>) -> Option<i64> {
    match (anterior, nuevo) {
        (Some(a), Some(b)) => Some(a.saturating_add(b)),
        (None, b) => b,
        (a, None) => a,
    }
}

/// El cierre de una peticion: lo que se reporta al final.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cierre {
    /// El modelo que respondio.
    pub modelo: String,
    /// El veredicto.
    pub resultado: Option<Resultado>,
    /// El motivo del fallo o de la cancelacion.
    pub motivo: Option<Motivo>,
    /// Milisegundos hasta el primer token (si se midio).
    pub primer_token_ms: Option<u64>,
    /// El uso.
    pub uso: Uso,
}

impl Cierre {
    /// Un cierre vacio.
    #[must_use]
    pub fn nuevo() -> Self {
        Self::default()
    }

    /// Anota el primer token con salida (una sola vez: el primero manda).
    pub fn primer_token(&mut self, ms: u64) {
        if self.primer_token_ms.is_none() {
            self.primer_token_ms = Some(ms);
        }
    }

    /// Clasifica el final de la peticion.
    pub fn clasifica(&mut self, respuesta: &Value, tipo: &str) {
        let (resultado, motivo) = clasifica_fin(respuesta, tipo);
        self.resultado = Some(resultado);
        self.motivo = motivo;
    }

    /// El cliente cancelo: el veredicto es cancelado, y no se pisa si ya lo estaba.
    pub fn cancela(&mut self) {
        if self.resultado != Some(Resultado::Cancelado) {
            self.resultado = Some(Resultado::Cancelado);
            self.motivo = Some(Motivo::ClienteCancelo);
        }
    }

    /// El uso observado (sustituye).
    pub fn observa(&mut self, respuesta: &Value) {
        self.uso = Uso::observado(respuesta);
    }

    /// El uso acumulado.
    pub fn acumula(&mut self, respuesta: &Value) {
        self.uso = Uso::acumulado(&self.uso, respuesta);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn el_veredicto_distingue_los_motivos() {
        let ok = json!({"status": "completed"});
        assert_eq!(
            clasifica_fin(&ok, "response.completed"),
            (Resultado::Exito, None)
        );
        let cancelado = json!({"status": "cancelled"});
        assert_eq!(
            clasifica_fin(&cancelado, "response.completed"),
            (Resultado::Cancelado, Some(Motivo::UpstreamCancelado))
        );
        let invalida = json!("no soy un objeto");
        assert_eq!(
            clasifica_fin(&invalida, "response.completed"),
            (Resultado::Fallo, Some(Motivo::RespuestaInvalida))
        );
        let otro_tipo = json!({"status": "completed"});
        assert_eq!(
            clasifica_fin(&otro_tipo, "response.in_progress"),
            (Resultado::Fallo, Some(Motivo::UpstreamTerminado))
        );
        let raro = json!({"status": "weird"});
        assert_eq!(
            clasifica_fin(&raro, "response.completed"),
            (Resultado::Fallo, Some(Motivo::NoCompletado))
        );
    }

    #[test]
    fn un_uso_que_no_viene_no_es_un_uso_de_cero() {
        assert_eq!(estado_uso(None), EstadoUso::Ausente);
        assert_eq!(estado_uso(Some(&Value::Null)), EstadoUso::Nulo);
        assert_eq!(estado_uso(Some(&json!("texto"))), EstadoUso::Invalido);
        assert_eq!(estado_uso(Some(&json!(-1))), EstadoUso::Invalido);
        assert_eq!(estado_uso(Some(&json!(7))), EstadoUso::Valor(7));
        let vacio = Uso::observado(&json!({}));
        assert_eq!(vacio.entrada, None);
        assert_ne!(vacio.entrada, Some(0));
    }

    #[test]
    fn observar_sustituye_y_acumular_suma() {
        let uno = json!({"usage": {"input_tokens": 10, "output_tokens": 2}});
        let dos = json!({"usage": {"input_tokens": 5}});
        let observado = Uso::observado(&uno);
        assert_eq!(observado.entrada, Some(10));
        let acumulado = Uso::acumulado(&observado, &dos);
        assert_eq!(acumulado.entrada, Some(15));
        assert_eq!(acumulado.salida, Some(2));
        // Lo que no llega no se inventa ni se borra.
        let sin_uso = Uso::acumulado(&acumulado, &json!({}));
        assert_eq!(sin_uso.entrada, Some(15));
    }

    #[test]
    fn el_cierre_toma_el_primer_token_y_el_motivo() {
        let mut c = Cierre::nuevo();
        c.primer_token(120);
        c.primer_token(400);
        assert_eq!(c.primer_token_ms, Some(120));
        c.clasifica(&json!({"status": "completed"}), "response.completed");
        assert_eq!(c.resultado, Some(Resultado::Exito));
        assert_eq!(c.motivo, None);
        c.cancela();
        assert_eq!(c.resultado, Some(Resultado::Cancelado));
        assert_eq!(c.motivo, Some(Motivo::ClienteCancelo));
        // Una cancelacion ya decidida no se pisa con otra cancelacion.
        c.cancela();
        assert_eq!(c.motivo, Some(Motivo::ClienteCancelo));
        assert_eq!(Resultado::Exito.as_str(), "success");
        assert_eq!(Motivo::NoCompletado.as_str(), "upstream_non_completed");
    }
}
