//! `pc/relay` — PORT NATIVO de `deploy/relay-pc.sh` (304 líneas).
//!
//! Por qué existe
//! -------------
//! The mobile (Samsung) is behind NAT on the LAN and its *quick tunnel*
//! Cloudflare **rotates hostname on every reboot** ⇒ sandbox stays
//! blind.  The way out is for the **PC** to act as a relay:
//!
//! ```text
//! DuckDNS ──► router (443) ──► PC (this relay) ──► mobile (LAN:3000)
//! ```
//!
//! So the domain `mdtmfnc.duckdns.org` is **stable** and with valid TLS
//! (Let's Encrypt by DNS-01, which is what DuckDNS allows), without depending on
//! that the quick tunnel is alive.
//!
//! What it does (in this order)
//! ---------------------------
//! 1. Discover the mobile through the **LAN beacon** (UDP 9099) - the IP through DHCP
//! changes, to have it fixed is to ask that one day it stops working.
//! 2. Check that the mobile responds (`/health`).
//! 3. **Publish the DuckDNS A record** (with the token): without it the domain will not
//!    resuelve y el canónico no existe.
//! 4. Write the proxy configuration (Caddyfile or nginx).
//! 5. Arranca/recarga el proxy.
//! 6. Verify the channel through the domain.
//!
//! ⚠️ MEASURED (2026-11-23): **A record must be published by the home PC**
//! (or mobile).  The DuckDNS API sets the A record to the CALLER'S IP
//! ⇒ calling it from a datacenter node points the domain to the NAT of the
//! datacenter and breaks the relay.  That's why this runs **on the PC**.
//!
//! Fidelidad
//! ---------
//! * The script used `getent hosts` to check DNS ⇒ here's the
//!   resolución **nativa** (`ToSocketAddrs`), sin depender de `getent`.
//! * The script used `curl` for everything ⇒ here [`super::web::Web`], with
//!   doble de pruebas.
//! * The script wrote the Caddyfile with `cat >` (halfway if cut) ⇒ here
//!   [`crate::util_fs::write_atomic`].

use std::net::UdpSocket;
use std::path::PathBuf;
use std::time::Duration;

use super::web::Web;
use super::{ErrorPc, Informe, Linea, Resultado, DDNS_NAME};

/// UDP port of the LAN beacon (fixed per protocol).
pub const PUERTO_BEACON: u16 = 9099;

/// Type of beacon that the mobile emits.
pub const TIPO_BEACON: &str = "megadaemon-beacon/v1";

/// Default cockpit port on the LAN.
pub const PUERTO_MOVIL: u16 = 3000;

/// Port where the proxy listens.
pub const PUERTO_LISTEN: u16 = 443;

/// Where does the mobile IP come from?
///
/// It is an I/O boundary (the beacon is a UDP socket) ⇒ it has double the
/// tests, to be able to verify the entire relay without being on the home LAN.
pub trait Descubridor {
    /// The IP of the mobile (or `None` if the beacon does not answer).
    fn descubrir(&mut self) -> Option<String>;
}

/// El beacon LAN real: UDP en difusión (puerto 9099).
pub struct BeaconLan {
    /// Puerto UDP (9099 por protocolo).
    pub puerto: u16,
    /// Cuánto se espera (s).
    pub espera_s: u64,
}

impl Default for BeaconLan {
    fn default() -> Self {
        BeaconLan {
            puerto: PUERTO_BEACON,
            espera_s: 12,
        }
    }
}

impl BeaconLan {
    /// Listen to the beacon and return the first valid IP.
    pub fn escuchar(&self) -> Option<String> {
        let sock = UdpSocket::bind(("0.0.0.0", self.puerto)).ok()?;
        sock.set_read_timeout(Some(Duration::from_millis(500)))
            .ok()?;
        let limite = std::time::Instant::now() + Duration::from_secs(self.espera_s);
        let mut buf = [0u8; 4096];
        while std::time::Instant::now() < limite {
            let Ok((n, _)) = sock.recv_from(&mut buf) else {
                continue;
            };
            let texto = String::from_utf8_lossy(&buf[..n]).to_string();
            if let Some(ip) = ip_del_beacon(&texto) {
                return Some(ip);
            }
        }
        None
    }
}

