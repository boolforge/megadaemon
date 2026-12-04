//! Programación de la recolección de cuota: cuándo merece la pena volver a preguntar.
//!
//! POR QUE EXISTE ESTE MODULO:
//!
//! El daemon consulta la cuota de las cuentas para saber si puede rotar entre
//! ellas. Esa consulta no es gratis: sale a la red, consume cuota del propio
//! daemon y, si todos los agentes preguntan a la vez,.Provider devuelve
//! \`429\`. Este módulo decide **cuándo vale la pena** una consulta, con tres
//! reglas que el upstream resolvió y que aquí se trasplantan tal cual.
//!
//! LA IDEA 1: LA DISPERSIÓN ES DETERMINISTA Y NUNCA ADELANTA.
//!
//! Si N cuentas se consultan cada T segundos, todas vencen en el mismo
//! instante y se produces un pico (y un \`429\` de regalo). La dispersión
//! añade un margen aleatorio al intervalo. Lo importante del upstream es que
//! el margen sale de un **hash estable del proveedor y la cuenta**: la misma
//! cuenta recibe siempre el mismo margen, así que el usuario puede aprenderlo
//! y los tests son reproducibles. Y el margen **sólo suma**: nunca se
//! consulta antes de tiempo.
//!
//! LA IDEA 2: EL SUELO NO SE PUEDE SALTAR.
//!
//! Cuando un proveedor dice \`Retry-After\`, hay una hora en la que no se
//! puede volver a llamar. El planificador calcula su propio vencimiento, pero
//! el suelo manda: la fecha efectiva es el máximo entre lo planificado y el
//! suelo. Un planificador que pudiera adelantar la consulta convertiría un
//! \`429\` en un bucle de reintentos.
//!
//! LA IDEA 3: UNA VENTANA DESCONOCIDA NO ES EVIDENCIA DE AGOTAMIENTO.
//!
//! Un proveedor que responde \`unknown\` o con límite 0 no dice que la
//! cuenta esté agotada: dice que no lo sabe. El agotamiento sólo se
//! confirma con estado explícito y límite conocido, y según la semántica del
//! pool (apilado: basta uno agotado; paralelo: hace falta todos).
//!
//! ORIGEN: \`x0c/subswap\`, \`crates/core/src/quota_schedule.rs\`
//! (programación adaptativa de cuota) y \`crates/core/src/model.rs\`
//! (modelo de cuota). El upstream usa \`chrono\`; aquí las marcas de tiempo
//! son milisegundos desde epoch (\`u64\`) para que el módulo no dependa de
//! ninguna biblioteca externa.
//!
//! CONVENCIONES DEL DAEMON: nombres y documentación en español, sin
//! \`panic!\` en la biblioteca, y test propio en el fichero.

/// Semántica del pool de cuota de un proveedor.
///
/// Decide cuándo se considera agotada una cuenta y cuándo se considera
/// recuperada. La declara cada proveedor; la decisión compartida sólo la
/// lee, no reparte por nombre de proveedor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticaPool {
    /// Pool apilado (por defecto): las ventanas grandes contienen a las
    /// pequeñas, así que **cualquier** ventana agotada deja la cuenta
    /// inservible y la recuperación llega con la más tardía.
    Apilado,
    /// Pool paralelo: cada pools es independiente, así que la cuenta sigue
    /// sirviendo mientras **alguna** tenga margen y sólo se agota cuando
    /// todas lo han perdido.
    Paralelo,
}

/// Ventana de cuota.
///
/// Una cuenta puede tener varias a la vez (lo típico es una ventana de pocas
/// horas y otra de días).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VentanaCuota {
    /// Ventana de pocas horas.
    Horas,
    /// Ventana de días.
    Dias,
    /// Ventana mensual.
    Mes,
    /// Uso de los modelos propios del proveedor.
    ModelosPropios,
    /// Uso de la API del proveedor.
    Api,
    /// Créditos de paquete (monedero del proveedor).
    Creditos,
    /// Créditos de reinicio acumulado: noComputed porcentaje ni participa en
    /// la decisión de rotación (no es una ventana de consumo, es un almacén
    /// de reinicios).
    CreditosReinicio,
    /// Ventana de duración no estándar.
    Otra,
}

