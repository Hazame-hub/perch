//! Intégrations : calendrier publié (ICS), appel de réunion saisi sur son ticket, alertes Jira venues de
//! l'extension, pages Confluence liées à un ticket, « Ne pas déranger » pendant un Pomodoro.
use super::*;
use perch::worklog::{coder, ics, plan::{self, TicketEvent}, pomodoro};
use ui::winx;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

const PREFIX: &str = "dpapi:";

#[derive(Default, Clone)]
pub(crate) struct IcsSt { pub n: usize, pub at: i64, pub err: Option<String> }

pub(crate) struct Ics {
    url: Arc<Mutex<Option<String>>>,
    kick: Arc<AtomicBool>,
    pub st: Arc<Mutex<IcsSt>>,
    pub edit: String,
}

fn decrypt(saved: &str) -> Option<String> {
    let raw = coder::unb64(saved.strip_prefix(PREFIX)?)?;
    String::from_utf8(ui::net::unprotect(&raw)?).ok()
}

/// « webcal:// » d'Outlook = https.
fn normalize(u: &str) -> String {
    let u = u.trim();
    match u.strip_prefix("webcal://") { Some(r) => format!("https://{r}"), None => u.to_string() }
}

impl Ics {
    pub fn start(cfg: &Config, plans: Plans, ctx: &egui::Context) -> Ics {
        let i = Ics { url: Arc::new(Mutex::new(decrypt(&cfg.ics_url))), kick: Arc::new(AtomicBool::new(true)), st: Default::default(), edit: String::new() };
        let (url, kick, st, ctx) = (i.url.clone(), i.kick.clone(), i.st.clone(), ctx.clone());
        let _ = std::thread::Builder::new().name("perch-ics".into()).spawn(move || {
            let mut last = Instant::now() - Duration::from_secs(3600);
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let due = kick.swap(false, Ordering::SeqCst) || last.elapsed() >= Duration::from_secs(15 * 60);
                let Some(u) = url.lock().unwrap().clone() else { continue };
                if !due { continue; }
                last = Instant::now();
                let n = now_ms();
                let r = ui::net::get(&u).map(|body| ics::meetings(&body, n - 86_400_000, n + 8 * 86_400_000));
                let mut g = st.lock().unwrap();
                match r {
                    Ok(list) if list.is_empty() && g.n == 0 => { g.err = Some("aucune réunion trouvée dans ce lien".into()); }
                    Ok(list) => { g.n = list.len(); g.err = None; g.at = n; let _ = plans.put_ics(list); }
                    Err(e) => g.err = Some(short(&e, 60)),
                }
                ctx.request_repaint();
            }
        });
        i
    }
    pub fn on(&self) -> bool { self.url.lock().unwrap().is_some() }
}

impl App {
    /// Chaque image : alertes Jira, « ne pas déranger » du Pomodoro.
    pub(crate) fn integr_tick(&mut self) {
        // alertes Jira (l'extension envoie la liste des tickets ; Perch compare avec la précédente)
        let ev = self.plans.take_events();
        if self.cfg.jira_alerts {
            for e in ev {
                match e {
                    TicketEvent::Status { key, summary, status } => self.badge(Icon::Check, format!("{key} → {status} · {}", short(&summary, 30)), pal().accent, 7.0),
                    TicketEvent::Assigned { key, summary } => self.badge(Icon::Target, format!("{} · {key} {}", tr("Assigné à toi"), short(&summary, 30)), pal().warn, 7.0),
                }
            }
        }
        // Pomodoro : silence pendant le travail, levé à la pause
        let work = self.m.pomo.as_ref().filter(|p| p.phase == pomodoro::Phase::Work && p.paused.is_none()).map(|p| p.until);
        match (self.cfg.pomo_dnd, work, self.m.pomo_dnd) {
            (true, Some(until), _) => {
                if !self.m.pomo_dnd {
                    self.m.pomo_dnd = true;
                    if self.cfg.windows_dnd { self.m.win_dnd = winx::set_windows_dnd(true); }
                }
                // le silence suit la fin du cycle (+5 min, remise à zéro…)
                if self.m.dnd_until < until { self.m.dnd_until = until; }
            }
            (_, _, true) => {
                self.m.pomo_dnd = false;
                if self.m.dnd_until > now_ms() { self.m.dnd_until = 0; }
                if self.m.win_dnd { winx::set_windows_dnd(false); self.m.win_dnd = false; }
            }
            _ => {}
        }
    }

