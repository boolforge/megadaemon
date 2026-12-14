//! Formal-verification lane: the invariants of the critical decision
//! functions of the daemon (pure functions, no I/O in the decision).
//!
//! Every test states ONE invariant.  A test that FAILS is a FALSIFIED
//! invariant and its panic message IS the counterexample; a test that PASSES
//! is a PROVEN invariant over the generated inputs.
//!
//! The generator is hand-rolled (xorshift64*): the lane adds NO dependency.

use megadaemon_core::channel::es_canal_muerto;
use megadaemon_core::mobile::supervisor::{
    tunel_muerto, veredicto_tunel, EstadoOrigen, VeredictoTunel,
};
use megadaemon_core::procs::{info_proceso, pid_estado, pid_lee, EstadoPid};
use megadaemon_core::sshd::authorized_keys_status;
use std::path::{Path, PathBuf};

// ------------------------------------------------------------------ generator

/// A hand-rolled generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            0
        } else {
            self.next() % n
        }
    }
    fn u16(&mut self) -> u16 {
        (self.next() >> 16) as u16
    }
}

// -------------------------------------------------------------- the tunnel

/// The three states of the local origin.
fn origen_aleatorio(rng: &mut Rng) -> EstadoOrigen {
    match rng.below(3) {
        0 => EstadoOrigen::Vivo,
        1 => EstadoOrigen::Muerto,
        _ => EstadoOrigen::Inconcluyente,
    }
}

/// The connections with the edge: None (unknown), Some(0) (none) or Some(n).
fn conexiones_aleatorias(rng: &mut Rng) -> Option<u64> {
    match rng.below(3) {
        0 => None,
        1 => Some(0),
        _ => Some(rng.below(64) + 1),
    }
}

#[test]
fn el_veredicto_es_determinista() {
    let mut rng = Rng::new(7);
    for _ in 0..5000 {
        let (c, o, k) = (rng.u16(), origen_aleatorio(&mut rng), conexiones_aleatorias(&mut rng));
        assert_eq!(
            veredicto_tunel(c, o, k),
            veredicto_tunel(c, o, k),
            "code {c} origin {o:?} connections {k:?}"
        );
    }
}

#[test]
fn un_veredicto_muerto_exige_que_el_origen_local_responda() {
    let mut rng = Rng::new(11);
    for _ in 0..20000 {
        let (c, o, k) = (rng.u16(), origen_aleatorio(&mut rng), conexiones_aleatorias(&mut rng));
        let v = veredicto_tunel(c, o, k);
        if v == VeredictoTunel::Muerto {
            assert_eq!(
                o,
                EstadoOrigen::Vivo,
                "the tunnel was declared dead with origin {o:?}: code {c} connections {k:?}"
            );
        }
    }
}

#[test]
fn un_origen_que_no_contesta_nunca_declara_muerto_el_tunel() {
    let mut rng = Rng::new(13);
    for _ in 0..20000 {
        let (c, o, k) = (rng.u16(), origen_aleatorio(&mut rng), conexiones_aleatorias(&mut rng));
        let v = veredicto_tunel(c, o, k);
        if matches!(o, EstadoOrigen::Muerto | EstadoOrigen::Inconcluyente) {
            assert_ne!(
                v,
                VeredictoTunel::Muerto,
                "the cloudflared would be restarted with origin {o:?}: code {c} connections {k:?}"
            );
        }
    }
}

#[test]
fn conexiones_con_el_edge_nunca_declaran_muerto_el_tunel() {
    let mut rng = Rng::new(17);
    for _ in 0..20000 {
        let (c, o, k) = (rng.u16(), origen_aleatorio(&mut rng), conexiones_aleatorias(&mut rng));
        let v = veredicto_tunel(c, o, k);
        if let Some(n) = k {
            if n > 0 {
                assert_eq!(
                    v,
                    VeredictoTunel::ConEdge,
                    "code {c} origin {o:?} connections {n}"
                );
            }
        }
    }
}

