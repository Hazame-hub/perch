//! « Commande terminée » : un petit serveur à part (127.0.0.1:47822 par défaut) qui n'accepte QUE
//!   POST /notify  ← {"cmd":"cargo build","code":0,"secs":95,"host":"devbox"}
//!   POST /pipeline ← {"name":"deploy","status":"running","stages":[{"name":"build","status":"success"}],"url"?,"id"?}
//! Prévu pour être transféré vers une machine distante (RemoteForward de SSH) sans exposer la relève du
//! planner (port 47821). Même garde que le serveur principal : hôte local + en-tête X-WLP: 1 (une page web
//! ne peut donc pas l'appeler). Texte tronqué, au plus 10 alertes par minute.
use serde_json::json;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const DEFAULT_PORT: u16 = 47822;

#[derive(Clone, Debug, PartialEq)]
pub struct Notice { pub cmd: String, pub code: Option<i64>, pub secs: Option<i64>, pub host: Option<String> }

impl Notice {
    pub fn ok(&self) -> bool { self.code.is_none_or(|c| c == 0) }
    /// « Terminé · cargo build · 1:35 · devbox » / « Échec (101) · cargo test ».
    pub fn text(&self) -> String {
        let mut t = if self.ok() { format!("Terminé · {}", self.cmd) } else { format!("Échec ({}) · {}", self.code.unwrap_or(1), self.cmd) };
        if let Some(s) = self.secs.filter(|s| *s > 0) { t += &format!(" · {}:{:02}", s / 60, s % 60); }
        if let Some(h) = &self.host { t += &format!(" · {h}"); }
        t
    }
}

fn clean(s: &str, max: usize) -> String {
    let t: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > max { format!("{}…", t.chars().take(max - 1).collect::<String>()) } else { t }
}

/// Lit le corps JSON ; None si inutilisable.
pub fn parse(body: &[u8]) -> Option<Notice> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    let cmd = clean(v["cmd"].as_str()?, 60);
    if cmd.is_empty() { return None; }
    let host = v["host"].as_str().map(|h| clean(h, 24)).filter(|h| !h.is_empty());
    Some(Notice { cmd, code: v["code"].as_i64(), secs: v["secs"].as_i64().map(|s| s.clamp(0, 30 * 86_400)), host })
}

#[derive(Clone, Default)]
pub struct Notices { inner: Arc<Mutex<(VecDeque<Notice>, VecDeque<Instant>)>>, pipes: Arc<Mutex<VecDeque<super::comps::Pipeline>>> }

impl Notices {
    /// Ajoute si la limite (10 par minute) le permet.
    pub fn push(&self, n: Notice) -> bool {
        let mut g = self.inner.lock().unwrap();
        let now = Instant::now();
        while g.1.front().is_some_and(|t| now.duration_since(*t) > Duration::from_secs(60)) { g.1.pop_front(); }
        if g.1.len() >= 10 { return false; }
        g.1.push_back(now);
        g.0.push_back(n);
        true
    }
    pub fn pop(&self) -> Option<Notice> { self.inner.lock().unwrap().0.pop_front() }
    /// Mise à jour de pipeline (pas de limite : un script en envoie une par étape ; 50 en attente au plus).
    pub fn push_pipe(&self, p: super::comps::Pipeline) { let mut q = self.pipes.lock().unwrap(); if q.len() < 50 { q.push_back(p); } }
    pub fn pop_pipe(&self) -> Option<super::comps::Pipeline> { self.pipes.lock().unwrap().pop_front() }
}

fn host_ok(h: Option<&str>) -> bool {
    let Some(h) = h else { return false };
    let name = h.rsplit_once(':').map(|(n, p)| if p.chars().all(|c| c.is_ascii_digit()) { n } else { h }).unwrap_or(h);
    matches!(name.to_ascii_lowercase().as_str(), "127.0.0.1" | "localhost" | "[::1]")
}

pub fn start(port: u16, notices: Notices, wake: impl Fn() + Send + Sync + 'static) -> std::io::Result<SocketAddr> {
    let l = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    let addr = l.local_addr()?;
    let wake = Arc::new(wake);
    std::thread::Builder::new().name("perch-notify".into()).spawn(move || {
        for s in l.incoming().flatten() {
            let (n, w) = (notices.clone(), wake.clone());
            let _ = std::thread::spawn(move || { if handle(s, &n) { w(); } });
        }
    })?;
    Ok(addr)
}

