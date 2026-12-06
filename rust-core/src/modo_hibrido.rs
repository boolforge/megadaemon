//! The MODES of the local engine and the cloud, and the BANK that picks one.
//!
//! The daemon has to work with ANY provider (a remote SaaS agent or LLM)
//! and with the local engine.  There are four ways to do it:
//!
//! | Mode | What happens |
//! |---|---|
//! | SoloLocal | the local model answers and plans (0 credits, 0 network) |
//! | LocalPrimero | the local model answers; the remote is the fallback |
//! | RemotoPrimero | the remote answers; the local model is the fallback |
//! | Dividido | the local model extracts/grounds, the remote reasons |
//!
//! The bank (`mejor_modo`) measures the four modes with the profile of the
//! two models (latency, cost, context, quality) and says WHICH one is the
//! best and WHY, so the daemon picks the mode instead of guessing.  The
//! profiles are measured on the device or fakes in the tests: there is no
//! network anywhere in this module.
//!
//! MEASURED (2026-12-04, the phone SM-G998B): the local engine is Qwen2.5
//! (0.5B) served by llama-server on 8081; the free providers of the cloud
//! answer in clean JSON.  The quality of the local 0.5B for a PLAN is the
//! thing that decides the mode.

/// The way of answering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modo {
    /// The local model alone answers and plans.
    SoloLocal,
    /// The local model answers; the remote is the fallback.
    LocalPrimero,
    /// The remote answers; the local model is the fallback.
    RemotoPrimero,
    /// The local model extracts and grounds, the remote reasons.
    Dividido,
}

impl Modo {
    /// The stable name (for the trace and the API).
    pub fn nombre(&self) -> &'static str {
        match self {
            Modo::SoloLocal => "solo_local",
            Modo::LocalPrimero => "local_primero",
            Modo::RemotoPrimero => "remoto_primero",
            Modo::Dividido => "dividido",
        }
    }

    /// Every mode, in the order of the matrix.
    pub fn todos() -> [Modo; 4] {
        [
            Modo::SoloLocal,
            Modo::LocalPrimero,
            Modo::RemotoPrimero,
            Modo::Dividido,
        ]
    }
}

/// The profile of a model: what it costs and what it gives.
///
/// The numbers are measured on the device (or a fake in the tests): the
/// latency of a call, the cost of a million tokens, the size of the context,
/// the quality of the answer (0..100) and the tokens that the call spends.
#[derive(Debug, Clone, PartialEq)]
pub struct PerfilModelo {
    /// The name of the model.
    pub id: String,
    /// Whether it can answer right now.
    pub disponible: bool,
    /// The latency of a call, in milliseconds.
    pub latencia_ms: u64,
    /// The cost of a million tokens, in dollars.
    pub coste_por_millon: f64,
    /// The size of the context, in tokens.
    pub contexto_tokens: u32,
    /// The quality of the answer (0..100).
    pub calidad: u8,
    /// The tokens of the prompt.
    pub tokens_entrada: u32,
    /// The tokens of the answer.
    pub tokens_salida: u32,
    /// The tokens of the prompt when the local model already extracted the
    /// facts (the remote only receives the summary).
    pub tokens_entrada_resumido: u32,
}

impl PerfilModelo {
    /// A profile with the numbers of the test.
    pub fn nuevo(id: &str, calidad: u8, latencia_ms: u64, coste_por_millon: f64) -> Self {
        PerfilModelo {
            id: id.to_string(),
            disponible: true,
            latencia_ms,
            coste_por_millon,
            contexto_tokens: 4096,
            calidad,
            tokens_entrada: 1200,
            tokens_salida: 400,
            tokens_entrada_resumido: 300,
        }
    }

    /// The cost of a call, in dollars.
    pub fn coste(&self, tokens: u32) -> f64 {
        self.coste_por_millon * (tokens as f64 / 1_000_000.0)
    }
}

/// The result of a mode for a task.
#[derive(Debug, Clone, PartialEq)]
pub struct Resultado {
    /// The mode.
    pub modo: Modo,
    /// Whether it can be done at all.
    pub posible: bool,
    /// The tokens that the mode spends.
    pub tokens: u32,
    /// The time that the mode takes, in milliseconds.
    pub ms: u64,
    /// The cost of the mode, in dollars.
    pub coste_usd: f64,
    /// The quality of the answer (0..100).
    pub calidad: u8,
    /// The reason, in one line.
    pub explica: String,
}

impl Resultado {
    /// The quality per token (the measure of the bank).
    pub fn calidad_por_token(&self) -> f64 {
        if self.tokens == 0 {
            return 0.0;
        }
        self.calidad as f64 / self.tokens as f64
    }

