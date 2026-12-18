//! Survol en onglets (Accueil en cartes, Minuteur, Agenda, Fichiers, Presse-papiers, Lanceur), carte de fin de
//! Pomodoro qui demande quoi faire, plusieurs activités côte à côte dans l'encoche repliée, anneau de réunion.
use super::*;
use perch::worklog::pomodoro;

/// Onglets du survol : vue, libellé, icône.
pub(crate) const TABS: [(View, &str, Icon); 6] = [
    (View::Peek, "Accueil", Icon::Circle),
    (View::Timer, "Minuteur", Icon::Tomato),
    (View::Agenda, "Agenda", Icon::Calendar),
    (View::Shelf, "Fichiers", Icon::File),
    (View::Clips, "Presse-papiers", Icon::Clip),
    (View::Launcher, "Lanceur", Icon::Terminal),
];
pub(crate) const TAB_H: f32 = 40.0;
const CARD: Color32 = Color32::from_rgb(19, 19, 23);
const RIM: Color32 = Color32::from_rgb(36, 36, 42);

pub(crate) fn is_tab(v: View) -> bool { TABS.iter().any(|t| t.0 == v) }

/// Fin d'une phase du Pomodoro : l'encoche s'ouvre et demande.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum PomoEnd { Work { n: u32, break_min: u32, long: bool }, Break }

/// Petite activité affichée à droite de l'encoche repliée, à côté de l'activité principale.
#[derive(Clone, PartialEq)]
pub(crate) enum Act { Call, Timer, Meeting, Download, Music, Pipe, Net }

/// Carte : fond un peu plus clair que l'encoche, liseré fin, coins de 16.
pub(crate) fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new().fill(CARD).stroke(Stroke::new(1.0, RIM)).corner_radius(16).inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| { ui.set_width(ui.available_width()); add(ui) }).inner
}


/// Bouton rond cerclé de couleur (arrêter, pause, lecture).
/// Couleur pêche du minuteur (la teinte « attention » de la palette, adoucie).
pub(crate) fn peach() -> Color32 {
    let w = pal().warn;
    let mix = |a: u8, b: u8| ((a as u16 + b as u16) / 2) as u8;
    Color32::from_rgb(mix(w.r(), 236), mix(w.g(), 168), mix(w.b(), 112))
}

/// Règle des minutes : un trait par minute, un chiffre toutes les 5, le repère ▲ au centre ; les bords s'effacent.
/// `value` (minutes, fractionnaire) est sous le repère.
pub(crate) fn ruler(p: &egui::Painter, r: Rect, value: f32, max: f32, col: Color32) {
    ruler_ex(p, r, value, &Scale { step: 1.0, label_every: 5, min: 0.0, max }, col, &|m| m.to_string());
}

/// Graduation d'une règle : minutes par trait, un chiffre tous les N traits, bornes.
pub(crate) struct Scale { pub step: f32, pub label_every: i32, pub min: f32, pub max: f32 }
pub(crate) const RULER_PX: f32 = 13.0;

/// « 30 », « 1h », « 1h30 » pour les règles en heures.
pub(crate) fn hm_label(m: i32) -> String { if m < 60 { m.to_string() } else if m % 60 == 0 { format!("{}h", m / 60) } else { format!("{}h{:02}", m / 60, m % 60) } }

pub(crate) fn ruler_ex(p: &egui::Painter, r: Rect, value: f32, sc: &Scale, col: Color32, label: &dyn Fn(i32) -> String) {
    let cx = r.center().x;
    let (label_y, top, bot) = (r.top() + 9.0, r.top() + 22.0, r.bottom() - 16.0);
    let half = r.width() / 2.0;
    let span = half / RULER_PX * sc.step;
    let first = ((value - span).max(0.0) / sc.step).floor() as i32;
    let last = ((value + span).min(sc.max) / sc.step).ceil() as i32;
    for k in first..=last {
        let m = k as f32 * sc.step;
        let x = cx + (m - value) / sc.step * RULER_PX;
        let d = ((x - cx).abs() / half).min(1.0);
        let fade = (1.0 - d.powf(2.2)).clamp(0.0, 1.0);
        if fade <= 0.02 { continue; }
        // à gauche du repère en plein, à droite en retrait ; sous le minimum, à peine visible
        let k_in = if m < sc.min - 0.01 { 0.15 } else if m <= value + 0.01 { 1.0 } else { 0.45 };
        let c = col.gamma_multiply(fade * k_in);
        p.rect_filled(Rect::from_min_max(egui::pos2(x - 1.8, top), egui::pos2(x + 1.8, bot)), 1.8, c);
        if k % sc.label_every == 0 {
            p.text(egui::pos2(x, label_y), egui::Align2::CENTER_CENTER, label(m.round() as i32), bold(14.0),
                col.gamma_multiply(fade * if (m - value).abs() < sc.step * 2.5 { 1.0 } else { 0.75 }));
        }
    }
    let y = r.bottom() - 11.0;
    p.add(egui::Shape::convex_polygon(vec![egui::pos2(cx, y - 6.0), egui::pos2(cx + 6.0, y + 4.0), egui::pos2(cx - 6.0, y + 4.0)], col, Stroke::NONE));
}

/// Règle à faire glisser (souris, molette, clic sur un trait) ; renvoie true quand la valeur arrêtée change.
pub(crate) fn ruler_pick(ui: &mut egui::Ui, salt: &str, value: &mut u32, sc: &Scale, col: Color32, label: &dyn Fn(i32) -> String) -> bool {
    let id = ui.scope_id().with(("regle", salt));
    let w = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(w, 74.0), egui::Sense::click_and_drag());
    let drag: Option<f32> = ui.data(|d| d.get_temp(id));
    let mut v = drag.unwrap_or(*value as f32);
    let per_px = sc.step / RULER_PX;
    let mut moving = false;
    if resp.dragged() { v -= resp.drag_delta().x * per_px; moving = true; }
    if resp.hovered() {
        let d = ui.input(|i| i.smooth_scroll_delta);
        let d = if d.x.abs() > d.y.abs() { -d.x } else { d.y };
        if d != 0.0 { v += d * per_px; moving = true; }
        ui.ctx().set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
    }
    v = v.clamp(sc.min, sc.max);
    let mut changed = false;
    if resp.clicked() && let Some(pos) = resp.interact_pointer_pos() {
        v = v + (pos.x - r.center().x) * per_px;
        moving = false;
    }
    if moving { ui.data_mut(|d| d.insert_temp(id, v)); ui.ctx().request_repaint(); }
    else {
        ui.data_mut(|d| d.remove::<f32>(id));
        let snapped = ((v / sc.step).round() * sc.step).clamp(sc.min, sc.max) as u32;
        if snapped != *value { *value = snapped; changed = true; }
        v = *value as f32;
    }
    ruler_ex(ui.painter(), r, v, sc, col, label);
    changed
}

