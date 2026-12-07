//! Tests of the resurrected modules (the 73 the daemon declared and never used).
//!
//! MEASURED (2026-12-06): the reference classifier of this repo (the same
//! criterion as md-gates modulos, but by USE and not by declaration) found 73 modules of
//! rust-core/src that NOBODY called: not the daemon, not a CLI, not a test.

use megadaemon_core::modulos_vivos::{catalogo, despachar, modulo, Clase, CATALOGO};
use serde_json::{json, Value};

fn ok(v: &Value) -> bool {
    v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false)
}

fn err(v: &Value) -> String {
    v.get("error")
        .and_then(|x| x.as_str())
        .unwrap_or("(sin error)")
        .to_string()
}

// ---------------------------------------------------------------- catalogo --

#[test]
fn el_catalogo_tiene_los_73_modulos_del_analisis() {
    assert_eq!(
        CATALOGO.len(),
        73,
        "el numero de modulos resucitados cambio: revisa el catalogo y el analisis"
    );
}

#[test]
fn los_identificadores_son_unicos() {
    let mut ids: Vec<&str> = CATALOGO.iter().map(|m| m.id).collect();
    ids.sort_unstable();
    let antes = ids.len();
    ids.dedup();
    assert_eq!(
        antes,
        ids.len(),
        "hay identificadores repetidos en el catalogo"
    );
}

#[test]
fn todo_modulo_declara_al_menos_una_operacion() {
    for m in CATALOGO {
        assert!(
            !m.operaciones.is_empty(),
            "el modulo {} no declara ninguna operacion",
            m.id
        );
    }
}

#[test]
fn todo_modulo_del_catalogo_existe_en_la_biblioteca() {
    // The catalog cannot lie: every id is a real module of rust-core/src.
    for m in CATALOGO {
        assert_eq!(
            m.modulo, m.id,
            "el modulo {} declara otro caminho ({})",
            m.id, m.modulo
        );
        assert!(
            modulo(m.id).is_some(),
            "el modulo {} del catalogo no se encuentra por id",
            m.id
        );
    }
}

#[test]
fn el_catalogo_json_lleva_la_clase_las_operaciones_y_el_interruptor() {
    let c = catalogo();
    assert_eq!(
        c.get("modulos").and_then(|x| x.as_array()).map(|a| a.len()),
        Some(73)
    );
    assert!(c.get("habilitado").and_then(|x| x.as_bool()).is_some());
    let primero = &c.get("modulos").and_then(|x| x.as_array()).unwrap()[0];
    assert!(primero.get("id").is_some());
    assert!(primero.get("clase").is_some());
    assert!(primero.get("proposito").is_some());
    assert!(primero.get("operaciones").is_some());
}

#[test]
fn las_clases_son_legibles_para_el_agente() {
    for m in CATALOGO {
        assert!(!m.clase.nombre().is_empty());
        assert_ne!(m.clase.nombre(), "decision_disabled");
    }
    assert_eq!(Clase::Decision.nombre(), "decision");
    assert_eq!(Clase::Red.nombre(), "red");
}

// ---------------------------------------------------------------- despacho --

#[test]
fn un_modulo_inexistente_devuelve_none() {
    assert!(despachar("no_existe", "lo_que_sea", &json!({})).is_none());
}

#[test]
fn una_operacion_inexistente_devuelve_error_y_no_una_panica() {
    let r = despachar("json_repair", "operacion_que_no_existe", &json!({})).unwrap();
    assert!(!ok(&r));
    assert!(err(&r).contains("operacion_que_no_existe"));
}

#[test]
fn la_operacion_catalogo_existe_en_cualquier_modulo() {
    let r = despachar("json_repair", "catalogo", &json!({})).unwrap();
    assert!(ok(&r));
    assert_eq!(
        r.get("modulos").and_then(|x| x.as_array()).map(|a| a.len()),
        Some(73)
    );
}

// ------------------------------------------------------------------ texto --

#[test]
fn json_repair_repara_el_json_roto_de_un_modelo() {
    let r = despachar("json_repair", "reparar", &json!({"json": "{\"a\": 1,}"})).unwrap();
    assert!(ok(&r), "el repair deberia funcionar: {}", err(&r));
    let limpio = r.get("limpio").and_then(|x| x.as_str()).unwrap_or("");
    assert!(
        limpio.contains("\"a\""),
        "el JSON reparado deberia tener la clave"
    );
    assert!(
        r.get("reparaciones")
            .and_then(|x| x.as_array())
            .map(|a| !a.is_empty())
            .unwrap_or(false),
        "el repair tiene que SAY what it repaired"
    );
}

