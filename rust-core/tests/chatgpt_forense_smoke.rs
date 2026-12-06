//! Arnés de pruebas del archivador forense de ChatGPT, por la API pública.
//!
//! Qué comprueba (todo determinista, sin red y sin móvil):
//!
//! * el árbol conserva los nodos sin mensaje y las ramas alternativas;
//! * el árbol conserva el objeto original de la parte y el metadata;
//! * el manifiesto y su SHA-256 cuadran, y verificar detecta un fichero
//!   alterado;
//! * la reanudación NO vuelve a descargar lo que ya está en el archivo;
//! * un 403 se reporta como error y no produce datos falsos;
//! * el reindexado reconstruye el manifiesto a partir de los ficheros crudos;
//! * los adjuntos se descargan, se nombran de forma segura y se verifican.

use megadaemon_core::chatgpt_forense::{
    archivar, construir_arbol, indexar, nombre_seguro, verificar, Opciones, Sesion, Transporte,
};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

/// The answer of the list of conversations.
const LISTA: &str = r#"{"total":2,"items":[{"id":"c1","title":"first","update_time":1700000100.0},{"id":"c2","title":"second","update_time":1700000200.0}]}"#;

/// The answer of one conversation: a branch, a node without a message and a
/// non textual part with its metadata.
const CONVERSACION: &str = r#"{
  "title": "forensic",
  "create_time": 1700000000.0,
  "update_time": 1700000100.0,
  "current_node": "n4",
  "default_model_slug": "gpt-4o",
  "mapping": {
    "n1": {"id":"n1","parent":null,"children":["n2","n3"],
      "message":{"id":"m1","author":{"role":"user"},"create_time":1700000000.0,
        "content":{"content_type":"text","parts":["hello"],"metadata":{}},
        "status":"finished_successfully","metadata":{"model_slug":"gpt-4o"}}},
    "n2": {"id":"n2","parent":"n1","children":["n4"],
      "message":{"id":"m2","author":{"role":"assistant"},"create_time":1700000010.0,
        "content":{"content_type":"text","parts":["the answer"],"metadata":{}},
        "status":"finished_successfully","metadata":{"model_slug":"gpt-4o","request_id":"req-1"}}},
    "n3": {"id":"n3","parent":"n1","children":[],
      "message":{"id":"m3","author":{"role":"assistant"},"create_time":1700000005.0,
        "content":{"content_type":"text","parts":["the other answer"],"metadata":{}},
        "status":"finished_successfully"}},
    "n4": {"id":"n4","parent":"n2","children":["n5"],
      "message":{"id":"m4","author":{"role":"tool"},"create_time":1700000020.0,
        "content":{"content_type":"multimodal_text",
          "parts":[{"content_type":"image_asset_pointer","asset_pointer":"file-service://file-ABC"},"and the text"],
          "metadata":{"attachments":{"file-service://file-ABC":{"file_name":"photo.png","mime_type":"image/png","file_size":9}}}},
        "status":"finished_successfully","metadata":{"model_slug":"gpt-4o"}}},
    "n5": {"id":"n5","parent":"n4","children":[],"message":null}
  }
}"#;

/// The bytes of the attachment (nine bytes, as the metadata says).
const ADJUNTO: &str = "PNG-BYTES";

/// A transport that answers from memory and counts the calls.
struct Falso {
    /// The status of the conversation (200 in the normal case, 403 in the
    /// test of the error).
    status_conversacion: u16,
    /// The calls it received.
    llamadas: Mutex<Vec<String>>,
}

impl Falso {
    fn nuevo(status_conversacion: u16) -> Falso {
        Falso {
            status_conversacion,
            llamadas: Mutex::new(Vec::new()),
        }
    }

    fn llamadas(&self) -> Vec<String> {
        match self.llamadas.lock() {
            Ok(c) => c.clone(),
            Err(e) => e.into_inner().clone(),
        }
    }
}

impl Transporte for Falso {
    fn descargar(
        &self,
        url: &str,
        _cookie: &str,
        _bearer: &str,
        dest: &std::path::Path,
    ) -> Result<u16, String> {
        {
            let mut c = match self.llamadas.lock() {
                Ok(c) => c,
                Err(e) => e.into_inner(),
            };
            c.push(url.to_string());
        }
        if url.contains("/download") {
            fs::write(dest, ADJUNTO.as_bytes()).expect("debe escribir el adjunto");
            return Ok(200);
        }
        if url.contains("/conversations?") {
            fs::write(dest, LISTA.as_bytes()).expect("debe escribir la lista");
            return Ok(200);
        }
        if self.status_conversacion != 200 {
            return Ok(self.status_conversacion);
        }
        fs::write(dest, CONVERSACION.as_bytes()).expect("debe escribir la conversacion");
        Ok(200)
    }
}

