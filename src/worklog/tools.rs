//! Petits outils du lanceur, sans réseau : décoder ce qui est copié (JSON, JWT, Base64, horodatage),
//! UUID, mot de passe, et lecture des sorties de `ping` et `netsh wlan show interfaces`.
use chrono::{DateTime, Local, TimeZone};

pub type Row = (&'static str, String);

/// Résultat d'un décodage : nature (« JWT », « JSON »…) et lignes « libellé → valeur ».
#[derive(Debug, Clone, PartialEq)]
pub struct Decoded { pub kind: &'static str, pub rows: Vec<Row> }

// ---------- aléa (système, cryptographique) ----------

fn random(buf: &mut [u8]) { let _ = getrandom::fill(buf); }

/// UUID version 4 en minuscules.
pub fn uuid_v4() -> String {
    let mut b = [0u8; 16];
    random(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// Mot de passe de `len` caractères : au moins une minuscule, une majuscule, un chiffre (et un symbole si demandé).
/// Pas de caractères ambigus (0/O, 1/l/I).
pub fn password(len: usize, symbols: bool) -> String {
    const LOW: &str = "abcdefghijkmnopqrstuvwxyz";
    const UP: &str = "ABCDEFGHJKLMNPQRSTUVWXYZ";
    const DIG: &str = "23456789";
    const SYM: &str = "!#$%&*+-=?@_";
    let len = len.clamp(8, 64);
    let mut sets: Vec<&[u8]> = vec![LOW.as_bytes(), UP.as_bytes(), DIG.as_bytes()];
    if symbols { sets.push(SYM.as_bytes()); }
    let all: Vec<u8> = sets.iter().flat_map(|s| s.iter().copied()).collect();
    // tirage sans biais : on rejette les octets au-delà du dernier multiple de n
    let pick = |n: usize| -> usize {
        let lim = 256 - 256 % n;
        loop { let mut b = [0u8; 1]; random(&mut b); if (b[0] as usize) < lim { return b[0] as usize % n; } }
    };
    loop {
        let out: Vec<u8> = (0..len).map(|_| all[pick(all.len())]).collect();
        if sets.iter().all(|s| out.iter().any(|c| s.contains(c))) { return String::from_utf8(out).unwrap_or_default(); }
    }
}

// ---------- décodage ----------

/// Base64 standard ou « url » (JWT), avec ou sans « = ». None si ce n'en est pas.
pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let s = s.trim().trim_end_matches('=');
    if s.is_empty() { return None; }
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32;
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 { bits -= 8; out.push((acc >> bits) as u8); acc &= (1 << bits) - 1; }
    }
    if s.len() % 4 == 1 { return None; }
    Some(out)
}

fn date_ms(ms: i64) -> Option<String> {
    let d: DateTime<Local> = Local.timestamp_millis_opt(ms).single()?;
    Some(d.format("%Y-%m-%d %H:%M:%S (%:z)").to_string())
}

fn ago(ms: i64, now: i64) -> String {
    let d = (now - ms) / 1000;
    let (a, fut) = (d.abs(), d < 0);
    let t = if a < 90 { format!("{a} s") } else if a < 5400 { format!("{} min", a / 60) } else if a < 172_800 { format!("{} h", a / 3600) } else { format!("{} j", a / 86_400) };
    if fut { format!("dans {t}") } else { format!("il y a {t}") }
}

/// Horodatage Unix en secondes (10 chiffres) ou millisecondes (13), plausible (2001–2100).
fn as_epoch_ms(s: &str) -> Option<i64> {
    if !s.bytes().all(|b| b.is_ascii_digit()) { return None; }
    let n: i64 = s.parse().ok()?;
    let ms = match s.len() { 9 | 10 => n * 1000, 12 | 13 => n, _ => return None };
    (1_000_000_000_000..4_102_444_800_000).contains(&ms).then_some(ms)
}

fn claim_rows(v: &serde_json::Value, now: i64, rows: &mut Vec<Row>) {
    let Some(o) = v.as_object() else { return };
    for (k, label) in [("sub", "Sujet (sub)"), ("iss", "Émetteur (iss)"), ("aud", "Audience (aud)"), ("name", "Nom"), ("email", "E-mail")] {
        if let Some(x) = o.get(k) { rows.push((label, x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string()))); }
    }
    for (k, label) in [("iat", "Émis (iat)"), ("nbf", "Valide dès (nbf)"), ("exp", "Expire (exp)")] {
        if let Some(t) = o.get(k).and_then(|x| x.as_i64()) && let Some(d) = date_ms(t * 1000) {
            let mut s = format!("{d} · {}", ago(t * 1000, now));
            if k == "exp" && t * 1000 < now { s.push_str(" · EXPIRÉ"); }
            rows.push((label, s));
        }
    }
}

/// Reconnaît et décode `text` : JWT, JSON, horodatage, date ISO, Base64. None si rien de connu.
pub fn decode(text: &str, now: i64) -> Option<Decoded> {
    let t = text.trim();
    if t.is_empty() || t.len() > 200_000 { return None; }
    // JWT : trois morceaux base64url, l'en-tête est un objet JSON avec « alg »
    let parts: Vec<&str> = t.split('.').collect();
    if parts.len() == 3 && t.starts_with("eyJ") {
        let js = |p: &str| b64_decode(p).and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
        if let (Some(h), Some(p)) = (js(parts[0]), js(parts[1])) && h.get("alg").is_some() {
            let mut rows = vec![("Algorithme", h["alg"].as_str().unwrap_or("?").to_string())];
            claim_rows(&p, now, &mut rows);
            rows.push(("En-tête", serde_json::to_string_pretty(&h).unwrap_or_default()));
            rows.push(("Contenu", serde_json::to_string_pretty(&p).unwrap_or_default()));
            rows.push(("Signature", "non vérifiée (Perch n'a pas la clé)".into()));
            return Some(Decoded { kind: "JWT", rows });
        }
    }
    if (t.starts_with('{') || t.starts_with('[')) && let Ok(v) = serde_json::from_str::<serde_json::Value>(t) {
        let n = match &v { serde_json::Value::Object(o) => format!("objet · {} clés", o.len()), serde_json::Value::Array(a) => format!("tableau · {} éléments", a.len()), _ => String::new() };
        return Some(Decoded { kind: "JSON", rows: vec![("Structure", n), ("Mis en forme", serde_json::to_string_pretty(&v).unwrap_or_default()), ("Compact", v.to_string())] });
    }
    if let Some(ms) = as_epoch_ms(t) {
        let d = date_ms(ms)?;
        let utc = chrono::Utc.timestamp_millis_opt(ms).single()?.format("%Y-%m-%dT%H:%M:%SZ").to_string();
        return Some(Decoded { kind: "Horodatage", rows: vec![("Heure locale", d), ("UTC (ISO 8601)", utc), ("Écart", ago(ms, now)), (if t.len() > 11 { "En secondes" } else { "En millisecondes" }, if t.len() > 11 { (ms / 1000).to_string() } else { ms.to_string() })] });
    }
    if let Ok(d) = DateTime::parse_from_rfc3339(t) {
        let ms = d.timestamp_millis();
        return Some(Decoded { kind: "Date", rows: vec![("Heure locale", date_ms(ms)?), ("Unix (s)", (ms / 1000).to_string()), ("Unix (ms)", ms.to_string()), ("Écart", ago(ms, now))] });
    }
    // Base64 : au moins 8 caractères, décodé en texte lisible
    if t.len() >= 8 && !t.contains(char::is_whitespace) && let Some(b) = b64_decode(t) && let Ok(s) = String::from_utf8(b)
        && !s.is_empty() && s.chars().all(|c| !c.is_control() || c == '\n' || c == '\r' || c == '\t') {
        let mut rows = vec![("Texte", s.clone())];
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) && v.is_object() { rows.push(("JSON", serde_json::to_string_pretty(&v).unwrap_or_default())); }
        return Some(Decoded { kind: "Base64", rows });
    }
    None
}

