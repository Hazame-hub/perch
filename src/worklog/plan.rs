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

#[derive(Clone)]
pub struct Plans { inner: Arc<Mutex<(PathBuf, Vec<Day>)>> }

impl Plans {
    pub fn open(path: PathBuf) -> Plans {
        let days = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Plans { inner: Arc::new(Mutex::new((path, days))) }
    }
    /// Remplace les jours reçus, garde les autres (14 derniers jours au plus).
    pub fn put(&self, days: Vec<Day>) -> std::io::Result<usize> {
        let mut g = self.inner.lock().unwrap();
        let n = days.len();
        for d in days.into_iter().filter(|d| d.date.len() == 10) {
            g.1.retain(|x| x.date != d.date);
            g.1.push(d);
        }
        g.1.sort_by(|a, b| a.date.cmp(&b.date));
        let keep = g.1.len().saturating_sub(14);
        g.1.drain(..keep);
        std::fs::write(&g.0, serde_json::to_string_pretty(&g.1).unwrap())?;
        Ok(n)
    }
    pub fn tasks(&self, date: &str) -> Vec<Task> {
        self.inner.lock().unwrap().1.iter().find(|d| d.date == date).map(|d| d.tasks.clone()).unwrap_or_default()
    }
}
