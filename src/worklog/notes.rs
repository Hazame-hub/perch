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

/// Historique du presse-papiers : textes et images (captures d'écran comprises), 50 éléments,
/// épingles, recherche. Gardé dans `clips/` du dossier de Perch (index.json + une image PNG par capture).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ClipData {
    Text { text: String },
    Image { file: String, w: u32, h: u32, hash: u64 },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Clip { pub id: u64, pub at: i64, #[serde(default)] pub pinned: bool, #[serde(flatten)] pub data: ClipData }

impl Clip {
    pub fn text(&self) -> Option<&str> { if let ClipData::Text { text } = &self.data { Some(text) } else { None } }
    pub fn is_image(&self) -> bool { matches!(self.data, ClipData::Image { .. }) }
}

pub const MAX_CLIPS: usize = 50;
const MAX_TEXT: usize = 100_000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ClipFilter { All, Text, Images, Pinned }

pub struct ClipStore { dir: Option<PathBuf>, pub items: Vec<Clip>, next: u64 }

/// Empreinte FNV-1a (pour reconnaître une image déjà copiée).
pub fn hash(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes { h ^= *b as u64; h = h.wrapping_mul(0x100000001b3); }
    h
}

impl ClipStore {
    /// `dir` = None : en mémoire seulement.
    pub fn open(dir: Option<PathBuf>) -> ClipStore {
        let items: Vec<Clip> = dir.as_ref().and_then(|d| std::fs::read_to_string(d.join("index.json")).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let next = items.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        ClipStore { dir, items, next }
    }
    pub fn image_path(&self, c: &Clip) -> Option<PathBuf> {
        match (&self.dir, &c.data) { (Some(d), ClipData::Image { file, .. }) => Some(d.join(file)), _ => None }
    }
    fn bring_front(&mut self, pos: usize, at: i64) {
        let mut c = self.items.remove(pos);
        c.at = at;
        self.items.insert(0, c);
    }
    /// Ajoute un texte copié ; false s'il est vide, trop long ou déjà en tête.
    pub fn push_text(&mut self, at: i64, text: &str) -> bool {
        let t = text.trim_end_matches(['\r', '\n']);
        if t.trim().is_empty() || t.len() > MAX_TEXT { return false; }
        match self.items.iter().position(|c| c.text() == Some(t)) {
            Some(0) => return false,
            Some(p) => self.bring_front(p, at),
            None => { let id = self.next; self.next += 1; self.items.insert(0, Clip { id, at, pinned: false, data: ClipData::Text { text: t.to_string() } }); }
        }
        self.trim_and_save();
        true
    }
    /// Ajoute une image (PNG déjà encodé) ; `h` = empreinte des pixels.
    pub fn push_image(&mut self, at: i64, png: &[u8], w: u32, h: u32, pixels_hash: u64) -> bool {
        match self.items.iter().position(|c| matches!(c.data, ClipData::Image { hash, .. } if hash == pixels_hash)) {
            Some(0) => return false,
            Some(p) => self.bring_front(p, at),
            None => {
                let id = self.next; self.next += 1;
                let file = format!("img-{id}.png");
                if let Some(d) = &self.dir {
                    let _ = std::fs::create_dir_all(d);
                    if std::fs::write(d.join(&file), png).is_err() { return false; }
                }
                self.items.insert(0, Clip { id, at, pinned: false, data: ClipData::Image { file, w, h, hash: pixels_hash } });
            }
        }
        self.trim_and_save();
        true
    }
    pub fn set_pinned(&mut self, id: u64, pinned: bool) { if let Some(c) = self.items.iter_mut().find(|c| c.id == id) { c.pinned = pinned; } self.save(); }
    pub fn remove(&mut self, id: u64) {
        if let Some(p) = self.items.iter().position(|c| c.id == id) { let c = self.items.remove(p); self.drop_file(&c); }
        self.save();
    }
    /// Vide l'historique, sauf les éléments épinglés.
    pub fn clear(&mut self) {
        let (keep, gone): (Vec<Clip>, Vec<Clip>) = std::mem::take(&mut self.items).into_iter().partition(|c| c.pinned);
        for c in &gone { self.drop_file(c); }
        self.items = keep;
        self.save();
    }
    /// Épinglés d'abord, puis du plus récent au plus ancien ; `q` cherche dans les textes (sans casse).
    pub fn view(&self, q: &str, f: ClipFilter) -> Vec<Clip> {
        let q = q.trim().to_lowercase();
        let mut v: Vec<Clip> = self.items.iter().filter(|c| match f {
            ClipFilter::All => true, ClipFilter::Text => !c.is_image(), ClipFilter::Images => c.is_image(), ClipFilter::Pinned => c.pinned,
        }).filter(|c| q.is_empty() || match &c.data {
            ClipData::Text { text } => text.to_lowercase().contains(&q),
            ClipData::Image { .. } => "image capture".contains(&q),
        }).cloned().collect();
        v.sort_by_key(|c| (!c.pinned, std::cmp::Reverse(c.at)));
        v
    }
    fn drop_file(&self, c: &Clip) { if let Some(p) = self.image_path(c) { let _ = std::fs::remove_file(p); } }
    fn trim_and_save(&mut self) {
        // au-delà de 50, on retire les plus anciens non épinglés
        while self.items.iter().filter(|c| !c.pinned).count() > MAX_CLIPS {
            let Some(p) = self.items.iter().rposition(|c| !c.pinned) else { break };
            let c = self.items.remove(p);
            self.drop_file(&c);
        }
        self.save();
    }
    fn save(&self) {
        let Some(d) = &self.dir else { return };
        let _ = std::fs::create_dir_all(d);
        let tmp = d.join("index.tmp");
        if std::fs::write(&tmp, serde_json::to_string(&self.items).unwrap()).is_ok() { let _ = std::fs::rename(tmp, d.join("index.json")); }
    }
}

/// Dossier des notes du jour en Markdown : `Documents\Perch\notes` (ou `~/Documents/Perch/notes`).
pub fn markdown_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join("Documents").join("Perch").join("notes")
}

/// Ajoute `- HH:MM texte` au fichier `dir/AAAA-MM-JJ.md` (titre « # Notes du … » à la création). Renvoie le chemin.
pub fn append_markdown(dir: &std::path::Path, at: i64, text: &str) -> std::io::Result<PathBuf> {
    use chrono::TimeZone;
    use std::io::Write;
    let d = chrono::Local.timestamp_millis_opt(at).single().unwrap_or_else(chrono::Local::now);
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{}.md", d.format("%Y-%m-%d")));
    let new = !path.exists();
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
    if new { writeln!(f, "# Notes du {}\n", d.format("%Y-%m-%d"))?; }
    let mut lines = text.trim().lines();
    writeln!(f, "- {} {}", d.format("%H:%M"), lines.next().unwrap_or(""))?;
    for l in lines { writeln!(f, "  {l}")?; }
    Ok(path)
}

#[cfg(test)]
mod md_tests {
    #[test]
    fn fichier_du_jour() {
        let dir = std::env::temp_dir().join(format!("perch-md-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let at = chrono::Local::now().timestamp_millis();
        let p = super::append_markdown(&dir, at, "première idée").unwrap();
        super::append_markdown(&dir, at, "deux\nlignes").unwrap();
        let s = std::fs::read_to_string(&p).unwrap();
        assert!(s.starts_with("# Notes du "));
        assert_eq!(s.matches("# Notes").count(), 1);
        assert!(s.contains("première idée") && s.contains("\n  lignes\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
