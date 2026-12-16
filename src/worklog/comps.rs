//! Petits composants v0.13 (logique sans interface) : fuseaux horaires, anneaux d'activité, carte de chaleur,
//! pipelines reçus en local, débit réseau.
use chrono::{Datelike, Duration as CDur, Local, NaiveDate, TimeZone, Timelike, Utc};
use serde::{Deserialize, Serialize};

// ---------- fuseaux horaires ----------

/// Villes par défaut (« Libellé|Zone IANA »).
pub fn default_zones() -> Vec<String> {
    ["New York|America/New_York", "Londres|Europe/London", "Casablanca|Africa/Casablanca", "Tokyo|Asia/Tokyo"].iter().map(|s| s.to_string()).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct ZoneRow { pub label: String, pub hm: String, pub hour: u32, pub day_delta: i64, pub abbr: String }

/// Heure de chaque ville à l'instant `at` (ms UTC). Les entrées illisibles sont ignorées.
pub fn zone_rows(zones: &[String], at: i64) -> Vec<ZoneRow> {
    let Some(utc) = Utc.timestamp_millis_opt(at).single() else { return Vec::new() };
    let local_day = utc.with_timezone(&Local).date_naive();
    zones.iter().filter_map(|z| {
        let (label, name) = z.split_once('|').unwrap_or((z.rsplit('/').next().unwrap_or(z), z));
        let tz: chrono_tz::Tz = name.trim().parse().ok()?;
        let t = utc.with_timezone(&tz);
        Some(ZoneRow {
            label: label.trim().replace('_', " "),
            hm: t.format("%H:%M").to_string(),
            hour: t.hour(),
            day_delta: (t.date_naive() - local_day).num_days(),
            abbr: t.format("%Z").to_string(),
        })
    }).collect()
}

/// Moment de la journée : 0 nuit, 1 soirée / tôt, 2 heures de bureau.
pub fn day_part(hour: u32) -> u8 { match hour { 9..=17 => 2, 7..=8 | 18..=21 => 1, _ => 0 } }

// ---------- anneaux d'activité ----------

/// Compteurs du jour (rings.json) : minutes de concentration, pauses prises, anneaux déjà fermés.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Day { pub date: String, pub focus_ms: i64, pub breaks: u32, pub closed: [bool; 3] }

impl Day {
    pub fn today() -> String { Local::now().format("%Y-%m-%d").to_string() }
    pub fn load(path: &std::path::Path) -> Day {
        let d: Day = std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        if d.date == Day::today() { d } else { Day { date: Day::today(), ..Default::default() } }
    }
    pub fn save(&self, path: &std::path::Path) { let _ = std::fs::write(path, serde_json::to_string(self).unwrap_or_default()); }
    /// Nouveau jour : on repart de zéro.
    pub fn roll(&mut self) { let t = Day::today(); if self.date != t { *self = Day { date: t, ..Default::default() }; } }
    /// Anneaux (0–1+) : saisi / objectif, concentration / objectif, pauses / objectif.
    pub fn fracs(&self, logged_min: i64, goal_min: i64, focus_goal_min: i64, breaks_goal: u32) -> [f32; 3] {
        [logged_min as f32 / goal_min.max(1) as f32, self.focus_ms as f32 / 60_000.0 / focus_goal_min.max(1) as f32, self.breaks as f32 / breaks_goal.max(1) as f32]
    }
    /// Anneaux qui viennent de se fermer (et les marque fermés).
    pub fn newly_closed(&mut self, f: [f32; 3]) -> Vec<usize> {
        let mut out = Vec::new();
        for (i, v) in f.iter().enumerate() { if *v >= 1.0 && !self.closed[i] { self.closed[i] = true; out.push(i); } }
        out
    }
}

// ---------- carte de chaleur ----------

/// Minutes saisies par jour local, des `weeks` dernières semaines (lundi → dimanche), la plus ancienne d'abord.
/// Chaque semaine est une colonne de 7 cases ; les jours à venir valent -1.
pub fn heatmap(items: &[(i64, i64)], weeks: usize, today: NaiveDate) -> Vec<[(NaiveDate, i64); 7]> {
    let monday = today - CDur::days(today.weekday().num_days_from_monday() as i64);
    let first = monday - CDur::weeks(weeks as i64 - 1);
    let mut out = Vec::with_capacity(weeks);
    for w in 0..weeks {
        let mut col = [(first, 0i64); 7];
        for (d, cell) in col.iter_mut().enumerate() {
            let day = first + CDur::days((w * 7 + d) as i64);
            *cell = (day, if day > today { -1 } else { 0 });
        }
        out.push(col);
    }
    for &(s, e) in items {
        let Some(d) = Local.timestamp_millis_opt(s).single().map(|d| d.date_naive()) else { continue };
        if d < first || d > today { continue; }
        let k = (d - first).num_days() as usize;
        out[k / 7][k % 7].1 += ((e - s) / 60_000).max(0);
    }
    out
}

/// Intensité 0–4 d'une case (comme GitHub) selon l'objectif du jour.
pub fn level(min: i64, goal: i64) -> u8 {
    if min <= 0 { return 0; }
    let f = min as f32 / goal.max(1) as f32;
    if f < 0.25 { 1 } else if f < 0.6 { 2 } else if f < 0.95 { 3 } else { 4 }
}

// ---------- pipelines ----------

#[derive(Clone, Debug, PartialEq)]
pub struct Stage { pub name: String, pub status: String }

/// Pipeline ou job suivi (GitLab, AAP, script…), reçu sur POST /pipeline ou relevé par Perch.
#[derive(Clone, Debug, PartialEq)]
pub struct Pipeline { pub id: String, pub name: String, pub status: String, pub stages: Vec<Stage>, pub url: Option<String>, pub source: String }

impl Pipeline {
    pub fn running(&self) -> bool { matches!(self.status.as_str(), "running" | "pending" | "created" | "waiting" | "preparing" | "new") }
    pub fn ok(&self) -> bool { matches!(self.status.as_str(), "success" | "successful" | "passed") }
    /// Étapes finies / total.
    pub fn done(&self) -> (usize, usize) {
        (self.stages.iter().filter(|s| matches!(s.status.as_str(), "success" | "successful" | "passed" | "skipped")).count(), self.stages.len())
    }
}

/// Statut normalisé (minuscules, synonymes AAP/GitLab).
pub fn norm_status(s: &str) -> String {
    match s.trim().to_ascii_lowercase().as_str() {
        "successful" | "passed" | "ok" | "succeeded" => "success".into(),
        "error" | "failure" | "errored" => "failed".into(),
        "cancelled" => "canceled".into(),
        other => other.to_string(),
    }
}

/// `{"name":"deploy","status":"running","stages":[{"name":"build","status":"success"}],"url":"…","id":"…"}`
pub fn parse_pipeline(body: &[u8]) -> Option<Pipeline> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    let name: String = v["name"].as_str()?.chars().filter(|c| !c.is_control()).take(48).collect();
    if name.trim().is_empty() { return None; }
    let status = norm_status(v["status"].as_str().unwrap_or("running"));
    let stages = v["stages"].as_array().map(|a| a.iter().take(12).filter_map(|s| Some(Stage {
        name: s["name"].as_str()?.chars().take(24).collect(), status: norm_status(s["status"].as_str().unwrap_or("pending")) })).collect()).unwrap_or_default();
    let url = v["url"].as_str().filter(|u| u.starts_with("https://") || u.starts_with("http://")).map(|u| u.chars().take(300).collect());
    let id = v["id"].as_str().map(str::to_string).or_else(|| v["id"].as_i64().map(|n| n.to_string())).unwrap_or_else(|| name.clone());
    Some(Pipeline { id, name, status, stages, url, source: v["source"].as_str().unwrap_or("local").chars().take(16).collect() })
}