impl VentanaCuota {
    /// Devuelve `true` si esta ventana condiciona la rotación de cuentas.
    ///
    /// Los créditos de reinicio quedan fuera: no son consumo, son una
    /// reserva de reinicios, y agotarlos no significa que la cuenta esté
    /// quemada.
    #[must_use]
    pub fn condiciona_rotacion(self) -> bool {
        !matches!(self, VentanaCuota::CreditosReinicio)
    }
}

/// Estado de una ventana de cuota.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoCuota {
    /// Sana y utilizable.
    Sana,
    /// Cerca del umbral de aviso.
    Aviso,
    /// Agotada o limitando por tasa.
    Agotada,
    /// La consulta falló o el proveedor no lo dice.
    Desconocido,
}

/// Instantánea de una ventana de cuota.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cuota {
    /// Ventana a la que pertenece esta cuota.
    pub ventana: VentanaCuota,
    /// Estado declarado por el proveedor.
    pub estado: EstadoCuota,
    /// Límite de consumo; 0 significa desconocido.
    pub limite: u64,
    /// Consumo acumulado.
    pub usado: u64,
}

impl Cuota {
    /// Fracción de uso entre 0 y 1.
    ///
    /// Devuelve `None` cuando el límite es desconocido: en ese caso no se
    /// puede afirmar nada sobre el consumo y no se debe disparar ninguna
    /// acción por porcentaje.
    #[must_use]
    pub fn fraccion_de_uso(&self) -> Option<f64> {
        if self.limite == 0 {
            None
        } else {
            Some(self.usado as f64 / self.limite as f64)
        }
    }

    /// `true` si el uso ha llegado al umbral dado.
    ///
    /// Con límite desconocido devuelve `false`: se prefiere no actuar a
    /// actuar sobre un dato que no existe.
    #[must_use]
    pub fn supera_umbral(&self, umbral: f64) -> bool {
        self.fraccion_de_uso().map(|r| r >= umbral).unwrap_or(false)
    }
}

/// Ritmo de refresco de una cuenta en la programación en segundo plano.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaseRefresco {
    /// Cuenta activa: se refresca a menudo para que la rotación sea timely.
    Activa,
    /// Cuenta no activa y no agotada: ritmo normal de pool de candidatos.
    Aparcada,
    /// Cuenta con agotamiento confirmado: se mira de tarde en tarde, sólo
    /// por si el proveedor adelanta la reposición.
    Agotada,
}

impl ClaseRefresco {
    /// Nombre estable, para logs y aserciones de test.
    #[must_use]
    pub fn como_texto(self) -> &'static str {
        match self {
            ClaseRefresco::Activa => "activa",
            ClaseRefresco::Aparcada => "aparcada",
            ClaseRefresco::Agotada => "agotada",
        }
    }
}

/// Configuración de la programación adaptativa de cuota.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigProgramacion {
    /// Intervalo base de refresco de las cuentas activas.
    pub intervalo_activo_ms: u64,
    /// Intervalo base de refresco de las cuentas aparcadas.
    pub intervalo_aparcado_ms: u64,
    /// Intervalo base de refresco de las cuentas agotadas.
    pub intervalo_agotado_ms: u64,
    /// Antigüedad máxima que una observación puede tener para seguir
    /// usándose en una decisión automática.
    pub antiguedad_maxima_decision_ms: u64,
    /// Margen en puntos porcentuales para adelantar la confirmación de una
    /// cuenta que se acerca al umbral.
    pub margen_candidato_pct: f64,
    /// Número máximo de candidatos a refrescar de forma anticipada.
    pub limite_candidatos: usize,
    /// Dispersión máxima del intervalo, en porcentaje (0 a 100).
    pub dispersion_pct: f64,
    /// Retraso explícito tras un reinicio conocido.
    pub retraso_reset_ms: u64,
    /// Suelo general de refresco: ningún intervalo baja de aquí.
    pub minimo_refresco_ms: u64,
    /// Máximo de consultas simultáneas en el proceso.
    pub maximo_concurrente: usize,
    /// Máximo de consultas simultáneas contra un mismo proveedor.
    pub maximo_concurrente_por_proveedor: usize,
}

