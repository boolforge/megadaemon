//! Permissions verdict: the gate decision is a **value**, and a hook that
//! rewrite a command can only rewrite if that value **does not change**.
//!
//! REAL PROBLEM: a hook that "optimizes" the order that the agent is going to execute
//! It can **degrade** the decision that the agent himself had. If the agent
//! deniega `git push` pero la regla de denegar no encaja con la orden
//! reescrita (`distill run -- 'git push'`), el hook convierte un **no** en un
//! "question" or, in automatic mode, in a **yes**. The order comes out with less
//! permissions that it had, and no one found out: the gate did not fail, the gate
//! **no llego a verse**.
//!
//! LA IDEA QUE SE TRASPLANTA (de `sahme209/distill`, `src/permissions.rs`):
//!
//! 1. El veredicto (`Denegar` / `Preguntar` / `Permitir` / `PorDefecto`) se
//! calculates on the ORIGINAL order and on the REWRITTEN.
//! 2. If the two verdicts are the same, rewriting is safe.
//! 3. If they change, it is **not** rewritten: the hook never downgrades a decision.
//! 4. The hook **never passes** on its own: at most it propagates a
//! "allowed" that the user had already given, and only when the verdict
//!    pasa de `Permitir` a `PorDefecto` (nunca de `Preguntar` a `Permitir`).
//!
//! QUE SE TRASPLANTA Y QUE NO
//!
//! - Se trasplanta el **nucleo de decision**: veredicto, reglas, glob,
//!   `mismo_veredicto` y `decidir`.
//! - The rules load is NOT transplanted per agent (Claude, Codex,
//!   Cursor, Gemini, Droid): eso vive en el `tool_policy.rs` del daemon, que
//! It already has its own policy store.
//! - Sin dependencias externas: solo `std`.
//!
//! PUERTO: sahme209/distill `src/permissions.rs` (`Verdict`,
//! `Rules::verdict`, `same_verdict`, `decide`, `glob`) — MIT — 2026-12-04.

/// Gate decision on an order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Veredicto {
    /// No rule fits: the agent decides on his own (usually "ask").
    PorDefecto,
    /// Una regla lo permite explicitamente.
    Permitir,
    /// A rule asks for confirmation.
    Preguntar,
    /// Una regla lo prohibe.
    Denegar,
}

/// What a hook can do with a rewrite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// No reescribir: el veredicto cambiaria.
    Omitir,
    /// Rewrite: the agent decides the same as without the hook.
    Reescribir,
    /// Rewrite and propagate the user's own "allowed".
    ReescribirPermitido,
}

/// Agent permission rules, in the decision order used by agents:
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
    /// Agents evaluate each part of a compound order separately: whether
    /// alguna parte esta denegada o se pregunta, manda eso; "permitido" solo
    /// when **all** parties are.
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
/// If the rules cannot be read, the response is **false**: the hook does not
/// never rewrites when it doesn't know (default shutdown).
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

/// Matching a glob pattern against an order.
///
/// Sintaxis al estilo de los agentes: `git push:*` es "git push" seguido de
/// cualquier cosa, un `*` suelto es cualquier cosa, y sin comodin el patron
/// It has to be the exact command or its prefix followed by a space.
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
/// The agent evaluates the command to be executed, not the wrapper: a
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

    /// The case that motivated the module: the deny rule does NOT fit the
    /// rewritten order, so rewriting it would make it "question".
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

    /// A rewrite that does not change the verdict can be done.
    #[test]
    fn la_reescritura_que_no_cambia_el_veredicto_si_se_hace() {
        let r = reglas();
        assert_eq!(
            decidir(&r, "cargo test", "cargo test --offline", false),
            Decision::Reescribir
        );
        assert!(mismo_veredicto(&r, "cargo test", "cargo test --offline"));
    }

    /// An "allow" rule that fails to fit would turn a yes into a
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

    /// Propagating the user's permission only goes from Allow to Default.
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

    /// Composite orders are evaluated in parts.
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
    fn ask_commands_over_allow() {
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
