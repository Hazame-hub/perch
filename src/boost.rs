//! Confort : réponse pré-remplie, ligne de la journée, temps restant du ticket, raccourcis, guide de démarrage.
use super::*;

/// Réglage VS Code conseillé (dossier, branche, machine distante dans le titre).
pub(crate) const VSCODE_TITLE: &str = r#""window.title": "${activeEditorShort}${separator}${rootName}${separator}${activeRepositoryBranchName}${separator}${remoteName}${separator}${appName}""#;

/// Raccourcis en plus de celui de la question.
pub(crate) struct Keys { pub work: Hotkey, pub task: Hotkey, pub pause: Hotkey, pub cmd: Hotkey, pub rec: Hotkey }

impl Keys {
    pub fn start(cfg: &Config, ctx: &egui::Context) -> Keys {
        let w = |s: &str| { let c = ctx.clone(); Hotkey::start(s, move || c.request_repaint()) };
        Keys { work: w(&cfg.hotkey_work), task: w(&cfg.hotkey_task), pause: w(&cfg.hotkey_pause), cmd: w(&cfg.hotkey_cmd), rec: w(&cfg.hotkey_rec) }
    }
}

impl App {
    /// Ce qu'on a sans doute fait pendant [a, b] : réunion qui couvre plus de la moitié, sinon ticket le plus vu
    /// (fenêtre active, branche VS Code), sinon ce qu'on code.
    pub(crate) fn best_guess(&self, a: i64, b: i64) -> Option<String> {
        let span = (b - a).max(1);
        for m in self.plans.meetings_between(a, b) {
            if (m.end.min(b) - m.start.max(a)) * 2 >= span { return Some(format!("Réunion : {}", m.title)); }
        }
        if let Some((k, _)) = self.detected(a).into_iter().next() { return Some(self.key_label(&k)); }
        self.code_hint().map(|(_, t)| t)
    }

    /// Reste à faire du ticket en cours, d'après le planner : (« 2h30 restantes », dépassé ?).
    pub(crate) fn ticket_left(&self) -> Option<(String, bool)> {
        let cur = self.focus.current.as_deref()?;
        let key = cur.split_whitespace().next()?;
        let t = self.plans.tickets().into_iter().find(|t| t.key == key)?;
        if let Some(o) = t.over.filter(|o| *o > 0) { return Some((format!("dépassé de {}", dur(o)), true)); }
        let r = t.rem?;
        Some(if r <= 0 { ("plus de reste à faire".into(), true) } else { (format!("{} restantes", dur(r)), false) })
    }

    /// Fine ligne sous l'encoche repliée : temps saisi aujourd'hui sur l'objectif.
    pub(crate) fn day_line(&self, p: &egui::Painter, shape: Rect) {
        if self.view != View::Collapsed || self.toast.is_some() || self.hud().is_some() { return; }
        let (_, total) = self.today_summary();
        if total <= 0 && !self.working { return; }
        let goal = self.cfg.day_goal_min.max(1) as f32;
        let f = (total as f32 / goal).clamp(0.0, 1.0);
        let inset = notch_radius(shape) + 6.0;
        let y = shape.bottom() - 2.5;
        let (l, r) = (shape.left() + inset, shape.right() - inset);
        if r - l < 40.0 { return; }
        p.line_segment([pos2(l, y), pos2(r, y)], Stroke::new(2.0, Color32::from_white_alpha(18)));
        if f > 0.0 { p.line_segment([pos2(l, y), pos2(l + (r - l) * f, y)], Stroke::new(2.0, if f >= 1.0 { pal().ok } else { pal().accent }.gamma_multiply(0.8))); }
    }

