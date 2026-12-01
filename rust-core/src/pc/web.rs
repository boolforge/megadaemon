//! `pc/web` — LA FRONTERA DE E/S DE RED (HTTP + DNS) DEL TOOLING DEL PC.
//!
//! El tooling del PC habla con internet de dos maneras:
//!
//! * el **relay** publica el A record de DuckDNS y verifica el canal por el
//!   dominio estable;
//! * el **conector** habla el MCP (JSON-RPC) con la instancia del móvil;
//! * la **recuperación** verifica el A record por DoH y `/health` por el
//!   dominio.
//!
//! En el sandbox la red de salida está filtrada ⇒ todo eso tiene que poder
//! verificarse con un doble.  Por eso la red también está detrás de un trait.
//!
//! MEASURED (2026-11-23): desde el sandbox **no** se puede publicar el A record
//! de DuckDNS (la API pone la IP de QUIEN LLAMA ⇒ apuntaría al NAT del
//! datacenter).  El relay se ejecuta **en el PC de casa**, que sí tiene la IP
//! pública buena.

use std::collections::BTreeMap;
use std::time::Duration;

use super::{ErrorPc, Resultado};

/// Respuesta HTTP (lo justo: código y cuerpo).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Respuesta {
    /// Código HTTP (0 = no hubo respuesta).
    pub codigo: u16,
    /// Cuerpo de la respuesta (texto, UTF-8 con pérdida).
    pub cuerpo: String,
    /// Cuerpo **exacto** (bytes): lo que se verifica por hash.
    pub bytes: Vec<u8>,
}

impl Respuesta {
    /// Respuesta con código y cuerpo de texto.
    pub fn nueva(codigo: u16, cuerpo: &str) -> Respuesta {
        Respuesta {
            codigo,
            cuerpo: cuerpo.to_string(),
            bytes: cuerpo.as_bytes().to_vec(),
        }
    }

    /// Respuesta con código y bytes exactos.
    pub fn con_bytes(codigo: u16, bytes: Vec<u8>) -> Respuesta {
        Respuesta {
            codigo,
            cuerpo: String::from_utf8_lossy(&bytes).to_string(),
            bytes,
        }
    }

    /// ¿Fue un 2xx?
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.codigo)
    }
}

/// La frontera de red.
pub trait Web {
    /// `GET` con cabeceras extra (nombre, valor).
    fn get(&mut self, url: &str, cabeceras: &[(String, String)]) -> Resultado<Respuesta>;

    /// `POST` con cuerpo y cabeceras extra.
    fn post(
        &mut self,
        url: &str,
        cuerpo: &str,
        cabeceras: &[(String, String)],
    ) -> Resultado<Respuesta>;

    /// `PUT` con cuerpo **binario** y cabeceras extra.
    ///
    /// Lo necesita la subida por trozos a Drive (sesión reanudable): el
    /// cuerpo son bytes, no texto.
    fn put(
        &mut self,
        url: &str,
        cuerpo: &[u8],
        cabeceras: &[(String, String)],
    ) -> Resultado<Respuesta>;

    /// Resuelve un nombre de host a una IP (la primera que exista).
    ///
    /// MEASURED: el guion `relay-pc.sh` usaba `getent hosts`; aquí es la
    /// resolución nativa de la biblioteca estándar (mismo resultado, sin
    /// depender de `getent`, que no está en todos los sistemas).
    fn resolver(&mut self, host: &str) -> Option<String> {
        use std::net::ToSocketAddrs;
        match (host, 0u16).to_socket_addrs() {
            Ok(mut it) => it.next().map(|a| a.ip().to_string()),
            Err(_) => None,
        }
    }
}

// ========================================================================= //
// Implementación real: `ureq` (el mismo que usa el resto del crate)
// ========================================================================= //

/// Cliente HTTP real (TLS con `rustls`, como el resto del crate).
pub struct WebUreq {
    timeout_s: u64,
}

impl WebUreq {
    /// Cliente con el timeout por defecto (15 s).
    pub fn nuevo() -> WebUreq {
        WebUreq { timeout_s: 15 }
    }

    /// Cliente con timeout propio.
    pub fn con_timeout(timeout_s: u64) -> WebUreq {
        WebUreq { timeout_s }
    }

    fn agente(&self) -> ureq::Agent {
        let cfg = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(self.timeout_s)))
            .timeout_connect(Some(Duration::from_secs(self.timeout_s.min(10))))
            .http_status_as_error(false)
            .build();
        ureq::Agent::new_with_config(cfg)
    }
}

impl Default for WebUreq {
    fn default() -> Self {
        WebUreq::nuevo()
    }
}

impl Web for WebUreq {
    fn get(&mut self, url: &str, cabeceras: &[(String, String)]) -> Resultado<Respuesta> {
        let mut req = self.agente().get(url);
        for (k, v) in cabeceras {
            req = req.header(k.as_str(), v.as_str());
        }
        match req.call() {
            Ok(resp) => {
                let codigo = resp.status().as_u16();
                let bytes = resp.into_body().read_to_vec().unwrap_or_default();
                Ok(Respuesta::con_bytes(codigo, bytes))
            }
            Err(ureq::Error::StatusCode(c)) => Ok(Respuesta::nueva(c, "")),
            Err(e) => Err(ErrorPc::Io(format!("GET {url}: {e}"))),
        }
    }