// ---------- débit réseau ----------

/// Octets reçus / envoyés cumulés d'après /proc/net/dev (hors Windows, pour les tests et démos).
pub fn proc_net_dev(s: &str) -> (u64, u64) {
    let (mut rx, mut tx) = (0u64, 0u64);
    for l in s.lines().skip(2) {
        let Some((name, rest)) = l.split_once(':') else { continue };
        if name.trim() == "lo" { continue; }
        let f: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if f.len() >= 9 { rx += f[0]; tx += f[8]; }
    }
    (rx, tx)
}

/// « 12,4 Mo/s », « 830 Ko/s ».
pub fn rate(bps: f64) -> String {
    if bps >= 1_000_000.0 { format!("{:.1} Mo/s", bps / 1_000_000.0).replace('.', ",") } else { format!("{:.0} Ko/s", bps / 1000.0) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fuseaux() {
        // 2026-01-15 12:00 UTC
        let at = Utc.with_ymd_and_hms(2026, 1, 15, 12, 0, 0).unwrap().timestamp_millis();
        let r = zone_rows(&["NY|America/New_York".into(), "Tokyo|Asia/Tokyo".into(), "bad|Nowhere/X".into()], at);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].hm, "07:00");
        assert_eq!(r[1].hm, "21:00");
        assert_eq!(day_part(7), 1);
        assert_eq!(day_part(14), 2);
        assert_eq!(day_part(2), 0);
        // été : décalage d'heure
        let summer = Utc.with_ymd_and_hms(2026, 7, 15, 12, 0, 0).unwrap().timestamp_millis();
        assert_eq!(zone_rows(&["NY|America/New_York".into()], summer)[0].hm, "08:00");
    }
    #[test]
    fn anneaux() {
        let mut d = Day { date: Day::today(), focus_ms: 60 * 60_000, breaks: 4, closed: [false; 3] };
        let f = d.fracs(450, 450, 120, 4);
        assert_eq!(f, [1.0, 0.5, 1.0]);
        assert_eq!(d.newly_closed(f), vec![0, 2]);
        assert!(d.newly_closed(f).is_empty());
    }
    #[test]
    fn chaleur() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 16).unwrap(); // mercredi
        let at = |d: u32, h: u32| Local.with_ymd_and_hms(2026, 12, d, h, 0, 0).unwrap().timestamp_millis();
        let m = heatmap(&[(at(16, 9), at(16, 11)), (at(14, 9), at(14, 10))], 4, today);
        assert_eq!(m.len(), 4);
        assert_eq!(m[3][2], (today, 120));
        assert_eq!(m[3][0].1, 60); // lundi 14
        assert_eq!(m[3][3].1, -1); // jeudi à venir
        assert_eq!(level(0, 450), 0);
        assert_eq!(level(450, 450), 4);
        assert_eq!(level(60, 450), 1);
    }
    #[test]
    fn pipelines() {
        let p = parse_pipeline(br#"{"name":"deploy-api","status":"running","stages":[{"name":"build","status":"passed"},{"name":"test","status":"running"},{"name":"deploy","status":"created"}],"url":"https://ci.example.com/p/1","id":42}"#).unwrap();
        assert!(p.running());
        assert_eq!(p.done(), (1, 3));
        assert_eq!(p.id, "42");
        let p = parse_pipeline(br#"{"name":"job","status":"successful"}"#).unwrap();
        assert!(p.ok() && !p.running());
        assert!(parse_pipeline(br#"{"status":"running"}"#).is_none());
        assert!(parse_pipeline(br#"{"name":"x","url":"javascript:alert(1)"}"#).unwrap().url.is_none());
    }
    #[test]
    fn debit() {
        let s = "Inter-|   Receive\n face |bytes\n    lo: 100 1 0 0 0 0 0 0 100 1 0 0 0 0 0 0\n  eth0: 5000 10 0 0 0 0 0 0 700 5 0 0 0 0 0 0\n";
        assert_eq!(proc_net_dev(s), (5000, 700));
        assert_eq!(rate(12_400_000.0), "12,4 Mo/s");
        assert_eq!(rate(830_000.0), "830 Ko/s");
    }
}
