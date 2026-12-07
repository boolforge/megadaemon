//! The bank of the shared intelligence: a fake transport tries to break the
//! chain in every way a real provider can break it (stuck, empty, garbage,
//! an error) and the chain has to survive.

use megadaemon_intel::{cadena, extraer, huella, preguntar, redactar, Claves, Peticion, Transporte};
use std::cell::RefCell;

/// A transport that answers what the test tells it, and counts the calls.
struct Falso {
    /// What each call returns: Ok(body) or Err(message).
    guion: RefCell<Vec<Result<String, String>>>,
    /// The requests it received.
    recibidas: RefCell<Vec<Peticion>>,
}

impl Falso {
    fn nuevo(guion: Vec<Result<String, String>>) -> Falso {
        Falso {
            guion: RefCell::new(guion),
            recibidas: RefCell::new(Vec::new()),
        }
    }
}

impl Transporte for Falso {
    fn send(&self, request: &Peticion) -> Result<String, String> {
        self.recibidas.borrow_mut().push(request.clone());
        let mut g = self.guion.borrow_mut();
        if g.is_empty() {
            return Err("the transport ran out of answers".to_string());
        }
        g.remove(0)
    }
}

fn claves_todas() -> Claves {
    Claves {
        google: Some("AIza-falsa".to_string()),
        openrouter: Some("sk-or-falsa".to_string()),
        openai: Some("sk-openai-falsa".to_string()),
        keyless: Some("http://127.0.0.1:11434/api/generate".to_string()),
        model_keyless: None,
        keyless_openai: None,
    }
}

/// The keyless endpoints, with the model the local server really has.
fn claves_keyless() -> Claves {
    Claves {
        google: None,
        openrouter: None,
        openai: None,
        keyless: Some("http://127.0.0.1:11434/api/generate".to_string()),
        model_keyless: Some("llama3".to_string()),
        keyless_openai: Some("http://127.0.0.1:1234/v1/chat/completions".to_string()),
    }
}

#[test]
fn el_primer_proveedor_responde_y_no_se_insiste() {
    let t = Falso::nuevo(vec![Ok("{\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"hola\"}]}}]}"
        .to_string())]);
    let r = preguntar("pregunta", &claves_todas(), &t).expect("debe responder");
    assert_eq!(r.proveedor, "google");
    assert_eq!(r.texto, "hola");
    assert_eq!(r.intentos, 1, "no debe reintentar si el primero responde");
    assert_eq!(t.recibidas.borrow().len(), 1);
}

#[test]
fn un_proveedor_atascado_pasa_al_siguiente() {
    // Google fails twice (its retries), then OpenRouter answers.
    let t = Falso::nuevo(vec![
        Err("timeout".to_string()),
        Err("timeout".to_string()),
        Ok("{\"choices\":[{\"message\":{\"content\":\"desde openrouter\"}}]}".to_string()),
    ]);
    let r = preguntar("pregunta", &claves_todas(), &t).expect("debe responder");
    assert_eq!(r.proveedor, "openrouter");
    assert_eq!(r.texto, "desde openrouter");
    assert_eq!(r.intentos, 3, "dos intentos de google y uno de openrouter");
}

#[test]
fn una_respuesta_sin_texto_util_es_un_fallo() {
    let t = Falso::nuevo(vec![
        Ok("{\"candidates\":[]}".to_string()),
        Ok("{\"candidates\":[]}".to_string()),
        Ok("{\"choices\":[{\"message\":{\"content\":\"ahora si\"}}]}".to_string()),
    ]);
    let r = preguntar("pregunta", &claves_todas(), &t).expect("debe responder");
    assert_eq!(r.proveedor, "openrouter");
    assert_eq!(r.texto, "ahora si");
    assert_eq!(r.intentos, 3);
}

#[test]
fn una_respuesta_vacia_es_un_fallo() {
    let t = Falso::nuevo(vec![
        Ok("{\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"   \"}]}}]}".to_string()),
        Ok("{\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"\"}]}}]}".to_string()),
        Ok("{\"choices\":[{\"message\":{\"content\":\"texto\"}}]}".to_string()),
    ]);
    let r = preguntar("pregunta", &claves_todas(), &t).expect("debe responder");
    assert_eq!(r.texto, "texto");
    assert_eq!(r.intentos, 3);
}

#[test]
fn si_todos_fallan_el_error_dice_cuantos_intentos() {
    let t = Falso::nuevo(vec![Err("boom".to_string()); 20]);
    let e = preguntar("pregunta", &claves_todas(), &t).expect_err("debe fallar");
    assert!(e.contains("no provider answered"), "{e}");
    // 1 google + 3 openrouter + 1 openai + 1 keyless = 6, two tries each.
    assert!(e.contains("12 attempts"), "{e}");
}

#[test]
fn sin_claves_no_hay_cadena() {
    let t = Falso::nuevo(vec![]);
    let e = preguntar("pregunta", &Claves::default(), &t).expect_err("debe fallar");
    assert!(e.contains("no provider"), "{e}");
    assert_eq!(t.recibidas.borrow().len(), 0, "no debe enviar nada");
}

