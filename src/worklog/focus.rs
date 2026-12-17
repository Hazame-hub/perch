//! Tâche en cours et minuteur de concentration. Pur, pour être testé.
//! Un minuteur arrêté devient directement une réponse de la file (début et fin exacts), et la question suivante
//! repart de l'arrêt : le même temps n'est jamais compté deux fois.

#[derive(Clone, Debug, PartialEq)]
pub struct Run { pub start: i64, pub text: String, pub goal_min: Option<u32>, pub goal_alerted: bool, /** En pause depuis. */ pub paused: Option<i64> }

#[derive(Clone, Debug, Default)]
pub struct Focus { pub current: Option<String>, pub run: Option<Run>, pub parked: Vec<Parked> }

/// Tâche mise de côté : son temps déjà enregistré aujourd'hui, pour reprendre où on en était.
#[derive(Clone, Debug, PartialEq)]
pub struct Parked { pub text: String, pub done_ms: i64, pub since: i64 }

/// Au plus 6 tâches en attente : les plus anciennes sortent.
pub const MAX_PARKED: usize = 6;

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
        self.run = Some(Run { start: now, text, goal_min, goal_alerted: false, paused: None });
        true
    }
    /// Arrête ; renvoie (début, fin, texte) à mettre en file si la session compte.
    /// Arrêté en pause : la fin est le moment de la pause.
    pub fn stop(&mut self, now: i64) -> Option<(i64, i64, String)> {
        let r = self.run.take()?;
        let end = r.paused.unwrap_or(now);
        (end - r.start >= MIN_RUN_MS).then_some((r.start, end, r.text))
    }
    /// Met la tâche en cours de côté (le minuteur s'arrête et son temps est enregistré) ; renvoie le segment à saisir.
    pub fn park(&mut self, now: i64) -> Option<(i64, i64, String)> {
        let text = self.run.as_ref().map(|r| r.text.clone()).or_else(|| self.current.clone())?;
        let done = self.elapsed_ms(now);
        let seg = self.stop(now);
        let prev = self.take_parked(&text).map(|p| p.done_ms).unwrap_or(0);
        self.parked.insert(0, Parked { text, done_ms: prev + if seg.is_some() { done } else { 0 }, since: now });
        self.parked.truncate(MAX_PARKED);
        self.current = None;
        seg
    }
    /// Passe à `text` : la tâche en cours est mise de côté, `text` sort de la file d'attente et son minuteur démarre.
    pub fn switch(&mut self, now: i64, text: &str) -> Option<(i64, i64, String)> {
        let t = text.trim();
        let goal = self.run.as_ref().and_then(|r| r.goal_min);
        let seg = if self.run.is_some() || self.current.as_deref().is_some_and(|c| c != t) { self.park(now) } else { None };
        self.take_parked(t);
        self.set_current(t);
        self.start(now, goal);
        seg
    }
    fn take_parked(&mut self, text: &str) -> Option<Parked> {
        let i = self.parked.iter().position(|p| p.text == text)?;
        Some(self.parked.remove(i))
    }
    pub fn forget_parked(&mut self, text: &str) { self.take_parked(text); }
    pub fn elapsed_ms(&self, now: i64) -> i64 { self.run.as_ref().map(|r| (r.paused.unwrap_or(now) - r.start).max(0)).unwrap_or(0) }
    pub fn is_paused(&self) -> bool { self.run.as_ref().is_some_and(|r| r.paused.is_some()) }
    /// Pause : le temps écoulé est gelé.
    pub fn pause(&mut self, now: i64) { if let Some(r) = self.run.as_mut() && r.paused.is_none() { r.paused = Some(now); } }
    /// Reprise : le début est décalé de la durée de la pause, qui n'est donc pas comptée.
    pub fn resume(&mut self, now: i64) {
        if let Some(r) = self.run.as_mut() && let Some(p) = r.paused.take() { r.start += (now - p).max(0); }
    }
    /// Vrai une seule fois, quand l'objectif (25 min, 50 min…) est atteint.
    pub fn goal_reached(&mut self, now: i64) -> bool {
        match &mut self.run {
            Some(r) if !r.goal_alerted && r.goal_min.is_some_and(|g| r.paused.unwrap_or(now) - r.start >= g as i64 * 60_000) => { r.goal_alerted = true; true }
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
    #[test]
    fn pause_non_comptee() {
        let mut f = Focus::default();
        f.set_current("ABC-1");
        f.start(0, Some(25));
        f.pause(10 * M);
        assert!(f.is_paused());
        assert_eq!(f.elapsed_ms(40 * M), 10 * M);
        assert!(!f.goal_reached(40 * M));
        f.resume(40 * M);
        assert_eq!(f.elapsed_ms(45 * M), 15 * M);
        f.pause(50 * M);
        assert_eq!(f.stop(60 * M), Some((30 * M, 50 * M, "ABC-1".into())));
    }
    #[test]
    fn plusieurs_taches() {
        let mut f = Focus::default();
        f.set_current("A");
        assert!(f.start(0, None));
        // passer à B : A est enregistrée (0 → 20 min) et mise de côté
        assert_eq!(f.switch(20 * M, "B"), Some((0, 20 * M, "A".into())));
        assert_eq!(f.run.as_ref().unwrap().text, "B");
        assert_eq!(f.parked, vec![Parked { text: "A".into(), done_ms: 20 * M, since: 20 * M }]);
        // reprendre A : B part en attente, A revient avec son cumul effacé de la file
        assert_eq!(f.switch(30 * M, "A"), Some((20 * M, 30 * M, "B".into())));
        assert_eq!(f.parked.len(), 1);
        assert_eq!(f.parked[0].text, "B");
        // remettre A de côté : son temps s'additionne
        assert_eq!(f.park(45 * M), Some((30 * M, 45 * M, "A".into())));
        assert!(f.run.is_none() && f.current.is_none());
        assert_eq!(f.parked[0], Parked { text: "A".into(), done_ms: 15 * M, since: 45 * M });
        f.forget_parked("B");
        assert_eq!(f.parked.len(), 1);
    }
}
