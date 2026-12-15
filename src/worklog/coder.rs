//! Espaces Coder : état et heure d'arrêt, prolongation d'une heure.
//! Le jeton de session n'est jamais écrit en clair : il est chiffré par Windows (DPAPI, lié au compte
//! Windows) avant d'aller dans config.json, et n'est envoyé qu'à l'adresse Coder configurée, en HTTPS.
use chrono::{DateTime, SecondsFormat, TimeZone, Utc};

#[derive(Clone, Debug, PartialEq)]
pub struct Ws { pub id: String, pub name: String, pub status: String, pub deadline: Option<i64>, pub max_deadline: Option<i64> }

impl Ws {
    pub fn running(&self) -> bool { self.status == "running" }
    /// Prolonger d'une heure (à partir de l'arrêt prévu, ou de maintenant s'il est passé), sans dépasser le maximum.
    pub fn extend_to(&self, now: i64) -> Option<i64> {
        let base = self.deadline?.max(now);
        let mut t = base + 3_600_000;
        if let Some(m) = self.max_deadline { t = t.min(m); }
        (t > base).then_some(t)
    }
}

fn ms(v: &serde_json::Value) -> Option<i64> {
    let t = DateTime::parse_from_rfc3339(v.as_str()?).ok()?.timestamp_millis();
    (t > 0).then_some(t) // « 0001-01-01T00:00:00Z » = pas d'arrêt prévu
}

/// Réponse de GET /api/v2/workspaces?q=owner:me
pub fn parse_workspaces(body: &str) -> Option<Vec<Ws>> {
    let v: serde_json::Value = serde_json::from_str(body.trim_start_matches('\u{feff}')).ok()?;
    // API : {"workspaces":[…]} ; CLI (« coder list -o json ») : […]
    let list = v.as_array().or_else(|| v["workspaces"].as_array())?;
    Some(list.iter().filter_map(|w| {
        let b = &w["latest_build"];
        Some(Ws { id: w["id"].as_str()?.to_string(), name: w["name"].as_str()?.to_string(), status: b["status"].as_str().unwrap_or("").to_string(),
                  deadline: ms(&b["deadline"]), max_deadline: ms(&b["max_deadline"]) })
    }).collect())
}

pub fn list_url(base: &str) -> String { format!("{}/api/v2/workspaces?q=owner%3Ame", base.trim().trim_end_matches('/')) }
pub fn extend_url(base: &str, id: &str) -> String { format!("{}/api/v2/workspaces/{}/extend", base.trim().trim_end_matches('/'), id) }
pub fn extend_body(t: i64) -> String {
    let d = Utc.timestamp_millis_opt(t).single().unwrap_or_else(Utc::now);
    serde_json::json!({ "deadline": d.to_rfc3339_opts(SecondsFormat::Secs, true) }).to_string()
}
/// Argument de « coder schedule extend <espace> <durée depuis maintenant> » pour arriver à `to`.
pub fn extend_arg(now: i64, to: i64) -> String { format!("{}m", ((to - now).max(60_000) + 59_999) / 60_000) }

/// Adresse acceptée : https seulement (le jeton ne part jamais en clair).
pub fn url_ok(base: &str) -> bool {
    let b = base.trim();
    b.starts_with("https://") && b.len() > 9 && !b.contains(char::is_whitespace)
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
pub fn b64(data: &[u8]) -> String {
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 { out.push(if i <= c.len() { B64[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' }); }
    }
    out
}
pub fn unb64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0);
    for ch in s.bytes().filter(|c| !c.is_ascii_whitespace()) {
        if ch == b'=' { break; }
        acc = acc << 6 | B64.iter().position(|x| *x == ch)? as u32;
        bits += 6;
        if bits >= 8 { bits -= 8; out.push((acc >> bits) as u8); acc &= (1 << bits) - 1; }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn espaces() {
        let b = r#"{"count":2,"workspaces":[
          {"id":"a1","name":"dev","latest_build":{"status":"running","deadline":"2026-12-15T18:30:00Z","max_deadline":"2026-12-15T20:00:00Z"}},
          {"id":"b2","name":"old","latest_build":{"status":"stopped","deadline":"0001-01-01T00:00:00Z"}}]}"#;
        let w = parse_workspaces(b).unwrap();
        assert_eq!(w.len(), 2);
        assert!(w[0].running() && !w[1].running());
        assert_eq!(w[1].deadline, None);
        let d = w[0].deadline.unwrap();
        assert_eq!(w[0].extend_to(d - 600_000), Some(d + 3_600_000));
        let near_max = Ws { max_deadline: Some(d + 1_800_000), ..w[0].clone() };
        assert_eq!(near_max.extend_to(d - 1), Some(d + 1_800_000));
        let at_max = Ws { max_deadline: Some(d), ..w[0].clone() };
        assert_eq!(at_max.extend_to(d - 1), None);
        assert_eq!(extend_body(d), r#"{"deadline":"2026-12-15T18:30:00Z"}"#);
        assert_eq!(list_url("https://coder.example.com/ "), "https://coder.example.com/api/v2/workspaces?q=owner%3Ame");
        assert!(url_ok("https://coder.example.com") && !url_ok("http://coder.example.com"));
    }
    #[test]
    fn sortie_cli() {
        let b = r#"[{"id":"a1","name":"dev","latest_build":{"status":"running","deadline":"2026-12-15T18:30:00Z"}}]"#;
        assert_eq!(parse_workspaces(b).unwrap()[0].name, "dev");
        assert_eq!(extend_arg(1_000, 1_000 + 61 * 60_000 + 1), "62m");
    }
    #[test]
    fn base64() {
        for s in ["", "f", "fo", "foo", "foob", "fooba", "foobar"] { assert_eq!(unb64(&b64(s.as_bytes())).unwrap(), s.as_bytes()); }
        assert_eq!(b64(b"foobar"), "Zm9vYmFy");
        assert_eq!(b64(b"fo"), "Zm8=");
    }
}