#[test]
fn la_cadena_tiene_el_orden_y_los_modelos_correctos() {
    let c = cadena("texto", &claves_todas());
    let nombres: Vec<(&str, &str)> = c
        .iter()
        .map(|p| (p.proveedor, p.modelo.as_str()))
        .collect();
    assert_eq!(
        nombres,
        vec![
            ("google", "gemini-2.0-flash"),
            ("openrouter", "google/gemma-3-27b-it:free"),
            ("openrouter", "meta-llama/llama-3.3-70b-instruct:free"),
            ("openrouter", "deepseek/deepseek-chat:free"),
            ("openai", "gpt-4o-mini"),
            ("keyless", "local"),
        ]
    );
}

#[test]
fn lo_que_viaja_va_redactado() {
    let c = cadena(
        "el token es sk-or-SECRETO y la clave AIza-OTRO\ny una linea normal",
        &claves_todas(),
    );
    for p in &c {
        assert!(!p.cuerpo.contains("sk-or-SECRETO"), "el secreto viajo: {}", p.cuerpo);
        assert!(!p.cuerpo.contains("AIza-OTRO"), "el secreto viajo: {}", p.cuerpo);
        assert!(p.cuerpo.contains("[redacted]"), "no se redacto: {}", p.cuerpo);
        assert!(p.cuerpo.contains("linea normal"), "se perdio el texto: {}", p.cuerpo);
    }
}

#[test]
fn la_redaccion_no_toca_los_identificadores_cortos() {
    let r = redactar("sha256 72e47ab6519c335f y una palabra normal");
    assert!(r.contains("72e47ab6519c335f"), "{r}");
    assert!(r.contains("palabra normal"), "{r}");
}

#[test]
fn extraer_lee_los_tres_cuerpos() {
    assert_eq!(
        extraer("{\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"a\"}]}}]}").as_deref(),
        Some("a")
    );
    assert_eq!(
        extraer("{\"choices\":[{\"message\":{\"content\":\"b\"}}]}").as_deref(),
        Some("b")
    );
    assert_eq!(extraer("{\"response\":\"c\"}").as_deref(), Some("c"));
    assert_eq!(extraer("{\"otra\":\"d\"}"), None);
    assert_eq!(extraer("sin json"), None);
}

#[test]
fn extraer_desescapa() {
    let cuerpo = "{\"response\":\"linea1\\nlinea2\\tcon tab\"}";
    assert_eq!(extraer(cuerpo).as_deref(), Some("linea1\nlinea2\tcon tab"));
}

#[test]
fn la_huella_es_estable_y_distinta() {
    assert_eq!(huella("a"), huella("a"));
    assert_ne!(huella("a"), huella("b"));
    assert_eq!(huella("a").len(), 16);
}

#[test]
fn el_cuerpo_json_escapa_las_comillas_y_los_saltos() {
    let c = cadena("dice \"hola\"\ny adios", &claves_todas());
    // The body must be valid JSON: the quotes and the newline are escaped.
    assert!(c[0].cuerpo.contains("\\\""), "{}", c[0].cuerpo);
    assert!(c[0].cuerpo.contains("\\n"), "{}", c[0].cuerpo);
    assert!(!c[0].cuerpo.contains('\n'), "el cuerpo tiene un salto real");
}

#[test]
fn the_keyless_endpoint_asks_for_the_model_the_caller_wants() {
    let c = cadena("pregunta", &claves_keyless());
    let ollama = c
        .iter()
        .find(|p| p.proveedor == "keyless")
        .expect("the Ollama one");
    assert_eq!(ollama.modelo, "llama3");
    assert!(
        ollama.cuerpo.contains("\"model\":\"llama3\""),
        "{}",
        ollama.cuerpo
    );
    assert!(
        ollama.cuerpo.contains("\"prompt\":\"pregunta"),
        "{}",
        ollama.cuerpo
    );
    assert!(
        ollama.cuerpo.contains("\"stream\":false"),
        "{}",
        ollama.cuerpo
    );
}

#[test]
fn the_openai_shaped_keyless_endpoint_uses_the_body_of_a_chat() {
    let c = cadena("pregunta", &claves_keyless());
    let openai = c
        .iter()
        .find(|p| p.proveedor == "keyless-openai")
        .expect("the OpenAI-shaped one");
    assert_eq!(openai.url, "http://127.0.0.1:1234/v1/chat/completions");
    assert_eq!(openai.modelo, "llama3");
    assert!(openai.cuerpo.contains("\"messages\""), "{}", openai.cuerpo);
    assert!(
        openai.cuerpo.contains("\"role\":\"user\""),
        "{}",
        openai.cuerpo
    );
    // The Ollama body is NOT the one of a chat.
    assert!(!openai.cuerpo.contains("\"prompt\""), "{}", openai.cuerpo);
}

#[test]
fn the_two_keyless_endpoints_are_the_last_of_the_chain() {
    let c = cadena("pregunta", &claves_keyless());
    let nombres: Vec<&str> = c.iter().map(|p| p.proveedor).collect();
    assert_eq!(nombres, vec!["keyless", "keyless-openai"]);
}

#[test]
fn without_a_keyless_model_the_chain_asks_for_local() {
    let c = cadena("pregunta", &claves_todas());
    let ollama = c
        .iter()
        .find(|p| p.proveedor == "keyless")
        .expect("the Ollama one");
    assert_eq!(ollama.modelo, "local");
}
