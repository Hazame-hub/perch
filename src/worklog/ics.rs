//! Calendrier publié (lien ICS d'Outlook) : réunions d'une période, récurrences simples comprises.
//! Lecture seule ; les heures avec TZID sont prises à l'heure locale du PC (le cas d'un calendrier à soi).
use super::plan::Meeting;
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, TimeZone, Utc, Weekday};
use std::collections::{HashMap, HashSet};

#[derive(Default, Clone, Debug)]
struct Ev { uid: String, start: Option<i64>, end: Option<i64>, title: String, join: Option<String>, rrule: Option<String>, exdates: Vec<i64>, recur_id: Option<i64>, cancelled: bool, all_day: bool }

fn unescape(s: &str) -> String { s.replace("\\n", " ").replace("\\N", " ").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\") }

/// « 20261215T090000Z », « 20261215T090000 » (heure locale), « 20261215 » (journée).
fn parse_dt(params: &str, v: &str) -> Option<(i64, bool)> {
    let v = v.trim();
    if params.contains("VALUE=DATE") && !params.contains("DATE-TIME") || v.len() == 8 {
        let d = NaiveDate::parse_from_str(v, "%Y%m%d").ok()?;
        return Local.from_local_datetime(&d.and_hms_opt(0, 0, 0)?).earliest().map(|t| (t.timestamp_millis(), true));
    }
    let utc = v.ends_with('Z');
    let n = NaiveDateTime::parse_from_str(v.trim_end_matches('Z'), "%Y%m%dT%H%M%S").ok()?;
    let ms = if utc { Utc.from_utc_datetime(&n).timestamp_millis() } else { Local.from_local_datetime(&n).earliest()?.timestamp_millis() };
    Some((ms, false))
}

fn teams_link(s: &str) -> Option<String> {
    let i = s.find("https://teams.microsoft.com/")?;
    let end = s[i..].find(|c: char| c.is_whitespace() || c == '>' || c == '<' || c == '"' || c == '\\').map(|e| i + e).unwrap_or(s.len());
    Some(s[i..end].to_string())
}

fn events(text: &str) -> Vec<Ev> {
    // lignes repliées : une ligne qui commence par une espace continue la précédente
    let mut lines: Vec<String> = Vec::new();
    for l in text.lines() {
        let l = l.trim_end_matches('\r');
        if (l.starts_with(' ') || l.starts_with('\t')) && let Some(last) = lines.last_mut() { last.push_str(&l[1..]); } else { lines.push(l.to_string()); }
    }
    let mut out = Vec::new();
    let mut cur: Option<Ev> = None;
    let mut depth_alarm = false;
    for l in lines {
        match l.as_str() {
            "BEGIN:VEVENT" => { cur = Some(Ev::default()); continue; }
            "END:VEVENT" => { if let Some(e) = cur.take() { out.push(e); } continue; }
            "BEGIN:VALARM" => { depth_alarm = true; continue; }
            "END:VALARM" => { depth_alarm = false; continue; }
            _ => {}
        }
        let Some(e) = cur.as_mut() else { continue };
        if depth_alarm { continue; }
        let Some((head, val)) = l.split_once(':') else { continue };
        let (name, params) = head.split_once(';').unwrap_or((head, ""));
        match name.to_ascii_uppercase().as_str() {
            "UID" => e.uid = val.to_string(),
            "SUMMARY" => e.title = unescape(val).trim().to_string(),
            "DTSTART" => if let Some((t, d)) = parse_dt(params, val) { e.start = Some(t); e.all_day = d; },
            "DTEND" => e.end = parse_dt(params, val).map(|x| x.0),
            "RRULE" => e.rrule = Some(val.to_string()),
            "EXDATE" => for v in val.split(',') { if let Some((t, _)) = parse_dt(params, v) { e.exdates.push(t); } },
            "RECURRENCE-ID" => e.recur_id = parse_dt(params, val).map(|x| x.0),
            "STATUS" => e.cancelled = val.eq_ignore_ascii_case("CANCELLED"),
            "X-MICROSOFT-SKYPETEAMSMEETINGURL" | "URL" if val.starts_with("https://teams.microsoft.com/") => e.join = Some(val.to_string()),
            "DESCRIPTION" | "X-ALT-DESC" if e.join.is_none() => e.join = teams_link(&unescape(val)),
            _ => {}
        }
    }
    out
}

fn weekday(s: &str) -> Option<Weekday> {
    Some(match s.get(s.len().saturating_sub(2)..)? { "MO" => Weekday::Mon, "TU" => Weekday::Tue, "WE" => Weekday::Wed, "TH" => Weekday::Thu, "FR" => Weekday::Fri, "SA" => Weekday::Sat, "SU" => Weekday::Sun, _ => return None })
}

/// Débuts des occurrences d'une règle DAILY / WEEKLY (INTERVAL, BYDAY, COUNT, UNTIL) jusqu'à `to`.
fn occurrences(start: i64, rule: &str, to: i64) -> Vec<i64> {
    let kv: HashMap<String, String> = rule.split(';').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.to_ascii_uppercase(), v.to_string())).collect();
    let freq = kv.get("FREQ").map(String::as_str).unwrap_or("");
    let interval = kv.get("INTERVAL").and_then(|v| v.parse::<i64>().ok()).unwrap_or(1).max(1);
    let count = kv.get("COUNT").and_then(|v| v.parse::<usize>().ok());
    let until = kv.get("UNTIL").and_then(|v| parse_dt("", v)).map(|x| x.0 + 86_399_000 * (v_is_date(kv.get("UNTIL")) as i64));
    let Some(first) = Local.timestamp_millis_opt(start).single() else { return vec![] };
    let days: Vec<Weekday> = kv.get("BYDAY").map(|v| v.split(',').filter_map(weekday).collect()).unwrap_or_default();
    let mut out = Vec::new();
    let limit = until.unwrap_or(i64::MAX).min(to);
    let mut n = 0usize;
    for i in 0..3700i64 {
        let day = first.date_naive() + Duration::days(i);
        let ok = match freq {
            "DAILY" => i % interval == 0,
            "WEEKLY" => {
                let week = (day - Duration::days(day.weekday().num_days_from_monday() as i64) - (first.date_naive() - Duration::days(first.weekday().num_days_from_monday() as i64))).num_days() / 7;
                week % interval == 0 && if days.is_empty() { day.weekday() == first.weekday() } else { days.contains(&day.weekday()) }
            }
            _ => i == 0,
        };
        if !ok { continue; }
        let Some(t) = Local.from_local_datetime(&day.and_time(first.time())).earliest().map(|t| t.timestamp_millis()) else { continue };
        if t > limit { break; }
        if t < start { continue; }
        out.push(t);
        n += 1;
        if count.is_some_and(|c| n >= c) { break; }
    }
    out
}
fn v_is_date(v: Option<&String>) -> bool { v.is_some_and(|v| v.len() == 8) }

