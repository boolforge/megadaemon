//! Veredicto de permisos: la decision del gate es un **valor**, y un hook que
//! reescribe una orden solo puede reescribir si ese valor **no cambia**.
//!
//! PROBLEMA REAL: un hook que "optimiza" la orden que el agente va a ejecutar
//! puede **degradar** la decision que el propio agente tenia. Si el agente
//! deniega `git push` pero la regla de denegar no encaja con la orden
//! reescrita (`distill run -- 'git push'`), el hook convierte un **no** en un
//! "pregunta" o, en modo automatico, en un **si**. La orden sale con menos
//! permisos de los que tenia, y nadie se entero: el gate no fallo, el gate
//! **no llego a verse**.
//!
//! LA IDEA QUE SE TRASPLANTA (de `sahme209/distill`, `src/permissions.rs`):
//!
//! 1. El veredicto (`Denegar` / `Preguntar` / `Permitir` / `PorDefecto`) se
//!    calcula sobre la orden ORIGINAL y sobre la REESCRITA.
//! 2. Si los dos veredictos son iguales, reescribir es seguro.
//! 3. Si cambian, **no** se reescribe: el hook nunca degrada una decision.
//! 4. El hook **nunca aprueba** por su cuenta: como mucho propaga un
//!    "permitido" que el usuario ya habia dado, y solo cuando el veredicto
//!    pasa de `Permitir` a `PorDefecto` (nunca de `Preguntar` a `Permitir`).
//!
//! QUE SE TRASPLANTA Y QUE NO
//!
//! - Se trasplanta el **nucleo de decision**: veredicto, reglas, glob,
//!   `mismo_veredicto` y `decidir`.
//! - NO se trasplanta la carga de las reglas por agente (Claude, Codex,
//!   Cursor, Gemini, Droid): eso vive en el `tool_policy.rs` del daemon, que
//!   ya tiene su propio almacen de politicas.
//! - Sin dependencias externas: solo `std`.
//!
//! PUERTO: sahme209/distill `src/permissions.rs` (`Verdict`,
//! `Rules::verdict`, `same_verdict`, `decide`, `glob`) — MIT — 2026-12-04.

/// Decision del gate sobre una orden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Veredicto {
    /// Ninguna regla encaja: decide el agente por su cuenta (suele ser "preguntar").
    PorDefecto,
    /// Una regla lo permite explicitamente.
    Permitir,
    /// Una regla pide confirmacion.
    Preguntar,
    /// Una regla lo prohibe.
    Denegar,
}

/// Que puede hacer un hook con una reescritura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// No reescribir: el veredicto cambiaria.
    Omitir,
    /// Reescribir: el agente decide igual que sin el hook.
    Reescribir,
    /// Reescribir y propagar el "permitido" del propio usuario.
    ReescribirPermitido,
}

/// Reglas de permiso del agente, en el orden de decision que usan los agentes:
/// primero lo que se prohibe, despues lo que se pregunta, y solo al final lo
/// que se permite.
#[derive(Debug, Clone, Default)]
pub struct Reglas {
    denegar: Vec<String>,
    preguntar: Vec<String>,
    permitir: Vec<String>,
}

impl Reglas {
    /// Reglas vacias: todo cae en `PorDefecto`.
    pub fn nueva() -> Self {
        Self::default()
    }

    /// Anade un patron que se **prohibe** (p. ej. `git push:*`).
    pub fn denegar(mut self, patron: &str) -> Self {
        self.denegar.push(patron.to_string());
        self
    }

    /// Anade un patron que **pregunta** (p. ej. `npm publish:*`).
    pub fn preguntar(mut self, patron: &str) -> Self {
        self.preguntar.push(patron.to_string());
        self
    }

    /// Anade un patron que **permite** (p. ej. `git status`).
    pub fn permitir(mut self, patron: &str) -> Self {
        self.permitir.push(patron.to_string());
        self
    }