/// Bouton pilule teinté (fond de la couleur à 18 %, texte de la couleur), icône facultative.
pub(crate) fn tint_pill(ui: &mut egui::Ui, text: &str, icon: Option<Icon>, col: Color32, enabled: bool) -> egui::Response {
    let g = ui.painter().layout_no_wrap(tr(text), bold(15.0), col);
    let iw = if icon.is_some() { 20.0 } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + iw + 32.0, 38.0), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    let p = ui.painter();
    p.rect_filled(r, 19.0, col.gamma_multiply(if resp.hovered() { 0.28 } else { 0.18 }));
    let mut x = r.left() + 16.0;
    if let Some(i) = icon { icons::paint(p, Rect::from_center_size(egui::pos2(x + 7.0, r.center().y), vec2(13.0, 13.0)), i, col); x += iw; }
    p.galley(egui::pos2(x, r.center().y - g.size().y / 2.0), g, col);
    resp
}



impl App {
    // ---------- onglets ----------

    /// Barre d'onglets : la pastille de l'onglet choisi glisse de l'un à l'autre.
    pub(crate) fn tab_strip(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width();
        let (bar, _) = ui.allocate_exact_size(vec2(w, 30.0), egui::Sense::hover());
        let widths: Vec<f32> = TABS.iter().map(|t| ui.painter().layout_no_wrap(tr(t.1), bold(12.5), INK).size().x + 22.0).collect();
        let total: f32 = widths.iter().sum::<f32>() + 4.0 * (TABS.len() - 1) as f32;
        let mut x = bar.left() + ((w - total) / 2.0).max(0.0);
        let mut rects = Vec::new();
        for wi in &widths { rects.push(Rect::from_min_size(pos2(x, bar.top()), vec2(*wi, 28.0))); x += wi + 4.0; }
        let cur = TABS.iter().position(|t| t.0 == self.view).unwrap_or(0);
        // pastille animée
        let id = ui.scope_id().with("onglet");
        let px = ui.ctx().animate_value_with_time(id, rects[cur].left(), 0.18);
        let pw = ui.ctx().animate_value_with_time(id.with("w"), rects[cur].width(), 0.18);
        ui.painter().rect_filled(Rect::from_min_size(pos2(px, bar.top()), vec2(pw, 28.0)), 14.0, pal().accent.gamma_multiply(0.22));
        for (i, (v, label, _)) in TABS.iter().enumerate() {
            let resp = ui.interact(rects[i], id.with(i), egui::Sense::click());
            let on = i == cur;
            let col = if on { INK } else if resp.hovered() { Color32::from_rgb(200, 200, 206) } else { SUB };
            ui.painter().text(rects[i].center(), egui::Align2::CENTER_CENTER, tr(*label), if on { bold(12.5) } else { reg(12.5) }, col);
            if resp.clicked() { self.go_tab(*v); }
        }
        ui.add_space(10.0);
    }
    pub(crate) fn go_tab(&mut self, v: View) {
        if self.view == v { return; }
        self.view = v;
        self.want_focus = matches!(v, View::Clips | View::Launcher);
        if v == View::Clips { self.clip_q.clear(); self.clip_sel = 0; self.clips.forget_target(); }
        if v == View::Launcher { self.open_launcher(); }
    }
    /// Ctrl+1…6 et glisser à deux doigts : onglet voisin.
    pub(crate) fn tab_keys(&mut self, ctx: &egui::Context, inside: bool) {
        if !is_tab(self.view) { self.m.tab_swipe = 0.0; return; }
        let keys = [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4, egui::Key::Num5, egui::Key::Num6];
        let hit = ctx.input_mut(|i| keys.iter().position(|k| i.consume_key(egui::Modifiers::COMMAND, *k)));
        if let Some(i) = hit { self.go_tab(TABS[i].0); return; }
        if !inside || self.view != View::Peek && self.view != View::Timer { return; }
        let dx = ctx.input(|i| i.smooth_scroll_delta.x);
        self.m.tab_swipe += dx;
        if self.m.tab_swipe.abs() > 120.0 {
            let cur = TABS.iter().position(|t| t.0 == self.view).unwrap_or(0) as i32;
            let next = (cur + if self.m.tab_swipe < 0.0 { 1 } else { -1 }).rem_euclid(TABS.len() as i32) as usize;
            self.m.tab_swipe = 0.0;
            self.go_tab(TABS[next].0);
        } else if dx == 0.0 { self.m.tab_swipe *= 0.9; }
    }
    /// Hauteur mesurée du contenu de la vue (Accueil, Minuteur), pour que l'encoche épouse son contenu.
    pub(crate) fn measured(&self, v: View, fallback: f32) -> f32 {
        self.m.measured.filter(|(mv, _)| *mv == v).map(|(_, h)| h + 24.0).unwrap_or(fallback)
    }

    // ---------- Accueil ----------

