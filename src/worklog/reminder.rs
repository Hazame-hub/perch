//! Rappels rapides : « 16h appeler Paul », « dans 10 min thé », « 10 min pause », « demain 9h30 revue ».
//! Gardés dans `reminders.json`.
use chrono::{Datelike, Local, NaiveDate, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Reminder { pub at: i64, pub text: String }

/// Lit une phrase de rappel. `now` en ms, heure locale. None = pas d'heure ni de délai reconnu.
pub fn parse(input: &str, now: i64) -> Option<Reminder> {
    let words: Vec<&str> = input.split_whitespace().collect();
    if words.is_empty() { return None; }
    let low: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let mut i = 0;
    let mut tomorrow = false;
    let mut relative = false;
    if low[i] == "demain" { tomorrow = true; i += 1; }
    if i < low.len() && (low[i] == "dans" || low[i] == "in") { relative = true; i += 1; }
    if i < low.len() && (low[i] == "à" || low[i] == "a" || low[i] == "at") { i += 1; }
    if i >= low.len() { return None; }
    // durée : « 10 min », « 10min », « 1h », « 1 h 30 », « 2 heures »
    let (mins, used) = duration(&low[i..]);
    // sans « dans », une durée en heures (« 16 h 30 ») est une heure d'horloge : seules les minutes sont un délai
    let hours = low[i..i + used].iter().any(|w| w.contains('h'));
    if let Some(m) = mins.filter(|_| relative || (!hours && !looks_like_clock(&low[i..]))) {
        if m <= 0 { return None; }
        return Some(Reminder { at: now + m * 60_000, text: text(&words[i + used..]) });
    }
    if relative { return None; }
    let (t, used) = clock(&low[i..])?;
    let today = Local.timestamp_millis_opt(now).single()?.date_naive();
    let mut day = if tomorrow { today.succ_opt()? } else { today };
    let mut at = local_ms(day, t)?;
    if at <= now && !tomorrow { day = day.succ_opt()?; at = local_ms(day, t)?; }
    Some(Reminder { at, text: text(&words[i + used..]) })
}

fn text(w: &[&str]) -> String { let t = w.join(" "); if t.trim().is_empty() { "Rappel".into() } else { t } }
fn local_ms(d: NaiveDate, t: NaiveTime) -> Option<i64> {
    Local.from_local_datetime(&d.and_time(t)).earliest().map(|x| x.timestamp_millis()).filter(|_| d.year() > 2000)
}
/// « 16h », « 16h30 », « 16:30 » sans « dans » = une heure ; « 2h » seul aussi (pas un délai).
fn looks_like_clock(w: &[String]) -> bool {
    let a = &w[0];
    a.contains(':') || (a.ends_with('h') && a.len() > 1 && a[..a.len() - 1].chars().all(|c| c.is_ascii_digit()))
        || (a.contains('h') && !a.ends_with('h') && a.split('h').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())))
}
/// Heure d'horloge et nombre de mots utilisés.
fn clock(w: &[String]) -> Option<(NaiveTime, usize)> {
    let a = w[0].as_str();
    // « 16 h » / « 16 h 30 »
    if a.chars().all(|c| c.is_ascii_digit()) && w.get(1).is_some_and(|u| u == "h") {
        let h = a.parse::<u32>().ok()?;
        return match w.get(2).filter(|m| m.len() <= 2 && m.chars().all(|c| c.is_ascii_digit())) {
            Some(m) => Some((NaiveTime::from_hms_opt(h, m.parse().ok()?, 0)?, 3)),
            None => Some((NaiveTime::from_hms_opt(h, 0, 0)?, 2)),
        };
    }
    let (h, m) = if let Some((h, m)) = a.split_once(':').or_else(|| a.split_once('h')) {
        (h.parse::<u32>().ok()?, if m.is_empty() { 0 } else { m.parse::<u32>().ok()? })
    } else { return None };
    // « 16 h 30 »
    let (m, used) = if m == 0 && a.ends_with('h') && w.len() > 1 && w[1].len() <= 2 && w[1].chars().all(|c| c.is_ascii_digit()) { (w[1].parse().ok()?, 2) } else { (m, 1) };
    Some((NaiveTime::from_hms_opt(h, m, 0)?, used))
}
/// Durée en minutes et nombre de mots utilisés.
fn duration(w: &[String]) -> (Option<i64>, usize) {
    fn unit(u: &str) -> Option<i64> {
        match u { "min" | "mn" | "m" | "minute" | "minutes" | "mins" => Some(1), "h" | "heure" | "heures" | "hr" | "hour" | "hours" => Some(60), _ => None }
    }
    let (mut total, mut i, mut any, mut after_hours) = (0i64, 0usize, false, false);
    while i < w.len() {
        let s = w[i].as_str();
        let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() { break; }
        let n: i64 = digits.parse().unwrap_or(0);
        let rest = &s[digits.len()..];
        if rest.is_empty() {
            match w.get(i + 1).and_then(|u| unit(u)) {
                Some(m) => { total += n * m; after_hours = m == 60; i += 2; any = true; }
                // « 1 h 15 » : nombre seul après des heures = minutes
                None if after_hours && digits.len() <= 2 => { total += n; i += 1; break; }
                None => break,
            }
        } else if let Some(m) = unit(rest) { total += n * m; after_hours = m == 60; i += 1; any = true; }
        else if let Some(mm) = rest.strip_prefix('h').filter(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit())) {
            total += n * 60 + mm.parse::<i64>().unwrap_or(0); i += 1; any = true; break;
        } else { break; }
    }
    (any.then_some(total), i)
}