#[test]
fn un_tunel_que_respondio_con_2xx_no_debe_declararse_muerto() {
    // INVARIANT (desired): a tunnel that answered a 2xx is serving; declaring
    // it dead restarts the cloudflared and changes the public hostname.
    let mut rng = Rng::new(19);
    for _ in 0..20000 {
        let (c, o, k) = (rng.u16(), origen_aleatorio(&mut rng), conexiones_aleatorias(&mut rng));
        let v = veredicto_tunel(c, o, k);
        if (200..300).contains(&c) && o == EstadoOrigen::Vivo {
            assert_ne!(
                v,
                VeredictoTunel::Muerto,
                "the tunnel answered HTTP {c} and it was declared dead: connections {k:?}"
            );
        }
    }
}

#[test]
fn sin_codigo_http_la_comprobacion_es_inconclusiva_y_no_mata() {
    // INVARIANT: when the origin check is inconclusive (or connections are
    // alive), code 0 must never trigger a tunnel kill.
    let v = veredicto_tunel(0, EstadoOrigen::Inconcluyente, Some(0));
    assert_ne!(
        v,
        VeredictoTunel::Muerto,
        "code 0 with an inconclusive origin was declared dead: {v:?}"
    );
    let v2 = veredicto_tunel(0, EstadoOrigen::Vivo, Some(2));
    assert_eq!(v2, VeredictoTunel::ConEdge);
}

#[test]
fn el_conjunto_de_codigos_muertos_del_supervisor() {
    // Characterization: the exact set the supervisor uses.
    let mut muertos = Vec::new();
    for c in 0u16..=600 {
        if tunel_muerto(c) {
            muertos.push(c);
        }
    }
    assert_eq!(muertos, vec![0, 502, 503, 504, 521, 522, 530]);
}

#[test]
fn el_supervisor_y_el_canal_coinciden_en_el_conjunto_de_codigos_muertos() {
    // INVARIANT: the two components of the daemon answer the same question
    // ("is the channel dead?") with the exact same truth table.
    for c in 0u16..=600 {
        assert_eq!(
            tunel_muerto(c),
            es_canal_muerto(c),
            "the supervisor and the channel disagree about the code {c}"
        );
    }
}

#[test]
fn el_conjunto_de_codigos_muertos_del_canal() {
    let mut muertos = Vec::new();
    for c in 0u16..=600 {
        if es_canal_muerto(c) {
            muertos.push(c);
        }
    }
    assert_eq!(muertos, vec![0, 502, 503, 504, 521, 522, 530]);
}

#[test]
fn el_canal_no_declara_muerto_un_codigo_que_no_es_muerte() {
    // INVARIANT: live HTTP responses (2xx/3xx/4xx) are never declared dead.
    for c in [200u16, 204, 301, 302, 400, 401, 403, 404, 429, 500] {
        assert!(
            !es_canal_muerto(c),
            "the channel declared itself dead on live HTTP status {c}"
        );
    }
}

// ------------------------------------------------------------- the identity

