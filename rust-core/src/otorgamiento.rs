//! Otorgamientos de capacidad: que puede hacer cada herramienta, sobre que rutas y
//! con que confirmacion.
//!
//! El daemon da muchas herramientas (leer ficheros, escribir, lanzar comandos,
//! tocar cuentas) y cada una necesita un permiso distinto y con un alcance
//! distinto: "leer solo .rs del proyecto", "escribir en /tmp", "no tocar la
//! carpeta de credenciales". Este modulo es el modelo de permiso:
//!
//! - Una CAPACIDAD (leer, escribir, limpiar...) describe QUE se permite.
//! - Un ALCANCE (raiz + patron) describe DONDE se permite.
//! - Un OTORGAMIENTO une las tres cosas (herramienta + capacidad + alcance) y se
//!   puede revocar.
//! - Las capacidades que MODIFICAN (escribir, limpiar, insertar) exigen una
//!   CONFIRMACION: un token de un solo uso que caduca a los 10 minutos y que
//!   va atado a la herramienta, a la capacidad y a la ruta exacta. Sin ese token
//!   la operacion no pasa.
//!
//! El alcance se comprueba contra el patron (comodin con "**" y "*") y la ruta
//! tiene que estar dentro de la raiz: la comprobacion de contencion la hace el
//! modulo "path_jail", que es la primitiva de contencion de este repo.
//!
//! Procedencia de la idea: Caffrey-Li/ankou-app, fichero "crates/core/src/guard.rs"
//! (simbolos "Capability", "Grant", "PathScope", "ConfirmToken"). Apache-2.0, asi que
//! hay cesion de derechos: esta pieza es una COPIA ADAPTADA con atribucion en el
//! aviso de licencias del daemon (patron "docs/ACP_VENDOR_LICENSE.md"). La
//! adaptacion al daemon: los nombres van en castellano, el reloj es inyectable
//! (para probar la caducidad sin esperar), el token se genera sin dependencias
//! externas y la API no depende de ningun framework de serializacion.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::path_jail;

/// Cuanto vive una confirmacion antes de caducar.
pub const VIGENCIA_CONFIRMACION: Duration = Duration::from_secs(10 * 60);

/// Capacidad que se puede otorgar a una herramienta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capacidad {
    /// Consultar el uso y las cuotas de una herramienta.
    Uso,
    /// Leer el historial de conversaciones.
    Conversacion,
    /// Enlazar una cuenta externa.
    EnlaceCuenta,
    /// Crear una conversacion nueva.
    CrearConversacion,
    /// Insertar contenido en una conversacion.
    InsertarContenido,
    /// Tocar una ubicacion protegida (credenciales, configuracion sensible).
    UbicacionProtegida,
    /// Limpiar espacio en disco.
    Limpieza,
    /// Recorrer el disco para ver el uso.
    BarridoEspacio,
}

impl Capacidad {
    /// Si la capacidad MODIFICA algo y por tanto exige confirmacion previa.
    pub fn es_escritura(self) -> bool {
        matches!(
            self,
            Self::CrearConversacion | Self::InsertarContenido | Self::Limpieza
        )
    }

    /// Nombre estable de la capacidad, para el registro y para los informes.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Uso => "uso",
            Self::Conversacion => "conversacion",
            Self::EnlaceCuenta => "enlace_cuenta",
            Self::CrearConversacion => "crear_conversacion",
            Self::InsertarContenido => "insertar_contenido",
            Self::UbicacionProtegida => "ubicacion_protegida",
            Self::Limpieza => "limpieza",
            Self::BarridoEspacio => "barrido_espacio",
        }
    }
}

/// Donde se permite la capacidad: una raiz y un patron de rutas relativas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlcanceRuta {
    /// Directorio raiz del alcance. Tiene que existir.
    pub raiz: PathBuf,
    /// Patron de las rutas relativas dentro de la raiz ("**/*.rs", "notas/*.txt").
    pub patron: String,
}

/// Un permiso concreto: herramienta, capacidad y alcance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Otorgamiento {
    /// Numero del permiso, unico dentro del registro.
    pub id: u64,
    /// Herramienta a la que se concede.
    pub herramienta: String,
    /// Capacidad que se concede.
    pub capacidad: Capacidad,
    /// Donde se permite.
    pub alcance: AlcanceRuta,
}