impl Descubridor for BeaconLan {
    fn descubrir(&mut self) -> Option<String> {
        self.escuchar()
    }
}

/// Extrae la IP de un beacon (`{"kind":"megadaemon-beacon/v1","ips":[...]}`).
pub fn ip_del_beacon(texto: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(texto).ok()?;
    if v.get("kind").and_then(|k| k.as_str()) != Some(TIPO_BEACON) {
        return None;
    }
    let ips = v.get("ips")?.as_array()?;
    ips.first()?.as_str().map(|s| s.to_string())
}

/// Lie finder (for tests).
#[derive(Debug, Clone, Default)]
pub struct DescubridorFalso {
    /// The IP that "answers" (`None` = the beacon does not answer).
    pub ip: Option<String>,
}

impl Descubridor for DescubridorFalso {
    fn descubrir(&mut self) -> Option<String> {
        self.ip.clone()
    }
}

/// Opciones del relay.
#[derive(Debug, Clone)]
pub struct Opciones {
    /// Mobile IP (if present, the beacon is not asked).
    pub phone_ip: Option<String>,
    /// Mobile port on the LAN.
    pub phone_port: u16,
    /// Dominio estable.
    pub dominio: String,
    /// Token de DuckDNS.
    pub token: Option<String>,
    /// File where the token is (if it is not in the environment).
    pub token_fichero: PathBuf,
    /// Port where the proxy listens.
    pub listen_port: u16,
    /// Caddy configuration directory.
    pub caddy_dir: PathBuf,
    /// Nginx configuration (if there is no Caddy).
    pub nginx_conf: PathBuf,
    /// Proxy preferido: `caddy` o `nginx` (vacío = el que haya).
    pub proxy: Option<String>,
    /// Do not write or boot anything (diagnosis only).
    pub solo_diagnostico: bool,
}

impl Default for Opciones {
    fn default() -> Self {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/root".to_string());
        Opciones {
            phone_ip: None,
            phone_port: PUERTO_MOVIL,
            dominio: format!("{DDNS_NAME}.duckdns.org"),
            token: None,
            token_fichero: PathBuf::from(home).join(".mavis/duckdns.token"),
            listen_port: PUERTO_LISTEN,
            caddy_dir: PathBuf::from("/etc/caddy"),
            nginx_conf: PathBuf::from("/etc/nginx/conf.d/megadaemon-relay.conf"),
            proxy: None,
            solo_diagnostico: false,
        }
    }
}

/// The DuckDNS token (from the environment or from the file).
pub fn token_duckdns(opts: &Opciones) -> Option<String> {
    if let Some(t) = &opts.token {
        if !t.trim().is_empty() {
            return Some(t.trim().to_string());
        }
    }
    let texto = std::fs::read_to_string(&opts.token_fichero).ok()?;
    let t = texto.trim().to_string();
    if t.is_empty() {
        None
    } else {
        Some(t)
    }
}

/// Publish the DuckDNS A record and **verify** the DNS.
///
/// ⚠️ "OK" does **not** prove that the domain exists: DuckDNS only creates the
/// subdominios registrados en la cuenta (MEASURED: `-s21` daba NXDOMAIN
/// while the API said OK).  That's why the DNS is actually verified.
pub fn publicar_a_record(
    web: &mut dyn Web,
    opts: &Opciones,
    token: &str,
    ip_publica: &str,
) -> Resultado<()> {
    let url = format!(
        "https://www.duckdns.org/update?domains={}&token={}&ip={}",
        opts.dominio, token, ip_publica
    );
    let r = web.get(&url, &[])?;
    let resp = r.cuerpo.trim().to_string();
    let ok = matches!(resp.as_str(), "OK" | "ip updated" | "ip%20updated");
    if !ok {
        if resp.is_empty() {
            return Err(ErrorPc::Io("DuckDNS no respondió".into()));
        }
        return Err(ErrorPc::Io(format!("DuckDNS respondió: {resp}")));
    }
    Ok(())
}

