use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Une réponse : de `start` à `end` (ms epoch), « sur quoi as-tu travaillé ? » → `text`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub id: String,
    pub start: i64,
    pub end: i64,
    pub text: String,
}

/// File des réponses non acquittées, persistée en JSONL : rien ne se perd si l'extension est fermée
/// ou si Notch redémarre. Partagée entre l'interface et le serveur.
#[derive(Clone)]
pub struct Queue { inner: Arc<Mutex<Inner>> }
struct Inner { path: PathBuf, entries: Vec<Entry>, seq: u64 }

impl Queue {
    pub fn open(path: PathBuf) -> Queue {
        let entries = std::fs::read_to_string(&path).map(|s| s.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()).unwrap_or_default();
        Queue { inner: Arc::new(Mutex::new(Inner { path, entries, seq: 0 })) }
    }
    pub fn push(&self, start: i64, end: i64, text: &str) -> std::io::Result<Entry> {
        let mut g = self.inner.lock().unwrap();
        g.seq += 1;
        let e = Entry { id: format!("{end}-{}-{}", std::process::id(), g.seq), start, end, text: text.trim().to_string() };
        if let Some(d) = g.path.parent() { std::fs::create_dir_all(d)?; }
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&g.path)?;
        writeln!(f, "{}", serde_json::to_string(&e).unwrap())?;
        g.entries.push(e.clone());
        Ok(e)
    }
    pub fn pending(&self) -> Vec<Entry> { self.inner.lock().unwrap().entries.clone() }
    /// Retire les ids acquittés et réécrit le fichier (écriture atomique par renommage).
    pub fn ack(&self, ids: &[String]) -> std::io::Result<usize> {
        let mut g = self.inner.lock().unwrap();
        let before = g.entries.len();
        g.entries.retain(|e| !ids.contains(&e.id));
        let removed = before - g.entries.len();
        if removed > 0 { save(&g)?; }
        Ok(removed)
    }
    /// Revue de fin de journée : change le texte et/ou la fin d'une réponse pas encore relevée.
    /// false si elle a déjà été relevée par le planner (ou n'existe pas).
    pub fn edit(&self, id: &str, text: Option<&str>, end: Option<i64>) -> std::io::Result<bool> {
        let mut g = self.inner.lock().unwrap();
        let Some(e) = g.entries.iter_mut().find(|e| e.id == id) else { return Ok(false) };
        if let Some(t) = text.map(str::trim).filter(|t| !t.is_empty()) { e.text = t.to_string(); }
        if let Some(x) = end.filter(|x| *x > e.start) { e.end = x; }
        save(&g)?;
        Ok(true)
    }
    /// Réponses récentes distinctes, la plus récente d'abord (pour l'autocomplétion).
    pub fn recent_texts(&self, history: &[String], n: usize) -> Vec<String> {
        let g = self.inner.lock().unwrap();
        let mut out: Vec<String> = Vec::new();
        for t in g.entries.iter().rev().map(|e| &e.text).chain(history.iter()) {
            if !t.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(t)) { out.push(t.clone()); }
            if out.len() >= n { break; }
        }
        out
    }
}

fn save(g: &Inner) -> std::io::Result<()> {
    let tmp = g.path.with_extension("tmp");
    let body: String = g.entries.iter().map(|e| serde_json::to_string(e).unwrap() + "\n").collect();
    std::fs::write(&tmp, body)?;
    std::fs::rename(&tmp, &g.path)
}
