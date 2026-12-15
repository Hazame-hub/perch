//! Quand poser la question. Pur (aucune horloge ni E/S) pour être testé.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    /// Rien à faire.
    Wait,
    /// Demander « sur quoi as-tu travaillé depuis `since` ? ».
    Ask { since: i64 },
    /// Trop longtemps inactif ou hors plage horaire : la période repart de `from` sans rien demander.
    Reset { from: i64 },
}

#[derive(Clone, Debug)]
pub struct Schedule {
    /// Début de la période en cours (ms).
    pub since: i64,
    /// Pas de question avant cet instant (pause).
    pub paused_until: i64,
    /// Question affichée en attente de réponse.
    pub asking: bool,
}

pub struct Ctx { pub now: i64, pub idle_ms: i64, pub interval_ms: i64, pub idle_reset_ms: i64, pub in_hours: bool }

impl Schedule {
    pub fn new(now: i64) -> Self { Self { since: now, paused_until: 0, asking: false } }

    pub fn tick(&self, c: &Ctx) -> Action {
        if self.asking { return Action::Wait; }
        if !c.in_hours || c.now < self.paused_until { return Action::Reset { from: c.now }; }
        // Absent depuis longtemps : la période se termine au dernier geste, on la demande si elle compte, sinon on repart.
        if c.idle_ms >= c.idle_reset_ms {
            let last_input = c.now - c.idle_ms;
            return if last_input - self.since >= c.interval_ms / 2 { Action::Ask { since: self.since } } else { Action::Reset { from: c.now } };
        }
        if c.now - self.since >= c.interval_ms { Action::Ask { since: self.since } } else { Action::Wait }
    }

    /// Fin de période pour une question posée après une absence : le dernier geste, pas maintenant.
    pub fn period_end(&self, c: &Ctx) -> i64 { if c.idle_ms >= c.idle_reset_ms { c.now - c.idle_ms } else { c.now } }
}
