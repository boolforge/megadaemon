// ! The HTTP probe: a tiny trait so the diagnostics and the test
// ! of the binary can be exercised WITHOUT the network.

use std::time::Duration;

// / The answer of a probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    // /The HTTP status.
    pub status: u16,
    // / The body of the answer.
    pub body: String,
}

// / Something that answers a GET.
pub trait Probe {
    /// Asks for `url` and waits at most `timeout`.
    fn get(&self, url: &str, timeout: Duration) -> Result<Reply, String>;
}

// / The probe that speaks HTTP (the real one).
#[derive(Debug, Clone, Default)]
pub struct HttpProbe;

impl HttpProbe {
    // / A probe that speaks HTTP.
    pub fn new() -> HttpProbe {
        HttpProbe
    }
}

impl Probe for HttpProbe {
    fn get(&self, url: &str, timeout: Duration) -> Result<Reply, String> {
        let agent = crate::net::agent(timeout);
        let response = agent
            .get(url)
            .call()
            .map_err(|e| format!("GET {url}: {e}"))?;
        let status = response.status().as_u16();
        let mut body = response.into_body();
        let text = body
            .read_to_string()
            .map_err(|e| format!("read {url}: {e}"))?;
        Ok(Reply { status, body: text })
    }
}