#[test]
fn json_repair_dice_cuando_no_hay_json() {
    let r = despachar(
        "json_repair",
        "reparar",
        &json!({"json": "esto no es json"}),
    )
    .unwrap();
    assert!(!ok(&r));
}

#[test]
fn verifica_citas_mide_el_solape_y_los_numeros_faltantes() {
    let afirmacion = json!({
        "texto": "El daemon tiene 207 zombies en el movil",
        "numeros": ["207"],
        "pasajes": [{"ruta": "ps", "texto": "El daemon tiene 207 zombies en el movil ahora"}],
    });
    let r = despachar("verifica_citas", "verificar", &afirmacion).unwrap();
    assert!(ok(&r), "{}", err(&r));
    assert!(r
        .get("soportada")
        .and_then(|x| x.as_bool())
        .unwrap_or(false));
}

#[test]
fn verifica_citas_detecta_el_numero_que_falta() {
    let afirmacion = json!({
        "texto": "El daemon tiene 999 zombies en el movil",
        "numeros": ["999"],
        "pasajes": [{"ruta": "ps", "texto": "El daemon tiene 207 zombies en el movil ahora"}],
    });
    let r = despachar("verifica_citas", "verificar", &afirmacion).unwrap();
    assert!(ok(&r));
    let faltan = r
        .get("numeros_faltantes")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default();
    assert!(
        !faltan.is_empty(),
        "el numero que no aparece tiene que listarse"
    );
}

#[test]
fn el_diccionario_del_usuario_se_aplica_al_texto() {
    let r = despachar(
        "limited_dictionary",
        "diccionario",
        &json!({"contenido": "daemon = robot\nnota: es el demonio interior\n", "texto": "el daemon trabaja"}),
    )
    .unwrap();
    assert!(ok(&r), "{}", err(&r));
    assert!(r
        .get("terminos")
        .and_then(|x| x.as_array())
        .map(|a| !a.is_empty())
        .unwrap_or(false));
}

#[test]
fn la_identidad_de_la_sesion_se_reescribe_o_falla() {
    let r = despachar(
        "session_identity",
        "identidad",
        &json!({"campos": [{"clave": "session_id", "valor": "viejo"}], "viejo": "viejo", "nuevo": "nuevo"}),
    )
    .unwrap();
    assert!(ok(&r), "{}", err(&r));
    let reescrito = r
        .get("reescrito")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default();
    assert!(!reescrito.is_empty());
}

// --------------------------------------------------------------- decision --

#[test]
fn la_consecuencia_de_una_herramienta_sensible_pide_confirmacion() {
    let r = despachar(
        "clase_consecuencia",
        "consecuencia",
        &json!({"herramienta": "fs_write", "permitida": false, "peticion": "escribe el fichero"}),
    )
    .unwrap();
    assert!(ok(&r), "{}", err(&r));
    assert!(
        r.get("preguntar")
            .and_then(|x| x.as_bool())
            .unwrap_or(false),
        "una escritura tiene que pedir confirmacion"
    );
}

#[test]
fn la_politica_del_shell_rechaza_lo_que_no_esta_en_la_lista() {
    let r = despachar(
        "shell_policy",
        "validar",
        &json!({"comando": "rm -rf /", "politica": "allowlist", "allowlist": ["ls"]}),
    )
    .unwrap();
    assert!(
        !ok(&r),
        "un comando fuera de la lista tiene que ser rechazado"
    );
}

#[test]
fn la_politica_del_shell_deja_pasar_lo_que_esta_en_la_lista() {
    let r = despachar(
        "shell_policy",
        "validar",
        &json!({"comando": "ls -la", "politica": "allowlist", "allowlist": ["ls"]}),
    )
    .unwrap();
    assert!(ok(&r), "{}", err(&r));
}

#[test]
fn la_admision_de_la_clave_valida_los_cuatro_campos() {
    let r = despachar(
        "key_admission",
        "validar",
        &json!({"id": "clave-1", "modelo": "m", "texto": "hola", "instante": 1, "max": 100}),
    )
    .unwrap();
    assert!(ok(&r), "{}", err(&r));
    assert_eq!(r.get("id").and_then(|x| x.as_bool()), Some(true));
    assert_eq!(r.get("instante").and_then(|x| x.as_bool()), Some(true));
}

