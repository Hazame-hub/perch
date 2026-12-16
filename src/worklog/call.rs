//! Appels : le micro utilisé plus de quelques minutes = un appel (Teams, Zoom, Meet…). Pendant l'appel la question
//! attend ; à la fin, Perch propose de saisir sa durée.

/// Micro coupé moins longtemps que ça : même appel (sourdine, changement de périphérique).
pub const GAP_MS: i64 = 20_000;
/// Au-delà : c'est un appel (la question attend).
pub const CONFIRM_MS: i64 = 60_000;
/// Appel assez long pour proposer de le saisir.
pub const MIN_CALL_MS: i64 = 3 * 60_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Call { pub start: i64, pub end: i64, pub app: String }

#[derive(Default, Debug)]
pub struct CallTracker { start: Option<i64>, last_seen: i64, app: String }

impl CallTracker {
    /// À appeler ~1 fois par seconde avec les applis qui utilisent le micro. Renvoie l'appel qui vient de finir,
    /// s'il a duré assez longtemps.
    pub fn feed(&mut self, now: i64, mic_apps: &[String]) -> Option<Call> {
        let apps: Vec<&String> = mic_apps.iter().filter(|a| !a.eq_ignore_ascii_case("perch")).collect();
        if let Some(a) = apps.first() {
            if self.start.is_none() { self.start = Some(now); self.app = (*a).clone(); }
            self.last_seen = now;
            return None;
        }
        let start = self.start?;
        if now - self.last_seen < GAP_MS { return None; }
        self.start = None;
        let end = self.last_seen;
        (end - start >= MIN_CALL_MS).then(|| Call { start, end, app: std::mem::take(&mut self.app) })
    }
    /// Appel en cours (micro utilisé depuis au moins une minute) : début et appli.
    pub fn current(&self, now: i64) -> Option<(i64, &str)> {
        self.start.filter(|s| now - s >= CONFIRM_MS).map(|s| (s, self.app.as_str()))
    }
}

/// Une fenêtre Teams porte le titre de la réunion (« Point hebdo | Microsoft Teams ») ?
pub fn window_is_meeting(window: &str, meeting: &str) -> bool {
    if !window.contains(" | ") { return false; }
    let norm = |s: &str| s.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    let w = norm(window.split(" | ").next().unwrap_or(window));
    let m = norm(meeting);
    if w.chars().count() < 4 || m.chars().count() < 4 { return false; }
    let head: String = m.chars().take(24).collect();
    w.contains(&head) || m.contains(&w) && w.chars().count() >= 8
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fenetre_reunion() {
        assert!(window_is_meeting("Point hebdo équipe | Microsoft Teams", "Point  hebdo équipe"));
        assert!(window_is_meeting("ABC-123 Revue du sprint 42 avec l'équipe produit | Microsoft Teams", "ABC-123 Revue du sprint 42 avec l'équipe produit et support"));
        assert!(!window_is_meeting("Conversation | Microsoft Teams", "Point hebdo"));
        assert!(!window_is_meeting("Microsoft Teams", "Teams"));
    }
    const S: i64 = 1000;
    #[test]
    fn appel_detecte_et_trous_toleres() {
        let mut t = CallTracker::default();
        let teams = vec!["Teams".to_string()];
        assert_eq!(t.feed(0, &teams), None);
        assert_eq!(t.current(30 * S), None);                     // moins d'une minute : pas encore un appel
        for s in 1..=300 { if !(100..110).contains(&s) { assert_eq!(t.feed(s * S, &teams), None); } else { assert_eq!(t.feed(s * S, &[]), None); } }
        assert_eq!(t.current(300 * S), Some((0, "Teams")));
        assert_eq!(t.feed(310 * S, &[]), None);                  // micro coupé 10 s : encore l'appel
        assert_eq!(t.feed(321 * S, &[]), Some(Call { start: 0, end: 300 * S, app: "Teams".into() }));
        assert_eq!(t.current(330 * S), None);
    }
    #[test]
    fn trop_court_ou_perch_ignore() {
        let mut t = CallTracker::default();
        t.feed(0, &["chrome".into()]);
        t.feed(60 * S, &["chrome".into()]);
        assert_eq!(t.feed(100 * S, &[]), None);                  // 1 min : pas proposé
        assert_eq!(t.feed(0, &["perch".into()]), None);
        assert_eq!(t.current(120 * S), None);
    }
}