    /// Veredicto de una orden.
    ///
    /// Los agentes evaluan cada parte de una orden compuesta por separado: si
    /// alguna parte esta denegada o se pregunta, manda eso; "permitido" solo
    /// cuando **todas** las partes lo estan.
    pub fn veredicto(&self, orden: &str) -> Veredicto {
        let partes: Vec<String> = orden
            .split("&&")
            .map(normaliza)
            .filter(|p| !p.is_empty())
            .collect();
        let alguna = |patrones: &[String]| {
            partes
                .iter()
                .any(|p| patrones.iter().any(|m| coincide_glob(m, p)))
        };
        if alguna(&self.denegar) {
            Veredicto::Denegar
        } else if alguna(&self.preguntar) {
            Veredicto::Preguntar
        } else if !partes.is_empty()
            && partes
                .iter()
                .all(|p| self.permitir.iter().any(|m| coincide_glob(m, p)))
        {
            Veredicto::Permitir
        } else {
            Veredicto::PorDefecto
        }
    }
}

/// True cuando reescribir `original` deja la decision del agente intacta.
///
/// Si las reglas no se pueden leer, la respuesta es **false**: el hook no
/// reescribe nunca cuando no sabe (cierre por defecto).
pub fn mismo_veredicto(reglas: &Reglas, original: &str, reescrito: &str) -> bool {
    reglas.veredicto(original) == reglas.veredicto(reescrito)
}

/// Que puede hacer un hook con la reescritura `original` -> `reescrito`.
///
/// `relevar_permiso` permite propagar un "permitido" del usuario, y solo en
/// el caso concreto de pasar de `Permitir` a `PorDefecto`: si el original
/// era `Preguntar` o `Denegar`, propagar seria aprobar por su cuenta.
pub fn decidir(
    reglas: &Reglas,
    original: &str,
    reescrito: &str,
    relevar_permiso: bool,
) -> Decision {
    let (antes, despues) = (reglas.veredicto(original), reglas.veredicto(reescrito));
    if antes == despues {
        Decision::Reescribir
    } else if relevar_permiso && antes == Veredicto::Permitir && despues == Veredicto::PorDefecto {
        Decision::ReescribirPermitido
    } else {
        Decision::Omitir
    }
}

/// Coincidencia de un patron de tipo glob contra una orden.
///
/// Sintaxis al estilo de los agentes: `git push:*` es "git push" seguido de
/// cualquier cosa, un `*` suelto es cualquier cosa, y sin comodin el patron
/// tiene que ser la orden exacta o su prefijo seguido de espacio.
pub fn coincide_glob(patron: &str, orden: &str) -> bool {
    let p = normaliza(&patron.replace(":*", " *"));
    if p.is_empty() || p.chars().all(|c| c == '*' || c == ' ') {
        return true;
    }
    if !p.contains('*') {
        return orden == p || orden.starts_with(&format!("{p} "));
    }
    if let Some(prefijo) = p.strip_suffix(" *") {
        if !prefijo.contains('*') {
            return orden == prefijo || orden.starts_with(&format!("{prefijo} "));
        }
    }
    coincide_patron(&p, orden)
}

/// Glob anclado: `*` casa con cualquier texto, el resto es literal.
fn coincide_patron(p: &str, s: &str) -> bool {
    let partes: Vec<&str> = p.split('*').collect();
    if partes.len() == 1 {
        return s == p;
    }
    if !s.starts_with(partes[0]) {
        return false;
    }
    let mut pos = partes[0].len();
    for segmento in &partes[1..partes.len() - 1] {
        if segmento.is_empty() {
            continue;
        }
        match s[pos..].find(segmento) {
            Some(i) => pos += i + segmento.len(),
            None => return false,
        }
    }
    let ultimo = partes[partes.len() - 1];
    if ultimo.is_empty() {
        return true;
    }
    s.ends_with(ultimo) && s.len() >= pos + ultimo.len()
}

/// Colapsa los espacios y quita las asignaciones `VAR=valor` del principio.
///
/// El agente evalua el comando que va a ejecutar, no el envoltorio: un
/// `GIT_TRACE=1 git push` es un `git push` con una variable de entorno.
fn normaliza(orden: &str) -> String {
    let palabras: Vec<&str> = orden.split_whitespace().collect();
    let inicio = palabras
        .iter()
        .position(|w| !es_asignacion(w))
        .unwrap_or(palabras.len());
    palabras[inicio..].join(" ")
}