// ---------- réseau : lecture de sorties de commandes ----------

/// Temps d'un `ping` (« temps=12 ms », « time<1ms », « time=0.45 ms »), en ms.
pub fn ping_ms(out: &str) -> Option<f32> {
    for line in out.lines() {
        let l = line.to_lowercase();
        let Some(i) = l.find("ms") else { continue };
        let head = &l[..i];
        let Some(j) = head.rfind(['=', '<']) else { continue };
        let num = head[j + 1..].trim().replace(',', ".");
        if let Ok(v) = num.parse::<f32>() { return Some(if head.as_bytes()[j] == b'<' { v.min(1.0) * 0.5 } else { v }); }
    }
    None
}

/// Wi-Fi d'après `netsh wlan show interfaces` (anglais ou français) : (SSID, signal %).
pub fn wifi(out: &str) -> Option<(String, u8)> {
    let mut ssid = None;
    let mut sig = None;
    for line in out.lines() {
        let Some((k, v)) = line.split_once(':') else { continue };
        let (k, v) = (k.trim().to_lowercase(), v.trim());
        if k == "ssid" { ssid = Some(v.to_string()); }
        if k == "signal" { sig = v.trim_end_matches('%').trim().parse::<u8>().ok(); }
    }
    Some((ssid?, sig?))
}

