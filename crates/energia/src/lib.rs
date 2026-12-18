// ! The energy policy of MegaDaemon: the class that says how much the
// ! phone may spend right now.
//!
//! WHY IT IS A CRATE OF ITS OWN
//! -----------------------------
// ! MEASURED (2026-12-07): the policy lived in TWO copies with no test that
// ! covered both: the shell of the Magisk service
//! (`deploy/99-megadaemon.sh`, the `energy_classify` function) and
//! the daemon (`rust-core/src/mobile/supervisor.rs`, the
//! `energy_classify` function).  The bank of the shell
//! (`tools/test-energia.sh`, now the native `md-test-energia`) proved ONLY
//! the shell copy: the daemon
//! could drift and nobody would ever know.
//!
//! This crate is the CANONICAL policy and the bank proves that the three
//! copies agree (this one, the shell and the daemon).  If a copy drifts, the
//! bank goes red: that is the hole this crate closes.
//!
//! WHY THE POLICY EXISTS (MEASURED 2026-11-27, SM-G998B, Android 14)
//! ---------------------------------------------------------------
// ! The brightness of the phone went 247 -> 60 -> 247 every ~75 s.  It was
// ! NOT the sensor of the ambient light: it was the power class of the
// ! service, which went in and out of "thermal" depending on the value that
// ! touched the threshold.  The daemon put the cap at 60, saved 247 and a
// ! minute later restored it.
//!
// ! So ESCALATION is immediate (a critical battery or a critical temperature)
// ! and RELAXATION needs a margin (the hysteresis): 45 C -> 44 C does NOT go
// ! back to "normal" (that was the flicker); it only goes back when the
//! value is CLEARLY good.
//!
//! WHAT IT IS NOT
//! --------------
// ! This crate does NOT read the system: the classification is a PURE
// ! function, so it can be tested with the values that were MEASURED (and
//! the daemon can keep its own reader of sysfs).

/// The class of energy: how much the phone may spend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaseEnergia {
    /// Nothing is restricted.
    Normal,
    /// The background work is restricted (the RAM is low or the battery is).
    Conserve,
    /// The temperature is high: the brightness is capped.
    Thermal,
    /// The battery or the temperature is critical: everything is capped.
    Seal,
}

impl ClaseEnergia {
    /// The name of the class (the one of the JSON, of the logs and of the
    /// state file).
    pub fn codigo(&self) -> &'static str {
        match self {
            ClaseEnergia::Normal => "normal",
            ClaseEnergia::Conserve => "conserve",
            ClaseEnergia::Thermal => "thermal",
            ClaseEnergia::Seal => "seal",
        }
    }

    /// The class of a name (the one of the state file of the previous turn).
    pub fn de_codigo(texto: &str) -> Option<ClaseEnergia> {
        match texto.trim() {
            "normal" => Some(ClaseEnergia::Normal),
            "conserve" => Some(ClaseEnergia::Conserve),
            "thermal" => Some(ClaseEnergia::Thermal),
            "seal" => Some(ClaseEnergia::Seal),
            _ => None,
        }
    }

    /// Whether the class restricts something (the hysteresis applies to it).
    pub fn es_restrictiva(&self) -> bool {
        !matches!(self, ClaseEnergia::Normal)
    }
}

/// The thresholds of the policy.
///
/// The values are the MEASURED ones (45/55/80 C, 512 MB of RAM, 20 % of
/// battery) and they are the ones of the two other copies: the bank proves
/// that the three agree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Umbrales {
    /// Below this percentage of battery the class is "seal".
    pub seal_below_pct: i64,
    /// From this temperature (C) the class is "thermal".
    pub thermal_warn_c: i64,
    /// From this temperature (C) the class is "thermal" (the critical one).
    pub thermal_crit_c: i64,
    /// From this temperature (C) the class is "seal".
    pub thermal_hard_c: i64,
    /// Below this amount of free RAM (kB) the class is "conserve".
    pub ram_floor_kb: i64,
    /// The margin of RAM (kB) to relax from a restrictive class.
    pub hyst_ram_kb: i64,
    /// The margin of temperature (C) to relax from a restrictive class.
    pub hyst_c: i64,
    /// The margin of battery (%) to relax from a restrictive class.
    pub hyst_pct: i64,
}