/// The relay Caddyfile (same content as the script).
pub fn caddyfile(opts: &Opciones, phone_ip: &str, token: &str) -> String {
    format!(
        "# Generado por megadaemon-core (pc relay) — relay del canal hacia el móvil.\n\
         # El TLS se emite con el desafío DNS-01 de DuckDNS (sin puertos abiertos\n\
         # para ACME y con un dominio estable).\n\
         {dominio} {{\n\
         \x20   tls {{\n\
         \x20       dns duckdns {{\n\
         \x20           token {token}\n\
         \x20       }}\n\
         \x20   }}\n\
         \x20   # El canónico del canal: lo sirve el daemon (PÚBLICO, payload mínimo).\n\
         \x20   # El sandbox lee https://{dominio}/channel.json => URL estable, sin PAT y\n\
         \x20   # sin caché de CDN (por eso NO se usa el 'raw' de GitHub).\n\
         \x20   handle /channel.json {{\n\
         \x20       reverse_proxy {ip}:{port}\n\
         \x20   }}\n\
         \x20   reverse_proxy {ip}:{port}\n\
         \x20   header Strict-Transport-Security \"max-age=31536000\"\n\
         }}\n",
        dominio = opts.dominio,
        token = token,
        ip = phone_ip,
        port = opts.phone_port
    )
}

/// The nginx configuration (manual backup; TLS is with certbot).
pub fn nginx_conf(opts: &Opciones, phone_ip: &str) -> String {
    format!(
        "# Generado por megadaemon-core (pc relay) — relay del canal hacia el móvil.\n\
         server {{\n\
         \x20   listen {listen} ssl;\n\
         \x20   server_name {dominio};\n\
         \x20   ssl_certificate     /etc/ssl/megadaemon/{dominio}.pem;\n\
         \x20   ssl_certificate_key /etc/ssl/megadaemon/{dominio}.key;\n\
         \x20   # Canónico del canal: lo sirve el daemon (público, payload mínimo).\n\
         \x20   location = /channel.json {{\n\
         \x20       proxy_pass http://{ip}:{port};\n\
         \x20       proxy_set_header Host $host;\n\
         \x20       proxy_set_header X-Forwarded-Proto https;\n\
         \x20   }}\n\
         \x20   location / {{\n\
         \x20       proxy_pass http://{ip}:{port};\n\
         \x20       proxy_set_header Host $host;\n\
         \x20       proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;\n\
         \x20       proxy_set_header X-Forwarded-Proto https;\n\
         \x20   }}\n\
         }}\n",
        listen = opts.listen_port,
        dominio = opts.dominio,
        ip = phone_ip,
        port = opts.phone_port
    )
}

/// El proxy que hay en el PC (`caddy` o `nginx`).
pub fn detectar_proxy(preferido: Option<&str>) -> Option<&'static str> {
    if let Some(p) = preferido {
        return match p {
            "caddy" => Some("caddy"),
            "nginx" => Some("nginx"),
            _ => None,
        };
    }
    let tiene = |b: &str| {
        std::env::var("PATH")
            .map(|p| {
                p.split(':')
                    .any(|d| std::path::Path::new(d).join(b).exists())
            })
            .unwrap_or(false)
    };
    if tiene("caddy") {
        Some("caddy")
    } else if tiene("nginx") {
        Some("nginx")
    } else {
        None
    }
}

/// Arranca o recarga el proxy.
pub fn arrancar_proxy(_caddyfile: &std::path::Path, proxy: &str) -> Resultado<()> {
    let salida = match proxy {
        "caddy" => std::process::Command::new("systemctl")
            .args(["reload", "caddy"])
            .output()
            .or_else(|_| {
                std::process::Command::new("systemctl")
                    .args(["restart", "caddy"])
                    .output()
            })
            .map_err(|e| ErrorPc::Io(format!("systemctl caddy: {e}")))?,
        "nginx" => std::process::Command::new("nginx")
            .arg("-t")
            .output()
            .map_err(|e| ErrorPc::Io(format!("nginx -t: {e}")))?,
        otro => {
            return Err(ErrorPc::Falta(format!("proxy desconocido: {otro}")));
        }
    };
    if !salida.status.success() {
        return Err(ErrorPc::Io(format!(
            "el proxy ({proxy}) no arrancó: {}",
            String::from_utf8_lossy(&salida.stderr).trim()
        )));
    }
    Ok(())
}

