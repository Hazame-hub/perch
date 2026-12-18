//! Réglages dans l'encoche (palette, options), ticket détecté, bilan du jour, VPN, musique en pause pendant les appels,
//! concentration au calme, Pomodoro, rappels, captures sur l'étagère, carillon, animation de charge.
use super::*;
use perch::worklog::{ide::{self, Ide}, journal::{self, Journal}, plan, pomodoro::{self, Pomodoro}, reminder::{self, Reminders}};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;
use ui::{notifs::Notif, winx};

pub(crate) struct More {
    pub journal: Journal,
    pub pomo: Option<Pomodoro>,
    pub reminders: Reminders,
    pub remind_text: String,
    /// Clés vues dans le titre de la fenêtre active : (clé, ms cumulées, dernière fois).
    seen: Vec<(String, i64, i64)>,
    title_at: Instant,
    pub vpn: Vec<String>,
    vpn_known: Option<bool>,
    vpn_at: Instant,
    pub reach: Arc<Mutex<Option<(String, Result<(), String>)>>>,
    reach_at: Option<Instant>,
    music_paused: bool,
    was_call: bool,
    held: Vec<Notif>,
    shots: HashSet<PathBuf>,
    shots_at: Instant,
    last_clip: u64,
    pub summary_shown: String,
    pub vpn_edit: String,
    /// Vue « Nouvelle tâche » : texte, ligne choisie, et ce qui démarre une fois la tâche choisie.
    pub task_text: String,
    pub task_sel: usize,
    pub after: After,
    /// Alertes en attente pendant qu'une autre est à l'écran (elles passent l'une après l'autre).
    pub queue: std::collections::VecDeque<(Icon, String, Color32, f32)>,
    /// Rappel arrivé à échéance, montré en carte (Fait / +10 min / +1 h).
    pub due: Option<(reminder::Reminder, Instant)>,
    pub tab_swipe: f32,
    /// Hauteur du contenu mesurée à l'image précédente (Accueil, Minuteur).
    pub measured: Option<(View, f32)>,
    /// Fin de phase du Pomodoro en attente de réponse.
    pub pomo_end: Option<(design::PomoEnd, Instant)>,
    /// Onglet Minuteur : mode choisi avant de démarrer (0 Pomodoro, 1 minuteur, 2 libre).
    pub timer_mode: u8,
    /// Durée du minuteur choisie sur la règle (minutes) et position pendant qu'on la fait glisser.
    pub timer_min: u32,
    pub timer_drag: Option<f32>,
    /// Rappels : 0 = rappel « dans N min », 1 = ne pas déranger.
    pub remind_mode: u8,
    pub remind_min: u32,
    /// Ne pas déranger : jusqu'à quand (ms) et durée choisie sur la règle.
    pub dnd_until: i64,
    pub dnd_min: u32,
    /// Fin de journée : minutes à enregistrer sur la tâche (None = le reste de l'objectif du jour).
    pub eod_min: Option<u32>,
    /// Animations : clic sur le café, confettis de l'objectif du jour, rappel d'étirement (ms du dernier).
    pub coffee_click: Option<Instant>,
    pub confetti: Option<Instant>,
    pub stretch_at: i64,
    /// « Ne pas déranger » posé par le Pomodoro (et celui de Windows), pour le lever à la pause.
    pub pomo_dnd: bool,
    pub win_dnd: bool,
    /// Dernière page Confluence non liée vue au premier plan (titre, quand).
    pub conf_page: Option<(String, i64)>,
    born: Instant,
    /// Dernier VS Code / code-server vu au premier plan, avec la clé tirée de sa branche, et quand.
    pub ide: Option<(Ide, Option<String>, i64)>,
    /// Temps passé dans l'éditeur sans mode travail (pour la proposition « Commencer ? »).
    code_ms: i64,
    /// Proposition affichée : quand elle est apparue.
    pub nudge: Option<i64>,
    nudge_at: i64,
}

/// Ce qui démarre quand la tâche est choisie.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum After { Nothing, Timer(Option<u32>), Pomodoro, Work, Log(u32), Call, Switch }

impl More {
    /// Horloge des animations (secondes depuis le lancement).
    pub fn anim_t(&self) -> f32 { self.born.elapsed().as_secs_f32() }
    pub fn new(cfg: &Config, dir: &std::path::Path, clips_last: u64) -> More {
        let shots = winx::screenshot_dirs().iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path())).collect();
        More {
            journal: Journal::open(dir.join("journal.jsonl"), now_ms()),
            pomo: None,
            reminders: Reminders::open(dir.join("reminders.json")),
            remind_text: String::new(),
            seen: Vec::new(),
            title_at: Instant::now(),
            vpn: Vec::new(),
            vpn_known: None,
            vpn_at: Instant::now() - Duration::from_secs(60),
            reach: Default::default(),
            reach_at: None,
            music_paused: false,
            was_call: false,
            held: Vec::new(),
            shots,
            shots_at: Instant::now(),
            last_clip: clips_last,
            summary_shown: String::new(),
            vpn_edit: cfg.vpn_check.clone(),
            task_text: String::new(),
            task_sel: 0,
            after: After::Nothing,
            queue: Default::default(),
            due: None,
            tab_swipe: 0.0,
            measured: None,
            pomo_end: None,
            timer_mode: 0,
            timer_min: 50,
            remind_mode: 0,
            remind_min: 10,
            dnd_until: 0,
            dnd_min: 60,
            eod_min: None,
            coffee_click: None,
            confetti: None,
            stretch_at: 0,
            pomo_dnd: false,
            win_dnd: false,
            conf_page: None,
            born: Instant::now(),
            timer_drag: None,
            ide: None,
            code_ms: 0,
            nudge: None,
            nudge_at: 0,
        }
    }
}

/// Début du jour local en ms.
fn day_start(now: i64) -> i64 {
    let d = Local.timestamp_millis_opt(now).single().map(|d| d.date_naive()).unwrap_or_default();
    Local.from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap()).earliest().map(|x| x.timestamp_millis()).unwrap_or(now)
}

