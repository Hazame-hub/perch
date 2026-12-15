//! Étagère : fichiers déposés sur l'encoche, gardés sous la main (le chemin seulement, rien n'est copié).
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const MAX_FILES: usize = 30;

#[derive(Clone)]
pub struct Shelf { inner: Arc<Mutex<(PathBuf, Vec<PathBuf>)>> }

impl Shelf {
    /// Relit la liste, sans les fichiers qui n'existent plus.
    pub fn open(path: PathBuf) -> Shelf {
        let list: Vec<PathBuf> = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let list = list.into_iter().filter(|p| p.exists()).collect();
        Shelf { inner: Arc::new(Mutex::new((path, list))) }
    }
    fn save(g: &(PathBuf, Vec<PathBuf>)) { let _ = std::fs::write(&g.0, serde_json::to_string_pretty(&g.1).unwrap()); }
    /// Ajoute en tête (un fichier déjà là remonte). Renvoie le nombre ajouté.
    pub fn add(&self, paths: &[PathBuf]) -> usize {
        let mut g = self.inner.lock().unwrap();
        let mut n = 0;
        for p in paths.iter().rev() {
            g.1.retain(|x| x != p);
            g.1.insert(0, p.clone());
            n += 1;
        }
        g.1.truncate(MAX_FILES);
        Shelf::save(&g);
        n
    }
    pub fn remove(&self, p: &Path) { let mut g = self.inner.lock().unwrap(); g.1.retain(|x| x != p); Shelf::save(&g); }
    pub fn clear(&self) { let mut g = self.inner.lock().unwrap(); g.1.clear(); Shelf::save(&g); }
    pub fn list(&self) -> Vec<PathBuf> { self.inner.lock().unwrap().1.clone() }
}

/// « rapport.pdf · 2,4 Mo »
pub fn describe(p: &Path) -> String {
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string());
    match std::fs::metadata(p) {
        Ok(m) if m.is_dir() => format!("{name} · dossier"),
        Ok(m) => format!("{name} · {}", size(m.len())),
        Err(_) => name,
    }
}
pub fn size(b: u64) -> String {
    match b {
        0..1_000 => format!("{b} o"),
        1_000..1_000_000 => format!("{} Ko", b / 1_000),
        1_000_000..1_000_000_000 => format!("{:.1} Mo", b as f64 / 1e6).replace('.', ","),
        _ => format!("{:.1} Go", b as f64 / 1e9).replace('.', ","),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn etagere() {
        let d = std::env::temp_dir().join(format!("perch-shelf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("a.txt"), d.join("b.txt"));
        std::fs::write(&a, "x").unwrap(); std::fs::write(&b, "yy").unwrap();
        let s = Shelf::open(d.join("shelf.json"));
        assert_eq!(s.add(&[a.clone(), b.clone()]), 2);
        assert_eq!(s.list(), vec![a.clone(), b.clone()]);
        s.add(&[b.clone()]);
        assert_eq!(s.list(), vec![b.clone(), a.clone()]);
        std::fs::remove_file(&a).unwrap();
        assert_eq!(Shelf::open(d.join("shelf.json")).list(), vec![b.clone()]);   // disparu : retiré
        assert_eq!(describe(&b), "b.txt · 2 o");
        assert_eq!(size(2_400_000), "2,4 Mo");
    }
}
