//! Journal local de ce qui a été saisi (même après relève par le planner), pour le bilan du jour.
//! `journal.jsonl` : une ligne par saisie ; on garde 100 jours (carte de chaleur).
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Logged { pub start: i64, pub end: i64, pub text: String }

pub struct Journal { path: Option<PathBuf>, pub items: Vec<Logged> }

impl Journal {
    pub fn open(path: PathBuf, now: i64) -> Journal {
        let keep = now - 100 * 86_400_000;
        let items: Vec<Logged> = std::fs::read_to_string(&path).unwrap_or_default().lines()
            .filter_map(|l| serde_json::from_str::<Logged>(l).ok()).filter(|e| e.end >= keep).collect();
        let j = Journal { path: Some(path), items };
        j.rewrite();
        j
    }
    pub fn memory() -> Journal { Journal { path: None, items: Vec::new() } }
    pub fn add(&mut self, start: i64, end: i64, text: &str) {
        let e = Logged { start, end, text: text.to_string() };
        if let Some(p) = &self.path && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            let _ = writeln!(f, "{}", serde_json::to_string(&e).unwrap_or_default());
        }
        self.items.push(e);
    }
    /// Revue de fin de journée : la saisie [start, end] change de texte / de fin, ou disparaît (text = None, remove).
    pub fn edit(&mut self, start: i64, end: i64, text: Option<&str>, new_end: Option<i64>, remove: bool) {
        let Some(i) = self.items.iter().position(|e| e.start == start && e.end == end) else { return };
        if remove { self.items.remove(i); } else {
            if let Some(t) = text.map(str::trim).filter(|t| !t.is_empty()) { self.items[i].text = t.to_string(); }
            if let Some(x) = new_end.filter(|x| *x > start) { self.items[i].end = x; }
        }
        self.rewrite();
    }
    fn rewrite(&self) {
        if let Some(p) = &self.path {
            let s: String = self.items.iter().map(|e| serde_json::to_string(e).unwrap_or_default() + "\n").collect();
            let _ = std::fs::write(p, s);
        }
    }
}

/// Bilan d'une période : (libellé, minutes) du plus long au plus court, et le total.
/// Le libellé est la clé Jira en tête de la saisie s'il y en a une (« ABC-12 revue » → « ABC-12 »), sinon le texte.
pub fn summary(items: &[Logged], from: i64, to: i64) -> (Vec<(String, i64)>, i64) {
    let mut by: Vec<(String, i64)> = Vec::new();
    let mut total = 0;
    for e in items {
        let (a, b) = (e.start.max(from), e.end.min(to));
        if b <= a { continue; }
        let m = (b - a) / 60_000;
        total += m;
        let first = e.text.split_whitespace().next().unwrap_or("");
        let label = if super::plan::is_key(first) { first.to_string() } else { e.text.trim().to_string() };
        match by.iter_mut().find(|(l, _)| l.eq_ignore_ascii_case(&label)) { Some(x) => x.1 += m, None => by.push((label, m)) }
    }
    by.sort_by(|a, b| b.1.cmp(&a.1));
    (by, total)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regroupe_par_ticket() {
        let h = 3_600_000;
        let items = vec![
            Logged { start: 0, end: h, text: "ABC-1 revue".into() },
            Logged { start: h, end: 2 * h, text: "ABC-1 tests".into() },
            Logged { start: 2 * h, end: 2 * h + 30 * 60_000, text: "Réunion : Daily".into() },
            Logged { start: -h, end: 0, text: "hier".into() },
        ];
        let (by, total) = summary(&items, 0, 10 * h);
        assert_eq!(total, 150);
        assert_eq!(by, vec![("ABC-1".into(), 120), ("Réunion : Daily".into(), 30)]);
    }
}
