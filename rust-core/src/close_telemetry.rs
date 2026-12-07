// ! How a petition is CLOSED: the verdict and the use, without inventing data.
//!
// ! # ORIGIN (direct port, MIT)
//!
//! | upstream | fichero | simbolo |
//! |---|---|---|
//! | `Joey-Kot/Codex-Pass` | `src/proxy/audit.rs` | `Audit` / `terminal_outcome` / `capture_usage` / `observe_usage` / `accumulate_usage` |
//!
//! La atribucion esta en `docs/PORTES-TANDA6-LICENCIAS.md`.
//!
// ! # THAT IS TRANSPLANT (the idea, not the file)
//!
// ! 1. The end of a request has THREE verdicts (success, canceled, failure)
// !    and the failure has its REASON, which is not the same:
//!    * `canceled` / `canceled` -> la cancelo el upstream;
//!    * el cliente cancelo -> `client_canceled`;
//!    * una respuesta que no es un objeto -> `invalid_completed_response`;
//!    * un tipo de evento terminal que no es `response.completed` ->
//!      `upstream_terminal`;
//!    * `completed` -> exito;
//!    * cualquier otro estado -> `upstream_non_completed`.
//! 2. Un uso que NO viene NO es un uso de cero: se distinguen `ausente`,
//!    `null`, `invalido` y `con valor`. Sumar ceros inventa una medida.
// ! 3. There are two ways to collect usage: OBSERVE (reported value replaces
// !    to the previous one) and ACCUMULATE (adds), because a converted event can
// !    produce several pieces and the use of the upstream must be conserved.
// ! 4. The first token is measured once: the time to the first chunk with
// !    exit.
//!
// ! # ADAPTATIONS (because it is not a copy)
//!
// ! * Without axum, without sqlite, without chrono: here only the verdict, the use and the
// !   clock.
//! * `serde_json::Value` se queda (el daemon ya lo tiene) para leer el cuerpo
// !   of the answer.
// ! *The names are in Spanish.

use serde_json::Value;

// / The verdict of a petition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resultado {
    // / Be complete.
    Exito,
    // / It was canceled (by the client or by the upstream).
    Cancelado,
    // / Failed.
    Fallo,
}

impl Resultado {
    // / The short name.
    # [must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exito => "success",
            Self::Cancelado => "canceled",
            Self::Fallo => "failure",
        }
    }
}

// / Why a request failed (or was cancelled).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motivo {
    // / The response was not an object.
    RespuestaInvalida,
    /// El upstream cancelo.
    UpstreamCancelado,
    // / A terminal event arrived that is not that of completeness.
    UpstreamTerminado,
    // / The upstream responded with a non-complete status.
    NoCompletado,
    // / The client canceled.
    ClienteCancelo,
}

impl Motivo {
    // / The short name.
    # [must_use]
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

// / The types of events that DO have completeness.
const TIPOS_TERMINALES: [&str; 4] = [
    "",
    "response.completed",
    "image_generation.completed",
    "image_edit.completed",
];

// / The verdict of a request based on the response and the type of event.
///
/// Devuelve el veredicto y el motivo (el motivo es `None` si fue un exito).
# [must_use]
pub fn clasifica_fin(respuesta: &Value, tipo: &str) -> (Resultado, Option<Motivo>) {
    if !respuesta.is_object() {
        return (Resultado::Fallo, Some(Motivo::RespuestaInvalida));
    }
    let estado = respuesta["status"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if estado == "canceled" || estado == "canceled" {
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

// / The status of a use field: absent, null, invalid or with a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoUso {
    // / The field does not come.
    Ausente,
    /// El campo viene en `null`.
    Nulo,
    // / The field comes but it is not a usable number.
    Invalido,
    // / The field has value.
    Valor(i64),
}

// /The state of a field using the response body.
///
// / A data that does not arrive is NOT a zero: it is distinguished so that the telemetry does not
// / make up measurements.
# [must_use]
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

// / The use of a request, in tokens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Uso {
    // / Entry tokens.
    pub entrada: Option<i64>,
    // / Output tokens.
    pub salida: Option<i64>,
    /// Tokens leidos de la cache.
    pub lectura_cache: Option<i64>,
    // / Tokens written to the cache.
    pub escritura_cache: Option<i64>,
    // / Reasoning Tokens.
    pub razonamiento: Option<i64>,
}

impl Uso {
    // / Reported usage (replaces the above).
    # [must_use]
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

    // / ACCUMULATED use: the reported replaces, and what doesn't come stays.
    ///
    // / A converted event can produce multiple chunks and use the upstream
    // / we must preserve it; What does not arrive is not invented.
    # [must_use]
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

// / The closing of a request: what is reported at the end.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cierre {
    // / The model that responded.
    pub modelo: String,
    // / The verdict.
    pub resultado: Option<Resultado>,
    // / The reason for the failure or cancellation.
    pub motivo: Option<Motivo>,
    // /Milliseconds until the first token (if measured).
    pub primer_token_ms: Option<u64>,
    // / The use.
    pub uso: Uso,
}

impl Cierre {
    // / An empty closure.
    # [must_use]
    pub fn nuevo() -> Self {
        Self::default()
    }

    // / Write down the first token with output (only once: the first one rules).
    pub fn primer_token(&mut self, ms: u64) {
        if self.primer_token_ms.is_none() {
            self.primer_token_ms = Some(ms);
        }
    }

    // / Classifies the end of the request.
    pub fn clasifica(&mut self, respuesta: &Value, tipo: &str) {
        let (resultado, motivo) = clasifica_fin(respuesta, tipo);
        self.resultado = Some(resultado);
        self.motivo = motivo;
    }

    // / The client canceled: the verdict is cancelled, and it is not stepped on if it already was.
    pub fn cancela(&mut self) {
        if self.resultado != Some(Resultado::Cancelado) {
            self.resultado = Some(Resultado::Cancelado);
            self.motivo = Some(Motivo::ClienteCancelo);
        }
    }

    // / Observed use (replaces).
    pub fn observa(&mut self, respuesta: &Value) {
        self.uso = Uso::observado(respuesta);
    }

    // / Accumulated usage.
    pub fn acumula(&mut self, respuesta: &Value) {
        self.uso = Uso::acumulado(&self.uso, respuesta);
    }
}

# [cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    # [test]
    fn el_veredicto_distingue_los_motivos() {
        let ok = json!({"status": "completed"});
        assert_eq!(
            clasifica_fin(&ok, "response.completed"),
            (Resultado::Exito, None)
        );
        let cancelado = json!({"status": "canceled"});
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

    # [test]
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

    # [test]
    fn observar_sustituye_y_acumular_suma() {
        let uno = json!({"usage": {"input_tokens": 10, "output_tokens": 2}});
        let dos = json!({"usage": {"input_tokens": 5}});
        let observado = Uso::observado(&uno);
        assert_eq!(observado.entrada, Some(10));
        let acumulado = Uso::acumulado(&observado, &dos);
        assert_eq!(acumulado.entrada, Some(15));
        assert_eq!(acumulado.salida, Some(2));
        // What does not arrive is not invented or erased.
        let sin_uso = Uso::acumulado(&acumulado, &json!({}));
        assert_eq!(sin_uso.entrada, Some(15));
    }

    # [test]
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
        // A cancellation already decided is not followed by another cancellation.
        c.cancela();
        assert_eq!(c.motivo, Some(Motivo::ClienteCancelo));
        assert_eq!(Resultado::Exito.as_str(), "success");
        assert_eq!(Motivo::NoCompletado.as_str(), "upstream_non_completed");
    }
}