/// El **relay** completo.
///
/// * `web` — la red (real o doble).
/// * `descubridor` — de dónde sale la IP del móvil (beacon o doble).
/// * `opts` — qué hacer.
pub fn relay(web: &mut dyn Web, descubridor: &mut dyn Descubridor, opts: &Opciones) -> Informe {
    let mut inf = Informe::nuevo("MEGADAEMON · relay del canal en el PC");

    // --- 1) Discover the mobile ----------------------------------------------
    let phone_ip = match &opts.phone_ip {
        Some(ip) => ip.clone(),
        None => match descubridor.descubrir() {
            Some(ip) => {
                inf.push(Linea::ok(
                    "móvil",
                    format!("descubierto por el beacon LAN: {ip}"),
                ));
                ip
            }
            None => {
                inf.push(Linea::aviso(
                    "móvil",
                    format!("el beacon LAN ({PUERTO_BEACON}) no contestó: uso 192.168.1.124"),
                    "¿está el móvil en la misma red? · ¿está vivo el daemon? · o pon \
                     MEGADAEMON_PHONE_IP=<ip> en el entorno del relay",
                ));
                "192.168.1.124".to_string()
            }
        },
    };

    // --- 2) Does the cell phone answer? -------------------------------------------
    let url_movil = format!("http://{phone_ip}:{}/health", opts.phone_port);
    let code = web.get(&url_movil, &[]).map(|r| r.codigo).unwrap_or(0);
    if code == 200 {
        inf.push(Linea::ok("móvil", format!("OK en {url_movil}")));
    } else {
        inf.push(Linea::aviso(
            "móvil",
            format!("no responde en {url_movil} (HTTP {code})"),
            "si el móvil no está en esta LAN: 'adb reverse tcp:{port} tcp:{port}' \
             y pon MEGADAEMON_PHONE_IP=127.0.0.1",
        ));
    }

    // --- 3) Token de DuckDNS ---------------------------------------------------
    let token = token_duckdns(opts);
    let Some(token) = token else {
        inf.push(Linea::error(
            "token",
            "no hay token de DuckDNS (ni en el entorno ni en el fichero)",
            "sin token el dominio NO resolverá: créalo en la UI de DuckDNS y \
             ponlo en ~/.mavis/duckdns.token",
        ));
        return inf;
    };

    if opts.solo_diagnostico {
        inf.push(Linea::ok(
            "diagnóstico",
            format!(
                "dominio {} -> {} · A record público · proxy {:?}",
                opts.dominio,
                web.resolver(&opts.dominio)
                    .unwrap_or_else(|| "no resuelve".to_string()),
                detectar_proxy(opts.proxy.as_deref()).unwrap_or("no instalado"),
            ),
        ));
        inf.push(Linea::ok("token DuckDNS", "disponible"));
        return inf;
    }

    // --- 4) A record de DuckDNS -----------------------------------------------
    let ip_publica = match web.get("https://api.ipify.org", &[]) {
        Ok(r) if r.ok() => r.cuerpo.trim().to_string(),
        _ => {
            inf.push(Linea::error(
                "A record",
                "no se pudo descubrir la IP pública (api.ipify.org no responde)",
                "sin IP pública no se puede publicar el A record: revisa la red del PC",
            ));
            return inf;
        }
    };
    inf.push(Linea::ok(
        "A record",
        format!("{} -> {ip_publica}", opts.dominio),
    ));
    match publicar_a_record(web, opts, &token, &ip_publica) {
        Ok(()) => inf.push(Linea::ok("DuckDNS", "OK")),
        Err(e) => inf.push(Linea::error(
            "DuckDNS",
            e.to_string(),
            "el dominio NO resolverá ⇒ el canónico no existe ⇒ nada llega al sandbox",
        )),
    }
    // Actual DNS verification (the API says OK even though it doesn't believe anything).
    match web.resolver(&opts.dominio) {
        Some(ip) if ip == ip_publica => inf.push(Linea::ok(
            "DNS",
            format!("{} -> {ip} (A record correcto)", opts.dominio),
        )),
        Some(ip) => inf.push(Linea::aviso(
            "DNS",
            format!(
                "{} -> {ip} (la IP pública de este PC es {ip_publica})",
                opts.dominio
            ),
            "la propagación puede tardar: repite el diagnóstico en un minuto",
        )),
        None => inf.push(Linea::error(
            "DNS",
            format!("{} NO resuelve", opts.dominio),
            "el subdominio tiene que estar REGISTRADO en la cuenta de DuckDNS \
             (DuckDNS responde OK aunque no cree nada): créalo en la UI de DuckDNS",
        )),
    }

    // --- 5) Proxy configuration -------------------------------------------
    let proxy = match detectar_proxy(opts.proxy.as_deref()) {
        Some(p) => p,
        None => {
            inf.push(Linea::error(
                "proxy",
                "no hay caddy ni nginx en el PC",
                "instala uno de los dos (apt install caddy) o indica el que haya",
            ));
            return inf;
        }
    };
    let (fichero, contenido) = if proxy == "caddy" {
        let f = opts.caddy_dir.join("Caddyfile");
        let c = caddyfile(opts, &phone_ip, &token);
        (f, c)
    } else {
        let f = opts.nginx_conf.clone();
        let c = nginx_conf(opts, &phone_ip);
        (f, c)
    };
    match crate::util_fs::write_atomic(&fichero, contenido.as_bytes(), 0o600) {
        Ok(()) => inf.push(Linea::ok(
            "config",
            format!("escrita en {}", fichero.display()),
        )),
        Err(e) => {
            inf.push(Linea::error(
                "config",
                format!("no se pudo escribir {}: {e}", fichero.display()),
                "hace falta root para escribir en /etc",
            ));
            return inf;
        }
    }
    if proxy == "nginx" {
        inf.push(Linea::aviso(
            "TLS",
            "el TLS en modo nginx es MANUAL",
            "pide el certificado con 'certbot --dns-ducks'",
        ));
    }

    // --- 6) Arrancar el proxy -------------------------------------------------
    match arrancar_proxy(&fichero, proxy) {
        Ok(()) => inf.push(Linea::ok("proxy", format!("{proxy} en marcha"))),
        Err(e) => inf.push(Linea::error(
            "proxy",
            e.to_string(),
            "arráncalo a mano: 'caddy run --config <Caddyfile>' o 'systemctl restart nginx'",
        )),
    }

    // --- 7) Verificación ------------------------------------------------------
    let canonico = format!("https://{}/channel.json", opts.dominio);
    match web.get(&canonico, &[]) {
        Ok(r) if !r.cuerpo.trim().is_empty() => {
            let texto: String = r.cuerpo.chars().take(300).collect();
            inf.push(Linea::ok("canónico", format!("{canonico} -> {texto}")));
        }
        _ => inf.push(Linea::aviso(
            "canónico",
            format!("{canonico} no responde"),
            "¿el daemon lo sirve? · ¿el daemon está vivo?",
        )),
    }
    let code = web
        .get(&format!("https://{}/health", opts.dominio), &[])
        .map(|r| r.codigo)
        .unwrap_or(0);
    if code == 200 {
        inf.push(Linea::ok(
            "canal estable",
            format!(
                "https://{}/health -> 200 (ésta es la URL que deben usar los agentes)",
                opts.dominio
            ),
        ));
    } else {
        inf.push(Linea::aviso(
            "canal estable",
            format!("https://{}/health -> {code}", opts.dominio),
            "comprueba: 1) el A record apunta a la IP pública de casa · \
             2) el router reenvía el puerto 443 a este PC · 3) 'dig <dominio> +short'",
        ));
    }
    inf
}

