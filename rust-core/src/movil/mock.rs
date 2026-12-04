//! Sistema de mentira para los tests de `movil`.
//!
//! Implementa el trait [`crate::autorreparacion::Sistema`] **completo**:
//! sin disco, sin `/proc`, sin red y sin reloj real.  Todo lo que el
//! código nativo del móvil consulta pasa por aquí, así que los tests
//! miden la **lógica** y no el entorno.
//!
//! Es la misma idea que el `Fake` de `autorreparacion.rs` (que es privado
//! a su módulo de tests), pero con las operaciones de fichero que el
//! tooling del móvil necesita de verdad: directorios con contenido,
//! ficheros con modo, rutas **no escribibles** y señales recibidas.

use crate::autorreparacion::{Proceso, Sistema};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

/// Un fichero del sistema de mentira.
#[derive(Debug, Clone)]
pub struct Fichero {
    /// Contenido.
    pub contenido: String,
    /// Modo (`0o7777`).
    pub modo: u32,
    /// Fecha de modificación (epoch).
    pub mtime: i64,
}

/// Sistema de mentira: memoria en vez de disco.
#[derive(Default)]
pub struct MockSistema {
    /// Instante que devuelve [`Sistema::ahora`].
    pub ahora: RefCell<i64>,
    /// Procesos visibles.
    pub procesos: RefCell<Vec<Proceso>>,
    /// PIDs considered vivos.
    pub vivos: RefCell<BTreeSet<i32>>,
    /// Ficheros (ruta → contenido/modo/mtime).
    pub ficheros: RefCell<BTreeMap<String, Fichero>>,
    /// Directorios y su contenido (ruta → entradas).
    pub dirs: RefCell<BTreeMap<String, Vec<String>>>,
    /// Rutas donde `escribir` falla (simula un disco lleno o sin permiso).
    pub no_escribibles: RefCell<BTreeSet<String>>,
    /// Puertos con listener.
    pub puertos: RefCell<Vec<u16>>,
    /// Respuestas de [`Sistema::sondear`] (URL → código).
    pub sondas: RefCell<BTreeMap<String, u16>>,
    /// Órdenes lanzadas con [`Sistema::lanzar`].
    pub lanzados: RefCell<Vec<Vec<String>>>,
    /// Señales enviadas (pid, sig).
    pub senales: RefCell<Vec<(i32, i32)>>,
    /// SHA-256 por ruta.
    pub shas: RefCell<BTreeMap<String, String>>,
    /// ¿`reconciliar_stack` funciona?
    pub stack_ok: RefCell<bool>,
    /// ¿`reparar_entorno_base` funciona?
    pub entorno_ok: RefCell<bool>,
    /// ¿`publicar_telemetria` funciona?
    pub telemetria_ok: RefCell<bool>,
    /// ¿`publicar_canal` funciona?
    pub canal_ok: RefCell<bool>,
    /// Desfasados del stack.
    pub desfasados: RefCell<u32>,
}

impl MockSistema {
    /// Un sistema vacío, con el reloj en un instante fijo.
    pub fn nuevo() -> MockSistema {
        MockSistema {
            ahora: RefCell::new(1_700_000_000),
            stack_ok: RefCell::new(true),
            entorno_ok: RefCell::new(true),
            telemetria_ok: RefCell::new(true),
            canal_ok: RefCell::new(true),
            ..Default::default()
        }
    }

    /// Añade un proceso vivo.
    pub fn con_proceso(&mut self, pid: i32, argv: &[&str]) -> &mut MockSistema {
        self.vivos.borrow_mut().insert(pid);
        self.procesos.borrow_mut().push(Proceso::nuevo(pid, argv));
        self
    }

    /// Añade un fichero con contenido.
    pub fn con_fichero(&mut self, ruta: &str, contenido: &str) -> &mut MockSistema {
        self.ficheros.borrow_mut().insert(
            ruta.to_string(),
            Fichero {
                contenido: contenido.to_string(),
                modo: 0o600,
                mtime: *self.ahora.borrow(),
            },
        );
        self
    }

    /// Añade un fichero con contenido, modo y fecha.
    pub fn con_fichero_completo(
        &mut self,
        ruta: &str,
        contenido: &str,
        modo: u32,
        mtime: i64,
    ) -> &mut MockSistema {
        self.ficheros.borrow_mut().insert(
            ruta.to_string(),
            Fichero {
                contenido: contenido.to_string(),
                modo,
                mtime,
            },
        );
        self
    }

    /// Añade un directorio con sus entradas.
    pub fn con_dir(&mut self, ruta: &str, entradas: &[&str]) -> &mut MockSistema {
        self.dirs.borrow_mut().insert(
            ruta.to_string(),
            entradas.iter().map(|s| s.to_string()).collect(),
        );
        self
    }

    /// Marca una ruta como **no escribible**.
    pub fn no_escribible(&mut self, ruta: &str) -> &mut MockSistema {
        self.no_escribibles.borrow_mut().insert(ruta.to_string());
        self
    }

    /// Añade una respuesta de sonda.
    pub fn con_sonda(&mut self, url: &str, code: u16) -> &mut MockSistema {
        self.sondas.borrow_mut().insert(url.to_string(), code);
        self
    }