    /// Raccourcis : mode travail, changer de tâche, pause.
    pub(crate) fn keys_tick(&mut self, ctx: &egui::Context) {
        let mut focus = false;
        if self.keys.work.take() {
            if self.working { self.set_working(false); } else { self.ask_task(more::After::Work); focus = true; }
        }
        if self.keys.task.take() { self.ask_task(more::After::Nothing); focus = true; }
        if self.keys.pause.take() {
            if self.focus.run.is_some() || self.m.pomo.is_some() { self.timer_toggle_pause(); }
            else if self.paused() {
                self.sched.paused_until = 0; self.sched.since = now_ms();
                self.island(Icon::Play, format!("C'est reparti · question à {}", hm(self.next_at())), pal().accent);
            } else if self.working {
                self.sched.paused_until = now_ms() + 3_600_000;
                self.island(Icon::Pause, format!("En pause · reprise à {}", hm(self.sched.paused_until)), pal().warn);
            }
        }
        self.update_tick();
        self.coder_tick();
        self.pam_tick();
        self.focus_sound_tick();
        self.rec_tick(ctx);
        self.comps_tick();
        self.stretch_tick();
        self.integr_tick();
        self.pair_tick();
        // « commande terminée » (machine distante via SSH)
        while let Some(n) = self.notices.pop() {
            self.badge(Icon::Terminal, n.text(), if n.ok() { pal().ok } else { pal().warn }, 6.0);
        }
        let errs: Vec<String> = [&self.keys.work, &self.keys.task, &self.keys.pause, &self.keys.cmd].iter().filter_map(|k| k.error.lock().unwrap().take()).collect();
        if !errs.is_empty() { self.toast(errs.join(" · "), pal().warn, 6.0); }
        if focus { self.want_focus = true; ctx.send_viewport_cmd(egui::ViewportCommand::Focus); }
    }

    // ---------- guide de démarrage ----------

    pub(crate) fn guide_view(&mut self, ui: &mut egui::Ui) {
        const N: usize = 3;
        let step = self.guide_step.min(N - 1);
        let (title, body): (&str, String) = match step {
            0 => ("Commence ta journée", format!("Survole l'encoche puis « ▶ Commencer » et choisis ton ticket. Perch te demande toutes les {} min sur quoi tu as travaillé ; « ■ Arrêter » quand tu as fini. Rien n'est demandé tant que tu n'as pas commencé.", self.cfg.interval_min)),
            1 => ("VS Code, code-server, Remote-SSH", "Perch lit le titre de la fenêtre pour proposer le ticket de ta branche (feature/ABC-123-…). Pour que la branche y figure, colle ce réglage dans settings.json de VS Code et de code-server.".into()),
            _ => ("Relier le planner et aller vite", format!("Dans le Worklog Planner, bouton Perch : le point « Planner » de l'accueil devient vert. Raccourcis : {} question · {} commencer/arrêter · {} changer de tâche · {} pause.",
                     self.cfg.hotkey, self.cfg.hotkey_work, self.cfg.hotkey_task, self.cfg.hotkey_pause)),
        };
        ui.horizontal(|ui| {
            ui.label(rt(format!("{} / {N}", step + 1)).font(bold(12.5)).color(pal().accent));
            ui.label(rt(title).font(bold(17.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::button(ui, Icon::Close, 13.0, "Passer le guide").clicked() { self.guide_done(); }
            });
        });
        ui.add_space(4.0);
        ui.add(egui::Label::new(rt(body).font(reg(13.5)).color(SUB)).wrap());
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if step == 1 && pill(ui, "Copier le réglage", false, true).clicked() && self.clips.copy(Paste::Text(VSCODE_TITLE.into()), false) {
                self.toast("Réglage copié : colle-le dans settings.json", pal().ok, 2.5);
            }
            if step > 0 && pill(ui, "Retour", false, true).clicked() { self.guide_step = step - 1; }
            let last = step + 1 == N;
            if pill(ui, if last { "C'est parti" } else { "Suivant" }, true, true).clicked() {
                if last { self.guide_done(); } else { self.guide_step = step + 1; }
            }
            // points d'avancement
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for i in (0..N).rev() {
                    let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 3.5, if i == step { pal().accent } else { FAINT });
                }
            });
        });
    }
    pub(crate) fn guide_done(&mut self) {
        self.view = View::Collapsed;
        self.guide_step = 0;
        if !self.cfg.onboarded {
            self.cfg.onboarded = true;
            let _ = self.cfg.save(&data_dir().join("config.json"));
        }
    }
    pub(crate) fn open_guide(&mut self) { self.guide_step = 0; self.view = View::Guide; self.hold_peek = None; }
}

// ---------- revue de fin de journée ----------

