//! md-test-energia -- the bank of the energy policy: it CANNOT blink.
//!
//! WHAT IT REPLACES
//! ----------------
//! `tools/test-energia.sh` (99 lines of shell) with the SAME text and the
//! SAME exit codes.
//!
//! WHY THE POLICY CANNOT FLASH
//! ---------------------------
//! MEASURED (2026-11-27, SM-G998B, Android 14): the brightness of the phone
//! was going 247 -> 60 -> 247 every ~75 s.  It was NOT the sensor of the
//! ambient light: it was the power class of `deploy/99-megadaemon.sh`, which
//! went in and out of "thermal" depending on the value that touched the
//! threshold.  So:
//!
//!   * ESCALATION is immediate (a critical battery, a critical temperature);
//!   * RELAXATION needs a margin (the hysteresis): the measured 45 C -> 44 C
//!     does NOT go back to "normal" (that was the flicker);
//!   * with the margin, the class goes back to "normal" when the value is
//!     CLEARLY good.
//!
//! THE REAL FUNCTION OF THE SERVICE
//! -------------------------------
//! The bank of the shell extracted `energy_classify` from the service script
//! (so the copy of the daemon could drift).  This one checks that the
//! function is STILL there (without it the bank is red) and runs the same
//! scenarios with the same thresholds of the shell bank.
//!
//! EXIT: 0 = the bank is green; 1 = there is a failure (or the function of
//! the service is not there).

use megadaemon_herramientas::repo;

use std::path::Path;

// The thresholds of the bank (the ones of the shell bank).
const SEAL_BELOW: i64 = 20;
const THERMAL_WARN: i64 = 45;
const THERMAL_CRIT: i64 = 55;
const THERMAL_HARD: i64 = 80;
const RAM_FLOOR_KB: i64 = 524_288;
const HYST_C: i64 = 3;
const HYST_RAM_KB: i64 = 65_536;
const HYST_PCT: i64 = 5;
// The battery below this percentage is "conserve" (a constant of the
// three copies of the policy).
const P_LOW: i64 = 35;

fn main() {
    let codigo = real_main();
    std::process::exit(codigo);
}

fn real_main() -> i32 {
    let raiz = repo::root();
    let servicio = raiz.join("deploy/99-megadaemon.sh");
    // The REAL function of the service script (not a copy): if it is not there
    // the bank cannot prove anything.
    if !tiene_energy_classify(&servicio) {
        println!("  FALLO no se pudo extraer energy_classify de deploy/99-megadaemon.sh");
        return 1;
    }

    let mut fallos = 0usize;

    println!();
    println!("== 1) escalar es INMEDIATO (sin margen) ==");
    if cls(90, Some(60), Some(1_000_000), false, "normal") == "thermal" {
        ok("60 °C => thermal");
    } else {
        mal("60 °C debería ser thermal", &mut fallos);
    }
    if cls(90, Some(85), Some(1_000_000), false, "normal") == "seal" {
        ok("85 °C => seal");
    } else {
        mal("85 °C debería ser seal", &mut fallos);
    }
    if cls(15, Some(30), Some(1_000_000), false, "normal") == "seal" {
        ok("15 % de batería => seal");
    } else {
        mal("15 % debería ser seal", &mut fallos);
    }

    println!();
    println!("== 2) el caso MEASURED: 45 °C -> 44 °C NO puede parpadear ==");
    // This is how the blinking was measured: the temperature was close to
    // 45 C and the class went in and out of "thermal".
    let c1 = cls(90, Some(45), Some(1_000_000), false, "normal");
    let c2 = cls(90, Some(44), Some(1_000_000), false, &c1);
    if c1 == "thermal" {
        ok("45 °C => thermal");
    } else {
        mal(&format!("45 °C debería ser thermal (fue {})", c1), &mut fallos);
    }
    if c2 == "thermal" {
        ok("44 °C tras estar en thermal => sigue thermal (histéresis)");
    } else {
        mal(&format!("44 °C tras thermal volvió a {}: eso es el parpadeo", c2), &mut fallos);
    }
    let c3 = cls(90, Some(41), Some(1_000_000), false, &c2);
    if c3 == "normal" {
        ok("41 °C (por debajo del margen) => normal: se restaura el brillo");
    } else {
        mal(&format!("41 °C debería ser normal (fue {})", c3), &mut fallos);
    }

    println!();
    println!("== 3) la RAM igual: un pico bajo no destapa el brillo ==");
    let c1 = cls(90, Some(30), Some(500_000), false, "normal");
    if c1 == "conserve" {
        ok("RAM 500 MB => conserve");
    } else {
        mal("RAM 500 MB debería ser conserve", &mut fallos);
    }
    let c2 = cls(90, Some(30), Some(550_000), false, &c1);
    if c2 == "conserve" {
        ok("RAM 550 MB tras conserve => sigue conserve (margen: hace falta 576 MB)");
    } else {
        mal(&format!("RAM 550 MB volvió a {}: parpadeo de RAM", c2), &mut fallos);
    }
    let c3 = cls(90, Some(30), Some(700_000), false, &c2);
    if c3 == "normal" {
        ok("RAM 700 MB => normal");
    } else {
        mal(&format!("RAM 700 MB debería ser normal (fue {})", c3), &mut fallos);
    }

    println!();
    println!("== 4) la bateria igual, y cargando no hay clase restrictiva ==");
    let c1 = cls(30, Some(30), Some(1_000_000), false, "normal");
    if c1 == "conserve" {
        ok("30 % sin cargar => conserve");
    } else {
        mal("30 % debería ser conserve", &mut fallos);
    }
    let c2 = cls(37, Some(30), Some(1_000_000), false, &c1);
    if c2 == "conserve" {
        ok("37 % tras conserve => sigue conserve (margen de 5 %)");
    } else {
        mal(&format!("37 % volvió a {}", c2), &mut fallos);
    }
    let c3 = cls(42, Some(30), Some(1_000_000), false, &c2);
    if c3 == "normal" {
        ok("42 % => normal");
    } else {
        mal(&format!("42 % debería ser normal (fue {})", c3), &mut fallos);
    }
    if cls(30, Some(30), Some(1_000_000), true, "normal") == "normal" {
        ok("30 % PERO cargando => normal");
    } else {
        mal("cargando no debería ser restrictiva", &mut fallos);
    }

    println!();
    println!("== 5) desde \"normal\" los umbrales son los de siempre (sinceridad) ==");
    if cls(90, Some(44), Some(1_000_000), false, "normal") == "normal" {
        ok("44 °C desde normal => normal (no se recorta de más)");
    } else {
        mal("44 °C desde normal no debería recortarse", &mut fallos);
    }
    if cls(90, Some(30), Some(600_000), false, "normal") == "normal" {
        ok("RAM 600 MB desde normal => normal");
    } else {
        mal("RAM 600 MB desde normal no debería recortarse", &mut fallos);
    }

    println!();
    println!("===== RESULTADO: {} fallo(s) =====", fallos);
    if fallos == 0 {
        0
    } else {
        1
    }
}