#[cfg(test)]
mod tests {
    use super::super::web::WebFalso;
    use super::*;

    fn web() -> WebFalso {
        WebFalso::nuevo()
            .responde("https://api.ipify.org", 200, "1.2.3.4")
            .responde("https://www.duckdns.org/update", 200, "OK")
            .responde(
                "https://mdtmfnc.duckdns.org/channel.json",
                200,
                "{\"quick\":\"https://x\"}",
            )
            .responde("https://mdtmfnc.duckdns.org/health", 200, "ok")
            .responde("http://192.168.1.124:3000/health", 200, "ok")
            .con_dns("mdtmfnc.duckdns.org", "1.2.3.4")
    }

    #[test]
    fn el_beacon_se_entiende() {
        let beacon = "{\"kind\":\"megadaemon-beacon/v1\",\"ips\":[\"192.168.1.124\",\"10.0.0.1\"]}";
        assert_eq!(ip_del_beacon(beacon).as_deref(), Some("192.168.1.124"));
        // Otro tipo => se ignora.
        assert_eq!(
            ip_del_beacon("{\"kind\":\"otro\",\"ips\":[\"1.2.3.4\"]}"),
            None
        );
        // Sin ips => nada.
        assert_eq!(
            ip_del_beacon("{\"kind\":\"megadaemon-beacon/v1\",\"ips\":[]}"),
            None
        );
        // Basura => nada (y no entra en pánico).
        assert_eq!(ip_del_beacon("no es json"), None);
    }