    pub(crate) fn home(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 8.0;
        self.undo_row(ui);
        self.rec_row(ui);
        self.call_row(ui);
        self.update_row(ui);
        self.live_meeting(ui);
        self.confluence_row(ui);
        if !self.x.comps.pipes.is_empty() { card(ui, |ui| self.pipes_card(ui)); }
        card(ui, |ui| {
            // une seule commande : Commencer (choix de la tâche) / Arrêter ; le minuteur n'apparaît ici que s'il tourne
            if self.focus.run.is_some() || self.m.pomo.is_some() { self.focus_block(ui); ui.add_space(4.0); }
            self.worklog_block(ui, true);
            self.parked_row(ui);
            if self.working {
                ui.add_space(2.0);
                let w = ui.available_width();
                progress(ui, self.frac(), if self.paused() { FAINT } else { pal().accent }, w);
            }
        });
        if let Some(m) = self.music() { card(ui, |ui| self.media_block(ui, &m)); }
        self.coder_card(ui);
        self.pam_card(ui);
        self.pair_card(ui);
        let half = (ui.available_width() - 8.0) / 2.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let col = egui::Layout::top_down(egui::Align::Min);
            // les deux cartes prennent la hauteur de la plus haute (mesurée à l'image précédente)
            let hid = ui.scope_id().with("cartes-accueil-h");
            let h = ui.data(|d| d.get_temp::<f32>(hid)).unwrap_or(62.0).max(62.0);
            let mut need = 62.0f32;
            ui.allocate_ui_with_layout(vec2(half, 84.0), col, |ui| { ui.set_max_width(half); if card(ui, |ui| {
                let top = ui.cursor().top(); ui.set_min_height(h); let r = self.agenda_card(ui); need = need.max(ui.min_rect().bottom() - top); r
            }) { self.go_tab(View::Agenda); } });
            ui.allocate_ui_with_layout(vec2(half, 84.0), col, |ui| { ui.set_max_width(half); card(ui, |ui| {
                let top = ui.cursor().top(); ui.set_min_height(h); self.info_card(ui); need = need.max(ui.min_rect().bottom() - top);
            }) });
            if (need - h).abs() > 0.5 { ui.data_mut(|d| d.insert_temp(hid, need)); ui.ctx().request_repaint(); }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            let notes = self.notes.list().len();
            if tool_chip(ui, Icon::Note, &if notes > 0 { format!("Notes · {notes}") } else { "Notes".into() }).clicked() { self.view = View::Notes; self.want_focus = true; }
            let rn = self.m.reminders.items.len();
            if tool_chip(ui, Icon::Alarm, &if rn > 0 { format!("Rappels · {rn}") } else { "Rappel".into() }).clicked() { self.m.remind_mode = 0; self.view = View::Remind; self.want_focus = true; }
            let dnd = self.dnd_on();
            if tool_chip(ui, Icon::Moon, &if dnd { format!("Silence · {}", hm(self.m.dnd_until)) } else { "Silence".into() }).hover_tr("Ne pas déranger").clicked() { self.m.remind_mode = 1; self.view = View::Remind; }
            if tool_chip(ui, Icon::Chart, "Bilan").clicked() { self.view = View::Summary; }
            if tool_chip(ui, Icon::Rings, "Activité").clicked() { self.view = View::Activity; }
            let offer = self.x.comps.offer_breathe;
            let b = tool_chip(ui, Icon::Breath, "Respirer").hover_tr("Une minute de respiration carrée");
            if offer { ui.painter().rect_stroke(b.rect, 15.0, Stroke::new(1.5, ui::anim::STAND), egui::StrokeKind::Inside); }
            if b.clicked() { self.open_breathe(); }
            if tool_chip(ui, Icon::Mirror, "Miroir").clicked() { self.view = View::Mirror; }
            if tool_chip(ui, Icon::Gear, "").clicked() { self.view = View::Settings; self.m.vpn_edit = self.cfg.vpn_check.clone(); }
        });
    }

    /// Carte Agenda : prochaine réunion (anneau pendant la réunion). Renvoie vrai si cliquée.
    fn agenda_card(&mut self, ui: &mut egui::Ui) -> bool {
        let now = now_ms();
        let resp = ui.interact(ui.max_rect(), ui.scope_id().with("carte-agenda"), egui::Sense::click());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), egui::Sense::hover());
            icons::paint(ui.painter(), r, Icon::Calendar, pal().accent);
            ui.label(rt("Agenda").font(bold(12.0)).color(SUB));
        });
        match self.plans.next_meeting(now).filter(|m| m.start - now < 12 * 3_600_000) {
            Some(m) => {
                let live = m.start <= now;
                ui.label(rt(short(&m.title, 24)).font(bold(14.0)));
                let when = if live { format!("en cours · reste {} min", (m.end - now) / 60_000 + 1) }
                    else { let u = (m.start - now) / 60_000; if u < 60 { format!("{} · dans {u} min", hm(m.start)) } else { format!("{} – {}", hm(m.start), hm(m.end)) } };
                ui.label(rt(when).font(reg(12.0)).color(if live { pal().accent } else { SUB }));
            }
            None => { ui.label(rt("Plus de réunion aujourd'hui").font(reg(13.0)).color(FAINT)); }
        }
        resp.clicked()
    }
    /// Carte Infos : météo, processeur/mémoire, VPN, liaison planner (un point).
    fn info_card(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(rt("Infos").font(bold(12.0)).color(SUB));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let last = server::LAST_OK.load(std::sync::atomic::Ordering::Relaxed);
                let col = if last == 0 { FAINT } else if now_ms() - last < 3 * 60_000 { pal().ok } else { pal().warn };
                let (d, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter().circle_filled(d.center(), 4.0, col);
                ui.label(rt("Planner").font(reg(11.5)).color(FAINT));
            });
        });
        let mut line1 = Vec::new();
        if let Some(w) = self.weather_now() { line1.push(w); }
        if let Some(s) = self.x.stats { line1.push(format!("CPU {:.0} % · RAM {:.0} %", s.cpu, s.ram)); }
        ui.label(rt(if line1.is_empty() { "—".into() } else { line1.join(" · ") }).font(reg(12.5)).color(INK));
        let (vpn, col) = self.vpn_text();
        if !vpn.is_empty() { ui.label(rt(vpn).font(reg(12.0)).color(col)); }
    }

    // ---------- onglet Minuteur ----------

    pub(crate) fn timer_tab(&mut self, ui: &mut egui::Ui) {
        let n = now_ms();
        // ce qui est affiché : (titre, sous-titre, temps, part restante 0–1, couleur, état)
        enum St { Idle, Running, Paused }
        let (title, sub, time, left, col, st) = if let Some(p) = self.m.pomo.clone() {
            let work = p.phase == pomodoro::Phase::Work;
            let st = if p.paused.is_some() { St::Paused } else { St::Running };
            let sub = if work { format!("Pomodoro n° {} · {} cycle{} fait{}", p.done + 1, p.done, if p.done > 1 { "s" } else { "" }, if p.done > 1 { "s" } else { "" }) } else { "Pause · souffle un peu".into() };
            (self.focus.current.clone().unwrap_or_else(|| "—".into()), sub, mmss(p.left_ms(n) as f64 / 1000.0), 1.0 - p.frac(n), if work { pal().warn } else { pal().ok }, st)
        } else if let Some(r) = self.focus.run.clone() {
            let el = self.focus.elapsed_ms(n);
            let st = if self.focus.is_paused() { St::Paused } else { St::Running };
            match r.goal_min.map(|g| g as i64 * 60_000) {
                Some(g) => (r.text, format!("Concentration · {} min", g / 60_000), mmss((g - el).max(0) as f64 / 1000.0), 1.0 - el as f32 / g as f32, pal().warn, st),
                None => (r.text, "Chrono libre · une barre = 2 min 30".into(), mmss(el as f64 / 1000.0), (el % 3_600_000) as f32 / 3_600_000.0, pal().warn, st),
            }
        } else {
            let mode = self.m.timer_mode.min(2);
            let (t, s) = match mode { 0 => (format!("{}:00", self.cfg.pomodoro_min), "Pomodoro · fais glisser la règle, Entrée = saisir"), 1 => (format!("{}:00", self.m.timer_min), "Minuteur · fais glisser la règle, Entrée = saisir"), _ => ("0:00".into(), "Chrono libre, sans limite") };
            (self.focus.current.clone().unwrap_or_default(), s.to_string(), t, if mode == 2 { 0.0 } else { 1.0 }, pal().warn, St::Idle)
        };
        let idle = matches!(st, St::Idle);
        let paused = matches!(st, St::Paused);
        let peach = peach();
        let mode = self.m.timer_mode.min(2);
        // 1. tâche (cliquable) et, à l'arrêt, le mode
        ui.horizontal(|ui| {
            // pause du Pomodoro : un café qui fume (un clic fait tourbillonner la vapeur)
            if self.m.pomo.as_ref().is_some_and(|p| matches!(p.phase, pomodoro::Phase::Break { .. })) {
                let (r, resp) = ui.allocate_exact_size(vec2(38.0, 38.0), egui::Sense::click());
                if resp.clicked() { self.m.coffee_click = Some(Instant::now()); }
                let sw = self.m.coffee_click.map(|c| (1.0 - c.elapsed().as_secs_f32() / 1.8).max(0.0)).unwrap_or(0.0);
                ui::anim::coffee(ui.painter(), r, self.m.anim_t(), sw * sw, pal().ok);
                ui.ctx().request_repaint_after(Duration::from_millis(33));
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let l = ui.add(egui::Label::new(rt(if title.is_empty() { "Choisir une tâche…".to_string() } else { short(&title, 34) }).font(bold(16.0))
                    .color(if title.is_empty() { pal().accent } else { INK })).sense(egui::Sense::click())).hover_tr("Changer de tâche");
                if l.clicked() { self.ask_task(more::After::Nothing); }
                ui.label(rt(if paused { format!("En pause · {sub}") } else { sub.clone() }).font(reg(12.5)).color(SUB));
            });
            if let Some(p) = self.m.pomo.as_ref() {
                // cycles du Pomodoro (un point par cycle avant la pause longue) et pauses prises
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        let k = p.d.long_every.max(2) as usize;
                        let lit = if p.done > 0 && p.done as usize % k == 0 && matches!(p.phase, pomodoro::Phase::Break { long: true }) { k } else { p.done as usize % k };
                        let (r, _) = ui.allocate_exact_size(vec2(k as f32 * 16.0, 12.0), egui::Sense::hover());
                        for i in 0..k {
                            let c = egui::pos2(r.left() + 8.0 + i as f32 * 16.0, r.center().y);
                            if i < lit { ui.painter().circle_filled(c, 5.0, peach); } else { ui.painter().circle_stroke(c, 4.5, Stroke::new(1.5, peach.gamma_multiply(0.45))); }
                        }
                        let b = if p.breaks == 0 { tr("aucune pause encore") } else { format!("{} {} · {}", p.breaks, tr(if p.breaks > 1 { "pauses prises" } else { "pause prise" }), dur(p.break_ms / 1000)) };
                        ui.label(rt(b).font(reg(11.5)).color(SUB));
                    });
                });
            }
            if idle {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (i, label) in [(2u8, "Libre"), (1, "Minuteur"), (0, "Pomodoro")] {
                        let on = mode == i;
                        let b = egui::Button::new(rt(label).font(reg(12.5)).color(if on { peach } else { SUB }))
                            .fill(if on { peach.gamma_multiply(0.18) } else { FIELD }).corner_radius(12);
                        if ui.add(b).clicked() { self.m.timer_mode = i; self.m.timer_drag = None; }
                    }
                });
            }
        });
        ui.add_space(2.0);
        // 2. la règle des minutes : on la fait glisser pour choisir, puis elle défile pendant le décompte
        let n = now_ms();
        let (value, editable) = if let Some(p) = &self.m.pomo { (p.left_ms(n) as f32 / 60_000.0, false) }
            else if let Some(r) = &self.focus.run {
                let el = self.focus.elapsed_ms(n) as f32 / 60_000.0;
                (r.goal_min.map(|g| (g as f32 - el).max(0.0)).unwrap_or(el), false)
            } else {
                let v = match mode { 0 => self.cfg.pomodoro_min as f32, 1 => self.m.timer_min as f32, _ => 0.0 };
                (self.m.timer_drag.unwrap_or(v), mode != 2)
            };
        let w = ui.available_width();
        let (r, resp) = ui.allocate_exact_size(vec2(w, 74.0), if editable { egui::Sense::click_and_drag() } else { egui::Sense::hover() });
        let max = if editable { 120.0 } else { value.max(60.0) + 30.0 };
        ruler(ui.painter(), r, value, max, if paused || mode == 2 && idle { SUB } else { peach });
        if editable {
            const PX: f32 = 13.0;
            let mut v = value;
            // on touche la règle : Perch prend le clavier pour qu'Entrée saisisse cette durée
            if resp.drag_started() || resp.clicked() { ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus); }
            if resp.dragged() { v = (v - resp.drag_delta().x / PX).clamp(1.0, max); self.m.timer_drag = Some(v); }
            if resp.hovered() {
                let d = ui.input(|i| i.smooth_scroll_delta);
                let d = if d.x.abs() > d.y.abs() { -d.x } else { d.y };
                if d != 0.0 { v = (v + d / PX).clamp(1.0, max); self.m.timer_drag = Some(v); }
                ui.ctx().set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
            }
            // clic sur un chiffre : on y va directement
            if resp.clicked() && let Some(pos) = resp.interact_pointer_pos() { v = (value + (pos.x - r.center().x) / PX).round().clamp(1.0, max); self.m.timer_drag = None; self.set_timer_min(mode, v as u32); }
            if resp.drag_stopped() || (!resp.dragged() && self.m.timer_drag.is_some() && ui.input(|i| i.smooth_scroll_delta == egui::Vec2::ZERO)) {
                self.m.timer_drag = None;
                self.set_timer_min(mode, v.round().max(1.0) as u32);
            } else if self.m.timer_drag.is_some() { ui.ctx().request_repaint(); }
        }
        ui.add_space(4.0);
        // 3. commandes à gauche, grand temps à droite
        let mut act: Option<u8> = None; // 0 arrêter, 1 pause, 2 lecture, 3 +5, 4 remise à zéro
        let shown = if idle && editable { format!("{}:00", value.round() as u32) } else { time.clone() };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if idle {
                if tint_pill(ui, "Démarrer", Some(Icon::Play), peach, true).clicked() { act = Some(2); }
                if editable {
                    let task = self.focus.current.clone().unwrap_or_default();
                    let tip = if task.is_empty() { tr("Saisir ce temps (la tâche est demandée d'abord) · Entrée") }
                              else { format!("{} {} → {} · {}", tr("Saisir"), dur(value.round() as i64 * 60), short(&task, 30), tr("finies maintenant · Entrée")) };
                    if tint_pill(ui, "Saisir", Some(Icon::Check), pal().ok, true).hover_tr(&tip).clicked() { act = Some(5); }
                }
            } else {
                if tint_pill(ui, if paused { "Reprendre" } else { "Pause" }, Some(if paused { Icon::Play } else { Icon::Pause }), peach, true).clicked() { act = Some(if paused { 2 } else { 1 }); }
                if tint_pill(ui, "Arrêter", Some(Icon::Stop), pal().over, true).hover_tr("Arrêter et enregistrer").clicked() { act = Some(0); }
                // chrono libre : les tours
                if self.m.pomo.is_none() && self.focus.run.as_ref().is_some_and(|r| r.goal_min.is_none()) && !paused
                    && tint_pill(ui, "Tour", Some(Icon::Flag), SUB, true).hover_tr("Marquer un tour").clicked() { act = Some(6); }
                if (self.m.pomo.is_some() || self.focus.run.as_ref().is_some_and(|r| r.goal_min.is_some())) && !paused
                    && tint_pill(ui, "5 min", Some(Icon::Plus), SUB, true).hover_tr("+5 min").clicked() { act = Some(3); }
                if self.m.pomo.is_some() {
                    let on = self.focus_sound_on();
                    let b = icons::button(ui, Icon::Wave, 16.0, if on { "Couper le son de concentration" } else { "Son de concentration (bruit brun ; à régler dans Réglages)" });
                    if on { ui.painter().circle_stroke(b.rect.center(), b.rect.width() / 2.0 - 1.0, Stroke::new(1.5, peach)); }
                    if b.clicked() { self.focus_sound_toggle(); }
                }
                if icons::button(ui, Icon::Reset, 16.0, if self.m.pomo.is_some() { "Repartir pour une phase complète" } else { "Remettre à zéro (le temps fait est enregistré)" }).clicked() { act = Some(4); }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(rt(&shown).font(reg(46.0)).color(if paused || mode == 2 && idle { SUB } else { peach }));
            });
        });
        let _ = (left, col);
        // saisie rapide au clavier : règle réglée, Entrée (si aucun champ texte n'a le clavier)
        if act.is_none() && idle && editable && ui.memory(|m| m.focused().is_none()) && ui.input(|i| i.key_pressed(egui::Key::Enter)) { act = Some(5); }
        match act {
            Some(0) => { if self.m.pomo.is_some() { self.pomo_stop(); } else { self.stop_run(); } }
            Some(1) => self.timer_toggle_pause(),
            Some(2) if idle => match mode { 0 => self.pomo_start(), 1 => self.start_run(Some(self.m.timer_min.max(1))), _ => self.start_run(None) },
            Some(2) => self.timer_toggle_pause(),
            Some(3) => {
                if let Some(p) = self.m.pomo.as_mut() { p.add_min(5); }
                else if let Some(r) = self.focus.run.as_mut() { r.goal_min = r.goal_min.map(|g| g + 5); }
            }
            Some(4) => self.timer_reset(),
            Some(5) => self.quick_log(value.round().max(1.0) as u32),
            Some(6) => self.add_lap(),
            _ => {}
        }
        self.laps_list(ui);
        ui.add_space(10.0);
        // aujourd'hui : temps saisi et objectif
        let (_, total) = self.today_summary();
        let goal = self.cfg.day_goal_min.max(1) as i64;
        ui.horizontal(|ui| {
            ui.label(rt(format!("Aujourd'hui · {} sur {}", dur(total * 60), dur(goal * 60))).font(reg(12.5)).color(SUB));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Label::new(rt("Bilan ›").font(bold(12.5)).color(pal().accent)).sense(egui::Sense::click())).clicked() { self.view = View::Summary; }
            });
        });
        let w = ui.available_width();
        progress(ui, (total as f32 / goal as f32).min(1.0), if total >= goal { pal().ok } else { pal().accent }, w);
        ui.ctx().request_repaint_after(Duration::from_millis(500));
    }

    // ---------- fin de session Pomodoro ----------

    /// Démo (PERCH_DEMO=pomo) : un Pomodoro qui se termine dans 2 s.
    pub(crate) fn demo_pomo(&mut self) {
        if self.focus.current.is_none() { self.focus.set_current("APP-12 Écran de connexion"); }
        self.pomo_start();
        if let Some(p) = self.m.pomo.as_mut() { p.until = now_ms() + 2_000; }
    }

    pub(crate) fn pomo_end_view(&mut self, ui: &mut egui::Ui) {
        let Some((end, born)) = self.m.pomo_end else { self.view = View::Collapsed; return };
        let age = born.elapsed().as_secs_f32();
        let work = matches!(end, PomoEnd::Work { .. });
        let col = if work { ui::anim::STAND } else { pal().pink };
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), egui::Sense::hover());
            // la tomate rebondit toutes les 3 s, avec une onde
            let beat = (age % 3.0) / 0.5;
            let hop = if beat < 1.0 { (beat * std::f32::consts::PI).sin() * 5.0 } else { 0.0 };
            if beat < 1.6 { let w = beat / 1.6; ui.painter().circle_stroke(r.center(), 18.0 + 12.0 * w, Stroke::new(2.0, col.gamma_multiply(0.7 * (1.0 - w)))); }
            ui.painter().circle_filled(r.center(), 18.0, col.gamma_multiply(0.2));
            // fin du travail : le bonhomme s'étire ; fin de la pause : la tomate rebondit
            if work { ui::anim::stretch(ui.painter(), Rect::from_center_size(r.center(), vec2(30.0, 30.0)), age, ui::anim::STAND); }
            else { icons::paint(ui.painter(), Rect::from_center_size(r.center() - vec2(0.0, hop), vec2(24.0, 24.0)), Icon::Tomato, col); }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let (a, b) = match end {
                    PomoEnd::Work { n, break_min, long } => (format!("Pomodoro n° {n} terminé"), format!("{} de {break_min} min ?", if long { "Pause longue" } else { "Une pause" })),
                    PomoEnd::Break => ("Fin de la pause".to_string(), format!("On repart pour {} min ?", self.cfg.pomodoro_min)),
                };
                ui.label(rt(a).font(reg(12.5)).color(SUB));
                ui.label(rt(b).font(bold(17.0)));
            });
        });
        ui.ctx().request_repaint();
        ui.add_space(8.0);
        let now = now_ms();
        let mut done = false;
        ui.horizontal(|ui| {
            if work {
                if pill(ui, "Prendre la pause", true, true).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if let Some(p) = self.m.pomo.as_mut() { p.resume(now); }
                    done = true;
                }
                if pill(ui, "+5 min", false, true).clicked() {
                    if let Some(p) = self.m.pomo.as_mut() { p.extend_work(now, 5); }
                    self.focus.start(now, None);
                    done = true;
                }
                if pill(ui, "Passer la pause", false, true).clicked() {
                    if let Some(p) = self.m.pomo.as_mut() { p.skip_break(now); }
                    self.focus.start(now, None);
                    done = true;
                }
            } else {
                if pill(ui, "Reprendre", true, true).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if let Some(p) = self.m.pomo.as_mut() { p.resume(now); }
                    self.focus.start(now, None);
                    done = true;
                }
                if pill(ui, "+5 min de pause", false, true).clicked() {
                    if let Some(p) = self.m.pomo.as_mut() { p.extend_break(now, 5); }
                    done = true;
                }
                if pill(ui, "Arrêter", false, true).clicked() { self.m.pomo = None; done = true; }
            }
        });
        if done { self.m.pomo_end = None; self.view = View::Collapsed; }
    }

    // ---------- encoche repliée : plusieurs activités ----------

    /// Activités en cours, de la plus importante à la moins importante.
    pub(crate) fn activities(&self) -> Vec<Act> {
        let mut v = Vec::new();
        if self.in_call() { v.push(Act::Call); }
        if self.focus.run.is_some() || self.m.pomo.is_some() { v.push(Act::Timer); }
        if self.soon().is_some() { v.push(Act::Meeting); }
        if !self.x.progress.active().is_empty() { v.push(Act::Download); }
        if self.running_pipe().is_some() { v.push(Act::Pipe); }
        if self.net_busy().is_some() { v.push(Act::Net); }
        if self.music().is_some_and(|m| m.playing) { v.push(Act::Music); }
        v
    }
    /// Activités secondaires (deux au plus) montrées à droite de la principale.
    pub(crate) fn minis(&self) -> Vec<Act> { self.activities().into_iter().skip(1).take(2).collect() }
    pub(crate) const MINI_W: f32 = 74.0;

    /// Peint les petites activités à droite et renvoie la zone restante pour l'activité principale.
    pub(crate) fn paint_minis(&mut self, ui: &mut egui::Ui) -> Option<Rect> {
        let minis = self.minis();
        if minis.is_empty() { return None; }
        let full = ui.max_rect();
        let n = now_ms();
        let mut x = full.right();
        for a in minis.iter().rev() {
            let r = Rect::from_min_max(pos2(x - Self::MINI_W, full.top()), pos2(x, full.bottom()));
            x -= Self::MINI_W;
            let p = ui.painter();
            // séparateur fin
            p.line_segment([pos2(r.left() + 2.0, r.center().y - 8.0), pos2(r.left() + 2.0, r.center().y + 8.0)], Stroke::new(1.0, RIM));
            let ic = Rect::from_center_size(pos2(r.left() + 18.0, r.center().y), vec2(14.0, 14.0));
            let (txt, col): (String, Color32) = match a {
                Act::Call => {
                    let s = self.x.calls.current(n).map(|(s, _)| s).unwrap_or(n);
                    p.circle_filled(ic.center(), 4.0, pal().ok);
                    (mmss((n - s) as f64 / 1000.0), pal().ok)
                }
                Act::Timer => {
                    icons::paint(p, ic, Icon::Tomato, pal().pink);
                    let t = match &self.m.pomo { Some(pm) => mmss(pm.left_ms(n) as f64 / 1000.0), None => mmss(self.focus.elapsed_ms(n) as f64 / 1000.0) };
                    (t, pal().pink)
                }
                Act::Meeting => {
                    let m = self.soon().unwrap();
                    if m.start <= n {
                        meeting_ring(p, ic.center(), 6.5, (n - m.start) as f32 / (m.end - m.start).max(1) as f32);
                        (format!("{} min", (m.end - n) / 60_000 + 1), pal().accent)
                    } else {
                        icons::paint(p, ic, Icon::Calendar, pal().accent);
                        (format!("{} min", (m.start - n) / 60_000 + 1), pal().accent)
                    }
                }
                Act::Download => {
                    icons::paint(p, ic, Icon::Download, pal().accent);
                    let d = self.x.progress.active().into_iter().next();
                    (d.and_then(|d| perch::worklog::progress::frac(&d)).map(|f| format!("{:.0} %", f * 100.0)).unwrap_or_else(|| "…".into()), pal().accent)
                }
                Act::Pipe => {
                    let pipe = self.running_pipe().cloned();
                    icons::paint(p, ic, Icon::Rings, pal().accent);
                    (pipe.map(|x| { let (d, n) = x.done(); format!("{d}/{n}") }).unwrap_or_default(), pal().accent)
                }
                Act::Net => {
                    let (down, bps) = self.net_busy().unwrap_or((true, 0.0));
                    let col = if down { pal().accent } else { pal().ok };
                    let s = self.x.comps.net.samples();
                    let vals: Vec<f64> = s.iter().rev().take(20).rev().map(|x| if down { x.0 } else { x.1 }).collect();
                    App::sparkline(p, Rect::from_min_max(pos2(r.left() + 10.0, r.center().y - 7.0), pos2(r.left() + 30.0, r.center().y + 7.0)), &vals, col);
                    (perch::worklog::comps::rate(bps).replace(" Mo/s", "M").replace(" Ko/s", "k"), col)
                }
                Act::Music => {
                    let mc = self.music_color(pal().pink);
                    let m = self.music();
                    match m.as_ref().and_then(|m| self.art_texture(ui.ctx(), m)) {
                        Some(t) => { egui::Image::new(&t).corner_radius(4).paint_at(ui, Rect::from_center_size(ic.center(), vec2(16.0, 16.0))); }
                        None => { ui.painter().circle_filled(ic.center(), 4.0, mc); }
                    }
                    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(r.left() + 32.0, r.top()), r.max)));
                    c.horizontal_centered(|ui| bars(ui, true, 12.0, mc));
                    continue;
                }
            };
            ui.painter().text(pos2(r.left() + 30.0, r.center().y), egui::Align2::LEFT_CENTER, tr(txt), bold(12.0), col);
        }
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        Some(Rect::from_min_max(full.min, pos2(x - 6.0, full.bottom())))
    }
}

