// ! File overlap between agents: whoever touches the same file as another will
// ! warns **before** the diffs are mixed.
//!
// ! REAL PROBLEM: with several agents in parallel, the collision of files is
// ! the number one cause of lost work. Git cannot merge changes that
// ! touch adjacent lines, and when two agents have rewritten the same
// ! file, the result is not "a conflict": there are two versions
// ! incompatible and one must be discarded by hand.
//!
//! LA IDEA QUE SE TRASPLANTA (de `feoren/hangar`, `src-tauri/src/claims.rs`):
//!
// ! 1. Each agent **claims** what they have touched: file, exchange rate and the
// !    **lines** (ranges on the base), not just the entire file.
// ! 2. Two claims are compared and a **level of overlap** comes out, sorted
// !    from least to most serious: none, same area, same file, lines
//!    solapadas.
// ! 3. Two **close** ranges count as overlapping: git can't either
// !    merge changes in adjacent lines, and some context lines of
// !    but they are always in the middle.
// ! 4. A change that affects the **entire file** (new, deleted, binary,
// !    without base) counts as overlapping lines: it cannot be refined.
//!
// ! WHAT IS TRANSPLANT AND WHAT IS NOT
//!
//! - Se trasplantan los **tipos** (`ChangeKind`, `LineRange`, `Claim`,
//!   `OverlapLevel`, `Overlap`, `ScanResult`) y la comparacion.
//! - NO se trasplanta el escaner de `git status` ni el servicio de claims:
// !   in the daemon the origin of the complaints is produced by the
//!   delegacion (`delegate.rs`) y el tablero (`board.rs`).
//! - Sin dependencias externas: solo `std`.
//!
//! PUERTO: feoren/hangar `src-tauri/src/claims.rs` (`ChangeKind`,
//! `LineRange`, `LineRange::near`, `Claim`, `OverlapLevel`, `Overlap`)
// ! — MIT — 2026-12-04.

// / Maximum fragments per file in a claim.
pub const MAX_FRAGMENTOS_POR_FICHERO: usize = 64;

// / Context lines that make two ranges considered close.
pub const RELLENO_LINEAS: u32 = 3;

// / What happened to a file with respect to the basis of the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoCambio {
    // / New file.
    Anadido,
    // / Modified file.
    Modificado,
    // / File deleted.
    Borrado,
    // / Unversioned file.
    SinVersionar,
    // / File in conflict.
    EnConflicto,
}

/// Rango de lineas `inicio..=fin` (base 1) sobre la base de la sesion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct RangoLineas {
    // / First line (base 1).
    pub inicio: u32,
    // / Last line (base 1).
    pub fin: u32,
}

impl RangoLineas {
    /// Si dos rangos estan a menos de [`RELLENO_LINEAS`] lineas.
    pub fn cerca(self, otro: RangoLineas) -> bool {
        self.inicio <= otro.fin.saturating_add(RELLENO_LINEAS)
            && otro.inicio <= self.fin.saturating_add(RELLENO_LINEAS)
    }

    // / If two ranks really step on each other.
    pub fn se_pisan(self, otro: RangoLineas) -> bool {
        self.inicio <= otro.fin && otro.inicio <= self.fin
    }
}

// / What an agent has touched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reclamacion {
    // / Path relative to the root of the worktree.
    pub ruta: String,
    // / Exchange rate.
    pub tipo: TipoCambio,
    // / The entire file counts (new, deleted, binary, no base).
    pub fichero_completo: bool,
    // / Ranks played on the base; empty if the entire file counts.
    pub rangos: Vec<RangoLineas>,
    /// Primera carpeta de la ruta (`None` si esta en la raiz).
    pub area: Option<String>,
}

impl Reclamacion {
    // / Claim of an entire file.
    pub fn completa(ruta: &str, tipo: TipoCambio) -> Self {
        Self {
            ruta: ruta.to_string(),
            tipo,
            fichero_completo: true,
            rangos: Vec::new(),
            area: area_de(ruta),
        }
    }

    // / Claim with specific ranges.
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

// / How much the work of two agents clashes. From least to most serious.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum NivelSolape {
    // / They don't touch each other.
    #[default]
    Ninguno,
    // / Touched files from the same folder.
    MismaArea,
    // / Played the same file, on different lines.
    MismoArchivo,
    // / Touched the same file, on the same lines.
    LineasSolapadas,
}

// / A crash, seen from a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Solape {
    // / Session from which the crash is seen.
    pub sesion: String,
    // / The other session.
    pub otra_sesion: String,
    // / Gravity.
    pub nivel: NivelSolape,
    /// Fichero, para `MismoArchivo` y `LineasSolapadas`.
    pub ruta: Option<String>,
    /// Area, para `MismaArea`.
    pub area: Option<String>,
    // / Lines where both collide.
    pub lineas: Vec<RangoLineas>,
}

// / Result of a sweep of a worktree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Barrido {
    // / Base (HEAD) of the worktree.
    pub base: Option<String>,
    // / What the session touched on.
    pub reclamaciones: Vec<Reclamacion>,
    // / The scan fell short: work may be missing.
    pub truncado: bool,
}

// / Clashes between the work of two sessions.
///
// / Returns an overlap for each pair of conflicting files, and the worst
// / first: the agent needs to know **which** of the two changes he is going to lose.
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

// / Compares two claims from the same file.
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

// / First folder of a relative path.
fn area_de(ruta: &str) -> Option<String> {
    ruta.split('/')
        .next()
        .filter(|p| !p.is_empty())
        .map(str::to_string)
}

# [cfg(test)]
mod tests {
    use super::*;

    fn rango(inicio: u32, fin: u32) -> RangoLineas {
        RangoLineas { inicio, fin }
    }

    // / Two agents that touch the same file see each other.
    # [test]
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

    // / If the lines are crossed (or almost), the overlap is of lines: there it is lost
    // / the real work.
    # [test]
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

    // / Two different files from the same folder: minor overlap.
    # [test]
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

    // / Unrelated files: no clash.
    # [test]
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

    // / An entire file counts as line overlap: it cannot be refined.
    # [test]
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

    // / The worst crash goes first: the agent needs to know which one loses.
    # [test]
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