/// The battery below this percentage is "conserve" (when it is not charging).
///
/// It is a constant in the two other copies too (the shell writes `p_low=35`
/// and the daemon writes `35 + u.hyst_pct`), so it is NOT a knob here
/// either: a knob that only exists in one copy is a divergence waiting to
/// happen.
pub const P_LOW_PCT: i64 = 35;

impl Default for Umbrales {
    fn default() -> Self {
        Umbrales {
            seal_below_pct: 20,
            thermal_warn_c: 45,
            thermal_crit_c: 55,
            thermal_hard_c: 80,
            ram_floor_kb: 524_288,
            hyst_ram_kb: 65_536,
            hyst_c: 3,
            hyst_pct: 5,
        }
    }
}

/// The class of the energy, from the measures of the phone.
///
/// `prev` is the PREVIOUS class (that is where the hysteresis comes
/// from).  The function is PURE: it reads nothing, so the bank can use the
/// values that were MEASURED.
///
/// The order of the checks is the order of the two other copies (the
/// temperature, then the RAM, then the battery): the class of a set of
/// measures must be the SAME in the three copies, and the bank proves it.
pub fn classify(
    u: &Umbrales,
    pct: Option<i64>,
    temp_c: Option<i64>,
    ram_kb: Option<i64>,
    cargando: bool,
    prev: Option<ClaseEnergia>,
) -> ClaseEnergia {
    let Some(pct) = pct else {
        return ClaseEnergia::Normal;
    };
    let restrictiva = prev.map(|c| c.es_restrictiva()).unwrap_or(false);
    // --- ENTRY thresholds (no margin): the escalation is IMMEDIATE ------
    if pct < u.seal_below_pct {
        return ClaseEnergia::Seal;
    }
    if let Some(t) = temp_c {
        if t >= u.thermal_hard_c {
            return ClaseEnergia::Seal;
        }
        if t >= u.thermal_crit_c {
            return ClaseEnergia::Thermal;
        }
    }
    // --- RELAXATION thresholds (with a margin when we come from a
    // restrictive class) --------------------------------------------------
    let t_low = if restrictiva {
        u.thermal_warn_c - u.hyst_c
    } else {
        u.thermal_warn_c
    };
    let ram_low = if restrictiva {
        u.ram_floor_kb + u.hyst_ram_kb
    } else {
        u.ram_floor_kb
    };
    let p_low = if restrictiva {
        P_LOW_PCT + u.hyst_pct
    } else {
        P_LOW_PCT
    };
    if let Some(t) = temp_c {
        if t >= t_low {
            return ClaseEnergia::Thermal;
        }
    }
    if let Some(r) = ram_kb {
        if r > 0 && r < ram_low {
            return ClaseEnergia::Conserve;
        }
    }
    if !cargando && pct < p_low {
        return ClaseEnergia::Conserve;
    }
    ClaseEnergia::Normal
}

/// One scenario of the bank: the measures and the class that MUST come out.
#[derive(Clone, Copy, Debug)]
pub struct Escenario {
    /// What the scenario proves (the text of the bank).
    pub nombre: &'static str,
    /// The battery (%).
    pub pct: i64,
    /// The temperature (C).
    pub temp_c: i64,
    /// The free RAM (kB).
    pub ram_kb: i64,
    /// Whether the phone is charging.
    pub cargando: bool,
    /// The previous class (the hysteresis).
    pub prev: &'static str,
    /// The class that MUST come out.
    pub esperado: &'static str,
}