/// « hôte:port » ou « hôte port » → (hôte, port). Accepte [IPv6]:port.
pub fn host_port(s: &str) -> Option<(String, u16)> {
    let s = s.trim();
    if let Some((h, p)) = s.split_once(char::is_whitespace) { return Some((h.trim().to_string(), p.trim().parse().ok()?)); }
    if let Some(rest) = s.strip_prefix('[') { let (h, p) = rest.split_once("]:")?; return Some((h.to_string(), p.parse().ok()?)); }
    let (h, p) = s.rsplit_once(':')?;
    if h.contains(':') || h.is_empty() { return None; }
    Some((h.to_string(), p.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: i64 = 1_765_000_000_000;

    #[test]
    fn uuid_et_mot_de_passe() {
        let u = uuid_v4();
        assert_eq!(u.len(), 36);
        assert_eq!(&u[14..15], "4");
        assert!("89ab".contains(&u[19..20]));
        assert_ne!(u, uuid_v4());
        let p = password(20, true);
        assert_eq!(p.len(), 20);
        assert!(p.chars().any(|c| c.is_ascii_digit()) && p.chars().any(|c| c.is_ascii_uppercase()) && p.chars().any(|c| "!#$%&*+-=?@_".contains(c)));
        assert!(!password(16, false).chars().any(|c| !c.is_ascii_alphanumeric()));
    }
    #[test]
    fn base64() {
        assert_eq!(b64_decode("aGVsbG8gd29ybGQ=").unwrap(), b"hello world");
        assert_eq!(b64_decode("aGVsbG8gd29ybGQ").unwrap(), b"hello world");
        assert!(b64_decode("not base64!").is_none());
        let d = decode("aGVsbG8gd29ybGQ=", NOW).unwrap();
        assert_eq!(d.kind, "Base64");
        assert_eq!(d.rows[0].1, "hello world");
    }
    #[test]
    fn jwt_json_dates() {
        // {"alg":"HS256","typ":"JWT"} . {"sub":"42","exp":1700000000}
        let jwt = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiI0MiIsImV4cCI6MTcwMDAwMDAwMH0.c2ln";
        let d = decode(jwt, NOW).unwrap();
        assert_eq!(d.kind, "JWT");
        assert!(d.rows.iter().any(|r| r.0 == "Sujet (sub)" && r.1 == "42"));
        assert!(d.rows.iter().any(|r| r.0 == "Expire (exp)" && r.1.contains("EXPIRÉ")));
        let d = decode(r#"{"a":1,"b":[1,2]}"#, NOW).unwrap();
        assert_eq!(d.kind, "JSON");
        assert!(d.rows[1].1.contains("\n"));
        let d = decode("1700000000", NOW).unwrap();
        assert_eq!(d.kind, "Horodatage");
        assert!(d.rows[1].1.starts_with("2023-11-14T22:13:20Z"));
        assert_eq!(decode("2023-11-14T22:13:20Z", NOW).unwrap().rows[1].1, "1700000000");
        assert!(decode("12345", NOW).is_none());
        assert!(decode("git status", NOW).is_none());
    }
    #[test]
    fn sorties() {
        assert_eq!(ping_ms("Réponse de 1.1.1.1 : octets=32 temps=12 ms TTL=57"), Some(12.0));
        assert_eq!(ping_ms("Reply from 10.0.0.1: bytes=32 time<1ms TTL=64"), Some(0.5));
        assert_eq!(ping_ms("64 bytes from 1.1.1.1: icmp_seq=1 ttl=57 time=4.21 ms"), Some(4.21));
        assert_eq!(ping_ms("Request timed out."), None);
        let w = "    Nom                    : Wi-Fi\n    SSID                   : MaBox\n    BSSID                  : aa:bb\n    Signal                 : 87%\n";
        assert_eq!(wifi(w), Some(("MaBox".into(), 87)));
        assert_eq!(host_port("db.example.com:5432"), Some(("db.example.com".into(), 5432)));
        assert_eq!(host_port("10.0.0.1 22"), Some(("10.0.0.1".into(), 22)));
        assert_eq!(host_port("[2001:db8::1]:443"), Some(("2001:db8::1".into(), 443)));
        assert_eq!(host_port("example.com"), None);
    }
}