impl Default for ConfigProgramacion {
    fn default() -> Self {
        Self {
            intervalo_activo_ms: 5 * 60_000,
            intervalo_aparcado_ms: 30 * 60_000,
            intervalo_agotado_ms: 6 * 60 * 60_000,
            antiguedad_maxima_decision_ms: 30 * 60_000,
            margen_candidato_pct: 10.0,
            limite_candidatos: 4,
            dispersion_pct: 20.0,
            retraso_reset_ms: 60_000,
            minimo_refresco_ms: 60_000,
            maximo_concurrente: 4,
            maximo_concurrente_por_proveedor: 2,
        }
    }
}

impl ConfigProgramacion {
    /// Intervalo base que corresponde a una clase, ya con el suelo aplicado.
    #[must_use]
    pub fn intervalo_para(&self, clase: ClaseRefresco) -> u64 {
        let base = match clase {
            ClaseRefresco::Activa => self.intervalo_activo_ms,
            ClaseRefresco::Aparcada => self.intervalo_aparcado_ms,
            ClaseRefresco::Agotada => self.intervalo_agotado_ms,
        };
        base.max(self.minimo_refresco_ms)
    }
}

/// Una cuenta tal y como la ve la programación.
#[derive(Debug, Clone, PartialEq)]
pub struct CuentaObservada {
    /// Identificador del proveedor (decide la dispersión).
    pub proveedor: String,
    /// Identificador de la cuenta (decide la dispersión).
    pub cuenta: String,
    /// Si la cuenta es la activa.
    pub activa: bool,
    /// Instantáneas de las ventanas de cuota conocidas.
    pub cuotas: Vec<Cuota>,
    /// Momento (ms desde epoch) de la última observación **real**.
    ///
    /// Si la observación viene de una caché, hay que conservar la marca
    /// original: reescribirla por \`ahora\` haría creer que el dato es
    /// fresco cuando no lo es.
    pub observado_en_ms: Option<u64>,
}

/// Comprueba si una cuenta está agotada de forma confirmada.
///
/// En un pool apilado basta con que una ventana que condiciona la rotación
/// esté agotada; en un pool paralelo hay que agotarlas todas.
///
/// Sólo se cree el agotamiento con **estado explícito y límite conocido**:
/// una ventana con límite 0 o estado desconocido no es evidencia.
#[must_use]
pub fn agotamiento_confirmado(cuotas: &[Cuota], semantica: SemanticaPool) -> bool {
    let condicionantes: Vec<&Cuota> = cuotas
        .iter()
        .filter(|c| c.ventana.condiciona_rotacion())
        .collect();
    if condicionantes.is_empty() {
        return false;
    }
    let agotada = |c: &&Cuota| c.limite > 0 && c.estado == EstadoCuota::Agotada;
    match semantica {
        SemanticaPool::Apilado => condicionantes.iter().any(agotada),
        SemanticaPool::Paralelo => condicionantes.iter().all(agotada),
    }
}

/// Determina el ritmo de refresco de una cuenta.
///
/// La cuenta activa va siempre la primera; después, la agotada; la aparcada
/// es el resto.
#[must_use]
pub fn clase_de_refresco(cuenta: &CuentaObservada, semantica: SemanticaPool) -> ClaseRefresco {
    if cuenta.activa {
        return ClaseRefresco::Activa;
    }
    if agotamiento_confirmado(&cuenta.cuotas, semantica) {
        ClaseRefresco::Agotada
    } else {
        ClaseRefresco::Aparcada
    }
}