/// The scenarios of the bank.
///
/// They are the ones of the old shell bank (`tools/test-energia.sh`, now the
/// native `md-test-energia`),
/// MEASURED 2026-11-27) and they are the MEASURED case: 45 C -> 44 C must
/// NOT go back to "normal" (that was the flicker of the brightness).
pub const ESCENARIOS: &[Escenario] = &[
    // 1) The escalation is IMMEDIATE (no margin).
    Escenario {
        nombre: "60 C => thermal",
        pct: 90,
        temp_c: 60,
        ram_kb: 1_000_000,
        cargando: false,
        prev: "normal",
        esperado: "thermal",
    },
    Escenario {
        nombre: "85 C => seal",
        pct: 90,
        temp_c: 85,
        ram_kb: 1_000_000,
        cargando: false,
        prev: "normal",
        esperado: "seal",
    },
    Escenario {
        nombre: "15 % of battery => seal",
        pct: 15,
        temp_c: 30,
        ram_kb: 1_000_000,
        cargando: false,
        prev: "normal",
        esperado: "seal",
    },
    // 2) The MEASURED case: 45 C -> 44 C cannot blink.
    Escenario {
        nombre: "45 C => thermal",
        pct: 90,
        temp_c: 45,
        ram_kb: 1_000_000,
        cargando: false,
        prev: "normal",
        esperado: "thermal",
    },
    Escenario {
        nombre: "44 C after thermal => still thermal (the hysteresis)",
        pct: 90,
        temp_c: 44,
        ram_kb: 1_000_000,
        cargando: false,
        prev: "thermal",
        esperado: "thermal",
    },
    Escenario {
        nombre: "41 C (below the margin) => normal: the brightness is restored",
        pct: 90,
        temp_c: 41,
        ram_kb: 1_000_000,
        cargando: false,
        prev: "thermal",
        esperado: "normal",
    },
    // 3) The RAM is the same: a low spike does not uncover the brightness.
    Escenario {
        nombre: "RAM 500 MB => conserve",
        pct: 90,
        temp_c: 30,
        ram_kb: 500_000,
        cargando: false,
        prev: "normal",
        esperado: "conserve",
    },
    Escenario {
        nombre: "RAM 550 MB after conserve => still conserve (the margin needs 576 MB)",
        pct: 90,
        temp_c: 30,
        ram_kb: 550_000,
        cargando: false,
        prev: "conserve",
        esperado: "conserve",
    },
    Escenario {
        nombre: "RAM 700 MB => normal",
        pct: 90,
        temp_c: 30,
        ram_kb: 700_000,
        cargando: false,
        prev: "conserve",
        esperado: "normal",
    },
    // 4) The battery is the same, and charging is not restrictive.
    Escenario {
        nombre: "30 % without charging => conserve",
        pct: 30,
        temp_c: 30,
        ram_kb: 1_000_000,
        cargando: false,
        prev: "normal",
        esperado: "conserve",
    },
    Escenario {
        nombre: "37 % after conserve => still conserve (the margin of 5 %)",
        pct: 37,
        temp_c: 30,
        ram_kb: 1_000_000,
        cargando: false,
        prev: "conserve",
        esperado: "conserve",
    },
    Escenario {
        nombre: "42 % => normal",
        pct: 42,
        temp_c: 30,
        ram_kb: 1_000_000,
        cargando: false,
        prev: "conserve",
        esperado: "normal",
    },
    Escenario {
        nombre: "30 % BUT charging => normal",
        pct: 30,
        temp_c: 30,
        ram_kb: 1_000_000,
        cargando: true,
        prev: "normal",
        esperado: "normal",
    },
    // 5) From "normal" the thresholds are the usual ones (the honesty).
    Escenario {
        nombre: "44 C from normal => normal (it does not cut too much)",
        pct: 90,
        temp_c: 44,
        ram_kb: 1_000_000,
        cargando: false,
        prev: "normal",
        esperado: "normal",
    },
    Escenario {
        nombre: "RAM 600 MB from normal => normal",
        pct: 90,
        temp_c: 30,
        ram_kb: 600_000,
        cargando: false,
        prev: "normal",
        esperado: "normal",
    },
];

/// A scenario that did NOT come out as it must.
#[derive(Clone, Copy, Debug)]
pub struct Fallo {
    /// What the scenario proves.
    pub nombre: &'static str,
    /// The class that came out.
    pub obtenido: &'static str,
}

/// Runs the scenarios and returns the failures (an empty list = all green).
///
/// It NEVER hides a failure: that is the whole point of the bank.
pub fn verificar_escenarios(u: &Umbrales) -> Vec<Fallo> {
    let mut fallos = Vec::new();
    for e in ESCENARIOS {
        let prev = ClaseEnergia::de_codigo(e.prev);
        let clase = classify(
            u,
            Some(e.pct),
            Some(e.temp_c),
            Some(e.ram_kb),
            e.cargando,
            prev,
        );
        if clase.codigo() != e.esperado {
            fallos.push(Fallo {
                nombre: e.nombre,
                obtenido: clase.codigo(),
            });
        }
    }
    fallos
}