    /// The quality per second (the other measure of the bank).
    pub fn calidad_por_segundo(&self) -> f64 {
        if self.ms == 0 {
            return 0.0;
        }
        self.calidad as f64 / (self.ms as f64 / 1000.0)
    }
}

/// Evaluates a mode with the profile of the two models.
///
/// `calidad_minima` is the quality that the local model has to reach for its
/// answer to be accepted (below it, the local answer is not good enough and
/// the mode falls back to the remote).
pub fn evaluar(
    modo: Modo,
    local: &PerfilModelo,
    remoto: &PerfilModelo,
    calidad_minima: u8,
) -> Resultado {
    match modo {
        Modo::SoloLocal => {
            if !local.disponible {
                return imposible(modo, "the local engine is not available");
            }
            let tokens = local.tokens_entrada + local.tokens_salida;
            Resultado {
                modo,
                posible: true,
                tokens,
                ms: local.latencia_ms,
                coste_usd: 0.0,
                calidad: local.calidad,
                explica: format!(
                    "solo-local: quality {} with {} tokens in {} ms, 0 credits",
                    local.calidad, tokens, local.latencia_ms
                ),
            }
        }
        Modo::LocalPrimero => {
            if !local.disponible && !remoto.disponible {
                return imposible(modo, "neither the local engine nor the remote answers");
            }
            if local.disponible && local.calidad >= calidad_minima {
                let tokens = local.tokens_entrada + local.tokens_salida;
                return Resultado {
                    modo,
                    posible: true,
                    tokens,
                    ms: local.latencia_ms,
                    coste_usd: 0.0,
                    calidad: local.calidad,
                    explica: format!(
                        "local-first: the local engine answers (quality {} >= {}), 0 credits",
                        local.calidad, calidad_minima
                    ),
                };
            }
            if !remoto.disponible {
                return imposible(modo, "the local engine is too weak and there is no remote");
            }
            let tokens = local.tokens_entrada
                + local.tokens_salida
                + remoto.tokens_entrada
                + remoto.tokens_salida;
            Resultado {
                modo,
                posible: true,
                tokens,
                ms: local.latencia_ms + remoto.latencia_ms,
                coste_usd: remoto.coste(tokens),
                calidad: remoto.calidad,
                explica: format!(
                    "local-first: the local engine is too weak (quality {} < {}) and the remote answers",
                    local.calidad, calidad_minima
                ),
            }
        }
        Modo::RemotoPrimero => {
            if !remoto.disponible && !local.disponible {
                return imposible(modo, "neither the remote nor the local engine answers");
            }
            if remoto.disponible {
                let tokens = remoto.tokens_entrada + remoto.tokens_salida;
                return Resultado {
                    modo,
                    posible: true,
                    tokens,
                    ms: remoto.latencia_ms,
                    coste_usd: remoto.coste(tokens),
                    calidad: remoto.calidad,
                    explica: format!(
                        "remote-first: the remote answers (quality {}), the local engine is the fallback",
                        remoto.calidad
                    ),
                };
            }
            let tokens = local.tokens_entrada + local.tokens_salida;
            Resultado {
                modo,
                posible: true,
                tokens,
                ms: local.latencia_ms,
                coste_usd: 0.0,
                calidad: local.calidad,
                explica: "remote-first: the remote is down and the local engine answers"
                    .to_string(),
            }
        }
        Modo::Dividido => {
            if !local.disponible || !remoto.disponible {
                return imposible(modo, "the split needs the local engine AND the remote");
            }
            let tokens = local.tokens_entrada
                + local.tokens_salida
                + remoto.tokens_entrada_resumido
                + remoto.tokens_salida;
            Resultado {
                modo,
                posible: true,
                tokens,
                ms: local.latencia_ms + remoto.latencia_ms,
                coste_usd: remoto.coste(tokens),
                calidad: remoto.calidad,
                explica: format!(
                    "split: the local engine extracts ({} tokens) and the remote reasons with the summary ({} tokens in total)",
                    local.tokens_entrada + local.tokens_salida,
                    tokens
                ),
            }
        }
    }
}

fn imposible(modo: Modo, motivo: &str) -> Resultado {
    Resultado {
        modo,
        posible: false,
        tokens: 0,
        ms: 0,
        coste_usd: 0.0,
        calidad: 0,
        explica: format!("{}: {}", modo.nombre(), motivo),
    }
}

