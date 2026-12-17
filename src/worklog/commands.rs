//! Barre de commandes (lanceur) : ce qu'on tape au clavier → une action de Perch.
//! « 30 ABC-123 », « log 1h30 revue », « timer 25 », « pomo », « note … », « ssh web01 », « hier », « santé »…

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    /// saisir `min` minutes se terminant maintenant ; texte vide = tâche en cours
    Log { min: u32, text: String },
    Timer(u32),
    Pomodoro,
    Note(String),
    Ssh(String),
    /// agenda : décalage en jours (0 = aujourd'hui)
    Day(i64),
    Go(Place),
    Calm,
    Undo,
    Start(String),
    Stop,
    /// l'encoche revient au centre, en haut de l'écran
    Recenter,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place { Settings, Health, Notes, Clips, Activity, Files, Timer, Review }

/// Durée « 30 », « 30m », « 1h », « 1h30 », « 1:30 », « 90min » → minutes (1 à 12 h).
pub fn minutes(s: &str) -> Option<u32> {
    let s = s.trim().to_lowercase();
    let s = s.trim_end_matches("minutes").trim_end_matches("min").trim_end_matches('m');
    let m = if let Some((h, r)) = s.split_once(['h', ':']) {
        let h: u32 = h.parse().ok()?;
        let r: u32 = if r.is_empty() { 0 } else { r.parse().ok()? };
        if r >= 60 { return None; }
        h * 60 + r
    } else { s.parse().ok()? };
    (1..=720).contains(&m).then_some(m)
}

/// None = pas une commande (la recherche normale continue).
pub fn parse(q: &str) -> Option<Cmd> {
    let q = q.trim();
    if q.is_empty() { return None; }
    let (w, rest) = q.split_once(char::is_whitespace).map(|(a, b)| (a, b.trim())).unwrap_or((q, ""));
    let lw = w.to_lowercase();
    let word = lw.trim_start_matches('/');
    match word {
        "log" | "saisir" | "+" => {
            let (d, t) = rest.split_once(char::is_whitespace).map(|(a, b)| (a, b.trim())).unwrap_or((rest, ""));
            return minutes(d).map(|min| Cmd::Log { min, text: t.to_string() });
        }
        "timer" | "minuteur" => return Some(Cmd::Timer(minutes(rest).unwrap_or(25))),
        "pomo" | "pomodoro" => return Some(Cmd::Pomodoro),
        "note" if !rest.is_empty() => return Some(Cmd::Note(rest.to_string())),
        "ssh" | "rdp" if !rest.is_empty() && !rest.contains(char::is_whitespace) => return Some(Cmd::Ssh(rest.to_string())),
        "hier" | "yesterday" if rest.is_empty() => return Some(Cmd::Day(-1)),
        "demain" | "tomorrow" if rest.is_empty() => return Some(Cmd::Day(1)),
        "aujourd'hui" | "today" | "agenda" if rest.is_empty() => return Some(Cmd::Day(0)),
        "agenda" | "jour" | "day" => return rest.trim_start_matches('+').parse::<i64>().ok().filter(|d| d.abs() <= 60).map(Cmd::Day),
        "réglages" | "reglages" | "settings" => return Some(Cmd::Go(Place::Settings)),
        "santé" | "sante" | "health" => return Some(Cmd::Go(Place::Health)),
        "notes" => return Some(Cmd::Go(Place::Notes)),
        "presse-papiers" | "clips" | "clipboard" => return Some(Cmd::Go(Place::Clips)),
        "activité" | "activite" | "activity" => return Some(Cmd::Go(Place::Activity)),
        "fichiers" | "files" => return Some(Cmd::Go(Place::Files)),
        "revue" | "review" => return Some(Cmd::Go(Place::Review)),
        "calme" | "calm" if rest.is_empty() => return Some(Cmd::Calm),
        "annuler" | "undo" if rest.is_empty() => return Some(Cmd::Undo),
        "recentrer" | "centrer" | "recenter" | "center" | "centre" if rest.is_empty() => return Some(Cmd::Recenter),
        "position" if matches!(rest.to_lowercase().as_str(), "" | "d'origine" | "origine" | "reset" | "par défaut" | "par defaut" | "default") => return Some(Cmd::Recenter),
        "commencer" | "start" => return Some(Cmd::Start(rest.to_string())),
        "stop" | "arrêter" | "arreter" if rest.is_empty() => return Some(Cmd::Stop),
        _ => {}
    }
    // « 30 ABC-123 … » ou « 1h30 revue » : une durée en tête = saisir
    if !rest.is_empty() && w.chars().next().is_some_and(|c| c.is_ascii_digit()) && let Some(min) = minutes(w) {
        return Some(Cmd::Log { min, text: rest.to_string() });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn durees() {
        assert_eq!(minutes("30"), Some(30));
        assert_eq!(minutes("1h30"), Some(90));
        assert_eq!(minutes("1:05"), Some(65));
        assert_eq!(minutes("2h"), Some(120));
        assert_eq!(minutes("45min"), Some(45));
        assert_eq!(minutes("1h75"), None);
        assert_eq!(minutes("0"), None);
        assert_eq!(minutes("abc"), None);
    }
    #[test]
    fn commandes() {
        assert_eq!(parse("30 ABC-123 revue"), Some(Cmd::Log { min: 30, text: "ABC-123 revue".into() }));
        assert_eq!(parse("log 1h"), Some(Cmd::Log { min: 60, text: String::new() }));
        assert_eq!(parse("timer"), Some(Cmd::Timer(25)));
        assert_eq!(parse("minuteur 40"), Some(Cmd::Timer(40)));
        assert_eq!(parse("note appeler le support"), Some(Cmd::Note("appeler le support".into())));
        assert_eq!(parse("ssh web01"), Some(Cmd::Ssh("web01".into())));
        assert_eq!(parse("hier"), Some(Cmd::Day(-1)));
        assert_eq!(parse("agenda -3"), Some(Cmd::Day(-3)));
        assert_eq!(parse("Santé"), Some(Cmd::Go(Place::Health)));
        assert_eq!(parse("annuler"), Some(Cmd::Undo));
        assert_eq!(parse("recentrer"), Some(Cmd::Recenter));
        assert_eq!(parse("position reset"), Some(Cmd::Recenter));
        assert_eq!(parse("position ABC-1"), None);
        assert_eq!(parse("192.168.1.0/24"), None);
        assert_eq!(parse("ping host"), None);
        assert_eq!(parse("web01"), None);
        assert_eq!(parse("8.8.8.8"), None);
    }
}