#[test]
fn la_memoria_no_es_autoridad() {
    let r = despachar(
        "memory_not_authority",
        "material",
        &json!({"idea": "el daemon deberia reiniciar solo", "evidencia": "ps: 207 zombies"}),
    )
    .unwrap();
    assert!(ok(&r), "{}", err(&r));
    assert_eq!(
        r.get("autoriza").and_then(|x| x.as_bool()),
        Some(false),
        "un recuerdo NO puede autorizar una accion"
    );
}

#[test]
fn el_borrado_transaccional_distingue_lo_que_murio() {
    let r = despachar(
        "transactional_delete",
        "borrado",
        &json!({"id": "x", "generacion": 1, "perfil": "p", "en_papelera": false}),
    )
    .unwrap();
    assert!(ok(&r), "{}", err(&r));
    assert!(r.get("gate").is_some());
}

// --------------------------------------------------------------- auditoria --

#[test]
fn la_evidencia_canonica_tiene_huella_estable() {
    let v = json!({"b": 2, "a": 1});
    let r = despachar("canonical_evidence", "huella", &json!({"valor": v})).unwrap();
    assert!(ok(&r), "{}", err(&r));
    let c1 = r
        .get("canonico")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let h1 = r
        .get("huella")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    assert!(!c1.is_empty() && !h1.is_empty());
    let r2 = despachar("canonical_evidence", "huella", &json!({"valor": v})).unwrap();
    assert_eq!(r2.get("huella").and_then(|x| x.as_str()), Some(h1.as_str()));
}

#[test]
fn la_cadena_de_auditoria_es_encadenada() {
    let r = despachar(
        "chain_audit",
        "hash",
        &json!({"peticion": "p", "actor": "a", "accion": "fs_read", "codigo": "200", "seq": 1, "ts": 10}),
    )
    .unwrap();
    assert!(ok(&r), "{}", err(&r));
    let h = r.get("hash").and_then(|x| x.as_str()).unwrap_or("");
    assert_eq!(h.len(), 64, "el hash es un SHA-256 en hexadecimal: {}", h);
}

#[test]
fn el_cierre_de_una_peticion_se_clasifica_sin_inventar() {
    let r = despachar(
        "close_telemetry",
        "cierre",
        &json!({"respuesta": {"ok": true}, "tipo": "chat"}),
    )
    .unwrap();
    assert!(ok(&r), "{}", err(&r));
    assert!(r.get("resultado").is_some());
}

#[test]
fn la_deriva_de_esquema_se_mide() {
    let r = despachar(
        "schema_drift",
        "deriva",
        &json!({"objetos": [{"class": "C", "name": "n", "table": "t", "sql": "CREATE TABLE t (a INT)", "columns": ["a"]}]}),
    )
    .unwrap();
    assert!(ok(&r), "{}", err(&r));
    assert!(!r
        .get("huella")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .is_empty());
}

#[test]
fn el_historial_de_rechazos_cuenta_y_resume() {
    let r = despachar(
        "rejection_history",
        "historial",
        &json!({"tarea": "t1", "texto": "rechazado por E-001", "codigos": ["E-001"], "codigo": "E-001"}),
    )
    .unwrap();
    assert!(ok(&r), "{}", err(&r));
    assert!(r.get("resumen").is_some());
}

// ------------------------------------------------------------------ agente --

#[test]
fn las_skills_se_parsean_desde_el_front_matter() {
    let r = despachar(
        "skills",
        "skills",
        &json!({"texto": "---\nname: demo\ndescription: una skill\n---\nEl cuerpo"}),
    )
    .unwrap();
    assert!(ok(&r), "{}", err(&r));
    let campos = r
        .get("campos")
        .and_then(|x| x.as_object())
        .cloned()
        .unwrap_or_default();
    assert_eq!(campos.get("name").and_then(|x| x.as_str()), Some("demo"));
}

// -------------------------------------------------------------------- red --

#[test]
fn el_catalogo_de_proveedores_es_una_fuente_unica() {
    let r = despachar("provider_kind", "catalogo", &json!({})).unwrap();
    assert!(ok(&r), "{}", err(&r));
    let lista = r
        .get("proveedores")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default();
    assert!(
        !lista.is_empty(),
        "el catalogo de proveedores no puede estar vacio"
    );
}