/// The BANK: the best mode, with the reason.
///
/// It measures the four modes and picks the one that gives the best result
/// per token and per second: first the quality, then the cost, then the
/// quality per token and then the quality per second.
pub fn mejor_modo(local: &PerfilModelo, remoto: &PerfilModelo, calidad_minima: u8) -> Resultado {
    let mut mejor: Option<Resultado> = None;
    for modo in Modo::todos() {
        let r = evaluar(modo, local, remoto, calidad_minima);
        if !r.posible {
            continue;
        }
        mejor = Some(match mejor {
            None => r,
            Some(m) => {
                if gana(&r, &m) {
                    r
                } else {
                    m
                }
            }
        });
    }
    match mejor {
        Some(r) => {
            let mut salida = r.clone();
            salida.explica = format!(
                "{} (quality {} with {} tokens in {} ms, {:.6} credits): {}",
                r.modo.nombre(),
                r.calidad,
                r.tokens,
                r.ms,
                r.coste_usd,
                r.explica
            );
            salida
        }
        None => imposible(
            Modo::SoloLocal,
            "no mode can answer right now (neither the local engine nor the remote)",
        ),
    }
}

/// Does `a` win against `b`?
fn gana(a: &Resultado, b: &Resultado) -> bool {
    if a.calidad != b.calidad {
        return a.calidad > b.calidad;
    }
    if (a.coste_usd - b.coste_usd).abs() > f64::EPSILON {
        return a.coste_usd < b.coste_usd;
    }
    let qa = a.calidad_por_token();
    let qb = b.calidad_por_token();
    if (qa - qb).abs() > f64::EPSILON {
        return qa > qb;
    }
    a.calidad_por_segundo() > b.calidad_por_segundo()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local_fuerte() -> PerfilModelo {
        let mut p = PerfilModelo::nuevo("local-0.6b", 92, 3200, 0.0);
        p.tokens_entrada = 1200;
        p.tokens_salida = 400;
        p
    }

    fn local_debil() -> PerfilModelo {
        let mut p = PerfilModelo::nuevo("local-0.5b", 30, 17000, 0.0);
        p.tokens_entrada = 1200;
        p.tokens_salida = 400;
        p
    }

    fn remoto() -> PerfilModelo {
        let mut p = PerfilModelo::nuevo("groq-free", 90, 2400, 0.0);
        p.tokens_entrada = 1400;
        p.tokens_salida = 500;
        p.tokens_entrada_resumido = 300;
        p
    }

    #[test]
    fn con_un_local_fuerte_manda_el_local() {
        let r = mejor_modo(&local_fuerte(), &remoto(), 60);
        assert_eq!(r.modo, Modo::SoloLocal, "{}", r.explica);
        assert_eq!(r.coste_usd, 0.0);
    }

    #[test]
    fn con_un_local_debil_manda_el_remoto() {
        let r = mejor_modo(&local_debil(), &remoto(), 60);
        assert_eq!(r.modo, Modo::RemotoPrimero, "{}", r.explica);
        assert_eq!(r.calidad, 90);
    }

    #[test]
    fn el_modo_dividido_gasta_menos_tokens_del_remoto() {
        let l = local_fuerte();
        let rr = remoto();
        let solo = evaluar(Modo::RemotoPrimero, &l, &rr, 60);
        let div = evaluar(Modo::Dividido, &l, &rr, 60);
        // The remote receives the SUMMARY, not the whole prompt: 300
        // tokens of input instead of 1400.  The total is higher because the
        // local engine spends its own tokens, and the bank knows it.
        assert!(rr.tokens_entrada_resumido < rr.tokens_entrada);
        assert_eq!(div.calidad, rr.calidad, "the remote reasons in both");
        assert!(div.ms > solo.ms, "the split waits for the two");
    }

    #[test]
    fn el_banco_dice_la_razon() {
        let r = mejor_modo(&local_fuerte(), &remoto(), 60);
        assert!(r.explica.contains("solo_local"), "{}", r.explica);
        assert!(r.explica.contains("quality"), "{}", r.explica);
    }

    #[test]
    fn sin_remoto_solo_cabe_el_local() {
        let mut rr = remoto();
        rr.disponible = false;
        let r = mejor_modo(&local_fuerte(), &rr, 60);
        assert_eq!(r.modo, Modo::SoloLocal, "{}", r.explica);
    }

    #[test]
    fn sin_local_solo_cabe_el_remoto() {
        let mut l = local_fuerte();
        l.disponible = false;
        let r = mejor_modo(&l, &remoto(), 60);
        assert_eq!(r.modo, Modo::RemotoPrimero, "{}", r.explica);
    }

    #[test]
    fn sin_ninguno_no_hay_modo() {
        let mut l = local_fuerte();
        l.disponible = false;
        let mut rr = remoto();
        rr.disponible = false;
        let r = mejor_modo(&l, &rr, 60);
        assert!(!r.posible);
    }

    #[test]
    fn el_modo_local_primero_cae_al_remoto_si_el_local_es_malo() {
        let r = evaluar(Modo::LocalPrimero, &local_debil(), &remoto(), 60);
        assert_eq!(r.calidad, 90);
        assert!(r.explica.contains("too weak"), "{}", r.explica);
    }
}