/// Por que se rechaza una peticion de permiso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorOtorgamiento {
    /// La raiz del alcance no existe o no es un directorio.
    RaizInvalida(String),
    /// El patron de rutas esta vacio.
    PatronInvalido,
    /// No hay ningun permiso para esa herramienta y esa capacidad.
    NoOtorgado {
        herramienta: String,
        capacidad: Capacidad,
    },
    /// La ruta esta fuera de la raiz del permiso.
    RutaFueraDeAlcance,
    /// La ruta esta dentro de la raiz, pero no encaja con el patron.
    PatronNoCoincide,
    /// La confirmacion no existe o no es valida.
    ConfirmacionInvalida,
    /// La confirmacion ya se uso.
    ConfirmacionUsada,
    /// La confirmacion caduco.
    ConfirmacionCaducada,
    /// La confirmacion es de otra herramienta, otra capacidad u otra ruta.
    ConfirmacionNoCorresponde,
    /// Se pidio confirmacion para una capacidad que no modifica nada.
    NoEsCapacidadDeEscritura,
}

impl std::fmt::Display for ErrorOtorgamiento {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RaizInvalida(motivo) => write!(f, "the scope root is not valid: {motivo}"),
            Self::PatronInvalido => write!(f, "the path pattern is empty"),
            Self::NoOtorgado {
                herramienta,
                capacidad,
            } => write!(
                f,
                "the tool '{herramienta}' has no permission for '{}'",
                capacidad.as_str()
            ),
            Self::RutaFueraDeAlcance => write!(f, "the path is outside the scope"),
            Self::PatronNoCoincide => write!(f, "the path does not match the permission pattern"),
            Self::ConfirmacionInvalida => write!(f, "the confirmation does not exist or is not valid"),
            Self::ConfirmacionUsada => write!(f, "the confirmation was already used"),
            Self::ConfirmacionCaducada => write!(f, "the confirmation expired"),
            Self::ConfirmacionNoCorresponde => {
                write!(f, "the confirmation is not for this operation")
            }
            Self::NoEsCapacidadDeEscritura => {
                write!(f, "this capability changes nothing, it does not ask for confirmation")
            }
        }
    }
}

impl std::error::Error for ErrorOtorgamiento {}

/// Reloj inyectable, para poder probar la caducidad sin esperar diez minutos.
pub trait Reloj: Send + Sync {
    /// Instante actual.
    fn ahora(&self) -> SystemTime;
}

/// El reloj del sistema.
#[derive(Debug, Default, Clone, Copy)]
pub struct RelojSistema;

impl Reloj for RelojSistema {
    fn ahora(&self) -> SystemTime {
        SystemTime::now()
    }
}

/// Token de confirmacion: 16 bytes, en hexadecimal.
#[derive(Clone, PartialEq, Eq)]
pub struct TokenConfirmacion {
    id: [u8; 16],
}

impl TokenConfirmacion {
    /// El token en hexadecimal, que es lo que ve el usuario.
    pub fn to_hex(&self) -> String {
        self.id.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// Lee un token de su forma hexadecimal.
    pub fn from_hex(texto: &str) -> Option<Self> {
        if texto.len() != 32 {
            return None;
        }
        let mut id = [0u8; 16];
        for (indice, byte) in id.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&texto[indice * 2..indice * 2 + 2], 16).ok()?;
        }
        Some(Self { id })
    }
}

impl std::fmt::Debug for TokenConfirmacion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TokenConfirmacion(..)")
    }
}

/// Comparacion en tiempo constante: no filtra cuantos bytes han coincidido.
fn comparar(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diferencia = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diferencia |= x ^ y;
    }
    diferencia == 0
}

/// Bytes aleatorios para el token, sin depender de ninguna libreria.
///
/// Se apoya en la aleatoriedad de las claves de "RandomState", que el sistema
/// operativo siembra en cada llamada.
fn bytes_aleatorios() -> [u8; 16] {
    let mut salida = [0u8; 16];
    let marca = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    for bloque in 0..2usize {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u64(marca);
        hasher.write_u64(std::process::id() as u64);
        hasher.write_usize(bloque);
        let valor = hasher.finish();
        salida[bloque * 8..(bloque + 1) * 8].copy_from_slice(&valor.to_le_bytes());
    }
    salida
}

