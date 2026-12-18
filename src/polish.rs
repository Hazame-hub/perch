//! Finitions v0.16 : annuler partout, barre de commandes au clavier, agenda des autres jours, page Santé,
//! mode calme, recherche dans les réglages, animations des appareils qui se connectent.
use super::*;
use perch::worklog::commands::{self, Cmd, Place};
use perch::worklog::plan;
use std::sync::atomic::Ordering;

/// Ce qu'« Annuler » défait (la dernière action seulement).
#[derive(Clone)]
pub(crate) enum UndoOp {
    /// une saisie de temps : retirée de la file tant que le planner ne l'a pas relevée
    Log { start: i64, end: i64, text: String },
    Note { at: i64, text: String },
    CallTask(Option<String>),
    Shelf(std::path::PathBuf),
    Meeting(Option<(i64, String)>),
    /// une saisie supprimée (agenda) : la remettre
    Restore { start: i64, end: i64, text: String },
}
pub(crate) struct Undo { pub label: String, pub op: UndoOp, pub at: Instant }

/// Encore annulable : 2 min après l'action.
const UNDO_FOR: Duration = Duration::from_secs(120);

impl App {
    // ---------- annuler ----------

    pub(crate) fn push_undo(&mut self, label: impl Into<String>, op: UndoOp) {
        self.x.undo = Some(Undo { label: label.into(), op, at: Instant::now() });
    }
    pub(crate) fn can_undo(&self) -> Option<&Undo> { self.x.undo.as_ref().filter(|u| u.at.elapsed() < UNDO_FOR) }

    /// Défait la dernière action (Ctrl+Z, « annuler », bouton de l'accueil).
    pub(crate) fn undo(&mut self) {
        let Some(u) = self.x.undo.take().filter(|u| u.at.elapsed() < UNDO_FOR) else { self.toast("Rien à annuler", SUB, 1.5); return };
        match u.op {
            UndoOp::Log { start, end, text } => {
                let ids: Vec<String> = self.queue.pending().into_iter().filter(|e| e.start == start && e.end == end && e.text == text).map(|e| e.id).collect();
                if self.queue.ack(&ids).unwrap_or(0) > 0 {
                    self.m.journal.edit(start, end, None, None, true);
                    self.last_pending = self.queue.pending().len();
                    self.island(Icon::Reset, format!("{} · {}", tr("Saisie annulée"), short(&text, 30)), SUB);
                } else {
                    self.toast("Déjà relevée par le planner : supprime-la dans le planner", pal().warn, 4.0);
                }
            }
            UndoOp::Note { at, text } => { let _ = self.notes.add(at, &text); self.island(Icon::Reset, "Note remise", SUB); }
            UndoOp::CallTask(prev) => { self.x.call_task = prev; self.island(Icon::Reset, "Lien de l'appel annulé", SUB); }
            UndoOp::Shelf(p) => { self.x.shelf.add(&[p]); self.island(Icon::Reset, "Fichier remis sur l'étagère", SUB); }
            UndoOp::Restore { start, end, text } => { self.log_range(start, end, &text); }
            UndoOp::Meeting(prev) => { self.x.chosen_meeting = prev; self.island(Icon::Reset, "Choix de réunion annulé", SUB); }
        }
    }