/// `VAR=valor` con nombre de variable valido.
fn es_asignacion(palabra: &str) -> bool {
    match palabra.split_once('=') {
        Some((nombre, _)) => {
            !nombre.is_empty()
                && nombre
                    .chars()
                    .all(|c| c == '_' || c.is_ascii_alphanumeric())
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reglas() -> Reglas {
        Reglas::nueva().denegar("git push:*")
    }

    /// El caso que motivo el modulo: la regla de denegar NO encaja con la
    /// orden reescrita, asi que reescribir la convertiria en "pregunta".
    #[test]
    fn la_reescritura_que_cambia_el_veredicto_no_se_hace() {
        let r = reglas();
        let original = "git push origin main";
        let reescrito = "distill run -- 'git push origin main'";
        assert_eq!(r.veredicto(original), Veredicto::Denegar);
        assert_eq!(r.veredicto(reescrito), Veredicto::PorDefecto);
        assert!(
            !mismo_veredicto(&r, original, reescrito),
            "reescribir aqui DEGRADA el no del gate"
        );
        assert_eq!(
            decidir(&r, original, reescrito, false),
            Decision::Omitir,
            "el hook no puede reescribir cuando el veredicto cambia"
        );
    }

    /// Una reescritura que no cambia el veredicto se puede hacer.
    #[test]
    fn la_reescritura_que_no_cambia_el_veredicto_si_se_hace() {
        let r = reglas();
        assert_eq!(
            decidir(&r, "cargo test", "cargo test --offline", false),
            Decision::Reescribir
        );
        assert!(mismo_veredicto(&r, "cargo test", "cargo test --offline"));
    }

    /// Una regla de "permitir" que deja de encajar convertiria un si en una
    /// pregunta: tambien se omite.
    #[test]
    fn la_regla_que_dejaria_de_encajar_tambien_omite() {
        let r = Reglas::nueva().permitir("git push:*");
        assert_eq!(r.veredicto("git push origin main"), Veredicto::Permitir);
        assert_eq!(
            decidir(
                &r,
                "git push origin main",
                "distill run -- 'git push origin main'",
                false
            ),
            Decision::Omitir,
            "reescribir añadiria una pregunta que el usuario no pidió"
        );
    }

    /// Propagar el permiso del usuario solo vale de Permitir a PorDefecto.
    #[test]
    fn relevar_el_permiso_solo_cuando_el_original_permite() {
        let r = Reglas::nueva().permitir("git push:*");
        assert_eq!(
            decidir(
                &r,
                "git push origin main",
                "distill run -- 'git push origin main'",
                true
            ),
            Decision::ReescribirPermitido
        );
        let r = Reglas::nueva()
            .preguntar("git push --force:*")
            .permitir("git push:*");
        assert_eq!(
            decidir(
                &r,
                "git push --force",
                "distill run -- 'git push --force'",
                true
            ),
            Decision::Omitir,
            "preguntar jamas se releva como permitido"
        );
    }

    /// El prefijo de entorno no cambia el veredicto.
    #[test]
    fn el_prefijo_de_entorno_no_cambia_el_veredicto() {
        let r = reglas();
        assert_eq!(r.veredicto("GIT_TRACE=1 git push"), Veredicto::Denegar);
        assert_eq!(r.veredicto("FOO=1 BAR=2 git push"), Veredicto::Denegar);
    }

    /// Las ordenes compuestas se evaluan por partes.
    #[test]
    fn las_ordenes_compuestas_se_evaluan_por_partes() {
        let r = reglas();
        assert_eq!(r.veredicto("cd app && git push"), Veredicto::Denegar);
        let r = Reglas::nueva().permitir("cd *").permitir("git status");
        assert_eq!(r.veredicto("cd app && git status"), Veredicto::Permitir);
        assert_eq!(r.veredicto("cd app && git log"), Veredicto::PorDefecto);
    }

    /// "preguntar" manda sobre "permitir".
    #[test]
    fn preguntar_manda_sobre_permitir() {
        let r = Reglas::nueva().permitir("*").preguntar("git push:*");
        assert_eq!(r.veredicto("git push origin main"), Veredicto::Preguntar);
        assert_eq!(r.veredicto("git status"), Veredicto::Permitir);
    }

    /// Formas de glob.
    #[test]
    fn las_formas_de_glob() {
        assert!(coincide_glob("git push:*", "git push origin main"));
        assert!(coincide_glob("git push:*", "git push"));
        assert!(!coincide_glob("git push:*", "git pushx"));
        assert!(coincide_glob("npm run *", "npm run build"));
        assert!(coincide_glob("git -C * diff *", "git -C /x diff --stat"));
        assert!(coincide_glob("*", "cualquier cosa"));
        assert!(coincide_glob("ls", "ls -la"));
        assert!(!coincide_glob("ls", "lsof"));
    }
}