/// Réunions (pas les journées entières ni les annulées) qui recouvrent [from, to].
pub fn meetings(text: &str, from: i64, to: i64) -> Vec<Meeting> {
    let evs = events(text);
    // occurrences déplacées ou annulées une à une : (uid, début d'origine)
    let moved: HashSet<(String, i64)> = evs.iter().filter_map(|e| e.recur_id.map(|r| (e.uid.clone(), r))).collect();
    let mut out = Vec::new();
    for e in &evs {
        let (Some(s), false, false) = (e.start, e.all_day, e.cancelled) else { continue };
        if e.title.is_empty() { continue; }
        let len = e.end.unwrap_or(s + 30 * 60_000).max(s + 60_000) - s;
        let starts = match (&e.rrule, e.recur_id) { (Some(r), None) => occurrences(s, r, to), _ => vec![s] };
        for st in starts {
            if e.recur_id.is_none() && (e.exdates.contains(&st) || moved.contains(&(e.uid.clone(), st))) { continue; }
            if st < to && st + len > from { out.push(Meeting { start: st, end: st + len, title: e.title.clone(), join: e.join.clone() }); }
        }
    }
    out.sort_by_key(|m| m.start);
    out.dedup_by(|a, b| a.start == b.start && a.title == b.title);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ms(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 { Local.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap().timestamp_millis() }
    const CAL: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Daily \\, équipe\r\nDTSTART;TZID=Romance Standard Time:20261214T093000\r\nDTEND;TZID=Romance Standard Time:20261214T094500\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR\r\nEXDATE;TZID=Romance Standard Time:20261216T093000\r\nDESCRIPTION:Rejoindre : https://teams.microsoft.com/l/meetup-join/abc\\n\r\nBEGIN:VALARM\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:a\r\nRECURRENCE-ID;TZID=Romance Standard Time:20261217T093000\r\nSUMMARY:Daily (décalé)\r\nDTSTART;TZID=Romance Standard Time:20261217T110000\r\nDTEND;TZID=Romance Standard Time:20261217T111500\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b\r\nSUMMARY:Revue ABC-123\r\nDTSTART:20261215T130000Z\r\nDTEND:20261215T140000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:c\r\nSUMMARY:Congés\r\nDTSTART;VALUE=DATE:20261215\r\nDTEND;VALUE=DATE:20261216\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:d\r\nSUMMARY:Annulée\r\nSTATUS:CANCELLED\r\nDTSTART:20261215T150000Z\r\nDTEND:20261215T153000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    #[test]
    fn semaine() {
        let m = meetings(CAL, ms(2026, 12, 14, 0, 0), ms(2026, 12, 19, 0, 0));
        let daily: Vec<i64> = m.iter().filter(|x| x.title.starts_with("Daily")).map(|x| x.start).collect();
        // lun, mar, (mer exclu), jeu déplacé à 11 h, ven
        assert_eq!(daily, vec![ms(2026, 12, 14, 9, 30), ms(2026, 12, 15, 9, 30), ms(2026, 12, 17, 11, 0), ms(2026, 12, 18, 9, 30)]);
        let d = m.iter().find(|x| x.start == ms(2026, 12, 14, 9, 30)).unwrap();
        assert_eq!(d.title, "Daily , équipe");
        assert_eq!(d.end - d.start, 15 * 60_000);
        assert_eq!(d.join.as_deref(), Some("https://teams.microsoft.com/l/meetup-join/abc"));
        assert!(m.iter().any(|x| x.title == "Revue ABC-123" && x.start == Utc.with_ymd_and_hms(2026, 12, 15, 13, 0, 0).unwrap().timestamp_millis()));
        assert!(!m.iter().any(|x| x.title == "Congés" || x.title == "Annulée"));
    }
    #[test]
    fn compte_et_jusqua() {
        let s = ms(2026, 1, 5, 10, 0);
        assert_eq!(occurrences(s, "FREQ=DAILY;COUNT=3", i64::MAX).len(), 3);
        assert_eq!(occurrences(s, "FREQ=WEEKLY;INTERVAL=2;UNTIL=20260202T000000Z", i64::MAX).len(), 2);
    }
}
