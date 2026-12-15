//! Tâches prévues, envoyées par l'extension (POST /wlp/v1/plan) : Notch les rappelle le matin et les propose
//! en choix rapides dans sa question. Copie locale dans plan.json pour survivre à un redémarrage.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Task {
    pub key: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub sec: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub note: Option<String>,
    #[serde(default)] pub done: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Day { pub date: String, pub tasks: Vec<Task> }

/// Réunion de l'agenda (lu par l'extension dans Outlook ou un .ics) : rappel, compte à rebours, bouton Rejoindre.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Meeting {
    pub start: i64,
    pub end: i64,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub join: Option<String>,
}

/// Ticket Jira « à moi » (assigné et ouvert, ou saisi récemment), envoyé par l'extension pour l'autocomplétion.
/// Perch ne contacte jamais Jira : il ne connaît que ce que l'extension lui donne.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Ticket {
    pub key: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub status: Option<String>,
    /// Reste à faire prévu (s), une fois le plan écrit dans Jira. Absent = pas de suivi du temps.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub rem: Option<i64>,
    /// Dépassement de l'estimation d'origine (s) : > 0 = dépassé, absent = dans les clous ou pas d'estimation.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub over: Option<i64>,
}

#[derive(Default, Serialize, Deserialize)]
struct Stored { #[serde(default)] days: Vec<Day>, #[serde(default)] meetings: Vec<Meeting>, #[serde(default)] tickets: Vec<Ticket> }

#[derive(Clone)]
pub struct Plans { inner: Arc<Mutex<(PathBuf, Stored)>> }

impl Plans {
    pub fn open(path: PathBuf) -> Plans {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        // ancien format : la liste des jours seule
        let st = serde_json::from_str::<Stored>(&text).ok()
            .or_else(|| serde_json::from_str::<Vec<Day>>(&text).ok().map(|days| Stored { days, ..Default::default() }))
            .unwrap_or_default();
        Plans { inner: Arc::new(Mutex::new((path, st))) }
    }
    fn save(g: &(PathBuf, Stored)) -> std::io::Result<()> { std::fs::write(&g.0, serde_json::to_string_pretty(&g.1).unwrap()) }
    /// Remplace toutes les réunions connues (l'extension envoie toujours la liste complète, sans URL autre que https).
    pub fn put_meetings(&self, mut list: Vec<Meeting>) -> std::io::Result<usize> {
        list.retain(|m| m.end > m.start && !m.title.is_empty());
        for m in &mut list { if m.join.as_deref().is_some_and(|u| !u.starts_with("https://")) { m.join = None; } }
        list.sort_by_key(|m| m.start);
        list.truncate(200);
        let mut g = self.inner.lock().unwrap();
        let n = list.len();
        g.1.meetings = list;
        Plans::save(&g)?;
        Ok(n)
    }
    /// Prochaine réunion pas encore finie à `now` (ms).
    pub fn next_meeting(&self, now: i64) -> Option<Meeting> {
        self.inner.lock().unwrap().1.meetings.iter().find(|m| m.end > now).cloned()
    }
    /// Réunions qui recouvrent la période [a, b].
    pub fn meetings_between(&self, a: i64, b: i64) -> Vec<Meeting> {
        self.inner.lock().unwrap().1.meetings.iter().filter(|m| m.start < b && m.end > a).cloned().collect()
    }
    /// Remplace les jours reçus, garde les autres (14 derniers jours au plus).
    pub fn put(&self, days: Vec<Day>) -> std::io::Result<usize> {
        let mut g = self.inner.lock().unwrap();
        let n = days.len();
        for d in days.into_iter().filter(|d| d.date.len() == 10) {
            g.1.days.retain(|x| x.date != d.date);
            g.1.days.push(d);
        }
        g.1.days.sort_by(|a, b| a.date.cmp(&b.date));
        let keep = g.1.days.len().saturating_sub(14);
        g.1.days.drain(..keep);
        Plans::save(&g)?;
        Ok(n)
    }
    pub fn tasks(&self, date: &str) -> Vec<Task> {
        self.inner.lock().unwrap().1.days.iter().find(|d| d.date == date).map(|d| d.tasks.clone()).unwrap_or_default()
    }
    /// Remplace la liste des tickets connus (l'extension envoie toujours la liste complète, dans son ordre de priorité).
    pub fn put_tickets(&self, mut list: Vec<Ticket>) -> std::io::Result<usize> {
        list.retain(|t| is_key(&t.key));
        let mut seen = std::collections::HashSet::new();
        list.retain(|t| seen.insert(t.key.clone()));
        for t in &mut list { t.summary = t.summary.chars().take(200).collect(); }
        list.truncate(500);
        let mut g = self.inner.lock().unwrap();
        let n = list.len();
        g.1.tickets = list;
        Plans::save(&g)?;
        Ok(n)
    }
    pub fn tickets(&self) -> Vec<Ticket> { self.inner.lock().unwrap().1.tickets.clone() }
    /// Ticket connu dont la clé ouvre le texte (« ABC-42 revue » → ABC-42), pour rappeler son titre.
    pub fn chosen(&self, text: &str) -> Option<Ticket> {
        let first = text.split_whitespace().next()?.to_uppercase();
        self.inner.lock().unwrap().1.tickets.iter().find(|t| t.key == first).cloned()
    }
    pub fn ticket_count(&self) -> usize { self.inner.lock().unwrap().1.tickets.len() }
    pub fn has_tickets(&self) -> bool { self.ticket_count() > 0 }
    /// Tickets qui correspondent à ce qui est tapé (voir [`suggest`]).
    pub fn suggest(&self, query: &str, n: usize) -> Vec<Ticket> { suggest(&self.inner.lock().unwrap().1.tickets, query, n) }
}

/// Clé Jira : PROJET-123 (lettres majuscules, chiffres ou _ puis un tiret et des chiffres).
pub fn is_key(s: &str) -> bool {
    let Some((p, n)) = s.rsplit_once('-') else { return false };
    p.len() >= 2 && p.len() <= 30 && p.starts_with(|c: char| c.is_ascii_uppercase())
        && p.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        && !n.is_empty() && n.len() <= 9 && n.chars().all(|c| c.is_ascii_digit())
}

/// Clés Jira dans un titre de fenêtre (« [ABC-123] Écran… - Jira », « feature/abc-123-login - VS Code »), dans l'ordre.
/// En minuscules (branches Git), seulement si le projet est connu (`projects`), pour éviter « utf-8 ».
pub fn find_keys(title: &str, projects: &[String]) -> Vec<String> {
    let b = title.as_bytes();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let starts = b[i].is_ascii_alphabetic() && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_'));
        if !starts { i += 1; continue; }
        let mut j = i;
        while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') { j += 1; }
        if j < b.len() && b[j] == b'-' && j + 1 < b.len() && b[j + 1].is_ascii_digit() {
            let mut k = j + 1;
            while k < b.len() && b[k].is_ascii_digit() { k += 1; }
            let end_ok = k == b.len() || !b[k].is_ascii_alphanumeric();
            let proj = &title[i..j];
            let upper = proj.chars().all(|c| !c.is_ascii_lowercase());
            let key = format!("{}-{}", proj.to_ascii_uppercase(), &title[j + 1..k]);
            if end_ok && is_key(&key) && (upper || projects.iter().any(|p| p.eq_ignore_ascii_case(proj))) && !out.contains(&key) { out.push(key); }
            i = k;
        } else { i = j; }
    }
    out
}