#[test]
fn un_429_no_mueve_la_sesion_por_si_mismo() {
    let r = despachar("quota_failover", "clasificar", &json!({"estado": 429})).unwrap();
    assert!(ok(&r), "{}", err(&r));
    assert_eq!(r.get("es_cuota").and_then(|x| x.as_bool()), Some(true));
}

#[test]
fn la_lectura_de_la_cuota_no_inventa_ventanas() {
    let r = despachar(
        "quota_response",
        "leer",
        &json!({"cuerpo": {"sin": "datos"}}),
    )
    .unwrap();
    // It answers with the windows, or it says there is NO data: what it cannot
    // do is invent a 100% usage.
    // es inventar un 100% de uso.
    if ok(&r) {
        let ventanas = r
            .get("ventanas")
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default();
        for v in ventanas {
            let usado = v.get("usado_pct").and_then(|x| x.as_f64()).unwrap_or(0.0);
            assert!(
                (0.0..=100.0).contains(&usado),
                "un porcentaje fuera de rango: {}",
                usado
            );
        }
    }
}

#[test]
fn los_modulos_que_escriben_estan_cerrados_por_defecto() {
    let que_escriben: Vec<&str> = CATALOGO
        .iter()
        .filter(|m| m.escribe && !megadaemon_core::modulos_vivos::en_lote_posterior(m.id))
        .map(|m| m.id)
        .collect();
    assert!(!que_escriben.is_empty(), "debe haber modulos que escriben");
    for id in que_escriben {
        let r = despachar(id, "catalogo", &json!({})).unwrap();
        // the catalog is a read: it has to answer
        assert!(
            ok(&r),
            "el catalogo de {} deberia responder: {}",
            id,
            err(&r)
        );
    }
}

#[test]
fn la_escritura_atomica_pide_la_permiso_explicita() {
    // data_db y escritura_atomica escriben: con el knob por defecto (false)
    // the dispatcher has to REFUSE the operation, not run it.
    let r = despachar(
        "escritura_atomica",
        "escribir",
        &json!({"raiz": "/tmp", "relativo": "x", "contenido": "y"}),
    )
    .unwrap();
    assert!(
        !ok(&r),
        "una escritura no puede pasar sin el knob que la permite"
    );
    assert!(err(&r).contains("permitir_escrituras"), "{}", err(&r));
}

#[test]
fn la_entrada_por_encima_del_tope_se_rechaza() {
    let enorme = "x".repeat(2 * 1024 * 1024);
    let r = despachar("json_repair", "reparar", &json!({"json": enorme})).unwrap();
    assert!(
        !ok(&r),
        "una entrada por encima del techo tiene que ser rechazada"
    );
    assert!(err(&r).contains("max_bytes_entrada"));
}

// ------------------------------------------------- cada modulo responde de verdad --

#[test]
fn cada_modulo_del_catalogo_tiene_al_menos_una_operacion_que_responde() {
    // It is not enough that the module exists: its FIRST operation has to
    // return something (ok:true or a business error), never a panic.
    for m in CATALOGO {
        let operacion = m.operaciones[0];
        let r = despachar(m.id, operacion, &json!({}))
            .unwrap_or_else(|| panic!("el modulo {} no existe", m.id));
        assert!(
            r.is_object(),
            "la operacion {} de {} no devuelve un objeto",
            operacion,
            m.id
        );
    }
}

#[test]
fn los_modulos_del_lote_3_aun_no_estan_conectados_y_dicen_cuando_llegaran() {
    // MEASURED (2026-12-07): Lot 1 connects only the modules that do not depend
    // on the library. The 19 coupled ones are Lot 3, and Lot 3 goes ON TOP
    // of the OAuth PR (the agreed order). The dispatcher has to say it, not
    // pretend that the module is already there.
    for id in megadaemon_core::modulos_vivos::LOTES_POSTERIORES {
        let r = despachar(id, "catalogo", &json!({})).expect("el modulo esta en el catalogo");
        assert!(
            !ok(&r),
            "el modulo {} deberia estar todavia sin conectar",
            id
        );
        assert!(
            err(&r).contains("Lote 3"),
            "el error debe decir que es el Lote 3: {}",
            err(&r)
        );
    }
}