/// Compara un patron de un segmento con un nombre de fichero.
///
/// Admite "*" como comodin dentro del segmento (nunca cruza una barra).
fn coincide_segmento(patron: &str, texto: &str) -> bool {
    if !patron.contains('*') {
        return patron == texto;
    }
    let partes: Vec<&str> = patron.split('*').collect();
    let ultimo = partes.len() - 1;
    let mut resto = texto;
    for (indice, parte) in partes.iter().enumerate() {
        if parte.is_empty() {
            continue;
        }
        if indice == 0 {
            if !resto.starts_with(parte) {
                return false;
            }
            resto = &resto[parte.len()..];
        } else if indice == ultimo {
            if !resto.ends_with(parte) {
                return false;
            }
            resto = "";
        } else {
            match resto.find(parte) {
                Some(posicion) => resto = &resto[posicion + parte.len()..],
                None => return false,
            }
        }
    }
    true
}

/// Compara la lista de segmentos del patron con las partes de la ruta.
fn coincide_segmentos(patron: &[&str], partes: &[String]) -> bool {
    if patron.is_empty() {
        return partes.is_empty();
    }
    if patron[0] == "**" {
        if coincide_segmentos(&patron[1..], partes) {
            return true;
        }
        for indice in 0..partes.len() {
            if coincide_segmentos(&patron[1..], &partes[indice + 1..]) {
                return true;
            }
        }
        return false;
    }
    if partes.is_empty() {
        return false;
    }
    coincide_segmento(patron[0], &partes[0]) && coincide_segmentos(&patron[1..], &partes[1..])
}

/// Dice si una ruta relativa encaja con el patron del alcance.
pub fn coincide_patron(patron: &str, ruta_relativa: &Path) -> bool {
    let segmentos: Vec<&str> = patron.split('/').filter(|s| !s.is_empty()).collect();
    if segmentos.is_empty() {
        return false;
    }
    let partes: Vec<String> = ruta_relativa
        .components()
        .filter_map(|componente| match componente {
            Component::Normal(nombre) => Some(nombre.to_string_lossy().to_string()),
            _ => None,
        })
        .collect();
    coincide_segmentos(&segmentos, &partes)
}

/// Registro de permisos y confirmaciones.
pub struct RegistroOtorgamientos {
    reloj: Arc<dyn Reloj>,
    siguiente_id: u64,
    otorgamientos: Vec<Otorgamiento>,
    confirmaciones: Vec<Confirmacion>,
}

/// Una confirmacion emitida, con su caducidad y su estado.
struct Confirmacion {
    token: TokenConfirmacion,
    herramienta: String,
    capacidad: Capacidad,
    ruta: PathBuf,
    emitida: SystemTime,
    usada: bool,
}

impl RegistroOtorgamientos {
    /// Registro con el reloj del sistema.
    pub fn nuevo() -> Self {
        Self::con_reloj(Arc::new(RelojSistema))
    }

    /// Registro con un reloj inyectado (para las pruebas).
    pub fn con_reloj(reloj: Arc<dyn Reloj>) -> Self {
        Self {
            reloj,
            siguiente_id: 0,
            otorgamientos: Vec::new(),
            confirmaciones: Vec::new(),
        }
    }

    /// Concede un permiso y devuelve su numero.
    ///
    /// Si ya existe un permiso identico (misma herramienta, misma capacidad,
    /// misma raiz y mismo patron) devuelve el numero del que ya hay, en vez de
    /// duplicarlo.
    pub fn otorgar(
        &mut self,
        herramienta: &str,
        capacidad: Capacidad,
        alcance: AlcanceRuta,
    ) -> Result<u64, ErrorOtorgamiento> {
        let patron = alcance.patron.trim();
        if patron.is_empty() {
            return Err(ErrorOtorgamiento::PatronInvalido);
        }
        let raiz = path_jail::canonical_root(&alcance.raiz)
            .map_err(|error| ErrorOtorgamiento::RaizInvalida(format!("{}", error)))?;
        if let Some(existente) = self.otorgamientos.iter().find(|otorgamiento| {
            otorgamiento.herramienta == herramienta
                && otorgamiento.capacidad == capacidad
                && otorgamiento.alcance.raiz == raiz
                && otorgamiento.alcance.patron == patron
        }) {
            return Ok(existente.id);
        }
        self.siguiente_id += 1;
        let id = self.siguiente_id;
        self.otorgamientos.push(Otorgamiento {
            id,
            herramienta: herramienta.to_string(),
            capacidad,
            alcance: AlcanceRuta {
                raiz,
                patron: patron.to_string(),
            },
        });
        Ok(id)
    }

    /// Revoca un permiso. Devuelve si estaba.
    pub fn revocar(&mut self, id: u64) -> bool {
        let antes = self.otorgamientos.len();
        self.otorgamientos
            .retain(|otorgamiento| otorgamiento.id != id);
        antes != self.otorgamientos.len()
    }

