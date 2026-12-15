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

#[derive(Default, Serialize, Deserialize)]
struct Stored { #[serde(default)] days: Vec<Day>, #[serde(default)] meetings: Vec<Meeting> }

#[derive(Clone)]
pub struct Plans { inner: Arc<Mutex<(PathBuf, Stored)>> }

impl Plans {
    pub fn open(path: PathBuf) -> Plans {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        // ancien format : la liste des jours seule
        let st = serde_json::from_str::<Stored>(&text).ok()
            .or_else(|| serde_json::from_str::<Vec<Day>>(&text).ok().map(|days| Stored { days, meetings: vec![] }))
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
}