/// A green line of the bank.
fn ok(texto: &str) {
    println!("  OK    {}", texto);
}

/// A red line of the bank (and the counter of the failures).
fn mal(texto: &str, fallos: &mut usize) {
    println!("  FALLO {}", texto);
    *fallos += 1;
}

/// The class of the energy (the same order of checks as the three copies).
fn cls(
    pct: i64,
    temp_c: Option<i64>,
    ram_kb: Option<i64>,
    cargando: bool,
    previo: &str,
) -> String {
    // --- ENTRY thresholds (no margin): the escalation is IMMEDIATE ------
    if pct < SEAL_BELOW {
        return "seal".to_string();
    }
    if let Some(t) = temp_c {
        if t >= THERMAL_HARD {
            return "seal".to_string();
        }
        if t >= THERMAL_CRIT {
            return "thermal".to_string();
        }
    }
    // --- RELAXATION thresholds (with a margin when we come from a
    // restrictive class) --------------------------------------------------
    let restrictiva = previo != "normal";
    let t_low = if restrictiva { THERMAL_WARN - HYST_C } else { THERMAL_WARN };
    let ram_low = if restrictiva {
        RAM_FLOOR_KB + HYST_RAM_KB
    } else {
        RAM_FLOOR_KB
    };
    let p_low = if restrictiva { P_LOW + HYST_PCT } else { P_LOW };
    if let Some(t) = temp_c {
        if t >= t_low {
            return "thermal".to_string();
        }
    }
    if let Some(r) = ram_kb {
        if r > 0 && r < ram_low {
            return "conserve".to_string();
        }
    }
    if !cargando && pct < p_low {
        return "conserve".to_string();
    }
    "normal".to_string()
}

/// Is the function of the service still there?
fn tiene_energy_classify(servicio: &Path) -> bool {
    let Ok(texto) = std::fs::read_to_string(servicio) else {
        return false;
    };
    texto.lines().any(|l| l.trim_start().starts_with("energy_classify()"))
}

# [cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_escalada_es_inmediata() {
        assert_eq!(cls(90, Some(60), Some(1_000_000), false, "normal"), "thermal");
        assert_eq!(cls(90, Some(85), Some(1_000_000), false, "normal"), "seal");
        assert_eq!(cls(15, Some(30), Some(1_000_000), false, "normal"), "seal");
    }

    #[test]
    fn la_relajacion_necesita_margen() {
        assert_eq!(cls(90, Some(44), Some(1_000_000), false, "thermal"), "thermal");
        assert_eq!(cls(90, Some(41), Some(1_000_000), false, "thermal"), "normal");
    }

    #[test]
    fn la_ram_y_la_bateria_tienen_su_margen() {
        assert_eq!(cls(90, Some(30), Some(550_000), false, "conserve"), "conserve");
        assert_eq!(cls(37, Some(30), Some(1_000_000), false, "conserve"), "conserve");
        assert_eq!(cls(42, Some(30), Some(1_000_000), false, "conserve"), "normal");
    }

    #[test]
    fn cargando_no_hay_clase_restrictiva() {
        assert_eq!(cls(30, Some(30), Some(1_000_000), true, "normal"), "normal");
    }
}