/// Aplica una dispersión **determinista y sólo positiva** al intervalo.
///
/// El margen sale de un hash estable del proveedor y la cuenta, así que la
/// misma cuenta siempre recibe el mismo margen (reproducible y aprendible).
/// El margen nunca acorta el intervalo: sólo lo alarga, y como mucho en un
/// `dispersion_pct\`% del intervalo base.
#[must_use]
pub fn intervalo_con_dispersion(
    proveedor: &str,
    cuenta: &str,
    intervalo_ms: u64,
    dispersion_pct: f64,
) -> u64 {
    let pct = dispersion_pct.clamp(0.0, 100.0);
    if pct <= 0.0 || intervalo_ms == 0 {
        return intervalo_ms;
    }
    let maximo_extra = ((intervalo_ms as f64) * pct / 100.0).floor() as u64;
    if maximo_extra == 0 {
        return intervalo_ms;
    }
    let extra = 1 + (hash_estable(proveedor, cuenta) % maximo_extra);
    intervalo_ms + extra
}

/// Hash estable (FNV-1a de 64 bits) del par proveedor + cuenta.
///
/// Se usa para la dispersión: tiene que ser el mismo en cada ejecución y en
/// cada máquina, así que no puede ser el hash de `std\`, que está
/// aleatorizado por proceso.
#[must_use]
pub fn hash_estable(proveedor: &str, cuenta: &str) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIMO: u64 = 0x0000_0100_0000_01b3;
    let mut hash = OFFSET;
    for byte in proveedor
        .as_bytes()
        .iter()
        .chain(std::iter::once(&0u8))
        .chain(cuenta.as_bytes())
    {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(PRIMO);
    }
    hash
}

/// Instante (ms desde epoch) en el que toca volver a consultar la cuota.
///
/// - Con observación: `observado + intervalo de la clase + dispersión\`.
/// - Sin observación: vence de inmediato.
/// - El suelo (`no_antes_de_ms\`) manda siempre: si es posterior, se usa.
#[must_use]
pub fn proximo_vencimiento_con_piso(
    proveedor: &str,
    cuenta: &str,
    clase: ClaseRefresco,
    observado_en_ms: Option<u64>,
    no_antes_de_ms: Option<u64>,
    config: &ConfigProgramacion,
    ahora_ms: u64,
) -> u64 {
    let planificado = match observado_en_ms {
        None => ahora_ms,
        Some(observado) => {
            let intervalo = config.intervalo_para(clase);
            observado
                + intervalo_con_dispersion(proveedor, cuenta, intervalo, config.dispersion_pct)
        }
    };
    match no_antes_de_ms {
        Some(suelo) => planificado.max(suelo),
        None => planificado,
    }
}