/// Anneau de réunion : se remplit au fil de la réunion.
pub(crate) fn meeting_ring(p: &egui::Painter, c: egui::Pos2, rad: f32, frac: f32) {
    p.circle_stroke(c, rad, Stroke::new(2.5, TRACK));
    let f = frac.clamp(0.0, 1.0);
    if f > 0.0 {
        let n = (40.0 * f).ceil() as usize + 1;
        let pts: Vec<egui::Pos2> = (0..n).map(|i| { let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * f * i as f32 / (n - 1) as f32; c + vec2(a.cos(), a.sin()) * rad }).collect();
        p.add(egui::Shape::line(pts, Stroke::new(2.5, pal().accent)));
    }
}

/// Petite étiquette en capitales grises (« MINUTEUR », « RÉUNION »), comme les activités en direct d'iOS.
fn caps(ui: &mut egui::Ui, t: &str) { ui.label(rt(tr(t).to_uppercase()).font(bold(10.5)).color(FAINT)); }

/// Pastille jaune façon porte d'embarquement (« C29 »).
fn yellow_pill(ui: &mut egui::Ui, icon: Option<Icon>, text: &str, click: bool) -> egui::Response {
    let y = Color32::from_rgb(255, 214, 10);
    let g = ui.painter().layout_no_wrap(tr(text), bold(13.0), Color32::BLACK);
    let iw = if icon.is_some() { 16.0 } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + iw + 20.0, 24.0), if click { egui::Sense::click() } else { egui::Sense::hover() });
    let p = ui.painter();
    p.rect_filled(r, 12.0, if resp.hovered() { y.gamma_multiply(0.85) } else { y });
    let mut x = r.left() + 10.0;
    if let Some(i) = icon { icons::paint(p, Rect::from_center_size(egui::pos2(x + 6.0, r.center().y), vec2(12.0, 12.0)), i, Color32::BLACK); x += iw; }
    p.galley(egui::pos2(x, r.center().y - g.size().y / 2.0), g, Color32::BLACK);
    resp
}