impl App {
    /// Saisies du jour, dans l'ordre : (début, fin, texte, id dans la file si pas encore relevée).
    fn review_rows(&self) -> Vec<(i64, i64, String, Option<String>)> {
        let n = now_ms();
        let d = Local.timestamp_millis_opt(n).single().map(|d| d.date_naive()).unwrap_or_default();
        let a = Local.from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap()).earliest().map(|x| x.timestamp_millis()).unwrap_or(n);
        let pending = self.queue.pending();
        let mut v: Vec<_> = self.m.journal.items.iter().filter(|e| e.end > a).map(|e| {
            let id = pending.iter().find(|p| p.start == e.start && p.end == e.end).map(|p| p.id.clone());
            (e.start, e.end, e.text.clone(), id)
        }).collect();
        v.sort_by_key(|r| r.0);
        v
    }
    pub(crate) fn review_h(&self) -> f32 { (120.0 + 34.0 * self.review_rows().len().max(1) as f32).min(470.0) }

    pub(crate) fn review_view(&mut self, ui: &mut egui::Ui) {
        let rows = self.review_rows();
        let total: i64 = rows.iter().map(|r| (r.1 - r.0) / 60_000).sum();
        self.header(ui, "Revue de la journée", &format!("{} · modifiable tant que le planner n'a pas relevé", dur(total * 60)));
        ui.add_space(4.0);
        if rows.is_empty() { ui.label(rt("Rien de saisi aujourd'hui.").font(reg(13.0)).color(FAINT)); }
        enum Act { Text(usize, String), Merge(usize), Delete(usize) }
        let mut act = None;
        egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
            for (i, (a, b, text, id)) in rows.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.add_sized([82.0, 22.0], egui::Label::new(rt(format!("{}–{}", hm(*a), hm(*b))).font(reg(12.0)).color(SUB)));
                    ui.add_sized([50.0, 22.0], egui::Label::new(rt(format!("{} min", (b - a) / 60_000)).font(bold(12.0)).color(SUB)));
                    if id.is_some() {
                        let buf = self.review_edit.entry((*a, *b)).or_insert_with(|| text.clone());
                        let r = ui.add(egui::TextEdit::singleline(buf).font(reg(13.0)).desired_width(300.0));
                        if r.lost_focus() && buf.trim() != text.trim() && !buf.trim().is_empty() { act = Some(Act::Text(i, buf.clone())); }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if icons::button(ui, Icon::Close, 12.0, "Supprimer").clicked() { act = Some(Act::Delete(i)); }
                            let next_ok = rows.get(i + 1).is_some_and(|n| n.3.is_some() && n.0 - b < 10 * 60_000);
                            if next_ok && icons::button(ui, Icon::List, 13.0, "Fusionner avec la suivante (garde ce texte)").clicked() { act = Some(Act::Merge(i)); }
                        });
                    } else {
                        ui.label(rt(short(text, 44)).font(reg(13.0)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(rt("relevé").font(reg(11.5)).color(FAINT)).hover_tr("Déjà dans le planner : à modifier là-bas"); });
                    }
                });
            }
        });
        let save = |app: &mut App, start: i64, end: i64, text: Option<&str>, new_end: Option<i64>, remove: bool| app.m.journal.edit(start, end, text, new_end, remove);
        match act {
            Some(Act::Text(i, t)) => {
                let (a, b, _, id) = rows[i].clone();
                if self.queue.edit(id.as_deref().unwrap_or(""), Some(&t), None).unwrap_or(false) { save(self, a, b, Some(&t), None, false); self.toast("Modifié", pal().ok, 1.2); }
                self.review_edit.clear();
            }
            Some(Act::Merge(i)) => {
                let (a, _, _, id) = rows[i].clone();
                let (na, nb, _, nid) = rows[i + 1].clone();
                let first_b = rows[i].1;
                if self.queue.edit(id.as_deref().unwrap_or(""), None, Some(nb)).unwrap_or(false) {
                    let _ = self.queue.ack(&[nid.unwrap_or_default()]);
                    save(self, na, nb, None, None, true);
                    save(self, a, first_b, None, Some(nb), false);
                    self.toast("Fusionné", pal().ok, 1.2);
                }
                self.review_edit.clear();
            }
            Some(Act::Delete(i)) => {
                let (a, b, _, id) = rows[i].clone();
                if self.queue.ack(&[id.unwrap_or_default()]).unwrap_or(0) > 0 { save(self, a, b, None, None, true); self.toast("Supprimé", SUB, 1.2); }
                self.review_edit.clear();
            }
            None => {}
        }
        self.last_pending = self.queue.pending().len();
    }
}