pub struct Reminders { path: Option<PathBuf>, pub items: Vec<Reminder> }

impl Reminders {
    pub fn open(path: PathBuf) -> Reminders {
        let items = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Reminders { path: Some(path), items }
    }
    pub fn add(&mut self, r: Reminder) { self.items.push(r); self.items.sort_by_key(|r| r.at); self.save(); }
    pub fn remove(&mut self, at: i64, text: &str) { self.items.retain(|r| !(r.at == at && r.text == text)); self.save(); }
    /// Retire et renvoie les rappels arrivés à échéance.
    pub fn due(&mut self, now: i64) -> Vec<Reminder> {
        let (due, keep): (Vec<_>, Vec<_>) = self.items.drain(..).partition(|r| r.at <= now);
        self.items = keep;
        if !due.is_empty() { self.save(); }
        due
    }
    fn save(&self) { if let Some(p) = &self.path { let _ = std::fs::write(p, serde_json::to_string(&self.items).unwrap_or_default()); } }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(h: u32, m: u32) -> i64 { Local.with_ymd_and_hms(2026, 12, 15, h, m, 0).unwrap().timestamp_millis() }
    #[test]
    fn delais_et_heures() {
        let now = at(14, 0);
        assert_eq!(parse("dans 10 min thé", now), Some(Reminder { at: at(14, 10), text: "thé".into() }));
        assert_eq!(parse("10min pause", now), Some(Reminder { at: at(14, 10), text: "pause".into() }));
        assert_eq!(parse("dans 1h30 point", now).unwrap().at, at(15, 30));
        assert_eq!(parse("dans 1 h 15", now).unwrap(), Reminder { at: at(15, 15), text: "Rappel".into() });
        assert_eq!(parse("16h appeler Paul", now), Some(Reminder { at: at(16, 0), text: "appeler Paul".into() }));
        assert_eq!(parse("à 16h45 revue", now).unwrap().at, at(16, 45));
        assert_eq!(parse("16:05 x", now).unwrap().at, at(16, 5));
        assert_eq!(parse("16 h 30 x", now).unwrap().at, at(16, 30));
        // heure passée : demain
        assert_eq!(parse("9h stand-up", now).unwrap().at, at(9, 0) + 86_400_000);
        assert_eq!(parse("demain 9h30 revue", now).unwrap().at, at(9, 30) + 86_400_000);
        assert_eq!(parse("appeler Paul", now), None);
        assert_eq!(parse("dans", now), None);
    }
}
