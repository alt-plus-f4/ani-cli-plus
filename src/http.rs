//! HTTP on one shared agent (rustls, gzip, connection reuse). Every call has its own timeout; failures come back
//! as Err with a short reason instead of panicking.

use serde_json::Value;
use std::io::Read;
use std::sync::OnceLock;
use std::time::Duration;

fn agent() -> &'static ureq::Agent {
    static A: OnceLock<ureq::Agent> = OnceLock::new();
    A.get_or_init(|| ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(8)).redirects(10).user_agent(crate::config::AGENT).build())
}

pub struct Resp {
    pub status: u16,
    pub body: String,
    pub url: String,
    /// the whole file's size, also after a Range request (Content-Range, else Content-Length)
    pub size: Option<u64>,
}

impl Resp {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

pub struct Req {
    r: ureq::Request,
    limit: Option<u64>,
}

pub fn get(url: &str) -> Req {
    Req { r: agent().get(url).timeout(Duration::from_secs(15)), limit: None }
}

pub fn request(method: &str, url: &str) -> Req {
    Req { r: agent().request(method, url).timeout(Duration::from_secs(15)), limit: None }
}

impl Req {
    pub fn header(mut self, k: &str, v: &str) -> Self {
        if !v.is_empty() {
            self.r = self.r.set(k, v);
        }
        self
    }
    pub fn ua(self, v: &str) -> Self {
        self.header("User-Agent", v)
    }
    pub fn referer(self, v: &str) -> Self {
        self.header("Referer", v)
    }
    pub fn timeout(mut self, secs: f64) -> Self {
        self.r = self.r.timeout(Duration::from_secs_f64(secs));
        self
    }
    /// only the first `n` bytes (a Range request, and reading stops there)
    pub fn range(mut self, n: u64) -> Self {
        self.r = self.r.set("Range", &format!("bytes=0-{}", n - 1));
        self.limit = Some(n);
        self
    }
    pub fn query(mut self, k: &str, v: &str) -> Self {
        self.r = self.r.query(k, v);
        self
    }

    fn finish(res: Result<ureq::Response, ureq::Error>, limit: Option<u64>) -> Result<Resp, String> {
        let resp = match res {
            Ok(r) => r,
            Err(ureq::Error::Status(_, r)) => r,
            Err(e) => return Err(short(&e)),
        };
        let status = resp.status();
        let url = resp.get_url().to_string();
        let size = resp.header("Content-Range").and_then(|r| r.rsplit('/').next()?.trim().parse().ok()).or_else(|| resp.header("Content-Length")?.trim().parse().ok());
        let mut buf = Vec::new();
        let reader = resp.into_reader();
        let read = match limit {
            Some(n) => reader.take(n).read_to_end(&mut buf),
            None => reader.take(64 << 20).read_to_end(&mut buf),
        };
        // a body cut off midway is an error, not a short answer (JSON from it read as "doesn't have it"). With a
        // limit (range probes) a partial body is what was asked for
        if read.is_err() && (buf.is_empty() || limit.is_none()) {
            return Err("connection dropped".into());
        }
        Ok(Resp { status, body: String::from_utf8_lossy(&buf).into_owned(), url, size })
    }

    pub fn send(self) -> Result<Resp, String> {
        let l = self.limit;
        Self::finish(self.r.call(), l)
    }
    pub fn send_json(self, body: &Value) -> Result<Resp, String> {
        let l = self.limit;
        Self::finish(self.r.set("Content-Type", "application/json").send_string(&body.to_string()), l)
    }
    pub fn send_body(self, body: &str) -> Result<Resp, String> {
        let l = self.limit;
        Self::finish(self.r.send_string(body), l)
    }
    pub fn send_form(self, pairs: &[(&str, &str)]) -> Result<Resp, String> {
        let l = self.limit;
        Self::finish(self.r.send_form(pairs), l)
    }
    /// the raw body (images) when the request answered 2xx with something in it
    pub fn bytes(self) -> Option<Vec<u8>> {
        let resp = self.r.call().ok()?;
        if !(200..300).contains(&resp.status()) {
            return None;
        }
        let mut buf = Vec::new();
        resp.into_reader().take(16 << 20).read_to_end(&mut buf).ok()?;
        (!buf.is_empty()).then_some(buf)
    }
    /// the body when the request answered 2xx with something in it
    pub fn text(self) -> Option<String> {
        self.send().ok().filter(|r| r.ok() && !r.body.is_empty()).map(|r| r.body)
    }
    pub fn json(self) -> Value {
        self.send().map(|r| r.json()).unwrap_or(Value::Null)
    }
}

fn short(e: &ureq::Error) -> String {
    let s = e.to_string();
    s.split(':').next_back().unwrap_or(&s).trim().to_string()
}