    /// Fin d'un appel : si une réunion le recouvre et qu'on connaît son ticket (clé dans le titre, ou apprise),
    /// le temps est saisi tout seul. Renvoie false s'il faut demander.
    pub(crate) fn call_autolog(&mut self, start: i64, end: i64) -> bool {
        // tâche liée à la main pendant l'appel : elle passe avant tout le reste
        if let Some(t) = self.x.call_task.take() {
            let m = self.meeting_for_call(start, end);
            let key = t.split_whitespace().next().filter(|k| plan::is_key(k)).map(str::to_string);
            let text = match (&key, &m) { (Some(k), Some(m)) => format!("{k} Réunion : {}", m.title), _ => t.clone() };
            if let Ok(_) = self.queue.push(start, end, &text) {
                self.logged(start, end, &text);
                self.last_pending = self.queue.pending().len();
                self.island(Icon::Headset, format!("{} · {} → {}", tr("Appel saisi"), dur((end - start) / 1000), short(&t, 28)), pal().ok);
                self.x.call_meeting = None;
                return true;
            }
        }
        let Some(m) = self.meeting_for_call(start, end) else { return false };
        self.x.call_meeting = Some(m.title.clone());
        if !self.cfg.call_autolog { return false; }
        let projects: Vec<String> = self.plans.tickets().iter().filter_map(|t| t.key.rsplit_once('-').map(|(p, _)| p.to_string())).collect();
        let key = plan::find_keys(&m.title, &projects).into_iter().next()
            .or_else(|| self.cfg.meeting_tickets.get(&m.title.to_lowercase()).cloned());
        let Some(key) = key else { return false };
        let text = format!("{key} Réunion : {}", m.title);
        match self.queue.push(start, end, &text) {
            Ok(_) => {
                self.logged(start, end, &text);
                self.last_pending = self.queue.pending().len();
                self.island(Icon::Headset, format!("{} · {} → {key}", short(&m.title, 24), dur((end - start) / 1000)), pal().ok);
                self.x.call_meeting = None;
                true
            }
            Err(_) => false,
        }
    }

    /// « Lier une tâche » pendant un appel ou une réunion : le temps de l'appel ira à cette tâche, et si c'est
    /// un ticket, la réunion de l'agenda est retenue pour ce ticket (les prochaines fois, c'est automatique).
    pub(crate) fn link_call(&mut self, t: &str) {
        let prev = self.x.call_task.replace(t.to_string());
        self.push_undo(format!("{} : {}", tr("Appel lié"), short(t, 30)), crate::polish::UndoOp::CallTask(prev));
        let n = now_ms();
        if let Some(m) = self.meeting_now(n).filter(|m| m.start - n <= 10 * 60_000)
            && let Some(k) = t.split_whitespace().next().filter(|k| plan::is_key(k)) {
            self.cfg.meeting_tickets.insert(m.title.to_lowercase(), k.to_string());
            let _ = self.cfg.save(&data_dir().join("config.json"));
        }
        self.view = View::Peek;
        self.island(Icon::Target, format!("{} · {}", tr("Appel lié"), short(t, 40)), pal().ok);
    }

    /// Réponse donnée après un appel de réunion : si elle commence par une clé, la réunion est liée à ce ticket.
    pub(crate) fn learn_meeting(&mut self, answer: &str) {
        let Some(title) = self.x.call_meeting.take() else { return };
        let Some(k) = answer.split_whitespace().next().filter(|k| plan::is_key(k)) else { return };
        self.cfg.meeting_tickets.insert(title.to_lowercase(), k.to_string());
        while self.cfg.meeting_tickets.len() > 200 { let first = self.cfg.meeting_tickets.keys().next().cloned().unwrap(); self.cfg.meeting_tickets.remove(&first); }
        let _ = self.cfg.save(&data_dir().join("config.json"));
    }

