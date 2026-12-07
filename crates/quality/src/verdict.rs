// ! The verdict of the quality check.
//!
// ! ONE verdict, ONE exit code: the binary says what failed, what is a
// ! warning and what blocks, and it exits 0 only when everything that
// ! blocks today passed.

// / The state of a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estado {
    /// It passed.
    Pasa,
    // / It failed but it does not block (the format and the clippy).
    Avisa,
    // / It failed and it blocks.
    Falla,
}

impl Estado {
    // / The label of the state.
    pub fn etiqueta(self) -> &'static str {
        match self {
            Estado::Pasa => "OK",
            Estado::Avisa => "WARNING",
            Estado::Falla => "FAILED",
        }
    }
}

// / The result of one step.
#[derive(Debug, Clone)]
pub struct Resultado {
    pub id: String,
    pub titulo: String,
    pub estado: Estado,
    // / The exit code of the command (0 when there was none).
    pub codigo: i32,
    // / A line that says what happened.
    pub detalle: String,
}

// / The verdict: every step and the red test binaries.
#[derive(Debug, Clone, Default)]
pub struct Veredicto {
    pub pasos: Vec<Resultado>,
    // / The red test binaries that are on the list of the known networks.
    pub conocidos: Vec<String>,
    // / The red test binaries that are NOT on the list: they block.
    pub inesperados: Vec<String>,
    // / The suite failed and no binary could be identified (a compilation
    // / error, most of the time).
    pub sin_binario: bool,
}

impl Veredicto {
    // / Does the verdict block?  Only a step that blocks and failed.
    pub fn bloquea(&self) -> bool {
        self.pasos.iter().any(|p| p.estado == Estado::Falla)
    }

    // / The exit code of the binary.
    pub fn codigo(&self) -> u8 {
        if self.bloquea() {
            1
        } else {
            0
        }
    }

    // / The report of the verdict (printed at the end of the run).
    pub fn informe(&self) -> String {
        let mut out = String::new();
        out.push_str("=== QUALITY VERDICT ===\n");
        for paso in &self.pasos {
            let mut linea = format!(
                "  {:<16} {:<62} {}",
                paso.id,
                paso.titulo,
                paso.estado.etiqueta()
            );
            if paso.estado == Estado::Avisa {
                linea.push_str(" (it does not block)");
            }
            if !paso.detalle.is_empty() {
                linea.push_str(&format!(" · {}", paso.detalle));
            }
            out.push_str(&linea);
            out.push('\n');
        }
        if !self.conocidos.is_empty() || !self.inesperados.is_empty() || self.sin_binario {
            out.push_str(&format!(
                "  the red test binaries: {} (known: {}, unexpected: {})\n",
                self.conocidos.len() + self.inesperados.len(),
                self.conocidos.len(),
                self.inesperados.len()
            ));
        }
        if self.sin_binario {
            out.push_str("  the suite failed and no failing binary could be identified\n");
        }
        if self.bloquea() {
            let n = self
                .pasos
                .iter()
                .filter(|p| p.estado == Estado::Falla)
                .count();
            out.push_str(&format!("QUALITY: FAIL ({} blocking step(s) failed)\n", n));
        } else {
            out.push_str("QUALITY: PASS (everything that blocks passed)\n");
        }
        out
    }
}

# [cfg(test)]
mod tests {
    use super::*;

    fn paso(id: &str, estado: Estado) -> Resultado {
        Resultado {
            id: id.to_string(),
            titulo: format!("the step {}", id),
            estado,
            codigo: if estado == Estado::Pasa { 0 } else { 1 },
            detalle: String::new(),
        }
    }

    # [test]
    fn un_aviso_no_bloquea() {
        let v = Veredicto {
            pasos: vec![paso("fmt", Estado::Avisa)],
            ..Default::default()
        };
        assert!(!v.bloquea());
        assert_eq!(v.codigo(), 0);
    }

    # [test]
    fn un_paso_que_bloquea_y_falla_hace_rojo_el_binario() {
        let v = Veredicto {
            pasos: vec![paso("fmt", Estado::Avisa), paso("suite", Estado::Falla)],
            ..Default::default()
        };
        assert!(v.bloquea());
        assert_eq!(v.codigo(), 1);
        assert!(v.informe().contains("QUALITY: FAIL"));
    }

    # [test]
    fn todo_en_verde_pasa() {
        let v = Veredicto {
            pasos: vec![paso("fmt", Estado::Pasa), paso("suite", Estado::Pasa)],
            ..Default::default()
        };
        assert!(!v.bloquea());
        assert_eq!(v.codigo(), 0);
        assert!(v.informe().contains("QUALITY: PASS"));
    }

    # [test]
    fn el_informe_dice_cuantos_rojos_hay_y_cuantos_son_conocidos() {
        let v = Veredicto {
            pasos: vec![paso("suite", Estado::Pasa)],
            conocidos: vec!["audit_scout_ui".to_string()],
            inesperados: vec!["otro".to_string()],
            sin_binario: false,
        };
        let informe = v.informe();
        assert!(informe.contains("the red test binaries: 2 (known: 1, unexpected: 1)"));
    }
}