/// The number of a copy of the policy written in the SHELL of the Magisk
/// service (`deploy/99-megadaemon.sh`).
///
/// The variables are `ENERGY_SEAL_BELOW=${MEGADAEMON_SEAL_BELOW_PCT:-20}`,
/// so the default is the one AFTER the `:-`.
pub fn umbrales_del_shell(texto: &str) -> Option<Umbrales> {
    Some(Umbrales {
        seal_below_pct: numero_del_shell(texto, "ENERGY_SEAL_BELOW=")?,
        thermal_warn_c: numero_del_shell(texto, "ENERGY_THERMAL_WARN=")?,
        thermal_crit_c: numero_del_shell(texto, "ENERGY_THERMAL_CRIT=")?,
        thermal_hard_c: numero_del_shell(texto, "ENERGY_THERMAL_HARD=")?,
        ram_floor_kb: numero_del_shell(texto, "ENERGY_RAM_FLOOR_KB=")?,
        hyst_ram_kb: numero_del_shell(texto, "ENERGY_HYST_RAM_KB=")?,
        hyst_c: numero_del_shell(texto, "ENERGY_HYST_C=")?,
        hyst_pct: numero_del_shell(texto, "ENERGY_HYST_PCT=")?,
    })
}

/// The number of a copy of the policy written in the DAEMON
/// (`rust-core/src/mobile/supervisor.rs`).
///
/// The defaults of `impl Default for Umbrales` are `name: value,`
/// and the thousands are separated with `_` (`524_288`).
pub fn umbrales_del_daemon(texto: &str) -> Option<Umbrales> {
    Some(Umbrales {
        seal_below_pct: numero_del_campo(texto, "seal_below_pct:")?,
        thermal_warn_c: numero_del_campo(texto, "thermal_warn_c:")?,
        thermal_crit_c: numero_del_campo(texto, "thermal_crit_c:")?,
        thermal_hard_c: numero_del_campo(texto, "thermal_hard_c:")?,
        ram_floor_kb: numero_del_campo(texto, "ram_floor_kb:")?,
        hyst_ram_kb: numero_del_campo(texto, "hyst_ram_kb:")?,
        hyst_c: numero_del_campo(texto, "hyst_c:")?,
        hyst_pct: numero_del_campo(texto, "hyst_pct:")?,
    })
}

/// The default of a variable of the shell copy.
fn numero_del_shell(texto: &str, etiqueta: &str) -> Option<i64> {
    for linea in texto.lines() {
        let Some(pos) = linea.find(etiqueta) else {
            continue;
        };
        let resto = &linea[pos + etiqueta.len()..];
        // The shell form: ${VAR:-45} => the default is after the :-.
        let trozo = match resto.find(":-") {
            Some(i) => &resto[i + 2..],
            None => resto,
        };
        let digitos: String = trozo
            .chars()
            .skip_while(|c| c.is_whitespace())
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if digitos.is_empty() {
            continue;
        }
        return digitos.parse().ok();
    }
    None
}