impl App {
    /// À chaque image : rappels, Pomodoro, titre de fenêtre, VPN, appels/musique, captures, bilan.
    pub(crate) fn more_tick(&mut self, ctx: &egui::Context) {
        let now = now_ms();
        for r in self.m.reminders.due(now) {
            if self.m.due.is_none() && !self.busy() && matches!(self.view, View::Collapsed | View::Peek) {
                self.m.due = Some((r, Instant::now()));
                self.view = View::Reminder;
                self.ring();
            } else { self.badge(Icon::Alarm, format!("Rappel · {}", short(&r.text, 44)), pal().warn, 12.0); }
        }
        if self.view == View::Reminder && self.m.due.as_ref().is_none_or(|(_, t)| t.elapsed() > Duration::from_secs(180)) { self.m.due = None; self.view = View::Collapsed; }
        if self.view != View::Reminder && self.m.due.is_some() { self.m.due = None; }
        // file d'alertes : la suivante dès que l'encoche est libre
        if self.toast.is_none() && let Some((i, t, c, secs)) = self.m.queue.pop_front() { self.badge(i, t, c, secs); }
        if !self.m.reminders.items.is_empty() { ctx.request_repaint_after(Duration::from_secs(1)); }
        self.pomo_tick(now);
        if self.cfg.detect_ticket && self.m.title_at.elapsed() >= Duration::from_secs(2) {
            let dt = self.m.title_at.elapsed().as_millis() as i64;
            self.m.title_at = Instant::now();
            if let Some(t) = winx::foreground_title().filter(|t| !t.starts_with("Perch")) {
                let projects: Vec<String> = self.plans.tickets().iter().filter_map(|t| t.key.rsplit_once('-').map(|(p, _)| p.to_string())).collect::<HashSet<_>>().into_iter().collect();
                // VS Code / code-server : la branche donne le ticket (feature/ABC-123-…), sinon une clé dans le titre
                let editor = if self.cfg.ide { ide::parse(&t) } else { None };
                let from_branch = editor.as_ref().and_then(|i| i.branch.as_deref()).and_then(|b| ide::branch_key(b, &projects));
                let mut key = from_branch.clone().or_else(|| plan::find_keys(&t, &projects).into_iter().next());
                // page Confluence liée à un ticket : son temps compte pour lui ; sinon on proposera de la lier
                if key.is_none() && let Some(page) = App::confluence_page(&t) {
                    match self.cfg.confluence_links.get(&page.to_lowercase()) {
                        Some(k) => key = Some(k.clone()),
                        None => self.m.conf_page = Some((page, now)),
                    }
                }
                if let Some(k) = key {
                    match self.m.seen.iter_mut().find(|s| s.0 == k) { Some(s) => { s.1 += dt.min(5_000); s.2 = now; } None => self.m.seen.push((k, dt.min(5_000), now)) }
                }
                if let Some(i) = editor {
                    if !self.working { self.m.code_ms += dt.min(5_000); }
                    self.m.ide = Some((i, from_branch, now));
                }
            }
            self.ide_nudge(now);
            self.m.seen.retain(|s| now - s.2 < 8 * 3_600_000);
            ctx.request_repaint_after(Duration::from_secs(2));
        }
        if self.cfg.vpn && self.m.vpn_at.elapsed() >= Duration::from_secs(5) {
            self.m.vpn_at = Instant::now();
            self.m.vpn = winx::vpn_adapters();
            let up = !self.m.vpn.is_empty();
            if let Some(was) = self.m.vpn_known && was != up {
                if up { self.badge(Icon::Lock, format!("VPN connecté · {}", short(&self.m.vpn[0], 30)), pal().ok, 3.0); }
                else { self.badge(Icon::Lock, "VPN déconnecté", pal().warn, 4.0); }
                self.m.reach_at = None;
            }
            self.m.vpn_known = Some(up);
            ctx.request_repaint_after(Duration::from_secs(5));
        }
        if !self.cfg.vpn_check.trim().is_empty() && self.m.reach_at.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
            self.m.reach_at = Some(Instant::now());
            let (spec, slot) = (self.cfg.vpn_check.trim().to_string(), self.m.reach.clone());
            let _ = std::thread::Builder::new().name("perch-serveur".into()).spawn(move || { let r = winx::reachable(&spec); *slot.lock().unwrap() = Some((spec, r)); });
        }
        // appel : la musique se met en pause, et repart après
        let call = self.in_call();
        if call != self.m.was_call {
            self.m.was_call = call;
            if self.cfg.pause_music_in_calls {
                let playing = self.media.get().is_some_and(|m| m.playing);
                if call && playing { self.media.send(MediaCmd::Toggle); self.m.music_paused = true; }
                if !call && self.m.music_paused { if !playing { self.media.send(MediaCmd::Toggle); } self.m.music_paused = false; }
            }
        }
        // fin de concentration : résumé des notifications gardées
        if self.focus.run.is_none() && !self.m.held.is_empty() {
            let n = std::mem::take(&mut self.m.held);
            let last = n.last().unwrap();
            self.badge(Icon::Bell, format!("{} notification{} pendant ta concentration · dernière : {}", n.len(), if n.len() > 1 { "s" } else { "" }, short(&last.app, 16)), pal().accent, 6.0);
        }
        if self.cfg.screenshots_to_shelf { self.shots_tick(); }
        // bilan du jour, une fois, à l'heure de fin
        let h = Local::now().hour();
        let d = today();
        if self.cfg.day_summary && h >= self.cfg.day_end_h && self.m.summary_shown != d && !self.busy() && matches!(self.view, View::Collapsed | View::Peek) {
            self.m.summary_shown = d;
            if self.today_summary().1 > 0 { self.view = View::Summary; }
        }
    }

    /// Notification Windows reçue : montrée tout de suite, ou gardée pendant un minuteur.
    pub(crate) fn notif_arrived(&mut self, n: Notif) {
        if self.cfg.focus_quiet && self.focus.run.is_some() { self.m.held.push(n); return; }
        let body = if n.body.is_empty() { String::new() } else { format!(" — {}", short(&n.body, 40)) };
        self.badge(Icon::Bell, format!("{} · {}{body}", short(&n.app, 16), short(&n.title, 34)), pal().accent, 5.0);
    }

    fn shots_tick(&mut self) {
        // historique du presse-papiers : une nouvelle image (Win+Maj+S) va aussi sur l'étagère
        let img = {
            let st = self.clips.store.lock().unwrap();
            let newest = st.items.iter().map(|c| c.id).max().unwrap_or(0);
            let found = st.items.iter().filter(|c| c.id > self.m.last_clip && c.is_image()).max_by_key(|c| c.id).and_then(|c| st.image_path(c));
            self.m.last_clip = self.m.last_clip.max(newest);
            found
        };
        let mut added = img.into_iter().collect::<Vec<_>>();
        // dossier des captures (Impr. écran, Outil Capture)
        if self.m.shots_at.elapsed() >= Duration::from_secs(3) {
            self.m.shots_at = Instant::now();
            for d in winx::screenshot_dirs() {
                for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                    let p = e.path();
                    let pic = p.extension().and_then(|x| x.to_str()).is_some_and(|x| matches!(x.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg"));
                    if pic && self.m.shots.insert(p.clone()) { added.push(p); }
                }
            }
        }
        if !added.is_empty() {
            self.x.shelf.add(&added);
            self.badge(Icon::File, "Capture posée sur l'étagère · glisse-la dans Jira ou Teams", pal().ok, 3.0);
        }
    }

    /// Une saisie vient d'être enregistrée : elle va aussi au journal du bilan.
    pub(crate) fn logged(&mut self, a: i64, b: i64, t: &str) {
        let goal = self.cfg.day_goal_min.max(1) as i64;
        let before = self.today_summary().1;
        self.m.journal.add(a, b, t);
        self.push_undo(format!("{} {} · {}", tr("Saisi"), dur((b - a) / 1000), short(t, 30)), crate::polish::UndoOp::Log { start: a, end: b, text: t.to_string() });
        let after = self.today_summary().1;
        // objectif du jour franchi : confettis
        if before < goal && after >= goal {
            self.m.confetti = Some(Instant::now());
            self.badge(Icon::Check, format!("Objectif du jour atteint · {}", dur(after * 60)), pal().ok, 6.0);
        }
    }

    /// Toutes les 90 min de travail sans pause (hors Pomodoro, qui a les siennes) : le bonhomme qui s'étire.
    pub(crate) fn stretch_tick(&mut self) {
        let now = now_ms();
        if !self.working || self.paused() || self.m.pomo.is_some() { self.m.stretch_at = 0; return; }
        if self.m.stretch_at == 0 { self.m.stretch_at = now; return; }
        if now - self.m.stretch_at >= 90 * 60_000 {
            self.m.stretch_at = now;
            self.badge(Icon::Stretch, "1 h 30 sans pause · lève-toi et étire-toi", ui::anim::STAND, 9.0);
        }
    }

    pub(crate) fn today_summary(&self) -> (Vec<(String, i64)>, i64) {
        let n = now_ms();
        journal::summary(&self.m.journal.items, day_start(n), n + 1)
    }

    /// Clés Jira vues dans la fenêtre active pendant [a, b], de la plus regardée à la moins, avec leurs minutes.
    pub(crate) fn detected(&self, a: i64) -> Vec<(String, i64)> {
        let mut v: Vec<(String, i64)> = self.m.seen.iter().filter(|s| s.2 >= a && s.1 >= 60_000).map(|s| (s.0.clone(), s.1 / 60_000)).collect();
        v.sort_by(|x, y| y.1.cmp(&x.1));
        v.truncate(3);
        v
    }
    /// Proposition « Tu codes · Commencer ? » : après 3 min dans l'éditeur sans mode travail, aux heures de travail,
    /// au plus une fois toutes les 2 h ; elle disparaît seule au bout de 20 min.
    fn ide_nudge(&mut self, now: i64) {
        let recent = self.m.ide.as_ref().is_some_and(|i| now - i.2 < 10 * 60_000);
        if self.working || !recent { self.m.code_ms = 0; }
        if self.working || self.m.nudge.is_some_and(|t| now - t > 20 * 60_000) { self.m.nudge = None; }
        if !self.working && self.cfg.ide && self.cfg.ide_nudge && self.m.nudge.is_none() && self.m.code_ms >= 3 * 60_000
            && now - self.m.nudge_at > 2 * 3_600_000 && self.sctx().in_hours && self.code_hint().is_some() {
            self.m.nudge = Some(now); self.m.nudge_at = now; self.m.code_ms = 0;
        }
    }
    /// Ce qu'on code en ce moment (vu dans les 15 dernières min) : (où, tâche proposée).
    pub(crate) fn code_hint(&self) -> Option<(String, String)> {
        let (i, key, at) = self.m.ide.as_ref()?;
        if now_ms() - at > 15 * 60_000 { return None; }
        let task = key.as_ref().map(|k| self.key_label(k)).or_else(|| i.label())?;
        Some((i.place(), task))
    }
    /// Démarre le mode travail sur la tâche vue dans l'éditeur.
    pub(crate) fn start_on_code(&mut self) {
        if let Some((_, t)) = self.code_hint() { self.focus.set_current(&t); }
        self.m.nudge = None;
        self.set_working(true);
    }
    /// « ABC-12 Titre du ticket » si le ticket est connu, sinon la clé seule.
    pub(crate) fn key_label(&self, k: &str) -> String {
        match self.plans.tickets().into_iter().find(|t| t.key == k) { Some(t) => format!("{} {}", t.key, t.summary), None => k.to_string() }
    }

    // ---------- Pomodoro ----------

    pub(crate) fn pomo_start(&mut self) {
        let d = pomodoro::Durations { work_min: self.cfg.pomodoro_min, short_min: self.cfg.break_min, long_min: self.cfg.long_break_min, long_every: self.cfg.long_break_every };
        if self.focus.run.is_none() && self.focus.current.is_none() { self.ask_task(After::Pomodoro); return; }
        if !self.working { self.set_working(true); }
        if self.focus.run.is_none() { self.focus.start(now_ms(), None); }
        self.m.pomo = Some(Pomodoro::start(now_ms(), d));
        self.island(Icon::Tomato, format!("Pomodoro · {} min de travail", d.work_min), pal().pink);
    }
    pub(crate) fn pomo_stop(&mut self) {
        self.m.pomo = None;
        if self.focus.run.is_some() { self.stop_run(); } else { self.island(Icon::Tomato, "Pomodoro arrêté", SUB); }
    }
    fn pomo_tick(&mut self, now: i64) {
        // minuteur arrêté à la main pendant le travail : le Pomodoro s'arrête aussi
        if self.m.pomo.as_ref().is_some_and(|p| p.phase == pomodoro::Phase::Work && p.paused.is_none()) && self.focus.run.is_none() && self.m.pomo_end.is_none() { self.m.pomo = None; return; }
        // carte en attente (l'encoche était occupée) : dès qu'elle est libre
        if self.m.pomo_end.is_some() && self.view != View::PomoEnd && !self.busy() && matches!(self.view, View::Collapsed | View::Peek) { self.view = View::PomoEnd; self.ring(); }
        let Some(ev) = self.m.pomo.as_mut().and_then(|p| p.tick(now)) else { return };
        // la phase suivante attend la réponse : « Prendre la pause / +5 min / Passer », « Reprendre / +5 min / Arrêter »
        if let Some(p) = self.m.pomo.as_mut() { p.pause(now); }
        let end = match ev {
            pomodoro::Event::WorkDone { n, long, break_min } => {
                let keep = self.m.pomo.take();
                self.stop_run();
                self.m.pomo = keep;
                design::PomoEnd::Work { n, break_min, long }
            }
            pomodoro::Event::BreakDone => design::PomoEnd::Break,
        };
        self.m.pomo_end = Some((end, Instant::now()));
        if !self.busy() && !matches!(self.view, View::Ask | View::Meeting | View::Reminder) { self.view = View::PomoEnd; self.ring(); }
    }
    /// Repliée pendant la pause du Pomodoro : tomate, « Pause », compte à rebours et anneau.
    pub(crate) fn pomo_collapsed(&self, ui: &mut egui::Ui) -> bool {
        let Some(p) = self.m.pomo.as_ref().filter(|p| matches!(p.phase, pomodoro::Phase::Break { .. })) else { return false };
        let n = now_ms();
        ui.horizontal_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
            ui::anim::coffee(ui.painter(), r, self.m.anim_t(), 0.0, pal().ok);
            ui.label(rt(format!("Pause · {} fait{}", p.done, if p.done > 1 { "s" } else { "" })).font(reg(13.0)).color(SUB));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(rt(mmss(p.left_ms(n) as f64 / 1000.0)).font(bold(17.0)).color(pal().ok));
                let (b, _) = ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::hover());
                ui::anim::ring(ui.painter(), b.center(), 7.0, 1.0 - p.frac(n), pal().ok);
            });
        });
        ui.ctx().request_repaint_after(Duration::from_millis(40));
        true
    }

    // ---------- survol : troisième rangée ----------

    pub(crate) fn vpn_text(&self) -> (String, Color32) {
        let reach = self.m.reach.lock().unwrap().clone().filter(|(s, _)| *s == self.cfg.vpn_check.trim());
        let host = |s: &str| s.split('.').next().unwrap_or(s).to_string();
        match (self.cfg.vpn, self.m.vpn.is_empty(), reach) {
            (_, _, Some((s, Ok(())))) => (format!("{} joignable", host(&s)), pal().ok),
            (_, _, Some((s, Err(_)))) => (format!("{} injoignable", host(&s)), pal().warn),
            (true, false, None) => ("VPN connecté".into(), pal().ok),
            (true, true, None) => ("Pas de VPN".into(), FAINT),
            _ => (String::new(), FAINT),
        }
    }

    // ---------- vues ----------

    pub(crate) fn remind_view(&mut self, ui: &mut egui::Ui) {
        let peach = design::peach();
        let now = now_ms();
        let dnd = self.dnd_on();
        ui.horizontal(|ui| {
            ui.label(rt(if self.m.remind_mode == 0 { "Rappel" } else { "Ne pas déranger" }).font(bold(17.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::button(ui, Icon::Close, 13.0, "Fermer (Échap)").clicked() { self.view = View::Collapsed; }
                ui.spacing_mut().item_spacing.x = 4.0;
                for (i, label) in [(1u8, if dnd { format!("{} · {}", tr("Ne pas déranger"), hm(self.m.dnd_until)) } else { tr("Ne pas déranger") }), (0, tr("Rappel"))] {
                    let on = self.m.remind_mode == i;
                    let b = egui::Button::new(rt(label).font(reg(12.5)).color(if on { peach } else { SUB })).fill(if on { peach.gamma_multiply(0.18) } else { FIELD }).corner_radius(12);
                    if ui.add(b).clicked() { self.m.remind_mode = i; }
                }
            });
        });
        ui.add_space(4.0);
        if self.m.remind_mode == 1 { self.dnd_panel(ui); return; }
        // un texte avec une heure (« 16h appeler Paul ») l'emporte ; sinon la règle donne le délai
        let parsed = reminder::parse(&self.m.remind_text, now);
        let r = ui.add(egui::TextEdit::singleline(&mut self.m.remind_text).hint_text(rt("Quoi ? (ou « 16h appeler Paul »)").color(FAINT))
            .font(reg(15.0)).desired_width(f32::INFINITY).margin(vec2(10.0, 7.0)));
        if self.want_focus { r.request_focus(); self.want_focus = false; }
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let sc = design::Scale { step: 1.0, label_every: 5, min: 1.0, max: 240.0 };
        let col = if parsed.is_some() { SUB } else { peach };
        design::ruler_pick(ui, "rappel", &mut self.m.remind_min, &sc, col, &design::hm_label);
        let what = self.m.remind_text.trim().to_string();
        let item = parsed.clone().or_else(|| (!what.is_empty()).then(|| reminder::Reminder { at: now + self.m.remind_min as i64 * 60_000, text: what.clone() }));
        let at = item.as_ref().map(|i| i.at).unwrap_or(now + self.m.remind_min as i64 * 60_000);
        ui.horizontal(|ui| {
            let add = design::tint_pill(ui, "Me le rappeler", Some(Icon::Alarm), peach, item.is_some()).hover_tr("Écris d'abord quoi te rappeler").clicked();
            if (add || enter) && let Some(p) = item.clone() {
                self.m.reminders.add(p.clone());
                self.m.remind_text.clear();
                self.island(Icon::Alarm, format!("Rappel à {} · {}", hm(p.at), short(&p.text, 30)), pal().ok);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(rt(hm(at)).font(reg(34.0)).color(col));
                let m = ((at - now) / 60_000).max(1);
                ui.label(rt(format!("{} {} ·", when_day(at), if m < 60 { format!("dans {m} min") } else { format!("dans {}", dur(m * 60)) }).trim().to_string()).font(reg(12.5)).color(SUB));
            });
        });
        ui.add_space(4.0);
        let mut del = None;
        for r in self.m.reminders.items.iter().take(5) {
            ui.horizontal(|ui| {
                ui.label(rt(format!("{} {}", when_day(r.at), hm(r.at))).font(bold(13.0)).color(peach));
                ui.label(rt(short(&r.text, 46)).font(reg(13.5)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { if icons::button(ui, Icon::Close, 11.0, "Supprimer").clicked() { del = Some(r.clone()); } });
            });
        }
        if let Some(r) = del { self.m.reminders.remove(r.at, &r.text); }
    }
    pub(crate) fn remind_h(&self) -> f32 {
        if self.m.remind_mode == 1 { 236.0 } else { 236.0 + 26.0 * self.m.reminders.items.len().min(5) as f32 }
    }

    /// Ne pas déranger en cours ?
    pub(crate) fn dnd_on(&self) -> bool { now_ms() < self.m.dnd_until }

    fn dnd_panel(&mut self, ui: &mut egui::Ui) {
        let peach = design::peach();
        let now = now_ms();
        let on = self.dnd_on();
        ui.label(rt("Pas de question ni d'alerte pendant ce temps ; les réunions et tes rappels passent quand même.").font(reg(12.5)).color(SUB));
        let sc = design::Scale { step: 5.0, label_every: 6, min: 5.0, max: 480.0 };
        let mut v = if on { (((self.m.dnd_until - now) as f32 / 60_000.0 / 5.0).ceil() * 5.0) as u32 } else { self.m.dnd_min };
        if design::ruler_pick(ui, "dnd", &mut v, &sc, peach, &design::hm_label) {
            self.m.dnd_min = v;
            if on { self.m.dnd_until = now + v as i64 * 60_000; }
        }
        ui.horizontal(|ui| {
            if on {
                if design::tint_pill(ui, "Arrêter", Some(Icon::Stop), pal().over, true).clicked() { self.m.dnd_until = 0; self.island(Icon::Bell, "Notifications rétablies", pal().ok); }
            } else if design::tint_pill(ui, "Activer", Some(Icon::Moon), ui::anim::FOCUS, true).clicked() {
                self.m.dnd_until = now + self.m.dnd_min as i64 * 60_000;
                self.island(Icon::Moon, format!("Ne pas déranger jusqu'à {}", hm(self.m.dnd_until)), ui::anim::FOCUS);
                self.view = View::Collapsed;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let until = if on { self.m.dnd_until } else { now + v as i64 * 60_000 };
                ui.label(rt(hm(until)).font(reg(34.0)).color(peach));
                ui.label(rt(if on { "en silence jusqu'à" } else { "jusqu'à" }).font(reg(12.5)).color(SUB));
            });
        });
    }

    pub(crate) fn summary_view(&mut self, ui: &mut egui::Ui) {
        let (by, total) = self.today_summary();
        let goal = self.cfg.day_goal_min.max(1) as i64;
        self.header(ui, "Bilan du jour", &format!("{} sur {} saisies", dur(total * 60), dur(goal * 60)));
        ui.add_space(6.0);
        let col = if total >= goal { pal().ok } else { pal().accent };
        progress(ui, (total as f32 / goal as f32).min(1.0), col, ui.available_width());
        ui.add_space(8.0);
        if by.is_empty() { ui.label(rt("Rien de saisi aujourd'hui pour l'instant.").font(reg(13.0)).color(FAINT)); }
        let max = by.first().map(|b| b.1).unwrap_or(1).max(1);
        for (label, m) in by.iter().take(7) {
            ui.horizontal(|ui| {
                let shown = if plan::is_key(label) { self.key_label(label) } else { label.clone() };
                ui.label(rt(short(&shown, 40)).font(reg(13.5)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(rt(dur(*m * 60)).font(bold(13.0)).color(SUB));
                    progress(ui, *m as f32 / max as f32, col.gamma_multiply(0.8), 90.0);
                });
            });
        }
        self.eod_card(ui, total, goal);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if pill(ui, "Copier le bilan", false, true).clicked() {
                let mut t = format!("Bilan du {} : {}\n", today(), dur(total * 60));
                for (l, m) in &by { t += &format!("- {} : {}\n", l, dur(*m * 60)); }
                if self.clips.copy(Paste::Text(t), false) { self.toast("Bilan copié", pal().ok, 1.5); }
            }
            if pill(ui, "Activité", false, true).hover_tr("Anneaux du jour et 12 semaines").clicked() { self.view = View::Activity; }
            if pill(ui, "Revoir les saisies", false, true).hover_tr("Renommer, fusionner ou supprimer avant que le planner ne relève").clicked() { self.review_edit.clear(); self.view = View::Review; }
            if pill(ui, "Fermer", true, true).clicked() { self.view = View::Collapsed; }
        });
    }
    pub(crate) fn summary_h(&self) -> f32 { 140.0 + 30.0 * self.today_summary().0.len().clamp(1, 7) as f32 + if self.eod_task().is_some() { 156.0 } else { 0.0 } }

    /// La tâche du moment (minuteur en marche, sinon la tâche choisie).
    fn eod_task(&self) -> Option<String> {
        self.focus.run.as_ref().map(|r| r.text.clone()).or_else(|| self.focus.current.clone()).filter(|t| !t.trim().is_empty())
    }

    /// Saisie rapide : `min` minutes finies maintenant, sur la tâche choisie (sinon on la demande d'abord).
    /// Va dans la même file que les réponses à la question : l'extension la relève et l'envoie à Jira.
    pub(crate) fn quick_log(&mut self, min: u32) {
        let min = min.clamp(1, 600);
        let Some(task) = self.focus.current.clone().filter(|t| !t.trim().is_empty()) else { self.ask_task(After::Log(min)); return };
        let now = now_ms();
        let a = now - min as i64 * 60_000;
        match self.queue.push(a, now, &task) {
            Ok(_) => {
                self.logged(a, now, &task);
                // la période de la question qui court est couverte : elle repart de maintenant
                if !self.sched.asking && self.sched.since >= a { self.sched.since = now; }
                self.last_pending = self.queue.pending().len();
                self.island(Icon::Check, format!("{} · {}", dur(min as i64 * 60), short(&task, 34)), pal().ok);
            }
            Err(e) => self.toast(format!("Erreur : {e}"), pal().warn, 5.0),
        }
    }

    /// Fin de journée : une règle pour enregistrer le reste (par défaut ce qui manque pour l'objectif) sur la tâche du moment.
    fn eod_card(&mut self, ui: &mut egui::Ui, total: i64, goal: i64) {
        let Some(task) = self.eod_task() else { return };
        let peach = design::peach();
        let running = self.focus.run.as_ref().map(|_| self.focus.elapsed_ms(now_ms()) / 60_000).unwrap_or(0);
        let left = ((goal - total - running).max(0) as u32 / 15) * 15;
        let mut v = self.m.eod_min.unwrap_or(left.max(15));
        ui.add_space(10.0);
        // directement sur le fond noir, comme le minuteur (pas de carte grise derrière la règle)
        ui.scope(|ui| {
            ui.horizontal(|ui| {
                ui.label(rt("Fin de journée").font(bold(12.0)).color(SUB));
                ui.label(rt(format!("· {} {}", tr("il manque"), dur((goal - total - running).max(0) * 60))).font(reg(12.0)).color(FAINT));
            });
            let sc = design::Scale { step: 15.0, label_every: 4, min: 15.0, max: 600.0 };
            if design::ruler_pick(ui, "fin-journee", &mut v, &sc, peach, &design::hm_label) { self.m.eod_min = Some(v); }
            ui.horizontal(|ui| {
                let label = format!("{} {}", tr("Tout enregistrer"), dur(v as i64 * 60));
                if design::tint_pill(ui, &label, Some(Icon::Check), peach, true).hover_tr("Le minuteur en cours est arrêté et enregistré d'abord ; ce temps finit maintenant").clicked() {
                    if self.focus.run.is_some() { self.stop_run(); }
                    let now = now_ms();
                    let a = now - v as i64 * 60_000;
                    match self.queue.push(a, now, &task) {
                        Ok(_) => { self.logged(a, now, &task); self.island(Icon::Check, format!("{} · {}", dur(v as i64 * 60), short(&task, 34)), pal().ok); self.last_pending = self.queue.pending().len(); self.m.eod_min = None; }
                        Err(e) => self.toast(format!("Erreur : {e}"), pal().warn, 5.0),
                    }
                }
                ui.label(rt(format!("→ {}", short(&task, 34))).font(bold(13.5)));
            });
        });
    }

    pub(crate) fn settings_view(&mut self, ui: &mut egui::Ui) {
        self.header(ui, "Réglages", "enregistrés tout de suite dans config.json");
        ui.add_space(6.0);
        // recherche : filtre les sections et les options (casse et accents ignorés, français ou anglais)
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.x.settings_q).hint_text(rt("Chercher un réglage… (pomodoro, réunion, calme, gitlab)").color(FAINT))
                .font(reg(13.5)).desired_width(ui.available_width() - 90.0).margin(vec2(10.0, 6.0)));
            if self.want_focus { r.request_focus(); self.want_focus = false; }
            if !self.x.settings_q.is_empty() && (pill(ui, "Effacer", false, true).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape))) { self.x.settings_q.clear(); }
        });
        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt("reglages-defile").max_height(380.0).auto_shrink([false, false]).show(ui, |ui| self.settings_body(ui));
    }

    fn settings_body(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let q = plan::fold(self.x.settings_q.trim());
        // un texte correspond s'il contient la recherche, en français ou traduit
        let hit = |s: &str| q.is_empty() || plan::fold(s).contains(&q) || plan::fold(&tr(s)).contains(&q);
        // section visible si son titre, un mot-clé ou une de ses options correspond
        let sec = |ui: &mut egui::Ui, title: &str, keys: &str, opts: &[&str]| -> Option<bool> {
            let all = hit(title) || keys.split(',').any(|k| !q.is_empty() && plan::fold(k.trim()).contains(&q));
            if !all && !opts.iter().any(|o| hit(o)) { return None; }
            ui.add_space(10.0);
            ui.label(rt(title).font(bold(13.0)).color(INK));
            ui.add_space(2.0);
            Some(all)
        };
        type Tog = (&'static str, fn(&mut Config) -> &mut bool);
        let toggles = |me: &mut App, ui: &mut egui::Ui, all: bool, list: &[Tog]| -> bool {
            let mut ch = false;
            let shown: Vec<&Tog> = list.iter().filter(|t| all || q.is_empty() || plan::fold(t.0).contains(&q) || plan::fold(&tr(t.0)).contains(&q)).collect();
            egui::Grid::new(ui.next_auto_id()).num_columns(2).spacing(vec2(18.0, 6.0)).show(ui, |ui| {
                for (i, (label, f)) in shown.iter().enumerate() {
                    if ui.checkbox(f(&mut me.cfg), rt(*label).font(reg(13.0))).changed() { ch = true; }
                    if i % 2 == 1 { ui.end_row(); }
                }
            });
            ch
        };

        // ----- Questions -----
        let qs: [Tog; 5] = [
            ("Ouvrir la question tout de suite", |c| &mut c.ask_popup),
            ("Proposer le ticket vu dans la fenêtre active", |c| &mut c.detect_ticket),
            ("Lire VS Code / code-server (dossier, branche)", |c| &mut c.ide),
            ("Proposer de commencer quand je code", |c| &mut c.ide_nudge),
            ("Bilan du jour à l'heure de fin", |c| &mut c.day_summary),
        ];
        if let Some(all) = sec(ui, "Question « sur quoi as-tu travaillé ? »", "question, intervalle, heures, interval, hours, ask", &qs.map(|t| t.0)) {
            if all || hit("Question toutes les") || hit("Questions entre") {
                ui.horizontal(|ui| {
                    ui.label(rt("Question toutes les").font(reg(13.0)).color(SUB));
                    for m in [15u32, 20, 30, 45, 60, 90, 120] {
                        let l = if m >= 60 { if m % 60 == 0 { format!("{} h", m / 60) } else { format!("{} h {:02}", m / 60, m % 60) } } else { format!("{m} min") };
                        if ui.selectable_label(self.cfg.interval_min == m, rt(l).font(reg(13.0))).clicked() { self.cfg.interval_min = m; changed = true; }
                    }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(rt("Questions entre").font(reg(13.0)).color(SUB));
                    let hour = |ui: &mut egui::Ui, v: &mut u32, lo: u32, hi: u32| -> bool {
                        let mut ch = false;
                        if pill(ui, "−", false, *v > lo).clicked() { *v -= 1; ch = true; }
                        ui.label(rt(format!("{:02}:00", v)).font(bold(13.5)));
                        if pill(ui, "+", false, *v < hi).clicked() { *v += 1; ch = true; }
                        ch
                    };
                    let (mut a, mut b) = (self.cfg.day_start_h, self.cfg.day_end_h);
                    if hour(ui, &mut a, 0, b.saturating_sub(1)) { self.cfg.day_start_h = a; changed = true; }
                    ui.label(rt("et").font(reg(13.0)).color(SUB));
                    if hour(ui, &mut b, a + 1, 24) { self.cfg.day_end_h = b; changed = true; }
                    ui.label(rt("· hors de ces heures, rien n'est demandé").font(reg(11.5)).color(FAINT));
                });
                ui.add_space(4.0);
            }
            if toggles(self, ui, all, &qs) { changed = true; }
        }

        // ----- Réunions et appels -----
        let calls: [Tog; 3] = [
            ("Réunion : saisir l'appel sur son ticket", |c| &mut c.call_autolog),
            ("Musique en pause pendant les appels", |c| &mut c.pause_music_in_calls),
            ("Alertes Jira (statut, assigné)", |c| &mut c.jira_alerts),
        ];
        if let Some(all) = sec(ui, "Réunions et appels", "teams, meeting, call, agenda, ics, jira", &calls.map(|t| t.0)) {
            if toggles(self, ui, all, &calls) { changed = true; }
        }

        // ----- Concentration -----
        let focus: [Tog; 4] = [
            ("Pomodoro : ne pas déranger", |c| &mut c.pomo_dnd),
            ("… et celui de Windows", |c| &mut c.windows_dnd),
            ("Notifications en attente pendant un minuteur", |c| &mut c.focus_quiet),
            ("20-20-20 : reposer les yeux", |c| &mut c.eye_rest),
        ];
        if let Some(all) = sec(ui, "Concentration", "pomodoro, minuteur, timer, focus, son, bruit, sound, yeux", &focus.map(|t| t.0)) {
            if all || hit("Pomodoro") {
                ui.horizontal(|ui| {
                    ui.label(rt("Pomodoro").font(reg(13.0)).color(SUB));
                    for m in [25u32, 50] {
                        if ui.selectable_label(self.cfg.pomodoro_min == m, rt(format!("{m} min")).font(reg(13.0))).clicked() {
                            self.cfg.pomodoro_min = m; self.cfg.break_min = if m == 50 { 10 } else { 5 }; changed = true;
                        }
                    }
                    ui.add_space(12.0);
                    if pill(ui, "Ne pas déranger de Windows…", false, true).clicked() { winx::open_quiet_settings(); }
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(rt("Son du Pomodoro").font(reg(13.0)).color(SUB));
                    for (k, l) in [("", "Aucun"), ("brown", "Bruit brun"), ("pink", "Pluie (bruit rose)")] {
                        if ui.selectable_label(self.cfg.focus_sound == k, rt(l).font(reg(13.0))).clicked() { self.cfg.focus_sound = k.to_string(); changed = true; }
                    }
                    if !self.cfg.focus_sound.is_empty() {
                        ui.label(rt("Volume").font(reg(12.5)).color(SUB));
                        if ui.add(egui::Slider::new(&mut self.cfg.focus_volume, 5..=100).show_value(false)).drag_stopped() { changed = true; }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(rt("Lien au début du Pomodoro").font(reg(13.0)).color(SUB));
                    let r = ui.add(egui::TextEdit::singleline(&mut self.cfg.focus_url).hint_text(rt("https://… (radio lo-fi, playlist), vide = aucun").color(FAINT))
                        .font(reg(13.0)).desired_width(300.0));
                    if r.lost_focus() { changed = true; }
                });
                ui.add_space(4.0);
            }
            if toggles(self, ui, all, &focus) { changed = true; }
        }

        // ----- Affichage et calme -----
        let look: [Tog; 10] = [
            ("Mode calme (moins d'animations et d'alertes)", |c| &mut c.calm),
            ("Interface en anglais", |c| &mut c.english),
            ("Se cacher en plein écran", |c| &mut c.hide_fullscreen),
            ("Animation de charge", |c| &mut c.charge_animation),
            ("Appareils : animation à la connexion", |c| &mut c.bluetooth),
            ("Carillon avec le réveil", |c| &mut c.alarm_sound),
            ("Voyant VPN", |c| &mut c.vpn),
            ("Courbe du débit pendant un gros transfert", |c| &mut c.net_spark),
            ("Captures d'écran sur l'étagère", |c| &mut c.screenshots_to_shelf),
            ("Notes aussi dans un fichier Markdown du jour", |c| &mut c.notes_md),
        ];
        if let Some(all) = sec(ui, "Affichage et calme", "couleurs, thème, theme, calm, langue, english, bluetooth, souris, airpods, animation, position, déplacer, move, centre", &look.map(|t| t.0)) {
            if all || hit("position") || hit("déplacer") || hit("move") || hit("centre") {
                ui.horizontal(|ui| {
                    ui.label(rt("Position").font(reg(13.0)).color(SUB));
                    let how = if self.cfg.move_keys.trim().is_empty() { tr("déplacement désactivé (move_keys)") }
                        else { format!("{} + {}", self.cfg.move_keys, tr("glisser l'encoche pour la déplacer")) };
                    ui.label(RichText::new(how).font(reg(12.5)).color(FAINT));
                    if !self.cfg.positions.is_empty() && pill(ui, "Au centre", false, true).clicked() { self.recenter(); }
                });
                ui.add_space(4.0);
            }
            if all || hit("Couleurs") {
                ui.horizontal(|ui| {
                    for (id, name, p) in PALETTES {
                        let on = self.cfg.theme == id || (id == "vif" && !PALETTES.iter().any(|x| x.0 == self.cfg.theme));
                        let (r, resp) = ui.allocate_exact_size(vec2(150.0, 40.0), egui::Sense::click());
                        let painter = ui.painter();
                        painter.rect_filled(r, 14.0, if on { Color32::from_rgb(40, 40, 46) } else { FIELD });
                        if on { painter.rect_stroke(r, 14.0, Stroke::new(1.5, p.accent), egui::StrokeKind::Inside); }
                        painter.text(pos2(r.left() + 12.0, r.center().y), egui::Align2::LEFT_CENTER, tr(name), bold(13.0), INK);
                        for (i, c) in [p.accent, p.ok, p.warn, p.pink, p.over].iter().enumerate() {
                            painter.circle_filled(pos2(r.left() + 66.0 + 15.0 * i as f32, r.center().y), 5.5, *c);
                        }
                        if resp.clicked() { self.cfg.theme = id.to_string(); set_theme(id); changed = true; }
                    }
                });
                ui.add_space(4.0);
            }
            let was = self.cfg.calm;
            if toggles(self, ui, all, &look) { changed = true; }
            if self.cfg.calm != was { let c = self.cfg.calm; self.cfg.calm = was; self.set_calm(c); }
        }

        // ----- Raccourcis -----
        if sec(ui, "Raccourcis clavier", "hotkey, shortcut, clavier, keyboard, commande, ctrl, enregistrer, record, gif", &[]).is_some() {
            let rows = [(self.cfg.hotkey_cmd.clone(), "barre de commande : saisir, minuteur, serveur, outil"), (self.cfg.hotkey.clone(), "ouvrir Perch"),
                        (self.cfg.hotkey_work.clone(), "commencer / arrêter le travail"), (self.cfg.hotkey_task.clone(), "changer de tâche"),
                        (self.cfg.hotkey_pause.clone(), "pause"), (self.cfg.hotkey_rec.clone(), "enregistrer l'écran (vidéo ou GIF) / arrêter"), ("Ctrl+Z".into(), "annuler la dernière action (2 min)"),
                        (format!("{} + glisser", self.cfg.move_keys), "déplacer Perch (double-clic : au centre)")];
            egui::Grid::new("raccourcis").num_columns(2).spacing(vec2(14.0, 4.0)).show(ui, |ui| {
                for (k, what) in rows {
                    ui.label(rt(k).font(bold(12.5)).color(pal().accent));
                    ui.label(rt(what).font(reg(12.5)).color(SUB));
                    ui.end_row();
                }
            });
            ui.label(rt("à changer dans config.json (hotkey_cmd, hotkey, move_keys…)").font(reg(11.0)).color(FAINT));
        }

        // ----- Intégrations -----
        let ssh: [Tog; 1] = [("Serveurs CyberArk : pastille « joignable »", |c| &mut c.ssh_dots)];
        if let Some(all) = sec(ui, "Intégrations", "coder, gitlab, cyberark, pamssh, ssh, rdp, ics, agenda, calendrier, vpn, serveur, token, extension, planner", &ssh.map(|t| t.0)) {
            if all || hit("Serveur à tester") {
                ui.horizontal(|ui| {
                    ui.label(rt("Serveur à tester").font(reg(13.0)).color(SUB));
                    let r = ui.add(egui::TextEdit::singleline(&mut self.m.vpn_edit).hint_text(rt("hôte:port, ex. serveur.entreprise.org:22").color(FAINT))
                        .font(reg(13.0)).desired_width(300.0));
                    if r.lost_focus() && self.m.vpn_edit.trim() != self.cfg.vpn_check {
                        self.cfg.vpn_check = self.m.vpn_edit.trim().to_string(); self.m.reach_at = None; *self.m.reach.lock().unwrap() = None; changed = true;
                    }
                });
                ui.add_space(6.0);
            }
            if all || hit("ics") || hit("agenda") || hit("calendrier") { if self.ics_settings(ui) { changed = true; } ui.add_space(6.0); }
            if all || hit("cyberark") || hit("pamssh") || hit("ssh") || hit("rdp") { self.pam_settings(ui); if toggles(self, ui, true, &ssh) { changed = true; } ui.add_space(6.0); }
            if all || hit("gitlab") { if self.gitlab_settings(ui) { changed = true; } ui.add_space(6.0); }
            if all || hit("coder") { if self.coder_settings(ui) { changed = true; } ui.add_space(6.0); }
            if all || hit("extension") || hit("planner") { self.pair_settings(ui); }
        }

        // pied : guide, et la page Santé (un peu cachée)
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if pill(ui, "Guide de démarrage", false, true).clicked() { self.open_guide(); }
            ui.add_space(8.0);
            let r = ui.add(egui::Label::new(rt("Santé ›").font(reg(11.5)).color(FAINT)).sense(egui::Sense::click()));
            if r.clicked() { self.view = View::Health; }
            r.on_hover_text(tr("Planner, pamssh, agenda, GitLab… et de quoi les réparer"));
        });
        if changed {
            ui::lang::set_lang(if self.cfg.english { "en" } else { "fr" });
            if let Err(e) = self.cfg.save(&data_dir().join("config.json")) { self.toast(format!("Réglages non enregistrés : {e}"), pal().warn, 4.0); }
        }
    }

    // ---------- carillon et charge ----------

    pub(crate) fn ring(&self) { if self.cfg.alarm_sound { winx::chime(); } }

    /// Pastille de charge : la batterie se remplit jusqu'au niveau, puis l'éclair apparaît.
    pub(crate) fn charge_badge(&self, ui: &mut egui::Ui, text: &str, color: Color32, age: f32) {
        let pct = self.battery.map(|b| b.percent as f32 / 100.0).unwrap_or(0.8);
        ui.horizontal_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(40.0, 24.0), egui::Sense::hover());
            let fill = pct * smooth((age / 0.9).clamp(0.0, 1.0));
            let bolt = back_out(((age - 0.7) / 0.4).clamp(0.0, 1.0));
            icons::charging(ui.painter(), r, color, fill, bolt);
            let k = smooth(((age - 0.3) / 0.35).clamp(0.0, 1.0));
            ui.add_space(6.0 - 14.0 * (1.0 - k));
            ui.scope(|ui| { ui.set_opacity(k); ui.label(rt(text).font(bold(14.0)).color(INK)); });
        });
        if age < 1.4 { ui.ctx().request_repaint(); }
    }
}