    /// Ctrl+Z quand Perch a le clavier et qu'aucun champ de texte n'est en cours (il a son propre annuler).
    pub(crate) fn undo_keys(&mut self, ctx: &egui::Context) {
        if ctx.memory(|m| m.focused().is_some()) { return; }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)) { self.undo(); }
    }

    /// Bandeau « Annuler » en haut de l'accueil, juste après une action.
    pub(crate) fn undo_row(&mut self, ui: &mut egui::Ui) {
        let Some(label) = self.can_undo().map(|u| u.label.clone()) else { return };
        let mut go = false;
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
            icons::paint(ui.painter(), r.shrink(2.0), Icon::Reset, SUB);
            ui.label(rt(short(&label, 52)).font(reg(12.5)).color(SUB));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if pill(ui, "Annuler", false, true).hover_tr("Ctrl+Z, ou « annuler » dans la barre de commandes").clicked() { go = true; }
            });
        });
        if go { self.undo(); }
    }

    // ---------- barre de commandes ----------

    /// Raccourci de la barre de commandes : ouvre le lanceur, curseur dans la recherche.
    pub(crate) fn command_hotkey(&mut self, ctx: &egui::Context) {
        if !self.keys.cmd.take() { return; }
        self.open_launcher();
        self.want_focus = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    fn describe(&self, c: &Cmd) -> (Icon, String) {
        match c {
            Cmd::Log { min, text } => {
                let t = if text.is_empty() { self.focus.current.clone().unwrap_or_else(|| tr("(choisir la tâche)")) } else { text.clone() };
                (Icon::Check, format!("{} {} → {}", tr("Saisir"), dur(*min as i64 * 60), short(&t, 40)))
            }
            Cmd::Timer(m) => (Icon::Clock, format!("{} {m} min", tr("Lancer un minuteur de"))),
            Cmd::Pomodoro => (Icon::Tomato, tr("Lancer un Pomodoro")),
            Cmd::Note(t) => (Icon::Note, format!("{} : {}", tr("Note"), short(t, 44))),
            Cmd::Ssh(a) => (Icon::Terminal, format!("{} {a}", tr("Ouvrir le serveur"))),
            Cmd::Day(d) => (Icon::Calendar, format!("{} · {}", tr("Agenda"), day_name(*d))),
            Cmd::Go(p) => (Icon::Gear, tr(match p { Place::Settings => "Ouvrir les réglages", Place::Health => "Ouvrir la page Santé", Place::Notes => "Ouvrir les notes", Place::Clips => "Ouvrir le presse-papiers", Place::Activity => "Ouvrir l'activité", Place::Files => "Ouvrir l'étagère", Place::Timer => "Ouvrir le minuteur", Place::Review => "Revoir les saisies" })),
            Cmd::Calm => (Icon::Moon, tr(if self.cfg.calm { "Quitter le mode calme" } else { "Passer en mode calme" })),
            Cmd::Undo => (Icon::Reset, match self.can_undo() { Some(u) => format!("{} : {}", tr("Annuler"), short(&u.label, 40)), None => tr("Rien à annuler") }),
            Cmd::Recenter => (Icon::Reset, tr("Remettre Perch au centre")),
            Cmd::Start(t) => (Icon::Play, if t.is_empty() { tr("Commencer (choisir la tâche)") } else { format!("{} {}", tr("Commencer sur"), short(t, 40)) }),
            Cmd::Stop => (Icon::Stop, tr("Arrêter le travail")),
        }
    }

    /// Lanceur : si la recherche est une commande, une ligne « ↵ … » ; Entrée l'exécute. true = Entrée prise.
    pub(crate) fn command_row(&mut self, ui: &mut egui::Ui, enter: bool) -> bool {
        let Some(c) = commands::parse(&self.x.launch_q) else { return false };
        let (icon, text) = self.describe(&c);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), egui::Sense::click());
        let p = ui.painter();
        p.rect_filled(r, 12.0, pal().accent.gamma_multiply(if resp.hovered() { 0.26 } else { 0.18 }));
        let b = Rect::from_center_size(pos2(r.left() + 22.0, r.center().y), vec2(26.0, 26.0));
        p.circle_filled(b.center(), 13.0, pal().accent.gamma_multiply(0.35));
        icons::paint(p, b.shrink(6.0), icon, INK);
        p.text(pos2(r.left() + 44.0, r.center().y), egui::Align2::LEFT_CENTER, text, bold(14.0), INK);
        p.text(pos2(r.right() - 14.0, r.center().y), egui::Align2::RIGHT_CENTER, "↵", bold(15.0), SUB);
        ui.add_space(6.0);
        if enter || resp.clicked() { self.run_command(c); return true; }
        false
    }

    pub(crate) fn run_command(&mut self, c: Cmd) {
        self.x.launch_q.clear();
        match c {
            Cmd::Log { min, text } => {
                if !text.is_empty() { self.focus.set_current(&text); }
                self.view = View::Collapsed;
                self.quick_log(min);
            }
            Cmd::Timer(m) => { self.view = View::Collapsed; self.m.timer_min = m; self.start_run(Some(m)); }
            Cmd::Pomodoro => { self.view = View::Collapsed; self.pomo_start(); }
            Cmd::Note(t) => {
                match self.notes.add(now_ms(), &t) { Ok(_) => self.island(Icon::Note, format!("{} · {}", tr("Note"), short(&t, 34)), pal().accent), Err(e) => self.toast(format!("Note non enregistrée : {e}"), pal().warn, 4.0) }
                if self.cfg.notes_md { let _ = perch::worklog::notes::append_markdown(&perch::worklog::notes::markdown_dir(), now_ms(), &t); }
            }
            Cmd::Ssh(a) => {
                let rdp = self.pam.status().is_some_and(|s| s.rdp.iter().any(|h| h.alias == a) && !s.hosts.iter().any(|h| h.alias == a));
                if rdp { self.pam.act(vec!["open".into(), "--rdp".into(), a.clone()], format!("{} · {a}", tr("Bureau à distance"))); } else { self.pam_open(&a); }
                self.view = View::Collapsed;
            }
            Cmd::Day(d) => { self.x.agenda_day = d; self.view = View::Agenda; }
            Cmd::Go(p) => match p {
                Place::Settings => self.view = View::Settings,
                Place::Health => self.view = View::Health,
                Place::Notes => { self.view = View::Notes; self.want_focus = true; }
                Place::Clips => { self.view = View::Clips; self.want_focus = true; self.clip_q.clear(); self.clip_sel = 0; }
                Place::Activity => self.view = View::Activity,
                Place::Files => self.view = View::Shelf,
                Place::Timer => self.view = View::Timer,
                Place::Review => { self.review_edit.clear(); self.view = View::Review; }
            },
            Cmd::Calm => self.set_calm(!self.cfg.calm),
            Cmd::Undo => self.undo(),
            Cmd::Start(t) => {
                if t.is_empty() { self.ask_task(more::After::Work); } else { self.focus.set_current(&t); self.view = View::Collapsed; self.set_working(true); }
            }
            Cmd::Recenter => { self.view = View::Collapsed; self.recenter(); }
            Cmd::Stop => { self.view = View::Collapsed; if self.focus.run.is_some() { self.stop_run(); } self.set_working(false); }
        }
    }

    // ---------- mode calme ----------

    pub(crate) fn set_calm(&mut self, on: bool) {
        self.cfg.calm = on;
        let _ = self.cfg.save(&data_dir().join("config.json"));
        if on { self.m.confetti = None; }
        self.island(Icon::Moon, tr(if on { "Mode calme · seulement ce qui te concerne" } else { "Mode calme désactivé" }), if on { pal().accent } else { SUB });
    }
    /// En mode calme, seules ces pastilles passent : réveil, réunion, clé CyberArk, batterie, alertes.
    pub(crate) fn calm_allows(&self, icon: Icon, color: Color32) -> bool {
        !self.cfg.calm || matches!(icon, Icon::Alarm | Icon::Lock | Icon::Bolt | Icon::Bell | Icon::Moon) || color == pal().warn || color == pal().over
    }

    // ---------- agenda d'un autre jour ----------

    /// Début (minuit local) du jour affiché dans l'agenda.
    pub(crate) fn agenda_start(&self) -> i64 {
        let d = Local::now().date_naive() + chrono::Duration::days(self.x.agenda_day);
        Local.from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap()).single().map(|t| t.timestamp_millis()).unwrap_or(0)
    }

    pub(crate) fn agenda_h(&self) -> f32 {
        let a = self.agenda_start();
        let meetings = self.plans.meetings_between(a, a + 86_400_000).len().min(8);
        let logs = self.day_logs(a).len().min(8);
        (150.0 + 30.0 * meetings as f32 + 30.0 * logs as f32 + if logs > 0 { 26.0 } else { 0.0 } + if self.x.agenda_add.is_some() { 48.0 } else { 0.0 }).clamp(210.0, 440.0)
    }

    /// Saisies du jour (journal local), avec « encore dans la file » (donc modifiable).
    fn day_logs(&self, a: i64) -> Vec<(perch::worklog::journal::Logged, bool)> {
        let pending = self.queue.pending();
        let mut v: Vec<_> = self.m.journal.items.iter().filter(|e| e.start >= a && e.start < a + 86_400_000)
            .map(|e| (e.clone(), pending.iter().any(|p| p.start == e.start && p.end == e.end && p.text == e.text))).collect();
        v.sort_by_key(|e| e.0.start);
        v
    }

    /// Enregistre [a, b] sur `text` (n'importe quel jour) avec « Annuler ».
    pub(crate) fn log_range(&mut self, a: i64, b: i64, text: &str) {
        if b <= a || text.trim().is_empty() { return; }
        match self.queue.push(a, b, text) {
            Ok(_) => { self.logged(a, b, text); self.last_pending = self.queue.pending().len(); self.toast(format!("{} · {}", dur((b - a) / 1000), short(text, 40)), pal().ok, 2.0); }
            Err(e) => self.toast(format!("Erreur : {e}"), pal().warn, 5.0),
        }
    }

    pub(crate) fn agenda_view(&mut self, ui: &mut egui::Ui) {
        let a = self.agenda_start();
        let now = now_ms();
        let mut list = self.plans.meetings_between(a, a + 86_400_000);
        list.sort_by_key(|m| m.start);
        let logs = self.day_logs(a);
        let total: i64 = logs.iter().map(|(e, _)| e.end - e.start).sum();
        let title = day_name(self.x.agenda_day);
        let sub = format!("{} · {}", Local.timestamp_millis_opt(a).single().map(|d| d.format("%d/%m").to_string()).unwrap_or_default(), if total == 0 { tr("rien de saisi") } else { format!("{} {}", dur(total / 1000), tr("saisies")) });
        // en-tête : ‹ jour › (flèches gauche / droite au clavier)
        let mut shift = 0i64;
        ui.horizontal(|ui| {
            if icons::button(ui, Icon::Back, 14.0, "Retour").clicked() { self.view = View::Peek; }
            if pill(ui, "‹", false, true).hover_tr("Jour précédent (←)").clicked() { shift = -1; }
            ui.label(rt(title).font(bold(17.0)));
            if pill(ui, "›", false, true).hover_tr("Jour suivant (→)").clicked() { shift = 1; }
            ui.label(rt(sub).font(reg(12.5)).color(SUB));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::button(ui, Icon::Close, 13.0, "Fermer (Échap)").clicked() { self.view = View::Collapsed; }
                if self.x.agenda_day != 0 && pill(ui, "Aujourd'hui", false, true).clicked() { self.x.agenda_day = 0; }
            });
        });
        let typing = ui.ctx().memory(|m| m.focused().is_some());
        if !typing {
            if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) { shift = -1; }
            if ui.input(|i| i.key_pressed(egui::Key::ArrowRight)) { shift = 1; }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) { self.view = View::Collapsed; }
        }
        if shift != 0 { self.x.agenda_day = (self.x.agenda_day + shift).clamp(-60, 60); self.x.agenda_add = None; return; }
        ui.add_space(4.0);
        let mut log_meeting: Option<Meeting> = None;
        egui::ScrollArea::vertical().id_salt("agenda-jour").max_height(330.0).auto_shrink([false, true]).show(ui, |ui| {
            if list.is_empty() { ui.label(rt("Aucune réunion connue ce jour-là.").font(reg(13.0)).color(FAINT)); }
            for m in list.iter().take(8) {
                let past = m.end <= now;
                let live = m.start <= now && now < m.end;
                let done = logs.iter().any(|(e, _)| e.start < m.end && e.end > m.start && e.text.contains(m.title.as_str()));
                ui.horizontal(|ui| {
                    ui.set_min_height(28.0);
                    let col = if done { pal().ok } else if past { FAINT } else if live { pal().pink } else { pal().accent };
                    let (d, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter().circle_filled(d.center(), 4.0, col);
                    ui.label(rt(format!("{} – {}", hm(m.start), hm(m.end))).font(reg(13.0)).color(if past { FAINT } else { SUB }));
                    ui.label(rt(short(&m.title, 34)).font(if past { reg(14.0) } else { bold(14.0) }).color(if past && !done { SUB } else { INK }));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if done { ui.label(rt("saisie").font(reg(12.0)).color(pal().ok)); }
                        else if m.start <= now && pill(ui, "Saisir", false, true).hover_tr("Enregistre la durée de la réunion (sur son ticket s'il est connu)").clicked() { log_meeting = Some(m.clone()); }
                        if let (false, Some(url)) = (past, m.join.clone()) { if pill(ui, "Rejoindre", live, true).clicked() { sys::open_url(&url); } }
                    });
                });
            }
            if !logs.is_empty() {
                ui.add_space(6.0);
                ui.label(rt("Temps saisi").font(bold(12.0)).color(SUB));
                let mut del = None;
                for (e, pending) in logs.iter().take(8) {
                    ui.horizontal(|ui| {
                        ui.set_min_height(26.0);
                        ui.label(rt(format!("{} – {}", hm(e.start), hm(e.end))).font(reg(12.5)).color(SUB));
                        ui.label(rt(short(&e.text, 40)).font(reg(13.5)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if *pending { if icons::button(ui, Icon::Close, 11.0, "Supprimer (Annuler la remet)").clicked() { del = Some(e.clone()); } }
                            else { ui.label(rt("envoyée").font(reg(11.5)).color(FAINT)).on_hover_text(tr("Déjà relevée par le planner : à modifier dans le planner")); }
                            ui.label(rt(dur((e.end - e.start) / 1000)).font(bold(12.5)).color(SUB));
                        });
                    });
                }
                if let Some(e) = del {
                    let ids: Vec<String> = self.queue.pending().into_iter().filter(|p| p.start == e.start && p.end == e.end && p.text == e.text).map(|p| p.id).collect();
                    if self.queue.ack(&ids).unwrap_or(0) > 0 {
                        self.m.journal.edit(e.start, e.end, None, None, true);
                        self.last_pending = self.queue.pending().len();
                        self.push_undo(format!("{} : {}", tr("Saisie supprimée"), short(&e.text, 30)), UndoOp::Restore { start: e.start, end: e.end, text: e.text.clone() });
                    }
                }
            }
        });
        // ajouter du temps ce jour-là : « 09:00 10:30 ABC-123 revue »
        ui.add_space(4.0);
        match self.x.agenda_add.as_mut() {
            None => { if pill(ui, "+ Ajouter du temps ce jour", false, true).clicked() { self.x.agenda_add = Some(String::new()); self.want_focus = true; } }
            Some(t) => {
                let mut go = false;
                let mut cancel = false;
                ui.horizontal(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(t).hint_text(rt("09:00 10:30 ABC-123 revue de code").color(FAINT)).font(reg(14.0)).desired_width(ui.available_width() - 120.0).margin(vec2(10.0, 7.0)));
                    if self.want_focus { r.request_focus(); self.want_focus = false; ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus); }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) { go = true; }
                    if r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) { cancel = true; }
                    if pill(ui, "Saisir", true, true).clicked() { go = true; }
                });
                if go {
                    match parse_range(t, a) {
                        Some((s, e, text)) => { self.x.agenda_add = None; self.log_range(s, e, &text); }
                        None => self.toast("Format : début fin texte, ex. 09:00 10:30 ABC-123 revue", pal().warn, 3.5),
                    }
                }
                if cancel { self.x.agenda_add = None; }
            }
        }
        if let Some(m) = log_meeting {
            let projects: Vec<String> = self.plans.tickets().iter().filter_map(|t| t.key.rsplit_once('-').map(|(p, _)| p.to_string())).collect();
            let key = plan::find_keys(&m.title, &projects).into_iter().next().or_else(|| self.cfg.meeting_tickets.get(&m.title.to_lowercase()).cloned());
            let text = match key { Some(k) => format!("{k} Réunion : {}", m.title), None => format!("Réunion : {}", m.title) };
            self.log_range(m.start, m.end.min(now), &text);
        }
    }

    // ---------- page Santé ----------

    pub(crate) fn health_view(&mut self, ui: &mut egui::Ui) {
        self.header(ui, "Santé", "ce qui est relié, ce qui coince");
        ui.add_space(4.0);
        let now = now_ms();
        let ago = |t: i64| if t <= 0 { tr("jamais") } else { let m = (now - t) / 60_000; if m < 1 { tr("à l'instant") } else if m < 60 { format!("{} {m} min", tr("il y a")) } else { format!("{} {} h", tr("il y a"), m / 60) } };
        // (état : 0 ok, 1 à voir, 2 en panne, 3 pas configuré), nom, détail, action
        let mut rows: Vec<(u8, &str, String, Option<(&str, u8)>)> = Vec::new();
        let last = server::LAST_OK.load(Ordering::Relaxed);
        rows.push((if last == 0 { 2 } else if now - last < 3 * 60_000 { 0 } else { 1 }, "Planner (extension)", format!("{} · {}", tr("dernier contact"), ago(last)), None));
        rows.push((if self.queue.pending().is_empty() { 0 } else { 1 }, "File des saisies", format!("{} {}", self.queue.pending().len(), tr("en attente de relève")), Some(("Revoir", 1))));
        {
            let st = self.ics.st.lock().unwrap();
            let (s, d) = if self.cfg.ics_url.is_empty() { (3, tr("pas de lien ICS (l'agenda vient du planner)")) }
                else if let Some(e) = &st.err { (2, short(e, 60)) } else { (0, format!("{} {} · {}", st.n, tr("réunions"), ago(st.at))) };
            rows.push((s, "Agenda (ICS)", d, Some(("Réglages", 2))));
        }
        {
            let g = self.pam.st.lock().unwrap();
            let (s, d) = match (&g.st, &g.exe, &g.err) {
                (Some(st), _, _) => (0, format!("{} {} · {} RDP{}", st.hosts.len(), tr("serveurs"), st.rdp.len(), if st.valid { format!(" · {}", tr("clé valide")) } else { String::new() })),
                (None, Some(_), Some(e)) => (2, short(e, 60)),
                (None, None, _) if g.searched => (3, tr("pamssh introuvable")),
                _ => (1, tr("recherche…")),
            };
            rows.push((s, "CyberArk (pamssh)", d, Some(("Chercher", 3))));
        }
        {
            let g = self.x.comps.gitlab.st.lock().unwrap();
            let (s, d) = if self.cfg.gitlab_token.is_empty() { (3, tr("pas de jeton")) } else if let Some(e) = &g.err { (2, short(e, 60)) }
                else { (0, format!("{} · {} {}", g.user.clone().unwrap_or_default(), g.projects, tr("projets"))) };
            rows.push((s, "GitLab", d, Some(("Réglages", 2))));
        }
        {
            let (s, d) = if self.coder.cli().is_some() { (0, tr("CLI Coder trouvé")) } else if self.cfg.coder_token.is_empty() { (3, tr("pas configuré")) } else { (0, tr("jeton enregistré")) };
            rows.push((s, "Coder", d, None));
        }
        rows.push(match self.x.notifs.access() {
            ui::notifs::Access::Allowed => (0, "Notifications Windows", tr("accès accordé"), None),
            ui::notifs::Access::Denied(w) => (2, "Notifications Windows", short(&w, 60), Some(("Paramètres", 4))),
            ui::notifs::Access::Unknown => (if self.cfg.notifications { 1 } else { 3 }, "Notifications Windows", tr(if self.cfg.notifications { "en attente" } else { "désactivées" }), None),
        });
        let seen = self.x.teams.seen();
        rows.push((if seen.windows.is_empty() { 3 } else { 0 }, "Teams (micro, réunion)", if seen.windows.is_empty() { tr("pas de fenêtre Teams vue (relevé seulement pendant un appel)") } else { format!("{} {}{}", seen.windows.len(), tr("fenêtre(s)"), match seen.mic_muted { Some(true) => format!(" · {}", tr("micro coupé")), Some(false) => format!(" · {}", tr("micro ouvert")), None => String::new() }) }, None));
        let up = self.upd.state.lock().unwrap().clone();
        rows.push((0, "Mise à jour", format!("{} {}", tr("version"), env!("CARGO_PKG_VERSION")), None));
        let _ = up;
        rows.push((0, "Données", short(&data_dir().display().to_string(), 60), Some(("Dossier", 5))));
        let mut act = None;
        egui::ScrollArea::vertical().id_salt("sante").max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
            for (s, name, detail, a) in &rows {
                ui.horizontal(|ui| {
                    ui.set_min_height(30.0);
                    let col = match s { 0 => pal().ok, 1 => pal().warn, 2 => pal().over, _ => FAINT };
                    let (d, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
                    ui.painter().circle_filled(d.center(), 4.5, col);
                    ui.label(rt(*name).font(bold(13.5)));
                    ui.label(rt(detail.clone()).font(reg(12.5)).color(SUB));
                    if let Some((label, id)) = a {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { if pill(ui, label, *s == 2, true).clicked() { act = Some(*id); } });
                    }
                });
            }
        });
        match act {
            Some(1) => { self.review_edit.clear(); self.view = View::Review; }
            Some(2) => self.view = View::Settings,
            Some(3) => self.pam.rescan(),
            Some(4) => ui::winx::open_quiet_settings(),
            Some(5) => ui::files::open(&data_dir()),
            _ => {}
        }
    }

    // ---------- appareils ----------

    /// Appareil (Bluetooth ou USB) connecté ou déconnecté : pastille animée selon son genre.
    pub(crate) fn device_badge(&mut self, kind: ui::devices::Kind, name: Option<&str>, battery: Option<u8>, on: bool) {
        // le même appareil vu en Bluetooth puis en HID : une seule annonce
        if self.x.dev_last.is_some_and(|(k, o, t)| k == kind && o == on && t.elapsed() < Duration::from_secs(6)) && name.is_none() { return; }
        self.x.dev_last = Some((kind, on, Instant::now()));
        let label = ui::devices::label(kind);
        let who = name.map(|n| short(n, 30)).unwrap_or_else(|| format!("{} USB", tr(label)));
        let low = battery.is_some_and(|b| b < 15);
        let text = match (on, battery) {
            (true, Some(b)) => format!("{who} · {b} %"),
            (true, None) => format!("{who} · {}", tr("connecté")),
            (false, _) => format!("{who} · {}", tr("déconnecté")),
        };
        let col = if !on { SUB } else if low { pal().over } else { device_color(kind) };
        self.x.dev_anim = Some((kind, battery, on));
        self.badge(device_icon(kind), text, col, if on { 4.0 } else { 2.5 });
    }
}

