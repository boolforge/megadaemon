//! Bank of the read-back of the publication to the repo (NO network).
//!
//! WHY (measured on the owner's phone, 2026-12-08): the publication of the
//! channel to the repo could answer 200/201 and the repo keep the PREVIOUS
//! version => the sandbox chased a tunnel that was dead; and the repo carried
//! a TRUNCATED URL (`https://vegetation-sendi`) => the fleet chased a URL that
//! does not exist.  The read-back is proven here with a FAKE transport.

use megadaemon_core::verificacion::verificar_publicacion_con;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

/// A fake transport: it answers with what the test says, in order.
struct Fake {
    respuestas: RefCell<VecDeque<Result<(u16, String), String>>>,
    llamadas: Cell<usize>,
    urls: RefCell<Vec<String>>,
}

impl Fake {
    fn nuevo(respuestas: Vec<Result<(u16, String), String>>) -> Self {
        Self {
            respuestas: RefCell::new(respuestas.into()),
            llamadas: Cell::new(0),
            urls: RefCell::new(Vec::new()),
        }
    }

    fn get(&self, url: &str) -> Result<(u16, String), String> {
        self.llamadas.set(self.llamadas.get() + 1);
        self.urls.borrow_mut().push(url.to_string());
        let mut q = self.respuestas.borrow_mut();
        if q.is_empty() {
            return Err("el transporte falso se ha quedado sin respuestas".to_string());
        }
        q.pop_front().unwrap()
    }
}

/// The answer of the `raw` URL of the repo with the given quick URL.
fn canal_en_el_repo(quick: &str) -> Result<(u16, String), String> {
    Ok((200, format!("{{\"quick\":\"{quick}\"}}")))
}

/// The read-back with NO wait between the attempts (the test is fast).
fn verificar(
    get: &mut impl FnMut(&str) -> Result<(u16, String), String>,
    quick: &str,
) -> Result<serde_json::Value, String> {
    verificar_publicacion_con(
        get,
        "boolforge",
        "megadaemon",
        "state/channel.json",
        quick,
        0,
        4,
    )
}

#[test]
fn el_canal_publicado_se_verifica_desde_el_raw() {
    let fake = Fake::nuevo(vec![canal_en_el_repo(
        "https://mag-stage.trycloudflare.com",
    )]);
    let mut get = |u: &str| fake.get(u);
    let v = verificar(&mut get, "https://mag-stage.trycloudflare.com")
        .expect("the publication must be verified");
    assert_eq!(
        v["quick"].as_str().unwrap_or(""),
        "https://mag-stage.trycloudflare.com"
    );
    let urls = fake.urls.borrow();
    assert_eq!(urls.len(), 1);
    assert!(
        urls[0].starts_with(
            "https://raw.githubusercontent.com/boolforge/megadaemon/main/state/channel.json"
        ),
        "the read-back must use the raw URL: {}",
        urls[0]
    );
}

#[test]
fn una_url_distinta_en_el_repo_es_un_fallo_que_dice_las_dos() {
    let fake = Fake::nuevo(vec![
        canal_en_el_repo("https://vegetation-sendi"),
        canal_en_el_repo("https://vegetation-sendi"),
        canal_en_el_repo("https://vegetation-sendi"),
        canal_en_el_repo("https://vegetation-sendi"),
    ]);
    let mut get = |u: &str| fake.get(u);
    let e = verificar(&mut get, "https://mag-stage.trycloudflare.com").unwrap_err();
    assert!(
        e.contains("vegetation-sendi"),
        "the error must name what the repo has: {e}"
    );
    assert!(
        e.contains("mag-stage"),
        "the error must name what was published: {e}"
    );
}

#[test]
fn un_500_transitorio_al_leer_el_raw_se_reintenta() {
    let fake = Fake::nuevo(vec![
        Ok((500, "boom".to_string())),
        canal_en_el_repo("https://mag-stage.trycloudflare.com"),
    ]);
    let mut get = |u: &str| fake.get(u);
    assert!(verificar(&mut get, "https://mag-stage.trycloudflare.com").is_ok());
    assert_eq!(fake.llamadas.get(), 2);
}

#[test]
fn un_404_al_leer_el_raw_dice_el_codigo_http() {
    let fake = Fake::nuevo(vec![Ok((404, "not found".to_string()))]);
    let mut get = |u: &str| fake.get(u);
    let e = verificar(&mut get, "https://mag-stage.trycloudflare.com").unwrap_err();
    assert!(
        e.contains("404"),
        "the error must name the HTTP status: {e}"
    );
    assert_eq!(fake.llamadas.get(), 1, "a 404 is not transient");
}
