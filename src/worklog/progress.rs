//! Progression en direct envoyée par l'extension (téléchargements Chrome) : POST /wlp/v1/progress.
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Item {
    pub id: String,
    pub name: String,
    #[serde(default)] pub received: u64,
    /// 0 = taille inconnue.
    #[serde(default)] pub total: u64,
    /// "in_progress", "complete" ou "interrupted".
    pub state: String,
}

#[derive(Clone, Default)]
pub struct Progress { inner: Arc<Mutex<(Vec<Item>, Vec<Item>)>> }

impl Progress {
    /// Remplace la liste ; ce qui vient de se terminer part dans les événements (pastille « Téléchargé »).
    pub fn put(&self, items: Vec<Item>) -> usize {
        let mut g = self.inner.lock().unwrap();
        for it in &items {
            let was_running = g.0.iter().any(|p| p.id == it.id && p.state == "in_progress");
            if was_running && it.state != "in_progress" { g.1.push(it.clone()); }
        }
        let n = items.len();
        g.0 = items.into_iter().filter(|i| i.state == "in_progress").take(20).collect();
        n
    }
    /// En cours, le plus avancé d'abord.
    pub fn active(&self) -> Vec<Item> { self.inner.lock().unwrap().0.clone() }
    pub fn take_done(&self) -> Vec<Item> { std::mem::take(&mut self.inner.lock().unwrap().1) }
}

/// Fraction 0–1, None si la taille est inconnue.
pub fn frac(i: &Item) -> Option<f32> { (i.total > 0).then(|| (i.received as f32 / i.total as f32).clamp(0.0, 1.0)) }

#[cfg(test)]
mod tests {
    use super::*;
    fn it(id: &str, st: &str, r: u64) -> Item { Item { id: id.into(), name: format!("{id}.zip"), received: r, total: 100, state: st.into() } }
    #[test]
    fn telechargements() {
        let p = Progress::default();
        p.put(vec![it("a", "in_progress", 10), it("b", "complete", 100)]);
        assert_eq!(p.active().len(), 1);
        assert!(p.take_done().is_empty());                       // b déjà fini à la première vue : pas d'événement
        p.put(vec![it("a", "complete", 100)]);
        assert_eq!(p.take_done().iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["a"]);
        assert!(p.active().is_empty());
        assert_eq!(frac(&it("x", "in_progress", 25)), Some(0.25));
    }
}