fn directorio(tag: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("md_chatgpt_forense_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).expect("debe crear el directorio de prueba");
    p
}

fn opciones(out: &PathBuf) -> Opciones {
    Opciones {
        out: out.clone(),
        limite: 0,
        adjuntos: true,
        hilos: 2,
        reanudar: true,
        timeout_ms: 5_000,
        max_attachment_bytes: 0,
        compresion_nivel: 22,
    }
}

/// The path of the raw file of a conversation, according to the manifest
/// (it may be stored compressed with zstd).
fn ruta_crudo(dir: &PathBuf, id: &str) -> String {
    let manifiesto =
        fs::read_to_string(dir.join("manifest.json")).expect("debe leer el manifiesto");
    let valor: Value = serde_json::from_str(&manifiesto).expect("manifiesto valido");
    let filas = valor["conversations"].as_array().expect("filas");
    let fila = filas
        .iter()
        .find(|f| f["id"].as_str() == Some(id))
        .expect("la fila de la conversacion");
    fila["raw_path"]
        .as_str()
        .expect("la ruta del crudo")
        .to_string()
}

fn sesion() -> Sesion {
    Sesion {
        cookie: "cookie-de-prueba".to_string(),
        bearer: String::new(),
        source: "test".to_string(),
    }
}

#[test]
fn el_arbol_conserva_los_nodos_sin_mensaje_y_las_ramas() {
    let conversacion: Value = serde_json::from_str(CONVERSACION).expect("fixture valido");
    let arbol = construir_arbol(&conversacion);
    let nodos = arbol["nodes"].as_array().expect("nodos");
    assert_eq!(nodos.len(), 5, "los cinco nodos del mapping");
    assert_eq!(
        arbol["stats"]["null_message"], 1,
        "el nodo sin mensaje se conserva"
    );
    assert_eq!(arbol["stats"]["branch_points"], 1, "n1 tiene dos hijos");
    assert_eq!(
        arbol["stats"]["alternatives"], 1,
        "n3 es la rama alternativa"
    );
    assert_eq!(arbol["main_path"], json!(["n1", "n2", "n4"]));
}

#[test]
fn el_arbol_conserva_el_objeto_de_la_parte_y_el_metadata() {
    let conversacion: Value = serde_json::from_str(CONVERSACION).expect("fixture valido");
    let arbol = construir_arbol(&conversacion);
    let nodos = arbol["nodes"].as_array().expect("nodos");
    let n4 = nodos
        .iter()
        .find(|n| n["id"] == json!("n4"))
        .expect("el nodo n4");
    let partes = n4["parts"].as_array().expect("partes");
    assert_eq!(partes.len(), 2);
    assert_eq!(
        partes[0]["asset_pointer"],
        json!("file-service://file-ABC"),
        "la parte conserva su objeto original"
    );
    assert_eq!(
        n4["content_metadata"]["attachments"]["file-service://file-ABC"]["file_name"],
        json!("photo.png"),
        "el metadata del contenido no se pierde"
    );
    // MEASURED (2026-12-06, CI): the `request_id` of the fixture is in the
    // node n2 (the n4 only carries `model_slug`): the harness asked for it
    // in the wrong node and the module kept the metadata right.
    let n2 = nodos
        .iter()
        .find(|n| n["id"] == json!("n2"))
        .expect("el nodo n2");
    assert_eq!(
        n2["metadata"]["request_id"],
        json!("req-1"),
        "el metadata del mensaje no se pierde"
    );
    let adjunto = &n4["attachments"].as_array().expect("adjuntos")[0];
    assert_eq!(adjunto["name"], json!("photo.png"));
    assert_eq!(adjunto["mime"], json!("image/png"));
    assert_eq!(adjunto["size"], json!(9));
}

#[test]
fn el_nombre_seguro_no_puede_salir_del_directorio() {
    let nombre = nombre_seguro("../../etc/passwd");
    assert!(!nombre.contains('/'), "no puede haber una barra");
    assert!(!nombre.contains(".."), "no puede haber un punto y otro");
    assert!(nombre.ends_with("passwd"), "conserva el nombre legible");
}

#[test]
fn el_archivo_manifiesta_y_su_sha256_cuadran() {
    let dir = directorio("manifiesto");
    let falso = Falso::nuevo(200);
    let informe = archivar(&opciones(&dir), &falso, Some(&sesion()));
    assert_eq!(informe["ok"], json!(true), "el archivo termina sin errores");
    assert_eq!(informe["conversations"], json!(2));
    assert!(dir.join("manifest.json").exists(), "el manifiesto existe");
    assert!(
        dir.join("manifest.sha256").exists(),
        "el hash del manifiesto existe"
    );
    assert!(
        dir.join(ruta_crudo(&dir, "c1")).exists(),
        "el crudo existe (comprimido o no)"
    );
    assert!(dir.join("tree/c1.json").exists(), "el arbol existe");
    assert!(
        dir.join("derived/c1.md").exists(),
        "el markdown derivado existe"
    );

    let v = verificar(&dir);
    assert_eq!(v["ok"], json!(true), "el archivo verifica: {:?}", v["bad"]);
    assert_eq!(v["manifest_sha256_ok"], json!(true));
    assert_eq!(v["conversations"], json!(2));
}

#[test]
fn verificar_detecta_un_fichero_alterado() {
    let dir = directorio("alterado");
    let falso = Falso::nuevo(200);
    let _ = archivar(&opciones(&dir), &falso, Some(&sesion()));
    let crudo = dir.join(ruta_crudo(&dir, "c1"));
    let mut bytes = fs::read(&crudo).expect("debe leer el crudo");
    bytes.push(b' ');
    fs::write(&crudo, &bytes).expect("debe alterar el fichero");
    let v = verificar(&dir);
    assert_eq!(v["ok"], json!(false), "un fichero alterado no verifica");
    let malos = v["bad"].as_array().expect("bad");
    assert!(!malos.is_empty(), "el fichero alterado se nombra");
    assert_eq!(malos[0]["file"], json!(ruta_crudo(&dir, "c1")));
}

#[test]
fn la_reanudacion_no_vuelve_a_descargar_lo_que_ya_esta() {
    let dir = directorio("reanudar");
    let primero = Falso::nuevo(200);
    let a = archivar(&opciones(&dir), &primero, Some(&sesion()));
    assert_eq!(a["ok"], json!(true));
    let llamadas_primero = primero.llamadas().len();
    assert!(llamadas_primero > 0, "la primera pasada descarga");

    let segundo = Falso::nuevo(200);
    let b = archivar(&opciones(&dir), &segundo, Some(&sesion()));
    assert_eq!(b["ok"], json!(true));
    assert_eq!(
        b["reused"],
        json!(2),
        "las dos conversaciones se reutilizan"
    );
    // MEASURED (2026-12-06, CI): the resumption reads the LISTING (one call:
    // without it it cannot know whether there are new conversations) and it
    // does NOT download the conversations again: the harness asked for ZERO
    // calls.
    assert_eq!(
        segundo.llamadas().len(),
        1,
        "la reanudacion solo lee el listado: no vuelve a descargar las conversaciones"
    );
}

#[test]
fn un_403_se_reporta_como_error_y_no_produce_datos_falsos() {
    let dir = directorio("prohibido");
    let falso = Falso::nuevo(403);
    let informe = archivar(&opciones(&dir), &falso, Some(&sesion()));
    assert_eq!(
        informe["ok"],
        json!(false),
        "un 403 no es un archivo correcto"
    );
    let errores = informe["errors"].as_array().expect("errores");
    assert_eq!(errores.len(), 2, "las dos conversaciones fallan");
    assert!(errores[0]["errors"][0]["error"]
        .as_str()
        .unwrap_or("")
        .contains("403"));
    assert!(
        !dir.join("raw/conversations/c1.json").exists()
            && !dir.join("raw/conversations/c1.json.zst").exists(),
        "un fallo no deja una conversacion a medias"
    );
}

#[test]
fn los_adjuntos_se_descargan_y_se_verifican() {
    let dir = directorio("adjuntos");
    let falso = Falso::nuevo(200);
    let informe = archivar(&opciones(&dir), &falso, Some(&sesion()));
    assert_eq!(informe["ok"], json!(true));
    assert!(
        informe["attachments"].as_u64().unwrap_or(0) >= 1,
        "hay adjuntos"
    );
    let dir_adjuntos = dir.join("attachments");
    let entradas = fs::read_dir(&dir_adjuntos).expect("directorio de adjuntos");
    let mut ficheros = 0;
    for e in entradas.flatten() {
        ficheros += 1;
        let nombre = e.file_name().to_string_lossy().to_string();
        assert!(
            nombre.ends_with("photo.png"),
            "el nombre es seguro: {nombre}"
        );
        assert!(!nombre.contains('/'), "el nombre no puede tener barras");
    }
    assert_eq!(ficheros, 1);
    let v = verificar(&dir);
    assert_eq!(v["ok"], json!(true), "los adjuntos verifican");
}

#[test]
fn el_reindexado_reconstruye_el_manifiesto_desde_los_crudos() {
    let dir = directorio("reindex");
    let falso = Falso::nuevo(200);
    let _ = archivar(&opciones(&dir), &falso, Some(&sesion()));
    // The manifest is lost: the truth is in the raw files.
    fs::remove_file(dir.join("manifest.json")).expect("debe borrar el manifiesto");
    fs::remove_file(dir.join("manifest.sha256")).expect("debe borrar el hash");
    let informe = indexar(&dir);
    assert_eq!(informe["ok"], json!(true));
    assert_eq!(informe["conversations"], json!(2));
    assert!(dir.join("manifest.json").exists(), "el manifiesto vuelve");
    let v = verificar(&dir);
    assert_eq!(v["ok"], json!(true), "el archivo reconstruido verifica");
    assert_eq!(v["conversations"], json!(2));
}