/// Minuscules sans accents, pour comparer « reunion » et « Réunion ».
pub fn fold(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).map(|c| match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a', 'ç' => 'c', 'è' | 'é' | 'ê' | 'ë' => 'e', 'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' => 'n', 'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o', 'ù' | 'ú' | 'û' | 'ü' => 'u', 'ý' | 'ÿ' => 'y', c => c,
    }).collect()
}

/// Autocomplétion : tickets dont la clé ou le résumé contient tous les mots tapés (casse et accents ignorés).
/// D'abord ceux dont la clé commence par le texte (« abc-4 »), puis ceux dont un mot du résumé commence
/// par le premier mot, puis le reste ; à égalité, l'ordre de l'extension (assignés ouverts, puis récents).
/// Rien quand le texte commence déjà par une clé suivie d'un espace : le ticket est choisi, on écrit le commentaire.
/// Texte vide : toute la liste (à parcourir), dans l'ordre de l'extension.
pub fn suggest(list: &[Ticket], query: &str, n: usize) -> Vec<Ticket> {
    let q = fold(query.trim_start());
    if let Some((first, _)) = q.split_once(char::is_whitespace) {
        if is_key(&first.to_uppercase()) { return vec![]; }
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    let Some(head) = words.first() else { return list.iter().take(n).cloned().collect() };
    let mut hits: Vec<(u8, &Ticket)> = list.iter().filter_map(|t| {
        let (key, sum) = (fold(&t.key), fold(&t.summary));
        let hay = format!("{key} {sum}");
        if !words.iter().all(|w| hay.contains(w)) { return None; }
        let rank = if key.starts_with(q.trim()) { 0 }
            else if sum.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(head)) { 1 }
            else { 2 };
        Some((rank, t))
    }).collect();
    hits.sort_by_key(|(r, _)| *r);
    hits.into_iter().take(n).map(|(_, t)| t.clone()).collect()
}

#[cfg(test)]
mod key_tests {
    use super::*;
    #[test]
    fn cles_dans_un_titre() {
        let p = vec!["APP".to_string()];
        assert_eq!(find_keys("[APP-12] Écran connexion - Jira", &p), vec!["APP-12"]);
        assert_eq!(find_keys("feature/app-123-login — perch - Visual Studio Code", &p), vec!["APP-123"]);
        assert_eq!(find_keys("utf-8 notes, x-1", &p), Vec::<String>::new());
        assert_eq!(find_keys("BLU-4 et BLU-4 puis OPS-77", &[]), vec!["BLU-4", "OPS-77"]);
    }
}