    /// Añade un puerto con listener.
    pub fn con_puerto(&mut self, puerto: u16) -> &mut MockSistema {
        self.puertos.borrow_mut().push(puerto);
        self
    }

    /// Fija el instante del reloj.
    pub fn con_ahora(&mut self, t: i64) -> &mut MockSistema {
        *self.ahora.borrow_mut() = t;
        self
    }
}

impl Sistema for MockSistema {
    fn ahora(&self) -> i64 {
        *self.ahora.borrow()
    }

    fn procesos(&self) -> Vec<Proceso> {
        self.procesos.borrow().clone()
    }

    fn proc_existe(&self, pid: i32) -> bool {
        self.vivos.borrow().contains(&pid)
    }

    fn senal(&self, pid: i32, sig: i32) -> bool {
        if sig != 0 {
            self.senales.borrow_mut().push((pid, sig));
        }
        self.vivos.borrow().contains(&pid)
    }

    fn leer(&self, ruta: &str) -> Option<String> {
        self.ficheros
            .borrow()
            .get(ruta)
            .map(|f| f.contenido.clone())
    }

    fn escribir(&self, ruta: &str, contenido: &str, modo: u32) -> Result<(), String> {
        if self.no_escribibles.borrow().contains(ruta) {
            return Err(format!("no se puede escribir {ruta}"));
        }
        let mtime = *self.ahora.borrow();
        self.ficheros.borrow_mut().insert(
            ruta.to_string(),
            Fichero {
                contenido: contenido.to_string(),
                modo,
                mtime,
            },
        );
        Ok(())
    }

    fn anadir(&self, ruta: &str, linea: &str) -> Result<(), String> {
        if self.no_escribibles.borrow().contains(ruta) {
            return Err(format!("no se puede escribir {ruta}"));
        }
        let mtime = *self.ahora.borrow();
        let mut ficheros = self.ficheros.borrow_mut();
        let entrada = ficheros.entry(ruta.to_string()).or_insert(Fichero {
            contenido: String::new(),
            modo: 0o600,
            mtime,
        });
        entrada.contenido.push_str(linea);
        Ok(())
    }

    fn existe(&self, ruta: &str) -> bool {
        self.ficheros.borrow().contains_key(ruta) || self.dirs.borrow().contains_key(ruta)
    }

    fn es_dir(&self, ruta: &str) -> bool {
        self.dirs.borrow().contains_key(ruta)
    }

    fn remover(&self, ruta: &str) -> Result<(), String> {
        self.ficheros.borrow_mut().remove(ruta);
        Ok(())
    }

    fn listar(&self, dir: &str) -> Vec<String> {
        self.dirs
            .borrow()
            .get(dir)
            .map(|v| v.clone())
            .unwrap_or_default()
    }

    fn modo(&self, ruta: &str) -> Option<u32> {
        self.ficheros.borrow().get(ruta).map(|f| f.modo)
    }

    fn puertos_listen(&self) -> Vec<u16> {
        self.puertos.borrow().clone()
    }

    fn sondear(&self, url: &str) -> Result<u16, String> {
        match self.sondas.borrow().get(url) {
            Some(c) => Ok(*c),
            None => Err(format!("sin sonda para {url}")),
        }
    }

    fn lanzar(&self, argv: &[&str]) -> Result<(), String> {
        self.lanzados
            .borrow_mut()
            .push(argv.iter().map(|s| s.to_string()).collect());
        Ok(())
    }

    fn sha256(&self, ruta: &str) -> Option<String> {
        self.shas.borrow().get(ruta).cloned().or_else(|| {
            self.ficheros
                .borrow()
                .get(ruta)
                .map(|_| "sha-de-mentira".to_string())
        })
    }

    fn reconciliar_stack(&self) -> Vec<String> {
        if *self.stack_ok.borrow() {
            vec!["stack reconciliado".to_string()]
        } else {
            Vec::new()
        }
    }

    fn reparar_entorno_base(&self) -> Vec<String> {
        if *self.entorno_ok.borrow() {
            vec!["entorno reparado".to_string()]
        } else {
            Vec::new()
        }
    }

    fn publicar_telemetria(&self) -> Result<(), String> {
        if *self.telemetria_ok.borrow() {
            Ok(())
        } else {
            Err("no se pudo publicar la telemetría".to_string())
        }
    }

    fn publicar_canal(&self) -> Result<(), String> {
        if *self.canal_ok.borrow() {
            Ok(())
        } else {
            Err("no se pudo publicar el canal".to_string())
        }
    }

    fn abrir_tablero(&self, ruta: &str) -> Result<(), String> {
        self.escribir(ruta, "sqlite", 0o600)
    }

    fn sha_de_arranque(&self) -> String {
        "sha-en-servicio".to_string()
    }

    fn dirs_tablero(&self) -> Vec<String> {
        vec!["/data/adb/megadaemon/state".to_string()]
    }

    fn eslabones_entorno(&self) -> Vec<Value> {
        vec![json!({
            "nombre": "binario",
            "estado": "ok",
            "que": "ELF",
            "toca": "nada",
            "bloquea": false,
        })]
    }

    fn informe_entorno(&self) -> Vec<String> {
        vec!["que: 1 eslabón, 0 roto(s)".to_string()]
    }

    fn desfasados_stack(&self) -> u32 {
        *self.desfasados.borrow()
    }
}