    fn post(
        &mut self,
        url: &str,
        cuerpo: &str,
        cabeceras: &[(String, String)],
    ) -> Resultado<Respuesta> {
        let mut req = self.agente().post(url);
        for (k, v) in cabeceras {
            req = req.header(k.as_str(), v.as_str());
        }
        match req.send(cuerpo) {
            Ok(resp) => {
                let codigo = resp.status().as_u16();
                let bytes = resp.into_body().read_to_vec().unwrap_or_default();
                Ok(Respuesta::con_bytes(codigo, bytes))
            }
            Err(ureq::Error::StatusCode(c)) => Ok(Respuesta::nueva(c, "")),
            Err(e) => Err(ErrorPc::Io(format!("POST {url}: {e}"))),
        }
    }

    fn put(
        &mut self,
        url: &str,
        cuerpo: &[u8],
        cabeceras: &[(String, String)],
    ) -> Resultado<Respuesta> {
        let mut req = self.agente().put(url);
        for (k, v) in cabeceras {
            req = req.header(k.as_str(), v.as_str());
        }
        match req.send(cuerpo) {
            Ok(resp) => {
                let codigo = resp.status().as_u16();
                let bytes = resp.into_body().read_to_vec().unwrap_or_default();
                Ok(Respuesta::con_bytes(codigo, bytes))
            }
            Err(ureq::Error::StatusCode(c)) => Ok(Respuesta::nueva(c, "")),
            Err(e) => Err(ErrorPc::Io(format!("PUT {url}: {e}"))),
        }
    }
}

// ========================================================================= //
// El DOBLE DE PRUEBAS
// ========================================================================= //

/// Red de mentira: responde por URL y **graba** las peticiones.
///
/// Se responde por **prefijo** de URL, que es como se escriben las URLs de
/// estos guiones (`https://mdtmfnc.duckdns.org/channel.json` empieza por
/// `https://mdtmfnc.duckdns.org`).
#[derive(Debug, Clone, Default)]
pub struct WebFalso {
    reglas: Vec<(String, Respuesta)>,
    defecto: Respuesta,
    /// Peticiones registradas (método + URL).
    pub llamadas: Vec<String>,
    /// Respuestas de DNS (host → IP).
    pub dns: BTreeMap<String, String>,
}

impl WebFalso {
    /// Red falsa vacía (todo responde 404).
    pub fn nuevo() -> WebFalso {
        WebFalso {
            reglas: Vec::new(),
            defecto: Respuesta::nueva(404, ""),
            llamadas: Vec::new(),
            dns: BTreeMap::new(),
        }
    }

    /// Responde `codigo`/`cuerpo` a cualquier URL que empiece por `prefijo`.
    pub fn responde(mut self, prefijo: &str, codigo: u16, cuerpo: &str) -> WebFalso {
        self.reglas
            .push((prefijo.to_string(), Respuesta::nueva(codigo, cuerpo)));
        self
    }

    /// Respuesta por defecto.
    pub fn por_defecto(mut self, codigo: u16, cuerpo: &str) -> WebFalso {
        self.defecto = Respuesta::nueva(codigo, cuerpo);
        self
    }

    /// Declara a qué IP resuelve un host.
    pub fn con_dns(mut self, host: &str, ip: &str) -> WebFalso {
        self.dns.insert(host.to_string(), ip.to_string());
        self
    }

    /// Las peticiones registradas.
    pub fn llamadas(&self) -> &[String] {
        &self.llamadas
    }

    /// ¿Se pidió algo que contenga `aguja`?
    pub fn pidio(&self, aguja: &str) -> bool {
        self.llamadas.iter().any(|c| c.contains(aguja))
    }

    fn buscar(&self, url: &str) -> Respuesta {
        for (prefijo, r) in &self.reglas {
            if url.starts_with(prefijo.as_str()) {
                return r.clone();
            }
        }
        self.defecto.clone()
    }
}

impl Web for WebFalso {
    fn get(&mut self, url: &str, cabeceras: &[(String, String)]) -> Resultado<Respuesta> {
        self.llamadas.push(format!("GET {url}"));
        let _ = cabeceras;
        Ok(self.buscar(url))
    }

    fn post(
        &mut self,
        url: &str,
        cuerpo: &str,
        cabeceras: &[(String, String)],
    ) -> Resultado<Respuesta> {
        self.llamadas.push(format!("POST {url} {cuerpo}"));
        let _ = cabeceras;
        Ok(self.buscar(url))
    }

    fn put(
        &mut self,
        url: &str,
        cuerpo: &[u8],
        cabeceras: &[(String, String)],
    ) -> Resultado<Respuesta> {
        self.llamadas
            .push(format!("PUT {url} ({} B)", cuerpo.len()));
        let _ = cabeceras;
        Ok(self.buscar(url))
    }

    fn resolver(&mut self, host: &str) -> Option<String> {
        self.llamadas.push(format!("DNS {host}"));
        self.dns.get(host).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_web_falsa_responde_por_prefijo() {
        let mut w = WebFalso::nuevo()
            .responde(
                "https://mdtmfnc.duckdns.org/channel.json",
                200,
                "{\"quick\":\"x\"}",
            )
            .por_defecto(404, "");
        let r = w
            .get("https://mdtmfnc.duckdns.org/channel.json", &[])
            .expect("get");
        assert_eq!(r.codigo, 200);
        assert!(r.ok());
        let r = w.get("https://otro.example/", &[]).expect("get");
        assert_eq!(r.codigo, 404);
        assert!(w.pidio("channel.json"));
    }

    #[test]
    fn el_dns_falso_solo_resuelve_lo_declarado() {
        let mut w = WebFalso::nuevo().con_dns("mdtmfnc.duckdns.org", "1.2.3.4");
        assert_eq!(
            w.resolver("mdtmfnc.duckdns.org"),
            Some("1.2.3.4".to_string())
        );
        assert_eq!(w.resolver("no.existe.example"), None);
    }
}