fn dir_prueba(nombre: &str) -> PathBuf {
    let base = std::env::current_dir()
        .unwrap()
        .join("target")
        .join("formal-prop");
    let _ = std::fs::create_dir_all(&base);
    let d = base.join(format!("{nombre}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn escribir(dir: &Path, nombre: &str, contenido: &str) -> PathBuf {
    let p = dir.join(nombre);
    std::fs::write(&p, contenido).unwrap();
    p
}

#[test]
fn el_fichero_de_pid_se_lee_como_pid_y_starttime() {
    let dir = dir_prueba("pidfile");
    let ruta = escribir(&dir, "a.pid", "1234 56789\n");
    assert_eq!(pid_lee(&ruta), Some((1234, 56789)));
    let ruta = escribir(&dir, "b.pid", "1234\n");
    assert_eq!(pid_lee(&ruta), Some((1234, 0)));
    let ruta = escribir(&dir, "c.pid", "no es un pid\n");
    assert_eq!(pid_lee(&ruta), None);
    let ruta = escribir(&dir, "d.pid", "");
    assert_eq!(pid_lee(&ruta), None);
}

#[test]
fn un_pid_reciclado_nunca_se_da_por_vivo() {
    let dir = dir_prueba("reciclado");
    let yo = std::process::id() as i32;
    let (starttime, _) = info_proceso(yo).expect("this process has a stat");
    // Our own process, with the RIGHT starttime: it is ours.
    let ruta = escribir(&dir, "vivo.pid", &format!("{yo} {starttime}\n"));
    assert_eq!(pid_estado(&ruta), EstadoPid::Vivo);
    // The same PID with ANOTHER starttime: the PID was recycled.
    let ruta = escribir(&dir, "reciclado.pid", &format!("{yo} {}\n", starttime + 1));
    assert_eq!(pid_estado(&ruta), EstadoPid::Muerto);
    // A PID that does not exist.
    let ruta = escribir(&dir, "nadie.pid", "999999999 1\n");
    assert_eq!(pid_estado(&ruta), EstadoPid::Muerto);
    // A file that cannot be interpreted: INCONCLUSIVE (the golden rule).
    let ruta = escribir(&dir, "basura.pid", "basura\n");
    assert_eq!(pid_estado(&ruta), EstadoPid::Inconcluyente);
    // No file at all.
    assert_eq!(pid_estado(&dir.join("nada.pid")), EstadoPid::SinRegistro);
}

#[test]
fn un_zombi_cuenta_como_muerto() {
    let dir = dir_prueba("zombi");
    // A child that exits and is NOT reaped: it stays a zombie.
    let hijo = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg("exit 0")
        .spawn()
        .expect("the shell exists");
    let pid = hijo.id() as i32;
    std::thread::sleep(std::time::Duration::from_millis(300));
    let ruta = escribir(&dir, "z.pid", &format!("{pid} 1\n"));
    assert_eq!(pid_estado(&ruta), EstadoPid::Muerto);
    std::mem::forget(hijo);
}

// ----------------------------------------------------------------- the ssh

/// Serialize tests that mutate `MEGADAEMON_STATE_DIR` and `authorized_keys`.
static STATE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The state directory of the daemon (the env var wins over the knob).
fn dir_estado() -> PathBuf {
    let d = std::env::current_dir()
        .unwrap()
        .join("target")
        .join("formal-estado");
    let _ = std::fs::create_dir_all(&d);
    std::env::set_var("MEGADAEMON_STATE_DIR", d.to_string_lossy().to_string());
    d
}

#[test]
fn el_analizador_de_claves_acepta_una_clave_valida_y_ignora_el_resto() {
    let _guard = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = dir_estado();
    let claves = [
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIB2xJ8uY1m0Q9kZ1nJ5t0Yk3nJ5t0Yk3nJ5t0Yk3n user@host",
        "# a comment",
        "@cert-authority *.example.com ssh-ed25519 AAAA",
        "ssh-ed25519 !!!not-base64!!! user@host",
        "",
    ]
    .join("\n");
    std::fs::write(dir.join("authorized_keys"), claves).unwrap();
    let v = authorized_keys_status();
    assert_eq!(v.get("count").and_then(|c| c.as_u64()), Some(1));
    let items = v.get("keys").and_then(|k| k.as_array()).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].get("type").and_then(|t| t.as_str()), Some("ssh-ed25519"));
    assert!(items[0]
        .get("fingerprint")
        .and_then(|f| f.as_str())
        .unwrap()
        .starts_with("SHA256:"));
}

#[test]
fn el_analizador_de_claves_acepta_una_linea_con_opciones() {
    let _guard = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = dir_estado();
    let linea = concat!(
        "command=\"/bin/ssh -t\",no-pty ssh-ed25519 ",
        "AAAAC3NzaC1lZDI1NTE5AAAAIB2xJ8uY1m0Q9kZ1nJ5t0Yk3nJ5t0Yk3nJ5t0Yk3n user@host"
    );
    std::fs::write(dir.join("authorized_keys"), linea).unwrap();
    let v = authorized_keys_status();
    assert_eq!(v.get("count").and_then(|c| c.as_u64()), Some(1));
    let items = v.get("keys").and_then(|k| k.as_array()).unwrap();
    assert_eq!(items[0].get("type").and_then(|t| t.as_str()), Some("ssh-ed25519"));
}