/// Icône de l'appareil (pour la pastille ; le dessin animé est dans ui::anim::device).
pub(crate) fn device_icon(k: ui::devices::Kind) -> Icon {
    use ui::devices::Kind::*;
    match k { Mouse => Icon::Mouse, Keyboard => Icon::Keyboard, Buds => Icon::Buds, Headphones => Icon::Headset, Speaker => Icon::Speaker, Phone => Icon::Phone, Gamepad => Icon::Gamepad, Watch => Icon::Watch, Pen | Other => Icon::Headset }
}
pub(crate) fn device_color(k: ui::devices::Kind) -> Color32 {
    use ui::devices::Kind::*;
    match k {
        Mouse => Color32::from_rgb(10, 132, 255), Keyboard => Color32::from_rgb(100, 210, 255), Buds => Color32::from_rgb(242, 242, 247),
        Headphones => Color32::from_rgb(191, 90, 242), Speaker => Color32::from_rgb(255, 159, 10), Phone => Color32::from_rgb(48, 209, 88),
        Gamepad => Color32::from_rgb(255, 55, 95), Watch => Color32::from_rgb(255, 214, 10), Pen | Other => pal().accent,
    }
}

/// « Aujourd'hui », « Hier », « Demain », sinon « mercredi 17 ».
pub(crate) fn day_name(d: i64) -> String {
    match d {
        0 => tr("Aujourd'hui"), -1 => tr("Hier"), 1 => tr("Demain"),
        _ => {
            let day = Local::now().date_naive() + chrono::Duration::days(d);
            let names = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
            let n = names[day.weekday().num_days_from_monday() as usize];
            format!("{} {}", tr(n), day.day())
        }
    }
}