impl App {
    /// Minuteur en cours, façon activité en direct (Flighty) : grande clé et grand temps, statut vert ou rouge, pastille jaune.
    pub(crate) fn live_timer(&mut self, ui: &mut egui::Ui) {
        let Some(r) = self.focus.run.clone() else { return };
        let n = now_ms();
        let el = self.focus.elapsed_ms(n);
        let paused = self.focus.is_paused();
        let (key, rest) = match r.text.split_once(' ') { Some((k, t)) if perch::worklog::plan::is_key(k) => (k.to_string(), t.to_string()), _ => (r.text.clone(), String::new()) };
        let goal = r.goal_min.map(|g| g as i64 * 60_000);
        let peach = peach();
        let green = pal().ok;
        let red = pal().over;
        ui.horizontal(|ui| {
            caps(ui, "Minuteur");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                caps(ui, if goal.is_some() { "Objectif" } else { "Chrono libre" });
            });
        });
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let l = ui.add(egui::Label::new(rt(short(&key, 18)).font(bold(22.0))).sense(egui::Sense::click())).hover_tr("Passer à une autre tâche (celle-ci est mise de côté)");
                if l.clicked() { self.ask_task(more::After::Switch); }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(rt(format!("{} {}", tr("depuis"), hm(r.start))).font(reg(12.5)).color(SUB));
                    ui.label(rt("·").font(reg(12.5)).color(FAINT));
                    ui.label(rt(if paused { tr("en pause") } else { tr("en cours") }).font(bold(12.5)).color(if paused { pal().warn } else { green }));
                });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let (time, col) = match goal {
                        Some(g) if el > g => (format!("+{}", mmss((el - g) as f64 / 1000.0)), red),
                        Some(g) => (mmss((g - el) as f64 / 1000.0), peach),
                        None => (mmss(el as f64 / 1000.0), peach),
                    };
                    ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                        ui.label(rt(time).font(bold(22.0)).color(if paused { SUB } else { col }));
                        if let Some(g) = goal {
                            let end = r.start + g + (n - r.start - el);
                            let late = el > g;
                            ui.label(rt(if late { format!("{} {}", tr("prévu"), hm(end)) } else { format!("{} {}", tr("fin"), hm(end)) }).font(reg(12.0)).color(if late { red } else { SUB }));
                        }
                    });
                });
            });
        });
        if !rest.is_empty() { ui.label(rt(short(&rest, 54)).font(reg(12.5)).color(SUB)); }
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let (txt, col) = match self.ticket_left() {
                Some((t, true)) => (t, red),
                Some((t, false)) => (t, green),
                None => (format!("{} {}", tr("Aujourd'hui"), dur(self.today_summary().1 * 60)), green),
            };
            ui.label(rt(txt).font(bold(13.5)).color(col));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if yellow_pill(ui, Some(Icon::Check), "Terminer", true).hover_tr("Arrêter le minuteur et enregistrer ce temps").clicked() { self.stop_run(); }
                if icons::button(ui, Icon::Next, 16.0, "Passer à une autre tâche").clicked() { self.ask_task(more::After::Switch); }
                if icons::button(ui, Icon::Pause, 16.0, "Mettre de côté (enregistre ce temps, reprise en un clic)").clicked() { self.park_task(); }
            });
        });
    }

    /// Réunion qui approche (moins de 45 min) ou en cours, façon carte d'embarquement.
    pub(crate) fn live_meeting(&mut self, ui: &mut egui::Ui) {
        let n = now_ms();
        let Some(m) = self.meeting_now(n) else { return };
        let others = self.meetings_now(n);
        let mut pick = None;
        let started = m.start <= n;
        let joined = self.meeting_joined(&m);
        // rejointe : tout passe au vert (on y est), sinon rouge quand elle a commencé sans nous
        let (green, red) = (pal().ok, if joined { pal().ok } else { pal().over });
        card(ui, |ui| {
            ui.horizontal(|ui| {
                caps(ui, "Réunion");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { caps(ui, if m.join.is_some() { "Teams" } else { "Agenda" }); });
            });
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(rt(hm(m.start)).font(bold(22.0)));
                    ui.label(rt(short(&m.title, 34)).font(reg(12.5)).color(SUB));
                });
                // trait pointillé et petit point qui avance, comme l'avion entre deux aéroports
                let (r, _) = ui.allocate_exact_size(vec2((ui.available_width() - 110.0).max(40.0), 30.0), egui::Sense::hover());
                let f = if started { ((n - m.start) as f32 / (m.end - m.start).max(1) as f32).clamp(0.0, 1.0) } else { 0.0 };
                let y = r.center().y;
                let mut x = r.left() + 6.0;
                while x < r.right() - 6.0 { ui.painter().circle_filled(egui::pos2(x, y), 1.3, FAINT); x += 7.0; }
                let px = r.left() + 6.0 + (r.width() - 12.0) * f;
                ui.painter().circle_filled(egui::pos2(px, y), 4.0, if started { red } else { INK });
                ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(rt(hm(m.end)).font(bold(22.0)).color(if started { red } else { INK }));
                    ui.label(rt(if started { format!("{} {} min", tr("reste"), (m.end - n) / 60_000 + 1) } else { tr("fin") }).font(reg(12.0)).color(if started { red } else { SUB }));
                });
            });
            ui.horizontal(|ui| {
                let until = (m.start - n + 59_999) / 60_000;
                let status = if joined { tr("Rejointe") } else if started { tr("En cours") } else { format!("{} {until} min", tr("Commence dans")) };
                ui.label(rt(status).font(bold(13.5)).color(if started { red } else { green }));
                if let Some(link) = m.join.clone().filter(|_| !joined) {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if yellow_pill(ui, Some(Icon::Headset), "Rejoindre", true).clicked() { sys::open_url(&link); }
                    });
                }
            });
            // plusieurs réunions à la même heure : on choisit celle où l'on est (agenda, appel saisi, ticket)
            if others.len() > 1 {
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    ui.label(rt("Je suis dans").font(reg(12.0)).color(SUB));
                    for o in &others {
                        let on = o.start == m.start && o.title == m.title;
                        let r = pill(ui, &format!("{} {}", hm(o.start), short(&o.title, 22)), on, true)
                            .hover_tr("Les appels et le temps de réunion iront à celle-ci");
                        if r.clicked() && !on { pick = Some(o.clone()); }
                    }
                });
            }
        });
        if let Some(o) = pick {
            self.choose_meeting(&o);
            self.island(Icon::Headset, format!("{} · {}", tr("Réunion choisie"), short(&o.title, 40)), pal().ok);
        }
    }
}