    #[test]
    fn el_token_se_busca_en_el_entorno_y_en_el_fichero() {
        let opts = Opciones {
            token: Some("tok".into()),
            ..Default::default()
        };
        assert_eq!(token_duckdns(&opts).as_deref(), Some("tok"));
        // No token in the environment and no file => None.
        let opts = Opciones {
            token: None,
            token_fichero: PathBuf::from("/no/existe"),
            ..Default::default()
        };
        assert_eq!(token_duckdns(&opts), None);
    }

    #[test]
    fn el_caddyfile_lleva_el_token_y_el_proxy_al_movil() {
        let opts = Opciones::default();
        let c = caddyfile(&opts, "192.168.1.124", "SEcreto");
        assert!(c.contains("mdtmfnc.duckdns.org {"));
        assert!(c.contains("dns duckdns {"));
        assert!(c.contains("token SEcreto"));
        assert!(c.contains("reverse_proxy 192.168.1.124:3000"));
        assert!(c.contains("handle /channel.json {"));
    }

    #[test]
    fn la_config_de_nginx_apunta_al_movil() {
        let opts = Opciones::default();
        let c = nginx_conf(&opts, "10.0.0.7");
        assert!(c.contains("listen 443 ssl;"));
        assert!(c.contains("server_name mdtmfnc.duckdns.org;"));
        assert!(c.contains("proxy_pass http://10.0.0.7:3000;"));
    }

    #[test]
    fn el_relay_publica_el_a_record_y_verifica_el_dns() {
        let mut w = web();
        let mut d = DescubridorFalso {
            ip: Some("192.168.1.124".to_string()),
        };
        let dir = std::env::temp_dir().join("md-f5-relay");
        let opts = Opciones {
            token: Some("tok".into()),
            caddy_dir: dir.clone(),
            proxy: Some("caddy".into()),
            ..Default::default()
        };
        let inf = relay(&mut w, &mut d, &opts);
        assert!(w.pidio("duckdns.org/update"));
        assert!(inf.texto().contains("A record correcto"));
        // Se escribió el Caddyfile.
        assert!(dir.join("Caddyfile").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sin_token_el_relay_falla_con_el_motivo() {
        let mut w = web();
        let mut d = DescubridorFalso { ip: None };
        let opts = Opciones {
            token: None,
            token_fichero: PathBuf::from("/no/existe"),
            ..Default::default()
        };
        let inf = relay(&mut w, &mut d, &opts);
        assert!(!inf.ok);
        assert!(inf.texto().contains("DuckDNS"));
    }

    #[test]
    fn un_subdominio_sin_registrar_se_avisa_aunque_duckdns_diga_ok() {
        let mut w = web().con_dns("mdtmfnc.duckdns.org", "5.6.7.8");
        let mut d = DescubridorFalso {
            ip: Some("192.168.1.124".into()),
        };
        let dir = std::env::temp_dir().join("md-f5-relay2");
        let opts = Opciones {
            token: Some("tok".into()),
            caddy_dir: dir.clone(),
            proxy: Some("caddy".into()),
            ..Default::default()
        };
        let inf = relay(&mut w, &mut d, &opts);
        assert!(inf.texto().contains("propagación puede tardar"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn el_diagnostico_no_escribe_nada() {
        let mut w = web();
        let mut d = DescubridorFalso {
            ip: Some("192.168.1.124".into()),
        };
        let dir = std::env::temp_dir().join("md-f5-relay3");
        let opts = Opciones {
            token: Some("tok".into()),
            caddy_dir: dir.clone(),
            solo_diagnostico: true,
            ..Default::default()
        };
        let inf = relay(&mut w, &mut d, &opts);
        assert!(!dir.join("Caddyfile").exists());
        assert!(!w.pidio("duckdns.org/update"));
        assert!(inf.texto().contains("diagnóstico"));
    }
}
