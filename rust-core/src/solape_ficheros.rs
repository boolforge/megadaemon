//! Solape de ficheros entre agentes: quien toca el mismo fichero que otro se
//! avisa **antes** de que los diffs se mezclen.
//!
//! PROBLEMA REAL: con varios agentes en paralelo, la colision de ficheros es
//! la causa numero uno de trabajo perdido. Git no puede fusionar cambios que
//! tocan lineas adyacentes, y cuando dos agentes han reescrito el mismo
//! fichero, el resultado no es "un conflicto": son dos versiones
//! incompatibles y hay que descartar una a mano.
//!
//! LA IDEA QUE SE TRASPLANTA (de `feoren/hangar`, `src-tauri/src/claims.rs`):
//!
//! 1. Cada agente **reclama** lo que ha tocado: fichero, tipo de cambio y las
//!    **lineas** (rangos sobre la base), no solo el fichero entero.
//! 2. Dos reclamaciones se comparan y sale un **nivel de solape**, ordenado
//!    de menos a mas grave: ninguna, misma area, mismo fichero, lineas
//!    solapadas.
//! 3. Dos rangos **cercanos** cuentan como solapados: git tampoco puede
//!    fusionar cambios en lineas adyacentes, y unas lineas de contexto de
//!    mas siempre andan por medio.
//! 4. Un cambio que afecta al **fichero entero** (nuevo, borrado, binario,
//!    sin base) cuenta como solape de lineas: no se puede afinar.
//!
//! QUE SE TRASPLANTA Y QUE NO
//!
//! - Se trasplantan los **tipos** (`ChangeKind`, `LineRange`, `Claim`,
//!   `OverlapLevel`, `Overlap`, `ScanResult`) y la comparacion.
//! - NO se trasplanta el escaner de `git status` ni el servicio de claims:
//!   en el daemon el origen de las reclamaciones lo produce el motor de
//!   delegacion (`delegate.rs`) y el tablero (`board.rs`).
//! - Sin dependencias externas: solo `std`.
//!
//! PUERTO: feoren/hangar `src-tauri/src/claims.rs` (`ChangeKind`,
//! `LineRange`, `LineRange::near`, `Claim`, `OverlapLevel`, `Overlap`)
//! — MIT — 2026-12-04.

/// Maximo de fragmentos por fichero en una reclamacion.
pub const MAX_FRAGMENTOS_POR_FICHERO: usize = 64;

/// Lineas de contexto que hacen que dos rangos se consideren cercanos.
pub const RELLENO_LINEAS: u32 = 3;

/// Que le paso a un fichero respecto a la base de la sesion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoCambio {
    /// Fichero nuevo.
    Anadido,
    /// Fichero modificado.
    Modificado,
    /// Fichero borrado.
    Borrado,
    /// Fichero sin versionar.
    SinVersionar,
    /// Fichero en conflicto.
    EnConflicto,
}

/// Rango de lineas `inicio..=fin` (base 1) sobre la base de la sesion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct RangoLineas {
    /// Primera linea (base 1).
    pub inicio: u32,
    /// Ultima linea (base 1).
    pub fin: u32,
}

impl RangoLineas {
    /// Si dos rangos estan a menos de [`RELLENO_LINEAS`] lineas.
    pub fn cerca(self, otro: RangoLineas) -> bool {
        self.inicio <= otro.fin.saturating_add(RELLENO_LINEAS)
            && otro.inicio <= self.fin.saturating_add(RELLENO_LINEAS)
    }

    /// Si dos rangos se pisan de verdad.
    pub fn se_pisan(self, otro: RangoLineas) -> bool {
        self.inicio <= otro.fin && otro.inicio <= self.fin
    }
}

/// Lo que un agente ha tocado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reclamacion {
    /// Ruta relativa a la raiz del worktree.
    pub ruta: String,
    /// Tipo de cambio.
    pub tipo: TipoCambio,
    /// El fichero entero cuenta (nuevo, borrado, binario, sin base).
    pub fichero_completo: bool,
    /// Rangos tocados sobre la base; vacio si el fichero entero cuenta.
    pub rangos: Vec<RangoLineas>,
    /// Primera carpeta de la ruta (`None` si esta en la raiz).
    pub area: Option<String>,
}