    /// Todos los permisos vivos.
    pub fn otorgamientos(&self) -> Vec<Otorgamiento> {
        self.otorgamientos.clone()
    }

    /// Los permisos vivos de una herramienta.
    pub fn otorgamientos_de(&self, herramienta: &str) -> Vec<Otorgamiento> {
        self.otorgamientos
            .iter()
            .filter(|otorgamiento| otorgamiento.herramienta == herramienta)
            .cloned()
            .collect()
    }

    /// Dice si la herramienta puede hacer la operacion en esa ruta.
    ///
    /// La ruta tiene que estar dentro de la raiz del permiso y encajar con su
    /// patron. Devuelve el permiso concreto que lo permite.
    pub fn permite(
        &self,
        herramienta: &str,
        capacidad: Capacidad,
        ruta: &Path,
    ) -> Result<Otorgamiento, ErrorOtorgamiento> {
        let candidatos: Vec<&Otorgamiento> = self
            .otorgamientos
            .iter()
            .filter(|otorgamiento| {
                otorgamiento.herramienta == herramienta && otorgamiento.capacidad == capacidad
            })
            .collect();
        if candidatos.is_empty() {
            return Err(ErrorOtorgamiento::NoOtorgado {
                herramienta: herramienta.to_string(),
                capacidad,
            });
        }
        let mut dentro_de_alcance = false;
        for otorgamiento in candidatos {
            let raiz = &otorgamiento.alcance.raiz;
            let joined = if ruta.is_absolute() {
                ruta.to_path_buf()
            } else {
                raiz.join(ruta)
            };
            let limpia = match path_jail::lexical_clean(&joined) {
                Ok(limpia) => limpia,
                Err(_) => continue,
            };
            if !limpia.starts_with(raiz) {
                continue;
            }
            dentro_de_alcance = true;
            let relativa = limpia.strip_prefix(raiz).unwrap_or(&limpia);
            if coincide_patron(&otorgamiento.alcance.patron, relativa) {
                return Ok(otorgamiento.clone());
            }
        }
        if dentro_de_alcance {
            Err(ErrorOtorgamiento::PatronNoCoincide)
        } else {
            Err(ErrorOtorgamiento::RutaFueraDeAlcance)
        }
    }

    /// Emite una confirmacion para una operacion que modifica algo.
    ///
    /// El token va atado a la herramienta, a la capacidad y a la ruta, caduca a
    /// los diez minutos y sirve una sola vez.
    pub fn pedir_confirmacion(
        &mut self,
        herramienta: &str,
        capacidad: Capacidad,
        ruta: &Path,
    ) -> Result<TokenConfirmacion, ErrorOtorgamiento> {
        if !capacidad.es_escritura() {
            return Err(ErrorOtorgamiento::NoEsCapacidadDeEscritura);
        }
        let token = TokenConfirmacion {
            id: bytes_aleatorios(),
        };
        self.confirmaciones.push(Confirmacion {
            token: token.clone(),
            herramienta: herramienta.to_string(),
            capacidad,
            ruta: ruta.to_path_buf(),
            emitida: self.reloj.ahora(),
            usada: false,
        });
        Ok(token)
    }

    /// Consume una confirmacion y dice si vale para esa operacion.
    pub fn consumir_confirmacion(
        &mut self,
        token: &TokenConfirmacion,
        herramienta: &str,
        capacidad: Capacidad,
        ruta: &Path,
    ) -> Result<(), ErrorOtorgamiento> {
        let ahora = self.reloj.ahora();
        let indice = self
            .confirmaciones
            .iter()
            .position(|confirmacion| comparar(&confirmacion.token.id, &token.id));
        let Some(indice) = indice else {
            return Err(ErrorOtorgamiento::ConfirmacionInvalida);
        };
        if self.confirmaciones[indice].usada {
            return Err(ErrorOtorgamiento::ConfirmacionUsada);
        }
        let confirmacion = &self.confirmaciones[indice];
        if ahora
            .duration_since(confirmacion.emitida)
            .map(|transcurrido| transcurrido >= VIGENCIA_CONFIRMACION)
            .unwrap_or(false)
        {
            return Err(ErrorOtorgamiento::ConfirmacionCaducada);
        }
        if confirmacion.herramienta != herramienta
            || confirmacion.capacidad != capacidad
            || confirmacion.ruta != ruta
        {
            return Err(ErrorOtorgamiento::ConfirmacionNoCorresponde);
        }
        self.confirmaciones[indice].usada = true;
        Ok(())
    }