fn handle(s: TcpStream, n: &Notices) -> bool {
    let reply = |mut s: &TcpStream, code: u16, body: serde_json::Value| {
        let b = body.to_string();
        let _ = write!(s, "HTTP/1.1 {code} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", if code == 200 { "OK" } else { "Refused" }, b.len());
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    let Ok(c) = s.try_clone() else { return false };
    let mut r = BufReader::new(c);
    let mut line = String::new();
    if r.read_line(&mut line).is_err() { return false; }
    let mut it = line.split_whitespace();
    let (method, path) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
    let (mut host, mut xwlp, mut origin, mut len) = (None, None, None, 0usize);
    for _ in 0..64 {
        let mut h = String::new();
        if r.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() { break; }
        if let Some((k, v)) = h.split_once(':') {
            let v = v.trim().to_string();
            match k.trim().to_ascii_lowercase().as_str() { "host" => host = Some(v), "x-wlp" => xwlp = Some(v), "origin" => origin = Some(v), "content-length" => len = v.parse().unwrap_or(0), _ => {} }
        }
    }
    if method != "POST" || (path != "/notify" && path != "/pipeline") { reply(&s, 404, json!({"error": "not found"})); return false; }
    // pas d'Origin (curl) : une page web en envoie toujours une, et X-WLP lui impose un pré-vol jamais accepté
    if !host_ok(host.as_deref()) || xwlp.as_deref() != Some("1") || origin.is_some() { reply(&s, 403, json!({"error": "refused"})); return false; }
    let mut body = vec![0; len.min(4096)];
    if r.read_exact(&mut body).is_err() { return false; }
    if path == "/pipeline" {
        return match super::comps::parse_pipeline(&body) {
            Some(p) => { n.push_pipe(p); reply(&s, 200, json!({"ok": true})); true }
            None => { reply(&s, 400, json!({"error": "bad body"})); false }
        };
    }
    match parse(&body).map(|x| n.push(x)) {
        Some(true) => { reply(&s, 200, json!({"ok": true})); true }
        Some(false) => { reply(&s, 403, json!({"error": "rate"})); false }
        None => { reply(&s, 400, json!({"error": "bad body"})); false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(addr: SocketAddr, headers: &str, body: &str) -> String {
        let mut s = TcpStream::connect(addr).unwrap();
        write!(s, "POST /notify HTTP/1.1\r\n{headers}Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    }

    #[test]
    fn texte() {
        let n = parse(br#"{"cmd":"cargo  build\n--release","code":0,"secs":95,"host":"devbox"}"#).unwrap();
        assert_eq!(n.text(), "Terminé · cargo build --release · 1:35 · devbox");
        let n = parse(br#"{"cmd":"cargo test","code":101}"#).unwrap();
        assert_eq!(n.text(), "Échec (101) · cargo test");
        assert!(parse(br#"{"cmd":""}"#).is_none());
        assert!(parse(b"nope").is_none());
        assert_eq!(parse(format!(r#"{{"cmd":"{}"}}"#, "x".repeat(200)).as_bytes()).unwrap().cmd.chars().count(), 60);
    }

    #[test]
    fn serveur() {
        let n = Notices::default();
        let addr = start(0, n.clone(), || {}).unwrap();
        let ok = "Host: localhost:47822\r\nX-WLP: 1\r\n";
        assert!(post(addr, ok, r#"{"cmd":"make"}"#).starts_with("HTTP/1.1 200"));
        assert_eq!(n.pop().unwrap().cmd, "make");
        assert!(post(addr, "Host: localhost\r\n", r#"{"cmd":"make"}"#).contains("403"));
        assert!(post(addr, "Host: evil.com\r\nX-WLP: 1\r\n", r#"{"cmd":"make"}"#).contains("403"));
        assert!(post(addr, "Host: localhost\r\nX-WLP: 1\r\nOrigin: https://evil.com\r\n", r#"{"cmd":"make"}"#).contains("403"));
        assert!(n.pop().is_none());
    }

    #[test]
    fn limite() {
        let n = Notices::default();
        let x = Notice { cmd: "a".into(), code: None, secs: None, host: None };
        for _ in 0..10 { assert!(n.push(x.clone())); }
        assert!(!n.push(x));
    }
}
