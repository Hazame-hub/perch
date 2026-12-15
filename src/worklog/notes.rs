//! Notes rapides (`notes.json` dans le dossier de Perch) et historique du presse-papiers (en mémoire seulement).
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Note { pub id: u64, pub at: i64, pub text: String }

#[derive(Clone)]
pub struct Notes { path: PathBuf, items: Arc<Mutex<Vec<Note>>> }

pub const MAX_NOTES: usize = 50;

impl Notes {
    pub fn open(path: PathBuf) -> Notes {
        let items = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        Notes { path, items: Arc::new(Mutex::new(items)) }
    }
    /// Plus récente d'abord.
    pub fn list(&self) -> Vec<Note> { self.items.lock().unwrap().clone() }
    pub fn add(&self, at: i64, text: &str) -> std::io::Result<()> {
        let t = text.trim();
        if t.is_empty() { return Ok(()); }
        let mut v = self.items.lock().unwrap();
        let id = v.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        v.insert(0, Note { id, at, text: t.chars().take(500).collect() });
        v.truncate(MAX_NOTES);
        self.save(&v)
    }
    pub fn remove(&self, id: u64) -> std::io::Result<()> {
        let mut v = self.items.lock().unwrap();
        v.retain(|n| n.id != id);
        self.save(&v)
    }
    fn save(&self, v: &[Note]) -> std::io::Result<()> {
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(v).unwrap())?;
        std::fs::rename(tmp, &self.path)
    }
}

/// Derniers textes copiés, du plus récent au plus ancien, sans doublon. Jamais écrit sur disque.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Clips { pub items: Vec<String> }

pub const MAX_CLIPS: usize = 8;

impl Clips {
    /// Ajoute un texte copié ; renvoie false s'il est ignoré (vide, trop long, ou déjà en tête).
    pub fn push(&mut self, text: &str) -> bool {
        let t = text.trim_end_matches(['\r', '\n']);
        if t.trim().is_empty() || t.len() > 20_000 || self.items.first().is_some_and(|f| f == t) { return false; }
        self.items.retain(|x| x != t);
        self.items.insert(0, t.to_string());
        self.items.truncate(MAX_CLIPS);
        true
    }
}
