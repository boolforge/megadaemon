// ! MegaDaemon v13.4 — Agent Gap Round: Tolerant parsing of proposals.
//!
// ! What it brings: The ability for a reviewer to read what has already been researched and propose
// ! a LIMITED number of extra jobs (the "gaps" that remain unanswered),
// ! without the agent repeating himself.
//!
//! De donde sale (puerto): `sbharga/rsc`, `src/research/gaps.rs`
//! (`MAX_GAP_AGENTS`, `gap_instructions`, `parse_gaps`). El upstream es una
//! ronda opcional: el revisor devuelve `{"notes": "...", "gaps": [{title, brief}]}`.
// ! Here **the pure part** is carried out: the tolerant parsing and the distribution of the
// ! input budget among agents who have finished.
//!
//! Donde se usa en el daemon: `crate::agent_mejora` (la nota de aprendizaje
//! se propone en esta misma forma) y `crate::agent_digest` (el presupuesto de
//! entrada se reparte con `per_agent_char_budget`).
//!
//! Convenciones: nada de `panic` ni de `unwrap` fuera de los tests; la API
//! publica es tolerante (`ok:false` + motivo) y devuelve `serde_json::Value`.

use serde_json::{json, Value};

// / Maximum number of proposals accepted from a round of slots.
pub const MAX_GAPS: usize = 4;

// / A proposal for additional work: a title and a self-contained assignment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap {
    // / Short title of the proposal (mandatory: without a title there is no proposal).
    pub title: String,
    // / 2-3 sentence assignment: what needs to be found out and what gap it solves.
    pub brief: String,
}

// / Result of a round of gaps.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GapReview {
    // / Reviewer's notes: that remains unanswered or that contradicts itself.
    pub notes: String,
    /// Propuestas aceptadas (como mucho `MAX_GAPS`).
    pub gaps: Vec<Gap>,
    // / Valid proposals that were left out due to the limit. It is a fact
    // / measured, not an opinion: says whether the cap has cut real work.
    pub dropped: usize,
}

// / Parse the text returned by the reviewer.
///
/// Devuelve `None` cuando el texto no es el JSON esperado (no es JSON, o le
/// falta el array `gaps`): el llamante decide que hacer con ese fallo en vez
// / to receive an empty list that looks like "there are no gaps."
# [must_use]
pub fn parse_gap_review(text: &str) -> Option<GapReview> {
    let value: Value = serde_json::from_str(text).ok()?;
    parse_gap_review_value(&value)
}

/// Parsea la ronda de huecos desde un `serde_json::Value` ya deserializado.
///
/// Es la misma regla que `parse_gap_review`, pero sin volver a pasar por texto:
/// el daemon ya habla en `Value` de punta a punta.
# [must_use]
pub fn parse_gap_review_value(value: &Value) -> Option<GapReview> {
    // El array `gaps` es obligatorio: sin el, la salida no es la esperada.
    let items = value.get("gaps")?.as_array()?;

    let mut gaps: Vec<Gap> = Vec::new();
    let mut dropped = 0usize;
    for item in items {
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        if title.is_empty() {
            // Without a title there is no proposal to discard: it is ignored.
            continue;
        }
        let brief = item
            .get("brief")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        if gaps.len() < MAX_GAPS {
            gaps.push(Gap {
                title: title.to_string(),
                brief: brief.to_string(),
            });
        } else {
            dropped += 1;
        }
    }

    let notes = value
        .get("notes")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    Some(GapReview {
        notes,
        gaps,
        dropped,
    })
}

// / API publishes to JSON: parses the text and returns the result or reason
// / of the failure. It never throws an exception.
# [must_use]
pub fn gap_review_json(text: &str) -> Value {
    match parse_gap_review(text) {
        Some(review) => {
            let gaps: Vec<Value> = review
                .gaps
                .iter()
                .map(|gap| json!({ "title": gap.title, "brief": gap.brief }))
                .collect();
            json!({
                "ok": true,
                "notes": review.notes,
                "gaps": gaps,
                "dropped": review.dropped,
                "max_gaps": MAX_GAPS,
            })
        }
        None => json!({
            "ok": false,
            "motivo": "the output is not the JSON expected from the gap round",
        }),
    }
}

// / Distribution of the entry budget among the agents who have finished.
///
// / It is the budget in characters of each report when summarized: the
/// presupuesto total de entrada dividido entre los agentes `done`, con un
// / margin of 4 characters per token. If there is no finished agent,
// / divide by 1 (never by zero) to avoid overflow.
///
/// `total_input_tokens` es el presupuesto de entrada de la ronda.
# [must_use]
pub fn per_agent_char_budget(total_input_tokens: u64, done_agents: usize) -> usize {
    let done = u64::try_from(done_agents).unwrap_or(0).max(1);
    let tokens = total_input_tokens / done;
    usize::try_from(tokens.saturating_mul(4)).unwrap_or(usize::MAX)
}

# [cfg(test)]
mod tests {
    use super::*;

    # [test]
    fn parse_trims_and_caps() {
        let text = r#"{"notes":" n ","gaps":[{"title":" A ","brief":" b "},{"title":" ","brief":"x"},
            {"title":"B","brief":"b"},{"title":"C","brief":"c"},{"title":"D","brief":"d"},{"title":"E","brief":"e"}]}"#;
        let review = parse_gap_review(text).expect("el JSON es valido");
        assert_eq!(review.notes, "n");
        assert_eq!(review.gaps.len(), MAX_GAPS);
        assert_eq!(
            review.gaps[0],
            Gap {
                title: "A".into(),
                brief: "b".into()
            }
        );
        assert_eq!(review.gaps[3].title, "D");
        // The proposal without a title does not count as cut: it was not a proposal.
        assert_eq!(review.dropped, 1);
    }

    # [test]
    fn parse_rejects_unexpected_output() {
        assert!(parse_gap_review("nope").is_none());
        assert!(parse_gap_review(r#"{"notes":"n"}"#).is_none());
        assert!(parse_gap_review(r#"{"notes":"n","gaps":"no"}"#).is_none());
    }

    # [test]
    fn parse_accepts_empty_gap_list() {
        let review = parse_gap_review(r#"{"notes":"n","gaps":[]}"#).expect("shape valido");
        assert!(review.gaps.is_empty());
        assert_eq!(review.dropped, 0);
    }

    # [test]
    fn json_api_reports_the_reason() {
        let ok = gap_review_json(r#"{"notes":"n","gaps":[{"title":"A","brief":"b"}]}"#);
        assert_eq!(ok["ok"], json!(true));
        assert_eq!(ok["gaps"][0]["title"], json!("A"));

        let ko = gap_review_json("esto no es json");
        assert_eq!(ko["ok"], json!(false));
        assert!(ko["motivo"].as_str().is_some_and(|m| !m.is_empty()));
    }

    # [test]
    fn budget_divides_between_finished_agents() {
        assert_eq!(per_agent_char_budget(1000, 2), 2000);
        assert_eq!(per_agent_char_budget(1000, 0), 4000);
        assert_eq!(per_agent_char_budget(0, 3), 0);
    }
}