/// « 09:00 10:30 texte » (ou « 9h 10h30 texte ») dans le jour qui commence à `day0` (ms).
pub(crate) fn parse_range(s: &str, day0: i64) -> Option<(i64, i64, String)> {
    let mut it = s.split_whitespace();
    let t = |x: &str| -> Option<i64> {
        let x = x.to_lowercase();
        let (h, m) = x.split_once([':', 'h']).unwrap_or((&x, "0"));
        let (h, m): (i64, i64) = (h.parse().ok()?, if m.is_empty() { 0 } else { m.parse().ok()? });
        (h < 24 && m < 60).then_some(h * 3_600_000 + m * 60_000)
    };
    let a = t(it.next()?)?;
    let b = t(it.next()?)?;
    let text = it.collect::<Vec<_>>().join(" ");
    (b > a && !text.is_empty()).then(|| (day0 + a, day0 + b, text))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plage() {
        assert_eq!(parse_range("09:00 10:30 ABC-1 revue", 0), Some((9 * 3_600_000, 10 * 3_600_000 + 30 * 60_000, "ABC-1 revue".into())));
        assert_eq!(parse_range("9h 10h15 x", 0), Some((9 * 3_600_000, 10 * 3_600_000 + 15 * 60_000, "x".into())));
        assert_eq!(parse_range("10:00 09:00 x", 0), None);
        assert_eq!(parse_range("10:00 11:00", 0), None);
    }
}