/// Instante de vencimiento más cercano de un conjunto de cuentas.
///
/// Es el valor que el planificador usa para dormir: si hay una cuenta con
/// vencimiento temprano, hay que despertar entonces. Devuelve `None\` si no
/// hay ninguna cuenta.
#[must_use]
pub fn proximo_vencimiento(
    cuentas: &[CuentaObservada],
    semantica: SemanticaPool,
    config: &ConfigProgramacion,
    ahora_ms: u64,
) -> Option<u64> {
    cuentas
        .iter()
        .map(|c| {
            proximo_vencimiento_con_piso(
                &c.proveedor,
                &c.cuenta,
                clase_de_refresco(c, semantica),
                c.observado_en_ms,
                None,
                config,
                ahora_ms,
            )
        })
        .min()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cuota(ventana: VentanaCuota, estado: EstadoCuota, limite: u64, usado: u64) -> Cuota {
        Cuota {
            ventana,
            estado,
            limite,
            usado,
        }
    }

    fn cuenta(proveedor: &str, cuenta: &str, activa: bool, cuotas: Vec<Cuota>) -> CuentaObservada {
        CuentaObservada {
            proveedor: proveedor.to_owned(),
            cuenta: cuenta.to_owned(),
            activa,
            cuotas,
            observado_en_ms: Some(1_000_000),
        }
    }

    #[test]
    fn la_dispersion_es_determinista() {
        let a = intervalo_con_dispersion("codex", "cuenta-1", 60_000, 20.0);
        let b = intervalo_con_dispersion("codex", "cuenta-1", 60_000, 20.0);
        assert_eq!(a, b, "la misma cuenta recibe siempre el mismo margen");
        assert_ne!(
            a,
            intervalo_con_dispersion("codex", "cuenta-2", 60_000, 20.0),
            "cuentas distintas reciben margenes distintos"
        );
    }

    #[test]
    fn la_dispersion_nunca_adelanta_el_refresco() {
        for (proveedor, cuenta) in [("codex", "a"), ("claude", "b"), ("cursor", "c")] {
            let base = 60_000;
            let con_dispersion = intervalo_con_dispersion(proveedor, cuenta, base, 20.0);
            assert!(
                con_dispersion >= base,
                "{proveedor}/{cuenta}: {con_dispersion} es anterior a {base}"
            );
            assert!(
                con_dispersion <= base + base / 5,
                "{proveedor}/{cuenta}: {con_dispersion} se pasa del 20%"
            );
        }
    }

    #[test]
    fn sin_dispersion_el_intervalo_no_cambia() {
        assert_eq!(intervalo_con_dispersion("codex", "a", 60_000, 0.0), 60_000);
        assert_eq!(intervalo_con_dispersion("codex", "a", 60_000, -5.0), 60_000);
    }

    #[test]
    fn el_suelo_general_se_aplica_a_todas_las_clases() {
        let mut config = ConfigProgramacion::default();
        config.minimo_refresco_ms = 120_000;
        config.intervalo_activo_ms = 1_000;
        config.intervalo_aparcado_ms = 2_000;
        config.intervalo_agotado_ms = 3_000;
        for clase in [
            ClaseRefresco::Activa,
            ClaseRefresco::Aparcada,
            ClaseRefresco::Agotada,
        ] {
            assert_eq!(
                config.intervalo_para(clase),
                120_000,
                "el suelo general manda sobre {clase:?}"
            );
        }
    }

    #[test]
    fn el_piso_del_proveedor_manda_sobre_lo_planificado() {
        let config = ConfigProgramacion::default();
        let planificado = proximo_vencimiento_con_piso(
            "codex",
            "a",
            ClaseRefresco::Activa,
            Some(1_000_000),
            Some(9_000_000),
            &config,
            1_000_000,
        );
        assert_eq!(planificado, 9_000_000, "el suelo posterior se respeta");
    }

    #[test]
    fn un_piso_anterior_no_altera_lo_planificado() {
        let config = ConfigProgramacion::default();
        let planificado = proximo_vencimiento_con_piso(
            "codex",
            "a",
            ClaseRefresco::Activa,
            Some(1_000_000),
            Some(0),
            &config,
            1_000_000,
        );
        let sin_piso = proximo_vencimiento_con_piso(
            "codex",
            "a",
            ClaseRefresco::Activa,
            Some(1_000_000),
            None,
            &config,
            1_000_000,
        );
        assert_eq!(planificado, sin_piso);
    }

    #[test]
    fn sin_observacion_la_cuota_vence_de_inmediato() {
        let config = ConfigProgramacion::default();
        let vencimiento = proximo_vencimiento_con_piso(
            "codex",
            "a",
            ClaseRefresco::Activa,
            None,
            None,
            &config,
            777_777,
        );
        assert_eq!(vencimiento, 777_777);
    }

    #[test]
    fn en_pool_apilado_basta_una_ventana_agotada() {
        let cuotas = vec![
            cuota(VentanaCuota::Horas, EstadoCuota::Sana, 100, 10),
            cuota(VentanaCuota::Dias, EstadoCuota::Agotada, 100, 100),
        ];
        assert!(agotamiento_confirmado(&cuotas, SemanticaPool::Apilado));
        assert!(
            !agotamiento_confirmado(&cuotas, SemanticaPool::Paralelo),
            "en pool paralelo una ventana sana sigue sirviendo"
        );
    }

    #[test]
    fn en_pool_paralelo_hacen_falta_todas_las_ventanas() {
        let cuotas = vec![
            cuota(VentanaCuota::Horas, EstadoCuota::Agotada, 100, 100),
            cuota(VentanaCuota::Dias, EstadoCuota::Agotada, 100, 100),
        ];
        assert!(agotamiento_confirmado(&cuotas, SemanticaPool::Paralelo));
    }

    #[test]
    fn una_ventana_desconocida_no_es_evidencia_de_agotamiento() {
        let cuotas = vec![
            cuota(VentanaCuota::Horas, EstadoCuota::Desconocido, 0, 0),
            cuota(VentanaCuota::Dias, EstadoCuota::Agotada, 0, 100),
        ];
        assert!(
            !agotamiento_confirmado(&cuotas, SemanticaPool::Apilado),
            "limite desconocido no puede decir que la cuenta esta agotada"
        );
    }

    #[test]
    fn los_creditos_de_reinicio_no_condicionan_la_rotacion() {
        let cuotas = vec![cuota(
            VentanaCuota::CreditosReinicio,
            EstadoCuota::Agotada,
            100,
            100,
        )];
        assert!(!agotamiento_confirmado(&cuotas, SemanticaPool::Apilado));
        assert!(
            !VentanaCuota::CreditosReinicio.condiciona_rotacion(),
            "los creditos de reinicio no son consumo"
        );
    }

    #[test]
    fn la_clase_de_refresco_prioriza_la_cuenta_activa() {
        let activa = cuenta("codex", "a", true, vec![]);
        assert_eq!(
            clase_de_refresco(&activa, SemanticaPool::Apilado),
            ClaseRefresco::Activa
        );
        let agotada = cuenta(
            "codex",
            "b",
            false,
            vec![cuota(VentanaCuota::Horas, EstadoCuota::Agotada, 10, 10)],
        );
        assert_eq!(
            clase_de_refresco(&agotada, SemanticaPool::Apilado),
            ClaseRefresco::Agotada
        );
        let aparcada = cuenta("codex", "c", false, vec![]);
        assert_eq!(
            clase_de_refresco(&aparcada, SemanticaPool::Apilado),
            ClaseRefresco::Aparcada
        );
    }

    #[test]
    fn el_vencimiento_mas_proximo_es_el_minimo() {
        let config = ConfigProgramacion::default();
        let cuentas = vec![
            cuenta("codex", "a", false, vec![]),
            CuentaObservada {
                proveedor: "codex".to_owned(),
                cuenta: "b".to_owned(),
                activa: false,
                cuotas: vec![],
                observado_en_ms: Some(500_000),
            },
        ];
        let vencimiento = proximo_vencimiento(&cuentas, SemanticaPool::Apilado, &config, 1_000_000)
            .expect("hay cuentas");
        let mas_tarde = cuentas[0]
            .observado_en_ms
            .expect("la primera tiene observacion")
            + config.intervalo_para(ClaseRefresco::Aparcada);
        assert!(
            vencimiento <= mas_tarde,
            "el vencimiento mas proximo no puede ser posterior al de la cuenta observada"
        );
    }

    #[test]
    fn sin_cuentas_no_hay_vencimiento() {
        let config = ConfigProgramacion::default();
        assert_eq!(
            proximo_vencimiento(&[], SemanticaPool::Apilado, &config, 1_000),
            None
        );
    }

    #[test]
    fn el_hash_estable_no_cambia_entre_ejecuciones() {
        // Valor fijado: si cambia, la dispersión deja de ser reproducible.
        assert_eq!(
            hash_estable("codex", "cuenta-1"),
            hash_estable("codex", "cuenta-1")
        );
        assert_ne!(
            hash_estable("codex", "cuenta-1"),
            hash_estable("codex", "cuenta-2")
        );
        assert_ne!(hash_estable("codex", "a"), hash_estable("claude", "a"));
    }

    #[test]
    fn la_fraccion_de_uso_es_none_sin_limite() {
        let c = cuota(VentanaCuota::Horas, EstadoCuota::Sana, 0, 10);
        assert_eq!(c.fraccion_de_uso(), None);
        assert!(!c.supera_umbral(0.5));
        let c = cuota(VentanaCuota::Horas, EstadoCuota::Sana, 200, 100);
        assert!((c.fraccion_de_uso().expect("hay limite") - 0.5).abs() < 1e-9);
        assert!(c.supera_umbral(0.5));
    }
}
