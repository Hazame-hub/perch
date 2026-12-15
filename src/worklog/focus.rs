//! Tâche en cours et minuteur de concentration. Pur, pour être testé.
//! Un minuteur arrêté devient directement une réponse de la file (début et fin exacts), et la question suivante
//! repart de l'arrêt : le même temps n'est jamais compté deux fois.

#[derive(Clone, Debug, PartialEq)]
pub struct Run { pub start: i64, pub text: String, pub goal_min: Option<u32>, pub goal_alerted: bool }

#[derive(Clone, Debug, Default)]
pub struct Focus { pub current: Option<String>, pub run: Option<Run> }

/// Moins d'une minute : faux départ, rien n'est enregistré.
pub const MIN_RUN_MS: i64 = 60_000;

impl Focus {
    pub fn set_current(&mut self, text: &str) {
        let t = text.trim();
        self.current = if t.is_empty() { None } else { Some(t.to_string()) };
    }
    /// Démarre sur la tâche en cours (refusé sans tâche ou si un minuteur tourne déjà).
    pub fn start(&mut self, now: i64, goal_min: Option<u32>) -> bool {
        if self.run.is_some() { return false; }
        let Some(text) = self.current.clone() else { return false };
        self.run = Some(Run { start: now, text, goal_min, goal_alerted: false });
        true
    }
    /// Arrête ; renvoie (début, fin, texte) à mettre en file si la session compte.
    pub fn stop(&mut self, now: i64) -> Option<(i64, i64, String)> {
        let r = self.run.take()?;
        (now - r.start >= MIN_RUN_MS).then_some((r.start, now, r.text))
    }
    pub fn elapsed_ms(&self, now: i64) -> i64 { self.run.as_ref().map(|r| (now - r.start).max(0)).unwrap_or(0) }
    /// Vrai une seule fois, quand l'objectif (25 min, 50 min…) est atteint.
    pub fn goal_reached(&mut self, now: i64) -> bool {
        match &mut self.run {
            Some(r) if !r.goal_alerted && r.goal_min.is_some_and(|g| now - r.start >= g as i64 * 60_000) => { r.goal_alerted = true; true }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const M: i64 = 60_000;
    #[test]
    fn cycle_complet() {
        let mut f = Focus::default();
        assert!(!f.start(0, None));                       // pas de tâche en cours
        f.set_current("  ABC-42 export ");
        assert_eq!(f.current.as_deref(), Some("ABC-42 export"));
        assert!(f.start(0, Some(25)));
        assert!(!f.start(5, None));                       // déjà lancé
        assert!(!f.goal_reached(24 * M));
        assert!(f.goal_reached(25 * M));
        assert!(!f.goal_reached(26 * M));                 // une seule alerte
        assert_eq!(f.elapsed_ms(30 * M), 30 * M);
        assert_eq!(f.stop(30 * M), Some((0, 30 * M, "ABC-42 export".into())));
        assert!(f.run.is_none());
        assert!(f.start(40 * M, None));
        assert_eq!(f.stop(40 * M + 30_000), None);        // faux départ
        f.set_current("");
        assert!(f.current.is_none());
    }
}