impl Reclamacion {
    /// Reclamacion de un fichero entero.
    pub fn completa(ruta: &str, tipo: TipoCambio) -> Self {
        Self {
            ruta: ruta.to_string(),
            tipo,
            fichero_completo: true,
            rangos: Vec::new(),
            area: area_de(ruta),
        }
    }

    /// Reclamacion con rangos concretos.
    pub fn con_rangos(ruta: &str, tipo: TipoCambio, rangos: Vec<RangoLineas>) -> Self {
        Self {
            ruta: ruta.to_string(),
            tipo,
            fichero_completo: rangos.is_empty(),
            rangos,
            area: area_de(ruta),
        }
    }
}

/// Cuanto choca el trabajo de dos agentes. De menos a mas grave.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum NivelSolape {
    /// No se tocan.
    #[default]
    Ninguno,
    /// Tocados ficheros de la misma carpeta.
    MismaArea,
    /// Tocado el mismo fichero, en lineas distintas.
    MismoArchivo,
    /// Tocado el mismo fichero, en las mismas lineas.
    LineasSolapadas,
}

/// Un choque, visto desde una sesion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Solape {
    /// Sesion de la que se ve el choque.
    pub sesion: String,
    /// La otra sesion.
    pub otra_sesion: String,
    /// Gravedad.
    pub nivel: NivelSolape,
    /// Fichero, para `MismoArchivo` y `LineasSolapadas`.
    pub ruta: Option<String>,
    /// Area, para `MismaArea`.
    pub area: Option<String>,
    /// Lineas donde chocan ambos.
    pub lineas: Vec<RangoLineas>,
}

/// Resultado de un barrido de un worktree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Barrido {
    /// Base (HEAD) del worktree.
    pub base: Option<String>,
    /// Lo que ha tocado la sesion.
    pub reclamaciones: Vec<Reclamacion>,
    /// El escaneo se quedo corto: puede faltar trabajo.
    pub truncado: bool,
}

/// Choques entre el trabajo de dos sesiones.
///
/// Devuelve un solape por cada par de ficheros en conflicto, y el peor
/// primero: el agente necesita saber **cual** de los dos cambios va a perder.
pub fn solapes(
    sesion: &str,
    otra: &str,
    mias: &[Reclamacion],
    suyas: &[Reclamacion],
) -> Vec<Solape> {
    let mut salida: Vec<Solape> = Vec::new();
    for a in mias {
        for b in suyas {
            let (nivel, lineas) = comparar(a, b);
            if nivel == NivelSolape::Ninguno {
                continue;
            }
            let (ruta, area) = match nivel {
                NivelSolape::MismaArea => (None, a.area.clone()),
                _ => (Some(a.ruta.clone()), None),
            };
            salida.push(Solape {
                sesion: sesion.to_string(),
                otra_sesion: otra.to_string(),
                nivel,
                ruta,
                area,
                lineas,
            });
        }
    }
    salida.sort_by_key(|x| std::cmp::Reverse(x.nivel));
    salida
}

/// Compara dos reclamaciones del mismo fichero.
fn comparar(a: &Reclamacion, b: &Reclamacion) -> (NivelSolape, Vec<RangoLineas>) {
    if a.ruta != b.ruta {
        return match (&a.area, &b.area) {
            (Some(x), Some(y)) if x == y => (NivelSolape::MismaArea, Vec::new()),
            _ => (NivelSolape::Ninguno, Vec::new()),
        };
    }
    if a.fichero_completo || b.fichero_completo {
        return (NivelSolape::LineasSolapadas, Vec::new());
    }
    let mut lineas: Vec<RangoLineas> = Vec::new();
    for x in &a.rangos {
        for y in &b.rangos {
            if x.cerca(*y) {
                lineas.push(*x);
                break;
            }
        }
    }
    if lineas.is_empty() {
        (NivelSolape::MismoArchivo, Vec::new())
    } else {
        (NivelSolape::LineasSolapadas, lineas)
    }
}

