//! Bank of the read-back of the uploads to Drive (NO network).
//!
//! WHY (measured on the owner's phone, 2026-12-08): the installation report
//! was uploaded to Drive and the phone still said "the report was NOT
//! uploaded" => the daemon reported the success of the API and nobody checked
//! that the object was really there.  A publish that cannot be read back is a
//! FAILURE, and the read-back is proven here with a FAKE transport: no
//! network, no token, no account and no flakiness.

use megadaemon_core::verificacion::verificar_archivo_con;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

/// The base of the Drive API (the same one the daemon uses).
const DRIVE_API: &str = "https://www.googleapis.com/drive/v3";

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

/// The answer of Drive when the object is there with the expected size.
fn objeto_de_drive(bytes: u64) -> Result<(u16, String), String> {
    Ok((
        200,
        format!("{{\"id\":\"X\",\"name\":\"f\",\"size\":{bytes}}}"),
    ))
}

/// The read-back with NO wait between the attempts (the test is fast).
fn verificar(
    get: &mut impl FnMut(&str) -> Result<(u16, String), String>,
    id: &str,
    bytes: u64,
) -> Result<(), String> {
    verificar_archivo_con(get, DRIVE_API, id, bytes, 0, 3)
}

#[test]
fn un_tamano_que_coincide_es_una_publicacion_verificada() {
    let fake = Fake::nuevo(vec![objeto_de_drive(1887)]);
    let mut get = |u: &str| fake.get(u);
    assert!(verificar(&mut get, "file-id", 1887).is_ok());
    assert_eq!(fake.llamadas.get(), 1);
    assert!(
        fake.urls.borrow()[0].contains("fields=id,name,size,md5Checksum"),
        "the read-back must ask for the size: {}",
        fake.urls.borrow()[0]
    );
}

#[test]
fn un_tamano_que_no_coincide_es_un_fallo_que_dice_la_causa_real() {
    let fake = Fake::nuevo(vec![
        objeto_de_drive(10),
        objeto_de_drive(10),
        objeto_de_drive(10),
    ]);
    let mut get = |u: &str| fake.get(u);
    let e = verificar(&mut get, "file-id", 1887).unwrap_err();
    assert!(
        e.contains("10 B"),
        "the error must name the size that was found: {e}"
    );
    assert!(
        e.contains("1887 B"),
        "the error must name the local size: {e}"
    );
}

#[test]
fn un_503_transitorio_se_reintenta_y_luego_pasa() {
    let fake = Fake::nuevo(vec![Ok((503, "busy".to_string())), objeto_de_drive(42)]);
    let mut get = |u: &str| fake.get(u);
    assert!(verificar(&mut get, "file-id", 42).is_ok());
    assert_eq!(
        fake.llamadas.get(),
        2,
        "the transient answer must be retried"
    );
}

#[test]
fn un_404_no_se_reintenta_y_dice_el_codigo_http() {
    let fake = Fake::nuevo(vec![Ok((404, "not found".to_string()))]);
    let mut get = |u: &str| fake.get(u);
    let e = verificar(&mut get, "file-id", 42).unwrap_err();
    assert!(
        e.contains("404"),
        "the error must name the HTTP status: {e}"
    );
    assert_eq!(fake.llamadas.get(), 1, "a 404 is not transient");
}

#[test]
fn un_id_vacio_es_un_fallo_y_no_una_llamada() {
    let fake = Fake::nuevo(vec![]);
    let mut get = |u: &str| fake.get(u);
    let e = verificar(&mut get, "", 42).unwrap_err();
    assert!(
        e.contains("id"),
        "the error must name what Drive did not return: {e}"
    );
    assert_eq!(fake.llamadas.get(), 0);
}

#[test]
fn un_error_de_red_se_reintenta_y_al_final_falla_con_la_causa() {
    let fake = Fake::nuevo(vec![
        Err("connection reset".to_string()),
        Err("connection reset".to_string()),
        Err("connection reset".to_string()),
    ]);
    let mut get = |u: &str| fake.get(u);
    let e = verificar(&mut get, "file-id", 42).unwrap_err();
    assert!(
        e.contains("connection reset"),
        "the error must name the transport cause: {e}"
    );
    assert_eq!(fake.llamadas.get(), 3, "the bounded retries must be tried");
}