/// « auj. », « demain » ou la date.
fn when_day(ms: i64) -> String {
    let d = Local.timestamp_millis_opt(ms).single().map(|d| d.date_naive());
    let t = Local::now().date_naive();
    match d { Some(d) if d == t => String::new(), Some(d) if Some(d) == t.succ_opt() => "demain".into(), Some(d) => d.format("%d/%m").to_string(), None => String::new() }
}

impl App {
    // ---------- nouvelle tâche ----------

    /// Ouvre « Sur quoi vas-tu travailler ? » ; `after` démarre ensuite (minuteur, Pomodoro).
    pub(crate) fn ask_task(&mut self, after: After) {
        self.m.after = after;
        self.m.task_text = if matches!(after, After::Call | After::Switch) { String::new() } else { self.focus.current.clone().unwrap_or_default() };
        self.m.task_sel = 0;
        self.view = View::NewTask;
        self.want_focus = true;
        self.hold_peek = None;
    }
    fn commit_task(&mut self, text: String) {
        let t = text.trim().to_string();
        if t.is_empty() { return; }
        if self.m.after == After::Call { self.m.after = After::Nothing; self.link_call(&t); return; }
        if self.m.after == After::Switch { self.m.after = After::Nothing; self.view = View::Peek; self.switch_to(&t); return; }
        self.focus.set_current(&t);
        match self.m.after {
            After::Pomodoro => { self.view = View::Collapsed; self.pomo_start(); }
            After::Timer(g) => { self.view = View::Collapsed; self.start_run(g); }
            After::Nothing => self.island(Icon::Target, format!("Tâche · {}", short(&t, 34)), pal().accent),
            After::Work => { self.view = View::Collapsed; self.set_working(true); }
            After::Log(m) => { self.view = View::Timer; self.m.after = After::Nothing; self.quick_log(m); }
            After::Call | After::Switch => {}
        }
        self.m.after = After::Nothing;
    }
    pub(crate) fn new_task_view(&mut self, ui: &mut egui::Ui) {
        let sub = match self.m.after { After::Pomodoro => "le Pomodoro démarre juste après", After::Timer(_) => "le minuteur démarre juste après", After::Nothing => "elle sera proposée à la prochaine question", After::Work => "le mode travail démarre juste après", After::Log(_) => "le temps de la règle y sera saisi juste après", After::Call => "le temps de l'appel y sera saisi à la fin, tout seul", After::Switch => "la tâche actuelle est mise de côté" };
        let title = if self.m.after == After::Call { "Pour quel ticket est cet appel ?" } else { "Sur quoi vas-tu travailler ?" };
        self.header(ui, title, sub);
        ui.add_space(6.0);
        // propositions : ticket vu dans la fenêtre active, tâches prévues, puis tickets qui correspondent
        let mut rows: Vec<(String, String)> = Vec::new();
        let q = self.m.task_text.trim().to_string();
        if q.is_empty() {
            for (k, m) in self.detected(now_ms() - 2 * 3_600_000) { rows.push((self.key_label(&k), format!("vu {m} min"))); }
            if let Some((place, t)) = self.code_hint() && !rows.iter().any(|r| r.0 == t) { rows.insert(0, (t, place)); }
            for t in self.planned().iter().filter(|t| !t.done) { rows.push((App::task_label(t), "prévue".into())); }
        }
        for t in self.plans.suggest(&q, 6) { let l = format!("{} {}", t.key, t.summary); if !rows.iter().any(|r| r.0 == l) { rows.push((l, String::new())); } }
        rows.truncate(6);
        self.m.task_sel = self.m.task_sel.min(rows.len().saturating_sub(1));
        let (mut down, mut up, mut enter, mut keep) = (false, false, false, false);
        ui.input_mut(|i| {
            if !rows.is_empty() {
                down = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown);
                up = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp);
            }
            keep = i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter);
            enter = i.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
        });
        if down { self.m.task_sel = (self.m.task_sel + 1) % rows.len(); }
        if up { self.m.task_sel = (self.m.task_sel + rows.len() - 1) % rows.len(); }
        let r = ui.add(egui::TextEdit::singleline(&mut self.m.task_text).hint_text(rt("Ticket (APP-12…) ou texte libre").color(FAINT))
            .font(reg(15.0)).desired_width(f32::INFINITY).margin(vec2(10.0, 7.0)));
        if self.want_focus { r.request_focus(); self.want_focus = false; ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus); }
        if r.changed() { self.m.task_sel = 0; }
        ui.add_space(4.0);
        let mut pick = None;
        for (i, (label, note)) in rows.iter().enumerate() {
            let sel = i == self.m.task_sel && (!q.is_empty() || down || up || i == 0);
            let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), egui::Sense::click());
            let h = ui.ctx().animate_bool(resp.id, resp.hovered() || sel);
            if h > 0.0 { ui.painter().rect_filled(row, 9.0, pal().accent.gamma_multiply(0.18 * h)); }
            ui.painter().text(pos2(row.left() + 10.0, row.center().y), egui::Align2::LEFT_CENTER, short(label, 56), reg(13.5), INK);
            if !note.is_empty() { ui.painter().text(pos2(row.right() - 10.0, row.center().y), egui::Align2::RIGHT_CENTER, tr(note.as_str()), reg(11.5), FAINT); }
            if resp.clicked() { pick = Some(label.clone()); }
        }
        if enter {
            pick = if keep || rows.is_empty() || (!down && !up && self.m.task_sel == 0 && plan::is_key(q.split_whitespace().next().unwrap_or(""))) { Some(q.clone()) }
                   else if q.is_empty() || !rows.is_empty() { rows.get(self.m.task_sel).map(|r| r.0.clone()).or(Some(q.clone())) } else { Some(q.clone()) };
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)) { pick = Some(q.clone()); }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let go = match self.m.after { After::Pomodoro => "Lancer le Pomodoro", After::Timer(_) => "Lancer le minuteur", After::Nothing => "Définir", After::Work => "Commencer", After::Log(_) => "Saisir", After::Call => "Lier", After::Switch => "Passer à cette tâche" };
            if pill(ui, go, true, !q.is_empty()).clicked() { pick = Some(q.clone()); }
            if pill(ui, "Annuler", false, true).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) { self.view = View::Peek; }
            ui.label(rt("Entrée = ligne choisie · Ctrl+Entrée = texte tel quel").font(reg(11.0)).color(FAINT));
        });
        if let Some(p) = pick.filter(|p| !p.trim().is_empty()) { self.commit_task(p); }
    }
    pub(crate) fn new_task_h(&self) -> f32 {
        let q = self.m.task_text.trim();
        let n = if q.is_empty() { (self.detected(now_ms() - 2 * 3_600_000).len() + 1 + self.planned().iter().filter(|t| !t.done).count() + self.plans.suggest("", 6).len()).min(6) }
                else { self.plans.suggest(q, 6).len() };
        150.0 + 28.0 * n as f32
    }

    // ---------- Pomodoro dans le survol ----------

    /// Ligne Pomodoro (remplace la ligne de tâche) : phase, tâche, temps restant, pause / +5 min / arrêt.
    pub(crate) fn pomo_block(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(p) = self.m.pomo.clone() else { return false };
        let n = now_ms();
        let work = p.phase == pomodoro::Phase::Work;
        let col = if work { pal().pink } else { pal().ok };
        ui.horizontal(|ui| {
            // anneau qui se vide
            let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), egui::Sense::hover());
            let painter = ui.painter();
            painter.circle_stroke(r.center(), 12.0, Stroke::new(3.0, TRACK));
            let left = 1.0 - p.frac(n);
            let pts: Vec<egui::Pos2> = (0..=40).map(|i| { let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * left * i as f32 / 40.0; r.center() + vec2(a.cos(), a.sin()) * 12.0 }).collect();
            if left > 0.0 { painter.add(egui::Shape::line(pts, Stroke::new(3.0, col))); }
            icons::paint(painter, Rect::from_center_size(r.center(), vec2(12.0, 12.0)), Icon::Tomato, col);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let phase = if work { format!("Pomodoro n° {}", p.done + 1) } else if matches!(p.phase, pomodoro::Phase::Break { long: true }) { "Pause longue".into() } else { "Pause".into() };
                ui.label(rt(if p.paused.is_some() { format!("{phase} · en pause") } else { phase }).font(reg(11.5)).color(SUB));
                ui.label(rt(short(self.focus.current.as_deref().unwrap_or("Pause"), 30)).font(bold(15.0)));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if icons::button(ui, Icon::Stop, 18.0, "Arrêter").clicked() { self.pomo_stop(); }
                let paused = p.paused.is_some();
                if icons::button(ui, if paused { Icon::Play } else { Icon::Pause }, 18.0, if paused { "Reprendre" } else { "Pause" }).clicked() { self.pomo_toggle_pause(); }
                if ui.add(egui::Button::new(rt("+5").font(bold(12.5))).fill(FIELD).corner_radius(12)).clicked() {
                    if let Some(p) = self.m.pomo.as_mut() { p.add_min(5); }
                }
                ui.label(rt(mmss(p.left_ms(n) as f64 / 1000.0)).font(bold(20.0)).color(if paused { SUB } else { col }));
            });
        });
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        true
    }
    pub(crate) fn pomo_toggle_pause(&mut self) {
        let n = now_ms();
        let Some(p) = self.m.pomo.as_mut() else { return };
        // le temps de pause ne compte pas dans la saisie
        if p.paused.is_some() { p.resume(n); self.focus.resume(n); } else { p.pause(n); self.focus.pause(n); }
    }
    /// Pause / reprise du minuteur affiché (Pomodoro ou minuteur libre).
    pub(crate) fn timer_toggle_pause(&mut self) {
        let n = now_ms();
        if self.m.pomo.is_some() { self.pomo_toggle_pause(); }
        else if self.focus.is_paused() { self.focus.resume(n); }
        else { self.focus.pause(n); }
    }
    /// Remet à zéro : le Pomodoro repart pour une phase complète ; le minuteur libre enregistre ce qui est fait puis repart de 0.
    pub(crate) fn timer_reset(&mut self) {
        let n = now_ms();
        if let Some(p) = self.m.pomo.as_mut() {
            if p.paused.is_some() { p.resume(n); self.focus.resume(n); }
            p.restart_phase(n);
            self.island(Icon::Tomato, "Remis à zéro", pal().pink);
        } else if let Some(r) = self.focus.run.clone() {
            self.stop_run();
            self.start_run(r.goal_min);
            self.island(Icon::Target, "Minuteur remis à zéro", pal().pink);
        }
    }

    // ---------- carte de rappel ----------

    pub(crate) fn reminder_view(&mut self, ui: &mut egui::Ui) {
        let Some((r, born)) = self.m.due.clone() else { self.view = View::Collapsed; return };
        let age = born.elapsed().as_secs_f32();
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(40.0, 40.0), egui::Sense::hover());
            // le réveil sonne par salves tant que la carte est là
            let (tilt, ring, _) = extras::ringing(age % 6.0).unwrap_or((0.0, 0.0, 0));
            ui.painter().circle_filled(rect.center(), 19.0, pal().warn.gamma_multiply(0.2));
            icons::alarm(ui.painter(), rect.shrink(6.0), pal().warn, tilt, ring);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(rt(format!("Rappel · {}", hm(r.at))).font(reg(12.5)).color(SUB));
                ui.label(rt(short(&r.text, 38)).font(bold(17.0)));
            });
        });
        ui.ctx().request_repaint();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if pill(ui, "Fait", true, true).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) { self.m.due = None; self.island(Icon::Check, "Rappel fait", pal().ok); }
            for (label, m) in [("+10 min", 10i64), ("+1 h", 60)] {
                if pill(ui, label, false, true).clicked() {
                    let at = now_ms() + m * 60_000;
                    self.m.reminders.add(reminder::Reminder { at, text: r.text.clone() });
                    self.m.due = None;
                    self.island(Icon::Alarm, format!("Rappel repoussé à {}", hm(at)), pal().warn);
                }
            }
        });
    }

    // ---------- message dans la vue ouverte ----------

    /// Un message (toast) arrive pendant qu'une vue est ouverte : il s'affiche tout de suite en bas de l'encoche,
    /// au lieu d'attendre qu'elle se replie.
    pub(crate) fn inline_toast(&self, ctx: &egui::Context, shape: Rect) {
        if matches!(self.view, View::Collapsed) { return; }
        let Some(t) = self.toast.as_ref().filter(|t| Instant::now() < t.until) else { return };
        let age = t.born.elapsed().as_secs_f32();
        let left = t.until.saturating_duration_since(Instant::now()).as_secs_f32();
        let k = smooth((age / 0.25).clamp(0.0, 1.0)) * smooth((left / 0.25).clamp(0.0, 1.0));
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("perch-toast"))).with_clip_rect(shape);
        let galley = p.layout_no_wrap(t.text.clone(), reg(13.0), INK);
        let w = (galley.size().x + 44.0).min(shape.width() - 24.0);
        let r = Rect::from_center_size(pos2(shape.center().x, shape.bottom() - 22.0 + 8.0 * (1.0 - k)), vec2(w, 30.0));
        p.rect_filled(r, 15.0, Color32::from_rgb(36, 36, 41).gamma_multiply(k));
        p.rect_stroke(r, 15.0, Stroke::new(1.0, t.color.gamma_multiply(0.5 * k)), egui::StrokeKind::Inside);
        let ic = Rect::from_center_size(pos2(r.left() + 17.0, r.center().y), vec2(14.0, 14.0));
        match t.icon { Some(i) => icons::paint(&p, ic, i, t.color.gamma_multiply(k)), None => { p.circle_filled(ic.center(), 4.0, t.color.gamma_multiply(k)); } }
        let mut painter = p.clone();
        painter.set_opacity(k);
        painter.galley(pos2(r.left() + 32.0, r.center().y - galley.size().y / 2.0), galley, INK);
        ctx.request_repaint();
    }
}


impl App {
    /// Durée choisie sur la règle : la durée du Pomodoro (enregistrée) ou celle du minuteur.
    pub(crate) fn set_timer_min(&mut self, mode: u8, m: u32) {
        let m = m.clamp(1, 120);
        if mode == 0 {
            if self.cfg.pomodoro_min != m { self.cfg.pomodoro_min = m; let _ = self.cfg.save(&data_dir().join("config.json")); }
        } else { self.m.timer_min = m; }
    }
}