/// Primera carpeta de una ruta relativa.
fn area_de(ruta: &str) -> Option<String> {
    ruta.split('/')
        .next()
        .filter(|p| !p.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rango(inicio: u32, fin: u32) -> RangoLineas {
        RangoLineas { inicio, fin }
    }

    /// Dos agentes que tocan el mismo fichero se ven.
    #[test]
    fn dos_agentes_que_tocan_el_mismo_fichero_se_ven() {
        let mias = vec![Reclamacion::con_rangos(
            "src/main.rs",
            TipoCambio::Modificado,
            vec![rango(10, 20)],
        )];
        let suyas = vec![Reclamacion::con_rangos(
            "src/main.rs",
            TipoCambio::Modificado,
            vec![rango(80, 90)],
        )];
        let s = solapes("a1", "b2", &mias, &suyas);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].nivel, NivelSolape::MismoArchivo);
        assert_eq!(s[0].ruta.as_deref(), Some("src/main.rs"));
    }

    /// Si las lineas se pisan (o casi), el solape es de lineas: ahi se pierde
    /// el trabajo de verdad.
    #[test]
    fn las_lineas_cercanas_cuentan_como_solape() {
        let mias = vec![Reclamacion::con_rangos(
            "src/main.rs",
            TipoCambio::Modificado,
            vec![rango(10, 20)],
        )];
        let suyas = vec![Reclamacion::con_rangos(
            "src/main.rs",
            TipoCambio::Modificado,
            vec![rango(22, 30)],
        )];
        let s = solapes("a1", "b2", &mias, &suyas);
        assert_eq!(s[0].nivel, NivelSolape::LineasSolapadas);
        assert_eq!(s[0].lineas.len(), 1);
    }

    /// Dos ficheros distintos de la misma carpeta: solape menor.
    #[test]
    fn la_misma_area_es_un_solape_menor() {
        let mias = vec![Reclamacion::con_rangos(
            "src/a.rs",
            TipoCambio::Modificado,
            vec![rango(1, 5)],
        )];
        let suyas = vec![Reclamacion::con_rangos(
            "src/b.rs",
            TipoCambio::Modificado,
            vec![rango(1, 5)],
        )];
        let s = solapes("a1", "b2", &mias, &suyas);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].nivel, NivelSolape::MismaArea);
        assert_eq!(s[0].area.as_deref(), Some("src"));
    }

    /// Ficheros sin relacion: no hay choque.
    #[test]
    fn ficheros_distintos_no_se_solapan() {
        let mias = vec![Reclamacion::con_rangos(
            "src/a.rs",
            TipoCambio::Modificado,
            vec![rango(1, 5)],
        )];
        let suyas = vec![Reclamacion::con_rangos(
            "docs/b.md",
            TipoCambio::Modificado,
            vec![rango(1, 5)],
        )];
        assert!(solapes("a1", "b2", &mias, &suyas).is_empty());
    }

    /// Un fichero entero cuenta como solape de lineas: no se puede afinar.
    #[test]
    fn el_archivo_completo_cuenta_para_todo_el_fichero() {
        let mias = vec![Reclamacion::completa("src/nuevo.rs", TipoCambio::Anadido)];
        let suyas = vec![Reclamacion::con_rangos(
            "src/nuevo.rs",
            TipoCambio::Modificado,
            vec![rango(500, 520)],
        )];
        let s = solapes("a1", "b2", &mias, &suyas);
        assert_eq!(s[0].nivel, NivelSolape::LineasSolapadas);
    }

    /// El peor choque va primero: el agente necesita saber cual pierde.
    #[test]
    fn el_peor_solape_va_primero() {
        let mias = vec![
            Reclamacion::con_rangos("docs/a.md", TipoCambio::Modificado, vec![rango(1, 2)]),
            Reclamacion::con_rangos("src/b.rs", TipoCambio::Modificado, vec![rango(1, 2)]),
        ];
        let suyas = vec![
            Reclamacion::con_rangos("docs/a.md", TipoCambio::Modificado, vec![rango(50, 60)]),
            Reclamacion::con_rangos("src/b.rs", TipoCambio::Modificado, vec![rango(1, 2)]),
        ];
        let s = solapes("a1", "b2", &mias, &suyas);
        assert_eq!(s[0].nivel, NivelSolape::LineasSolapadas);
        assert_eq!(s[0].ruta.as_deref(), Some("src/b.rs"));
    }
}
