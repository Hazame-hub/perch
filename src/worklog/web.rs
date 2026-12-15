//! Météo (open-meteo.com) et paroles (lrclib.net) : construction des adresses et lecture des réponses.
//! Les requêtes ne partent que si l'utilisateur a activé la fonction dans la config.

/// Encodage d'un paramètre d'URL.
pub fn enc(s: &str) -> String {
    s.bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
        _ => format!("%{b:02X}"),
    }).collect()
}

pub fn weather_url(lat: f64, lon: f64) -> String {
    format!("https://api.open-meteo.com/v1/forecast?latitude={lat:.3}&longitude={lon:.3}&current=temperature_2m,weather_code&timezone=auto")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Weather { pub temp: f32, pub code: u32 }

pub fn parse_weather(body: &str) -> Option<Weather> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let c = &v["current"];
    Some(Weather { temp: c["temperature_2m"].as_f64()? as f32, code: c["weather_code"].as_u64()? as u32 })
}

/// Code météo WMO → (pictogramme, libellé).
pub fn weather_label(code: u32) -> (&'static str, &'static str) {
    match code {
        0 => ("☀", "Dégagé"),
        1 | 2 => ("⛅", "Éclaircies"),
        3 => ("☁", "Couvert"),
        45 | 48 => ("🌫", "Brouillard"),
        51..=57 => ("🌦", "Bruine"),
        61..=67 | 80..=82 => ("🌧", "Pluie"),
        71..=77 | 85 | 86 => ("❄", "Neige"),
        95..=99 => ("⛈", "Orage"),
        _ => ("·", "—"),
    }
}

pub fn lyrics_url(artist: &str, title: &str, duration_s: Option<u32>) -> String {
    let mut u = format!("https://lrclib.net/api/get?artist_name={}&track_name={}", enc(artist), enc(title));
    if let Some(d) = duration_s { u += &format!("&duration={d}"); }
    u
}

/// Paroles synchronisées « [mm:ss.xx] ligne » → (ms, ligne), dans l'ordre. Vide si la réponse n'en a pas.
pub fn parse_lyrics(body: &str) -> Vec<(u32, String)> {
    let v: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
    let Some(lrc) = v["syncedLyrics"].as_str() else { return vec![] };
    let mut out = Vec::new();
    for line in lrc.lines() {
        let Some(rest) = line.strip_prefix('[') else { continue };
        let Some((ts, text)) = rest.split_once(']') else { continue };
        let Some((m, s)) = ts.split_once(':') else { continue };
        let (Ok(m), Ok(s)) = (m.parse::<u32>(), s.parse::<f32>()) else { continue };
        out.push((m * 60_000 + (s * 1000.0) as u32, text.trim().to_string()));
    }
    out.sort_by_key(|(t, _)| *t);
    out
}

/// Ligne en cours à `pos_ms` (la dernière commencée), et la suivante.
pub fn lyric_at(lines: &[(u32, String)], pos_ms: u32) -> (Option<&str>, Option<&str>) {
    let i = lines.partition_point(|(t, _)| *t <= pos_ms);
    let cur = i.checked_sub(1).map(|j| lines[j].1.as_str()).filter(|s| !s.is_empty());
    (cur, lines.get(i).map(|(_, l)| l.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn meteo() {
        assert_eq!(parse_weather(r#"{"current":{"temperature_2m":7.4,"weather_code":61}}"#), Some(Weather { temp: 7.4, code: 61 }));
        assert_eq!(parse_weather("{}"), None);
        assert_eq!(weather_label(61).1, "Pluie");
        assert!(weather_url(48.8566, 2.3522).contains("latitude=48.857&longitude=2.352"));
    }
    #[test]
    fn paroles() {
        let body = r#"{"syncedLyrics":"[00:01.50] Bonjour\n[00:04.00] le monde\n[01:00.00] fin"}"#;
        let l = parse_lyrics(body);
        assert_eq!(l, vec![(1500, "Bonjour".into()), (4000, "le monde".into()), (60000, "fin".into())]);
        assert_eq!(lyric_at(&l, 0), (None, Some("Bonjour")));
        assert_eq!(lyric_at(&l, 4200), (Some("le monde"), Some("fin")));
        assert!(parse_lyrics(r#"{"plainLyrics":"x"}"#).is_empty());
        assert_eq!(enc("Édith Piaf & co"), "%C3%89dith%20Piaf%20%26%20co");
    }
}