    /// Numero de confirmaciones emitidas que siguen sin usar.
    pub fn confirmaciones_vivas(&self) -> usize {
        self.confirmaciones
            .iter()
            .filter(|confirmacion| !confirmacion.usada)
            .count()
    }
}

impl Default for RegistroOtorgamientos {
    fn default() -> Self {
        Self::nuevo()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Mutex;

    static CONTADOR: AtomicU64 = AtomicU64::new(0);

    /// Reloj que se puede mover a mano.
    struct RelojFalso {
        instante: Mutex<SystemTime>,
    }

    impl Reloj for RelojFalso {
        fn ahora(&self) -> SystemTime {
            *self.instante.lock().expect("reloj")
        }
    }

    fn escenario() -> (PathBuf, PathBuf) {
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let base = std::env::temp_dir().join(format!(
            "md-otorgamiento-{}-{}-{}",
            std::process::id(),
            nanos,
            CONTADOR.fetch_add(1, Ordering::SeqCst)
        ));
        let raiz = base.join("raiz");
        std::fs::create_dir_all(raiz.join("notas")).expect("raiz");
        std::fs::write(raiz.join("nota.txt"), "ok").expect("nota");
        std::fs::write(raiz.join("notas/guia.md"), "ok").expect("guia");
        (base, raiz)
    }

    fn alcance(raiz: &Path, patron: &str) -> AlcanceRuta {
        AlcanceRuta {
            raiz: raiz.to_path_buf(),
            patron: patron.to_string(),
        }
    }

    #[test]
    fn un_permiso_permite_dentro_del_alcance() {
        let (base, raiz) = escenario();
        let mut registro = RegistroOtorgamientos::nuevo();
        registro
            .otorgar(
                "lector",
                Capacidad::Conversacion,
                alcance(&raiz, "**/*.txt"),
            )
            .expect("otorga");
        let permitido = registro
            .permite("lector", Capacidad::Conversacion, Path::new("nota.txt"))
            .expect("permite");
        assert_eq!(permitido.capacidad, Capacidad::Conversacion);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn el_patron_decide_y_no_solo_la_raiz() {
        let (base, raiz) = escenario();
        let mut registro = RegistroOtorgamientos::nuevo();
        registro
            .otorgar(
                "lector",
                Capacidad::Conversacion,
                alcance(&raiz, "**/*.txt"),
            )
            .expect("otorga");
        assert_eq!(
            registro.permite(
                "lector",
                Capacidad::Conversacion,
                Path::new("notas/guia.md")
            ),
            Err(ErrorOtorgamiento::PatronNoCoincide)
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn fuera_de_la_raiz_no_pasa_ni_con_patron_amplio() {
        let (base, raiz) = escenario();
        let mut registro = RegistroOtorgamientos::nuevo();
        registro
            .otorgar("lector", Capacidad::Conversacion, alcance(&raiz, "**/*"))
            .expect("otorga");
        assert_eq!(
            registro.permite("lector", Capacidad::Conversacion, Path::new("../fuera.txt")),
            Err(ErrorOtorgamiento::RutaFueraDeAlcance)
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn sin_permiso_no_pasa_y_con_otra_herramienta_tampoco() {
        let (base, raiz) = escenario();
        let mut registro = RegistroOtorgamientos::nuevo();
        registro
            .otorgar("lector", Capacidad::Conversacion, alcance(&raiz, "**/*"))
            .expect("otorga");
        assert_eq!(
            registro.permite("otro", Capacidad::Conversacion, Path::new("nota.txt")),
            Err(ErrorOtorgamiento::NoOtorgado {
                herramienta: "otro".to_string(),
                capacidad: Capacidad::Conversacion
            })
        );
        assert_eq!(
            registro.permite("lector", Capacidad::Limpieza, Path::new("nota.txt")),
            Err(ErrorOtorgamiento::NoOtorgado {
                herramienta: "lector".to_string(),
                capacidad: Capacidad::Limpieza
            })
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn revocar_deja_el_permiso_sin_efecto() {
        let (base, raiz) = escenario();
        let mut registro = RegistroOtorgamientos::nuevo();
        let id = registro
            .otorgar("lector", Capacidad::Conversacion, alcance(&raiz, "**/*"))
            .expect("otorga");
        assert!(registro.revocar(id));
        assert!(!registro.revocar(id));
        assert!(registro
            .permite("lector", Capacidad::Conversacion, Path::new("nota.txt"))
            .is_err());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn un_permiso_identico_no_se_duplica() {
        let (base, raiz) = escenario();
        let mut registro = RegistroOtorgamientos::nuevo();
        let primero = registro
            .otorgar("lector", Capacidad::Conversacion, alcance(&raiz, "**/*"))
            .expect("otorga");
        let segundo = registro
            .otorgar("lector", Capacidad::Conversacion, alcance(&raiz, "**/*"))
            .expect("otorga");
        assert_eq!(primero, segundo);
        assert_eq!(registro.otorgamientos().len(), 1);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn escribir_exige_confirmacion_y_el_token_sirve_una_vez() {
        let (base, raiz) = escenario();
        let mut registro = RegistroOtorgamientos::nuevo();
        registro
            .otorgar("escritor", Capacidad::Limpieza, alcance(&raiz, "**/*"))
            .expect("otorga");
        let token = registro
            .pedir_confirmacion("escritor", Capacidad::Limpieza, Path::new("nota.txt"))
            .expect("confirmacion");
        assert!(registro
            .consumir_confirmacion(
                &token,
                "escritor",
                Capacidad::Limpieza,
                Path::new("nota.txt")
            )
            .is_ok());
        assert_eq!(
            registro.consumir_confirmacion(
                &token,
                "escritor",
                Capacidad::Limpieza,
                Path::new("nota.txt")
            ),
            Err(ErrorOtorgamiento::ConfirmacionUsada)
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn el_token_no_sirve_para_otra_operacion() {
        let (base, raiz) = escenario();
        let mut registro = RegistroOtorgamientos::nuevo();
        let token = registro
            .pedir_confirmacion("escritor", Capacidad::Limpieza, Path::new("nota.txt"))
            .expect("confirmacion");
        assert_eq!(
            registro.consumir_confirmacion(
                &token,
                "escritor",
                Capacidad::Limpieza,
                Path::new("notas/guia.md")
            ),
            Err(ErrorOtorgamiento::ConfirmacionNoCorresponde)
        );
        assert_eq!(
            registro.consumir_confirmacion(
                &token,
                "otro",
                Capacidad::Limpieza,
                Path::new("nota.txt")
            ),
            Err(ErrorOtorgamiento::ConfirmacionNoCorresponde)
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn el_token_caduca() {
        let (base, raiz) = escenario();
        let reloj = Arc::new(RelojFalso {
            instante: Mutex::new(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000)),
        });
        let mut registro = RegistroOtorgamientos::con_reloj(reloj.clone());
        let token = registro
            .pedir_confirmacion("escritor", Capacidad::Limpieza, Path::new("nota.txt"))
            .expect("confirmacion");
        *reloj.instante.lock().expect("reloj") += VIGENCIA_CONFIRMACION + Duration::from_secs(1);
        assert_eq!(
            registro.consumir_confirmacion(
                &token,
                "escritor",
                Capacidad::Limpieza,
                Path::new("nota.txt")
            ),
            Err(ErrorOtorgamiento::ConfirmacionCaducada)
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn una_capacidad_de_lectura_no_pide_confirmacion() {
        let (base, _raiz) = escenario();
        let mut registro = RegistroOtorgamientos::nuevo();
        assert_eq!(
            registro.pedir_confirmacion("lector", Capacidad::Conversacion, Path::new("nota.txt")),
            Err(ErrorOtorgamiento::NoEsCapacidadDeEscritura)
        );
        assert!(!Capacidad::Conversacion.es_escritura());
        assert!(Capacidad::Limpieza.es_escritura());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn el_token_va_y_vuelve_en_hexadecimal() {
        let token = TokenConfirmacion {
            id: bytes_aleatorios(),
        };
        let hex = token.to_hex();
        assert_eq!(hex.len(), 32);
        let leido = TokenConfirmacion::from_hex(&hex).expect("lee");
        assert_eq!(leido, token);
        assert!(TokenConfirmacion::from_hex("corto").is_none());
    }

    #[test]
    fn una_raiz_que_no_existe_no_se_puede_otorgar() {
        let mut registro = RegistroOtorgamientos::nuevo();
        assert!(matches!(
            registro.otorgar(
                "lector",
                Capacidad::Conversacion,
                alcance(Path::new("/no/existe/este/directorio"), "**/*")
            ),
            Err(ErrorOtorgamiento::RaizInvalida(_))
        ));
    }
}
