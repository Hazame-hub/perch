//! Pomodoro : travail (minuteur Perch, donc saisi à la fin), pause courte, et une pause longue tous les N cycles.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase { Work, Break { long: bool } }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Durations { pub work_min: u32, pub short_min: u32, pub long_min: u32, pub long_every: u32 }

#[derive(Clone, Debug, PartialEq)]
pub struct Pomodoro { pub phase: Phase, pub started: i64, pub until: i64, pub done: u32, pub d: Durations, pub paused: Option<i64>,
    /// Pauses vraiment prises (jusqu'au bout) et leur durée totale (ms).
    pub breaks: u32, pub break_ms: i64 }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// Fin d'un cycle de travail (n = nombre de cycles faits) ; une pause commence.
    WorkDone { n: u32, long: bool, break_min: u32 },
    /// Fin de la pause : un nouveau cycle de travail commence.
    BreakDone,
}

impl Pomodoro {
    pub fn start(now: i64, d: Durations) -> Pomodoro {
        let d = Durations { work_min: d.work_min.clamp(5, 120), short_min: d.short_min.clamp(1, 30), long_min: d.long_min.clamp(1, 60), long_every: d.long_every.clamp(2, 10) };
        Pomodoro { phase: Phase::Work, started: now, until: now + d.work_min as i64 * 60_000, done: 0, d, paused: None, breaks: 0, break_ms: 0 }
    }
    /// Fait avancer la phase si son temps est écoulé.
    pub fn tick(&mut self, now: i64) -> Option<Event> {
        if self.paused.is_some() || now < self.until { return None; }
        match self.phase {
            Phase::Work => {
                self.done += 1;
                let long = self.done % self.d.long_every == 0;
                let m = if long { self.d.long_min } else { self.d.short_min };
                self.phase = Phase::Break { long };
                self.started = now;
                self.until = now + m as i64 * 60_000;
                Some(Event::WorkDone { n: self.done, long, break_min: m })
            }
            Phase::Break { .. } => {
                self.breaks += 1;
                self.break_ms += (now - self.started).max(0);
                self.phase = Phase::Work;
                self.started = now;
                self.until = now + self.d.work_min as i64 * 60_000;
                Some(Event::BreakDone)
            }
        }
    }
    pub fn left_ms(&self, now: i64) -> i64 { (self.until - self.paused.unwrap_or(now)).max(0) }
    pub fn frac(&self, now: i64) -> f32 { ((self.paused.unwrap_or(now) - self.started) as f32 / (self.until - self.started).max(1) as f32).clamp(0.0, 1.0) }
    /// Pause : le temps restant est gelé.
    pub fn pause(&mut self, now: i64) { if self.paused.is_none() { self.paused = Some(now); } }
    /// Reprise : renvoie la durée de la pause (ms), à retirer aussi du minuteur de travail.
    pub fn resume(&mut self, now: i64) -> i64 {
        let Some(p) = self.paused.take() else { return 0 };
        let d = (now - p).max(0);
        self.started += d;
        self.until += d;
        d
    }
    /// Fin de session : « +N min » de travail (le cycle n'est pas encore compté comme fait).
    pub fn extend_work(&mut self, now: i64, m: u32) {
        if matches!(self.phase, Phase::Break { .. }) { self.done = self.done.saturating_sub(1); }
        self.phase = Phase::Work; self.started = now; self.until = now + m as i64 * 60_000; self.paused = None;
    }
    /// Fin de session : passer la pause, nouveau cycle de travail tout de suite.
    pub fn skip_break(&mut self, now: i64) {
        // pause interrompue en cours de route : le temps déjà pris compte
        if matches!(self.phase, Phase::Break { .. }) && now - self.started >= 60_000 && self.paused.is_none() { self.breaks += 1; self.break_ms += now - self.started; }
        self.phase = Phase::Work; self.started = now; self.until = now + self.d.work_min as i64 * 60_000; self.paused = None;
    }
    /// Fin de pause : « +N min » de pause.
    pub fn extend_break(&mut self, now: i64, m: u32) {
        let long = matches!(self.phase, Phase::Break { long: true });
        self.phase = Phase::Break { long }; self.started = now; self.until = now + m as i64 * 60_000; self.paused = None;
    }
    /// Remet la phase en cours à zéro (compte à rebours complet, sans pause).
    pub fn restart_phase(&mut self, now: i64) {
        let m = match self.phase { Phase::Work => self.d.work_min, Phase::Break { long: true } => self.d.long_min, Phase::Break { long: false } => self.d.short_min };
        self.started = now; self.until = now + m as i64 * 60_000; self.paused = None;
    }
    /// Ajoute des minutes à la phase en cours.
    pub fn add_min(&mut self, m: u32) { self.until += m as i64 * 60_000; }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cycles_et_pause_longue() {
        let d = Durations { work_min: 25, short_min: 5, long_min: 15, long_every: 2 };
        let mut p = Pomodoro::start(0, d);
        assert_eq!(p.tick(60_000), None);
        assert_eq!(p.tick(25 * 60_000), Some(Event::WorkDone { n: 1, long: false, break_min: 5 }));
        assert_eq!(p.tick(30 * 60_000), Some(Event::BreakDone));
        assert_eq!(p.phase, Phase::Work);
        assert_eq!(p.tick(55 * 60_000), Some(Event::WorkDone { n: 2, long: true, break_min: 15 }));
        assert_eq!(p.until, 70 * 60_000);
        assert_eq!((p.breaks, p.break_ms), (1, 5 * 60_000));
        // pause longue coupée au bout de 4 min : comptée ; pause passée tout de suite : pas comptée
        p.skip_break(59 * 60_000);
        assert_eq!((p.breaks, p.break_ms), (2, 9 * 60_000));
        p.tick(84 * 60_000);
        p.skip_break(84 * 60_000 + 10_000);
        assert_eq!(p.breaks, 2);
    }
    #[test]
    fn pause_et_cinq_minutes() {
        let d = Durations { work_min: 25, short_min: 5, long_min: 15, long_every: 4 };
        let mut p = Pomodoro::start(0, d);
        p.pause(10 * 60_000);
        assert_eq!(p.tick(40 * 60_000), None);
        assert_eq!(p.left_ms(40 * 60_000), 15 * 60_000);
        assert_eq!(p.resume(20 * 60_000), 10 * 60_000);
        assert_eq!(p.until, 35 * 60_000);
        p.add_min(5);
        assert_eq!(p.tick(39 * 60_000), None);
        assert!(p.tick(40 * 60_000).is_some());
    }
    #[test]
    fn fin_de_session_au_choix() {
        let d = Durations { work_min: 25, short_min: 5, long_min: 15, long_every: 4 };
        let mut p = Pomodoro::start(0, d);
        assert!(matches!(p.tick(25 * 60_000), Some(Event::WorkDone { n: 1, .. })));
        p.extend_work(26 * 60_000, 5);
        assert_eq!((p.phase, p.done, p.until), (Phase::Work, 0, 31 * 60_000));
        assert!(matches!(p.tick(31 * 60_000), Some(Event::WorkDone { n: 1, .. })));
        p.skip_break(32 * 60_000);
        assert_eq!((p.phase, p.done, p.until), (Phase::Work, 1, 57 * 60_000));
    }
}