/// The default of a field of the Rust copy.
fn numero_del_campo(texto: &str, campo: &str) -> Option<i64> {
    for linea in texto.lines() {
        let Some(pos) = linea.find(campo) else {
            continue;
        };
        let resto = &linea[pos + campo.len()..];
        // MEASURED (2026-12-07): the value is what FOLLOWS the colon.  The
        // declaration of the field (\"pub seal_below_pct: i64,\") is not a
        // value: with a scan that skipped ANY non-digit, the \"64\" of
        // \"i64\" was read as the threshold of everything.
        let trozo: String = resto
            .chars()
            .skip_while(|c| c.is_whitespace())
            .take_while(|c| c.is_ascii_digit() || *c == '_')
            .collect();
        let digitos: String = trozo.chars().filter(|c| c.is_ascii_digit()).collect();
        if digitos.is_empty() {
            continue;
        }
        return digitos.parse().ok();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_escalada_es_inmediata() {
        let u = Umbrales::default();
        assert_eq!(
            classify(&u, Some(90), Some(60), Some(1_000_000), false, None),
            ClaseEnergia::Thermal
        );
        assert_eq!(
            classify(&u, Some(90), Some(85), Some(1_000_000), false, None),
            ClaseEnergia::Seal
        );
        assert_eq!(
            classify(&u, Some(15), Some(30), Some(1_000_000), false, None),
            ClaseEnergia::Seal
        );
    }

    #[test]
    fn la_relajacion_necesita_margen() {
        let u = Umbrales::default();
        let previo = Some(ClaseEnergia::Thermal);
        assert_eq!(
            classify(&u, Some(90), Some(44), Some(1_000_000), false, previo),
            ClaseEnergia::Thermal
        );
        assert_eq!(
            classify(&u, Some(90), Some(41), Some(1_000_000), false, previo),
            ClaseEnergia::Normal
        );
    }

    #[test]
    fn sin_bateria_no_hay_clase() {
        let u = Umbrales::default();
        assert_eq!(classify(&u, None, Some(90), Some(10), false, None), ClaseEnergia::Normal);
    }

    #[test]
    fn el_codigo_y_su_vuelta() {
        for c in [
            ClaseEnergia::Normal,
            ClaseEnergia::Conserve,
            ClaseEnergia::Thermal,
            ClaseEnergia::Seal,
        ] {
            assert_eq!(ClaseEnergia::de_codigo(c.codigo()), Some(c));
        }
        assert_eq!(ClaseEnergia::de_codigo("inventado"), None);
        assert!(ClaseEnergia::Thermal.es_restrictiva());
        assert!(!ClaseEnergia::Normal.es_restrictiva());
    }

    #[test]
    fn el_banco_de_los_escenarios_es_verde() {
        assert!(verificar_escenarios(&Umbrales::default()).is_empty());
    }

    #[test]
    fn un_umbral_roto_hace_fallar_el_banco() {
        let mut u = Umbrales::default();
        u.thermal_warn_c = 30;
        let fallos = verificar_escenarios(&u);
        assert!(!fallos.is_empty(), "a broken threshold must be reported");
    }

    #[test]
    fn los_umbrales_del_shell_se_leen() {
        let texto = "ENERGY_SEAL_BELOW=${MEGADAEMON_SEAL_BELOW_PCT:-20}\n\
                     ENERGY_THERMAL_WARN=${MEGADAEMON_THERMAL_WARN_C:-45}\n\
                     ENERGY_THERMAL_CRIT=${MEGADAEMON_THERMAL_CRIT_C:-55}\n\
                     ENERGY_THERMAL_HARD=${MEGADAEMON_THERMAL_HARD_C:-80}\n\
                     ENERGY_RAM_FLOOR_KB=${MEGADAEMON_RAM_FLOOR_KB:-524288}\n\
                     ENERGY_HYST_RAM_KB=${MEGADAEMON_ENERGY_HYST_RAM_KB:-65536}\n\
                     ENERGY_HYST_C=${MEGADAEMON_ENERGY_HYST_C:-3}\n\
                     ENERGY_HYST_PCT=${MEGADAEMON_ENERGY_HYST_PCT:-5}\n";
        let u = umbrales_del_shell(texto).expect("the thresholds of the shell");
        assert_eq!(u.seal_below_pct, 20);
        assert_eq!(u.ram_floor_kb, 524288);
        assert_eq!(u, Umbrales::default());
    }

    #[test]
    fn los_umbrales_del_daemon_se_leen() {
        let texto = "            seal_below_pct: 20,\n            thermal_warn_c: 45,\n\
                     thermal_crit_c: 55,\n            thermal_hard_c: 80,\n\
                     ram_floor_kb: 524_288,\n            hyst_ram_kb: 65_536,\n\
                     hyst_c: 3,\n            hyst_pct: 5,\n";
        let u = umbrales_del_daemon(texto).expect("the thresholds of the daemon");
        assert_eq!(u.seal_below_pct, 20);
        assert_eq!(u.ram_floor_kb, 524288);
        assert_eq!(u, Umbrales::default());
    }

    #[test]
    fn una_copia_incompleta_no_se_inventa() {
        // A copy that does not have ALL the thresholds cannot be compared:
        // the check must say so instead of comparing a half a policy.
        let texto = "ENERGY_SEAL_BELOW=${MEGADAEMON_SEAL_BELOW_PCT:-20}\n";
        assert!(umbrales_del_shell(texto).is_none());
    }
}