    /// Page Confluence au premier plan : son titre (« Page - Espace - Confluence »).
    pub(crate) fn confluence_page(title: &str) -> Option<String> {
        if !title.contains("Confluence") { return None; }
        let page = title.split(" - ").next()?.trim();
        (!page.is_empty() && page != "Confluence").then(|| page.to_string())
    }

    /// Accueil : la page Confluence regardée à l'instant n'est liée à aucun ticket ; on propose la tâche en cours.
    pub(crate) fn confluence_row(&mut self, ui: &mut egui::Ui) {
        let Some((page, at)) = self.m.conf_page.clone() else { return };
        if now_ms() - at > 3 * 60_000 { return; }
        let Some(key) = self.focus.current.as_deref().and_then(|t| t.split_whitespace().next()).filter(|k| plan::is_key(k)).map(String::from) else { return };
        let mut link = false;
        design::card(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
                icons::paint(ui.painter(), r, Icon::File, pal().accent);
                ui.label(rt(format!("« {} »", short(&page, 34))).font(bold(13.0)));
                ui.label(rt(format!("{} {key} ?", tr("compter pour"))).font(reg(12.5)).color(SUB));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::button(ui, Icon::Close, 11.0, "Plus tard").clicked() { self.m.conf_page = None; }
                    if pill(ui, "Lier", true, true).hover_tr("Le temps passé sur cette page comptera pour ce ticket").clicked() { link = true; }
                });
            });
        });
        if link {
            self.cfg.confluence_links.insert(page.to_lowercase(), key.clone());
            let _ = self.cfg.save(&data_dir().join("config.json"));
            self.m.conf_page = None;
            self.island(Icon::Check, format!("{} → {key}", short(&page, 30)), pal().ok);
        }
    }

    /// Réglages : lien du calendrier publié (chiffré par Windows, jamais affiché).
    pub(crate) fn ics_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let st = self.ics.st.lock().unwrap().clone();
        ui.horizontal(|ui| {
            ui.label(rt("Calendrier").font(reg(13.0)).color(SUB));
            let has = !self.cfg.ics_url.is_empty();
            ui.add(egui::TextEdit::singleline(&mut self.ics.edit).password(true)
                .hint_text(rt(if has { "lien enregistré (chiffré)" } else { "lien ICS publié par Outlook" }).color(FAINT)).font(reg(13.0)).desired_width(260.0));
            if pill(ui, "Enregistrer", false, true).clicked() {
                let u = normalize(&std::mem::take(&mut self.ics.edit));
                if !u.starts_with("https://") { self.toast("Lien du calendrier : https:// ou webcal:// obligatoire", pal().warn, 3.0); return; }
                match ui::net::protect(u.as_bytes()) {
                    Some(enc) => { self.cfg.ics_url = format!("{PREFIX}{}", coder::b64(&enc)); *self.ics.url.lock().unwrap() = Some(u); self.ics.kick.store(true, Ordering::SeqCst); changed = true; self.toast("Calendrier enregistré", pal().ok, 1.5); }
                    None => self.toast("Chiffrement indisponible : lien non enregistré", pal().warn, 3.0),
                }
            }
            if has && icons::button(ui, Icon::Close, 12.0, "Oublier le lien").clicked() {
                self.cfg.ics_url.clear(); *self.ics.url.lock().unwrap() = None; let _ = self.plans.put_ics(Vec::new()); changed = true;
            }
            if self.ics.on() {
                match &st.err {
                    Some(e) => { ui.label(rt(e).font(reg(12.0)).color(pal().warn)); }
                    None if st.at > 0 => { ui.label(rt(format!("{} {} · {}", st.n, tr("réunions"), hm(st.at))).font(reg(12.0)).color(pal().ok)); }
                    None => { ui.label(rt("lecture…").font(reg(12.0)).color(SUB)); }
                }
            }
        });
        changed
    }
}
