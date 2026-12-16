//! Petits composants v0.13, même style île dynamique : anneaux d'activité, carte de chaleur, respiration,
//! 20-20-20, fuseaux horaires (lanceur), tours du chrono, pipelines suivis, courbe du débit réseau.
use super::*;
use perch::worklog::comps::{self, Day, Pipeline};
use perch::worklog::pomodoro;
use ui::netrate::NetRate;

/// Couleurs des anneaux, façon Apple : saisi (rose-rouge), concentration (vert), pauses (cyan).
pub(crate) const RING: [Color32; 3] = [Color32::from_rgb(250, 17, 79), Color32::from_rgb(166, 255, 0), Color32::from_rgb(30, 234, 250)];
const RING_NAMES: [&str; 3] = ["Saisi", "Concentration", "Pauses"];
const BREATHE_SECS: f32 = 64.0; // 4 cycles de respiration carrée (4-4-4-4)

pub(crate) struct Comps {
    pub day: Day,
    tick_at: i64,
    saved_at: i64,
    was_break: bool,
    pub bursts: [Option<Instant>; 3],
    pub offer_breathe: bool,
    pub breathe: Option<Instant>,
    offered_for: i64,
    eye_since: i64,
    pub pipes: Vec<(Pipeline, Instant)>,
    pub laps: Vec<(i64, Instant)>,
    pub net: NetRate,
    /// Règle des fuseaux : minutes depuis (maintenant - 24 h), arrondi au quart d'heure.
    tz_v: Option<u32>,
    pub gitlab: crate::gitlabui::Gitlab,
}

impl Comps {
    pub fn new(cfg: &Config, ctx: &egui::Context) -> Comps {
        let c = ctx.clone();
        let mut pipes = Vec::new();
        if std::env::var("PERCH_DEMO").is_ok_and(|d| d == "pipeline" || d == "accueil") {
            let st = |n: &str, s: &str| comps::Stage { name: n.into(), status: s.into() };
            pipes.push((Pipeline { id: "1".into(), name: "deploy-api".into(), status: "running".into(), source: "gitlab".into(), url: None,
                stages: vec![st("build", "success"), st("test", "success"), st("scan", "running"), st("deploy", "created"), st("verify", "created")] }, Instant::now()));
        }
        Comps { day: Day::load(&data_dir().join("rings.json")), tick_at: 0, saved_at: 0, was_break: false, bursts: [None; 3], offer_breathe: false,
                breathe: None, offered_for: 0, eye_since: 0, pipes, laps: Vec::new(), net: NetRate::start(move || c.request_repaint()), tz_v: None, gitlab: crate::gitlabui::Gitlab::start(cfg, ctx) }
    }
}

/// Anneaux concentriques (rayon extérieur `r`, épaisseur `w`) ; au-delà d'un tour, le surplus repasse par-dessus.
pub(crate) fn rings(p: &egui::Painter, c: egui::Pos2, r: f32, w: f32, fracs: [f32; 3], bursts: &[Option<Instant>; 3]) {
    use std::f32::consts::{FRAC_PI_2, TAU};
    for (k, f) in fracs.iter().enumerate() {
        let rad = r - w / 2.0 - k as f32 * (w + 2.5);
        let col = RING[k];
        p.circle_stroke(c, rad, Stroke::new(w, col.gamma_multiply(0.2)));
        let f = f.max(0.0).min(2.0);
        if f > 0.001 {
            let n = (90.0 * f).ceil() as usize + 2;
            let pts: Vec<egui::Pos2> = (0..n).map(|i| { let a = -FRAC_PI_2 + TAU * f * i as f32 / (n - 1) as f32; c + vec2(a.cos(), a.sin()) * rad }).collect();
            p.add(egui::Shape::line(pts, Stroke::new(w, col)));
            // bouts arrondis ; le bout de tête porte une petite ombre pour se détacher au deuxième tour
            p.circle_filled(c + vec2(0.0, -rad), w / 2.0, col);
            let a = -FRAC_PI_2 + TAU * f;
            let head = c + vec2(a.cos(), a.sin()) * rad;
            if f > 1.0 { p.circle_filled(head + vec2(a.cos() + FRAC_PI_2.cos(), a.sin()) * 1.5, w / 2.0, Color32::from_black_alpha(90)); }
            p.circle_filled(head, w / 2.0, col);
        }
        // anneau qui vient de se fermer : une gerbe de points qui s'éloignent du haut de l'anneau
        if let Some(b) = bursts[k] {
            let t = b.elapsed().as_secs_f32() / 1.4;
            if t < 1.0 {
                let top = c + vec2(0.0, -rad);
                for i in 0..14 {
                    let a = TAU * i as f32 / 14.0 + k as f32;
                    let d = (8.0 + 30.0 * t) * (0.7 + 0.3 * ((i * 7 % 5) as f32 / 4.0));
                    p.circle_filled(top + vec2(a.cos(), a.sin()) * d, (w * 0.32) * (1.0 - t), col.gamma_multiply(1.0 - t));
                }
            }
        }
    }
}

impl App {
    // ---------- à chaque image ----------

    pub(crate) fn comps_tick(&mut self) {
        let now = now_ms();
        let c = &mut self.x.comps;
        c.day.roll();
        // concentration : minuteur en marche (hors pause) ou travail du Pomodoro
        let focusing = (self.focus.run.is_some() && !self.focus.is_paused()) || self.m.pomo.as_ref().is_some_and(|p| p.phase == pomodoro::Phase::Work && p.paused.is_none());
        if c.tick_at > 0 && focusing { c.day.focus_ms += (now - c.tick_at).clamp(0, 5_000); }
        c.tick_at = now;
        // une pause du Pomodoro qui commence compte comme pause prise
        let brk = self.m.pomo.as_ref().is_some_and(|p| matches!(p.phase, pomodoro::Phase::Break { .. }) && p.paused.is_none());
        if brk && !c.was_break { c.day.breaks += 1; }
        c.was_break = brk;
        // anneaux fermés : gerbe + badge
        let fr = self.ring_fracs();
        let closed = self.x.comps.day.newly_closed(fr);
        for k in closed {
            self.x.comps.bursts[k] = Some(Instant::now());
            self.badge(Icon::Rings, format!("{} · {}", tr("Anneau fermé"), tr(RING_NAMES[k])), RING[k], 4.0);
        }
        if now - self.x.comps.saved_at > 60_000 { self.x.comps.saved_at = now; self.x.comps.day.save(&data_dir().join("rings.json")); }
        // chrono libre arrêté : les tours partent avec lui
        if self.focus.run.is_none() && !self.x.comps.laps.is_empty() { self.x.comps.laps.clear(); }
        self.eye_tick(now);
        self.pipe_tick();
        self.breathe_offer_tick(now);
    }

    /// Anneaux du jour : saisi / objectif, concentration / objectif, pauses / objectif.
    pub(crate) fn ring_fracs(&self) -> [f32; 3] {
        let total = self.today_summary().1;
        self.x.comps.day.fracs(total, self.cfg.day_goal_min as i64, self.cfg.focus_goal_min as i64, self.cfg.breaks_goal)
    }

    /// 20-20-20 : 20 min d'écran sans s'absenter → regarder à 6 m pendant 20 s.
    fn eye_tick(&mut self, now: i64) {
        if !self.cfg.eye_rest || !self.working { self.x.comps.eye_since = 0; return; }
        let idle = sys::idle_ms();
        if idle > 5 * 60_000 { self.x.comps.eye_since = 0; return; } // parti : on repart de zéro au retour
        if self.x.comps.eye_since == 0 { self.x.comps.eye_since = now; return; }
        if now - self.x.comps.eye_since >= 20 * 60_000 {
            self.x.comps.eye_since = now;
            if self.in_call() || self.x.hidden || self.dnd_on() || self.paused() { return; }
            self.badge(Icon::Eye, tr("20-20-20 · regarde à 6 mètres pendant 20 s"), ui::anim::STAND, 20.0);
        }
    }

    /// Mises à jour reçues sur POST /pipeline : fin → badge vert ou rouge ; les finis partent après 10 min.
    fn pipe_tick(&mut self) {
        while let Some(p) = self.notices.pop_pipe().or_else(|| self.x.comps.gitlab.q.pop_pipe()) {
            let old = self.x.comps.pipes.iter().position(|(q, _)| q.id == p.id && q.source == p.source);
            let was_running = old.map(|i| self.x.comps.pipes[i].0.running()).unwrap_or(true);
            if !p.running() && was_running {
                let (ok, name) = (p.ok(), p.name.clone());
                let st = if ok { tr("réussi") } else if p.status == "canceled" { tr("annulé") } else { tr("échoué") };
                self.badge(if ok { Icon::Check } else { Icon::Close }, format!("{name} · {st}"), if ok { pal().ok } else { pal().over }, 8.0);
            }
            match old { Some(i) => self.x.comps.pipes[i] = (p, Instant::now()), None => self.x.comps.pipes.push((p, Instant::now())) }
        }
        self.x.comps.pipes.retain(|(p, t)| p.running() || t.elapsed() < Duration::from_secs(600));
        self.x.comps.pipes.truncate(8);
    }

    /// Longue réunion (≥ 45 min) qui vient de finir : « Respirer » est proposé en tête de l'accueil.
    fn breathe_offer_tick(&mut self, now: i64) {
        if let Some(m) = self.plans.meetings_between(now - 3 * 60_000, now).into_iter().find(|m| m.end <= now && m.end - m.start >= 45 * 60_000)
            && self.x.comps.offered_for != m.end {
            self.x.comps.offered_for = m.end;
            self.x.comps.offer_breathe = true;
            self.badge(Icon::Breath, tr("Longue réunion finie · une minute pour respirer ?"), ui::anim::STAND, 6.0);
        }
    }

    // ---------- vue Activité : anneaux + carte de chaleur ----------

    pub(crate) fn activity_view(&mut self, ui: &mut egui::Ui) {
        self.header(ui, "Activité", "aujourd'hui et les 12 dernières semaines");
        ui.add_space(6.0);
        let fr = self.ring_fracs();
        let total = self.today_summary().1;
        let vals = [
            format!("{} / {}", dur(total * 60), dur(self.cfg.day_goal_min as i64 * 60)),
            format!("{} / {}", dur(self.x.comps.day.focus_ms / 1000), dur(self.cfg.focus_goal_min as i64 * 60)),
            format!("{} / {}", self.x.comps.day.breaks, self.cfg.breaks_goal),
        ];
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(128.0, 128.0), egui::Sense::hover());
            rings(ui.painter(), r.center(), 62.0, 14.0, fr, &self.x.comps.bursts);
            ui.add_space(14.0);
            ui.vertical(|ui| {
                ui.add_space(10.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                for k in 0..3 {
                    ui.label(rt(RING_NAMES[k]).font(bold(13.0)).color(INK));
                    ui.horizontal(|ui| {
                        ui.label(rt(&vals[k]).font(bold(19.0)).color(RING[k]));
                        if fr[k] >= 1.0 { ui.label(rt("✓").font(bold(15.0)).color(RING[k])); }
                    });
                    ui.add_space(4.0);
                }
            });
        });
        if self.x.comps.bursts.iter().flatten().any(|b| b.elapsed().as_secs_f32() < 1.5) { ui.ctx().request_repaint(); }
        ui.add_space(10.0);
        self.heatmap(ui);
    }

    fn heatmap(&mut self, ui: &mut egui::Ui) {
        const WEEKS: usize = 12;
        const CELL: f32 = 15.0;
        const GAP: f32 = 4.0;
        let today = Local::now().date_naive();
        let items: Vec<(i64, i64)> = self.m.journal.items.iter().map(|e| (e.start, e.end)).collect();
        let grid = comps::heatmap(&items, WEEKS, today);
        let goal = self.cfg.day_goal_min as i64;
        let w = 30.0 + WEEKS as f32 * (CELL + GAP);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0 + 7.0 * (CELL + GAP)), egui::Sense::hover());
        let p = ui.painter();
        let x0 = r.left() + (r.width() - w).max(0.0) / 2.0 + 30.0;
        let y0 = r.top() + 18.0;
        for (d, l) in [(0usize, "lun."), (2, "mer."), (4, "ven.")] {
            p.text(pos2(x0 - 8.0, y0 + d as f32 * (CELL + GAP) + CELL / 2.0), egui::Align2::RIGHT_CENTER, tr(l), reg(10.5), FAINT);
        }
        let base = pal().ok;
        let mut tip = None;
        let mut last_month = 0;
        for (wi, col) in grid.iter().enumerate() {
            let x = x0 + wi as f32 * (CELL + GAP);
            let m = col[0].0.month();
            if m != last_month && col[0].0.day() <= 7 {
                const MOIS: [&str; 12] = ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
                p.text(pos2(x, r.top() + 6.0), egui::Align2::LEFT_CENTER, tr(MOIS[m as usize - 1]), reg(10.5), FAINT);
                last_month = m;
            }
            for (di, (day, min)) in col.iter().enumerate() {
                if *min < 0 { continue; }
                let cell = Rect::from_min_size(pos2(x, y0 + di as f32 * (CELL + GAP)), vec2(CELL, CELL));
                let lv = comps::level(*min, goal);
                let fill = if lv == 0 { Color32::from_rgb(30, 30, 35) } else { base.gamma_multiply([0.0, 0.3, 0.5, 0.75, 1.0][lv as usize]) };
                p.rect_filled(cell, 4.0, fill);
                if *day == today { p.rect_stroke(cell.expand(1.5), 5.0, Stroke::new(1.2, INK), egui::StrokeKind::Outside); }
                if resp.hover_pos().is_some_and(|h| cell.expand(GAP / 2.0).contains(h)) {
                    p.rect_stroke(cell, 4.0, Stroke::new(1.2, INK), egui::StrokeKind::Inside);
                    tip = Some(format!("{} · {}", day.format("%d/%m"), if *min > 0 { dur(min * 60) } else { tr("rien de saisi") }));
                }
            }
        }
        // légende « moins → plus »
        let ly = y0 + 7.0 * (CELL + GAP) - 2.0;
        let lx = x0 + WEEKS as f32 * (CELL + GAP) - 5.0 * 12.0 - 40.0;
        p.text(pos2(lx - 6.0, ly + 5.0), egui::Align2::RIGHT_CENTER, "−", reg(12.0), FAINT);
        for lv in 0..5 {
            let fill = if lv == 0 { Color32::from_rgb(30, 30, 35) } else { base.gamma_multiply([0.0, 0.3, 0.5, 0.75, 1.0][lv]) };
            p.rect_filled(Rect::from_min_size(pos2(lx + lv as f32 * 12.0, ly), vec2(10.0, 10.0)), 3.0, fill);
        }
        p.text(pos2(lx + 5.0 * 12.0 + 4.0, ly + 5.0), egui::Align2::LEFT_CENTER, "+", reg(12.0), FAINT);
        if let Some(t) = tip { resp.on_hover_text(rt(t).font(reg(12.5))); }
        ui.add_space(14.0);
    }

    // ---------- respiration ----------

    pub(crate) fn breathe_view(&mut self, ui: &mut egui::Ui) {
        ui.add_space(18.0);
        let start = *self.x.comps.breathe.get_or_insert_with(Instant::now);
        self.x.comps.offer_breathe = false;
        let t = start.elapsed().as_secs_f32();
        if t >= BREATHE_SECS {
            self.x.comps.breathe = None;
            self.x.comps.day.breaks += 1;
            self.island(Icon::Breath, tr("Respiration faite · une pause de plus"), ui::anim::STAND);
            self.view = View::Collapsed;
            return;
        }
        // respiration carrée : inspire 4 s, retiens 4 s, expire 4 s, retiens 4 s
        let ph = (t % 16.0) / 4.0;
        let (label, k) = match ph as u32 { 0 => ("Inspire", ph.fract()), 1 => ("Retiens", 1.0), 2 => ("Expire", 1.0 - ph.fract()), _ => ("Retiens", 0.0) };
        let ease = |x: f32| 0.5 - 0.5 * (std::f32::consts::PI * x).cos();
        let s = 0.32 + 0.68 * ease(k);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(190.0, 190.0), egui::Sense::hover());
            let c = r.center();
            let p = ui.painter();
            // anneau de la minute entière
            ui::anim::ring(p, c, 72.0, 1.0 - t / BREATHE_SECS, ui::anim::STAND.gamma_multiply(0.6));
            // fleur : six pétales qui s'écartent en inspirant, en tournant un peu
            let rot = 0.5 * ease(k);
            for i in 0..6 {
                let a = std::f32::consts::TAU * i as f32 / 6.0 + rot;
                let col = if i % 2 == 0 { ui::anim::STAND } else { pal().ok };
                p.circle_filled(c + vec2(a.cos(), a.sin()) * 27.0 * s, 27.0 * s, col.gamma_multiply(0.30));
            }
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.add_space(36.0);
                ui.label(rt(label).font(reg(34.0)).color(INK));
                ui.label(rt(format!("{} · {}", tr("Respiration carrée"), mmss((BREATHE_SECS - t) as f64))).font(reg(13.0)).color(SUB));
                ui.add_space(10.0);
                if design::tint_pill(ui, "Arrêter", Some(Icon::Stop), SUB, true).clicked() { self.x.comps.breathe = None; self.view = View::Collapsed; }
            });
        });
        ui.ctx().request_repaint_after(Duration::from_millis(16));
    }
    pub(crate) fn open_breathe(&mut self) { self.x.comps.breathe = Some(Instant::now()); self.view = View::Breathe; }

    // ---------- fuseaux horaires (carte du lanceur) ----------

    pub(crate) fn zones_card(&mut self, ui: &mut egui::Ui, enter: bool) -> bool {
        let now = Local::now();
        let hour0 = now.with_minute(0).and_then(|d| d.with_second(0)).and_then(|d| d.with_nanosecond(0)).unwrap_or(now);
        let base = hour0.timestamp_millis() - 24 * 3_600_000;
        let here = (24 * 60 + now.minute() / 15 * 15) as u32;
        let mut v = self.x.comps.tz_v.unwrap_or(here);
        let at = base + v as i64 * 60_000;
        let moved = v != here;
        let head_sub = if moved { format!("{} {}", tr("le"), Local.timestamp_millis_opt(at).single().map(|d| d.format("%d/%m · %H:%M").to_string()).unwrap_or_default()) } else { tr("maintenant · fais glisser la règle") };
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(34.0, 34.0), egui::Sense::hover());
            ui.painter().circle_filled(r.center(), 17.0, pal().accent.gamma_multiply(0.22));
            icons::paint(ui.painter(), r.shrink(9.0), Icon::Clock, pal().accent);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(rt("Fuseaux horaires").font(bold(15.0)));
                ui.label(rt(head_sub).font(reg(12.0)).color(SUB));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if moved && design::tint_pill(ui, "Maintenant", Some(Icon::Reset), SUB, true).clicked() { self.x.comps.tz_v = None; }
            });
        });
        let sc = design::Scale { step: 15.0, label_every: 4, min: 0.0, max: 48.0 * 60.0 };
        let label = |m: i32| Local.timestamp_millis_opt(base + m as i64 * 60_000).single().map(|d| d.format("%Hh").to_string()).unwrap_or_default();
        if design::ruler_pick(ui, "fuseaux", &mut v, &sc, pal().accent, &label) { self.x.comps.tz_v = Some(v); }
        let at = base + v as i64 * 60_000;
        let mut rows = vec![("Ici".to_string(), Local.timestamp_millis_opt(at).single().map(|d| (d.format("%H:%M").to_string(), d.hour(), 0i64, d.format("%Z").to_string())))];
        let local_day = Local.timestamp_millis_opt(at).single().map(|d| d.date_naive());
        for z in comps::zone_rows(&self.cfg.zones, at) {
            // décalage de jour par rapport à la date choisie ici (pas à aujourd'hui)
            let dd = local_day.map(|ld| z.day_delta - (ld - Local::now().date_naive()).num_days()).unwrap_or(z.day_delta);
            rows.push((z.label, Some((z.hm, z.hour, dd, z.abbr))));
        }
        let mut copy = Vec::new();
        for (label, r) in rows {
            let Some((hm, hour, dd, abbr)) = r else { continue };
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 25.0), egui::Sense::hover());
            let p = ui.painter();
            let part = comps::day_part(hour);
            let dot = [Color32::from_rgb(90, 90, 110), pal().warn, pal().ok][part as usize];
            p.circle_filled(pos2(row.left() + 10.0, row.center().y), 4.5, dot);
            p.text(pos2(row.left() + 24.0, row.center().y), egui::Align2::LEFT_CENTER, tr(&label), reg(14.0), INK);
            let mut right = hm.clone();
            if dd != 0 { right = format!("{right}  {}{dd} j", if dd > 0 { "+" } else { "" }); }
            p.text(pos2(row.right() - 8.0, row.center().y), egui::Align2::RIGHT_CENTER, &right, bold(18.0), if part == 2 { INK } else { SUB });
            p.text(pos2(row.left() + 160.0, row.center().y), egui::Align2::LEFT_CENTER, abbr, reg(11.5), FAINT);
            copy.push(format!("{hm} {}", tr(&label)));
        }
        ui.label(rt("● heures de bureau  ● matin / soir  ● nuit · villes dans config.json (« zones »)").font(reg(11.0)).color(FAINT));
        if enter { let t = copy.join(" · "); if self.clips.copy(Paste::Text(t.clone()), false) { self.island(Icon::Check, format!("{} · {}", tr("Copié"), short(&t, 40)), pal().ok); } return true; }
        false
    }

    // ---------- chrono : tours ----------

    pub(crate) fn add_lap(&mut self) {
        let el = self.focus.elapsed_ms(now_ms());
        self.x.comps.laps.push((el, Instant::now()));
    }

    /// Liste des tours (plus récent en haut), qui glissent en arrivant ; meilleur en vert, pire en rouge.
    pub(crate) fn laps_list(&mut self, ui: &mut egui::Ui) {
        let laps = &self.x.comps.laps;
        if laps.is_empty() { return; }
        let splits: Vec<i64> = laps.iter().enumerate().map(|(i, (t, _))| t - if i == 0 { 0 } else { laps[i - 1].0 }).collect();
        let (best, worst) = if splits.len() >= 3 {
            (splits.iter().enumerate().min_by_key(|x| x.1).map(|x| x.0), splits.iter().enumerate().max_by_key(|x| x.1).map(|x| x.0))
        } else { (None, None) };
        ui.add_space(4.0);
        let mut anim = false;
        for i in (0..laps.len()).rev().take(5) {
            let age = laps[i].1.elapsed().as_secs_f32();
            let k = (age / 0.35).min(1.0);
            let k = 1.0 - (1.0 - k).powi(3);
            if k < 1.0 { anim = true; }
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), egui::Sense::hover());
            let row = row.translate(vec2(0.0, -12.0 * (1.0 - k)));
            let col = if Some(i) == best { pal().ok } else if Some(i) == worst { pal().over } else { INK };
            let p = ui.painter();
            p.line_segment([pos2(row.left(), row.top()), pos2(row.right(), row.top())], Stroke::new(1.0, Color32::from_white_alpha((14.0 * k) as u8)));
            p.text(pos2(row.left() + 4.0, row.center().y), egui::Align2::LEFT_CENTER, format!("{} {}", tr("Tour"), i + 1), reg(13.0), col.gamma_multiply(k));
            p.text(pos2(row.center().x, row.center().y), egui::Align2::CENTER_CENTER, mmss(splits[i] as f64 / 1000.0), egui::FontId::monospace(14.0), col.gamma_multiply(k));
            p.text(pos2(row.right() - 4.0, row.center().y), egui::Align2::RIGHT_CENTER, mmss(laps[i].0 as f64 / 1000.0), egui::FontId::monospace(12.5), SUB.gamma_multiply(k));
        }
        if anim { ui.ctx().request_repaint(); }
    }

    // ---------- pipelines ----------

    pub(crate) fn running_pipe(&self) -> Option<&Pipeline> { self.x.comps.pipes.iter().map(|(p, _)| p).find(|p| p.running()) }

    /// Points des étapes : faite (vert plein), en cours (pulse), échouée (rouge), à venir (cercle).
    pub(crate) fn stage_dots(&self, p: &egui::Painter, left: egui::Pos2, pipe: &Pipeline, t: f32) -> f32 {
        let mut x = left.x;
        for s in &pipe.stages {
            let c = pos2(x + 5.0, left.y);
            match s.status.as_str() {
                "success" | "skipped" => { p.circle_filled(c, 4.5, pal().ok); }
                "failed" => { p.circle_filled(c, 4.5, pal().over); }
                "running" => {
                    let k = 0.55 + 0.45 * (t * 3.0).sin().abs();
                    p.circle_filled(c, 4.5, pal().accent.gamma_multiply(k));
                    p.circle_stroke(c, 7.0, Stroke::new(1.2, pal().accent.gamma_multiply(0.4 * k)));
                }
                _ => { p.circle_stroke(c, 3.8, Stroke::new(1.3, Color32::from_white_alpha(70))); }
            }
            x += 14.0;
        }
        x - left.x
    }

    pub(crate) fn pipe_collapsed(&self, ui: &mut egui::Ui) -> bool {
        let Some(pipe) = self.running_pipe().cloned() else { return false };
        let t = self.m.anim_t();
        ui.horizontal_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::hover());
            icons::paint(ui.painter(), r.shrink(2.0), Icon::Rings, pal().accent);
            ui.label(rt(short(&pipe.name, 20)).font(reg(13.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (d, n) = pipe.done();
                ui.label(rt(format!("{d}/{n}")).font(bold(12.5)).color(pal().accent));
                let w = 14.0 * pipe.stages.len() as f32;
                let (r, _) = ui.allocate_exact_size(vec2(w, 16.0), egui::Sense::hover());
                self.stage_dots(ui.painter(), pos2(r.left(), r.center().y), &pipe, t);
            });
        });
        ui.ctx().request_repaint_after(Duration::from_millis(50));
        true
    }

    /// Carte des pipelines sur l'accueil : nom, étapes, lien.
    pub(crate) fn pipes_card(&mut self, ui: &mut egui::Ui) {
        if self.x.comps.pipes.is_empty() { return; }
        let t = self.m.anim_t();
        let list: Vec<Pipeline> = self.x.comps.pipes.iter().map(|(p, _)| p.clone()).take(3).collect();
        for pipe in list {
            let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), if pipe.url.is_some() { egui::Sense::click() } else { egui::Sense::hover() });
            let p = ui.painter();
            if resp.hovered() && pipe.url.is_some() { p.rect_filled(row, 8.0, Color32::from_white_alpha(10)); }
            let col = if pipe.running() { pal().accent } else if pipe.ok() { pal().ok } else { pal().over };
            icons::paint(p, Rect::from_center_size(pos2(row.left() + 12.0, row.center().y), vec2(14.0, 14.0)), if pipe.running() { Icon::Rings } else if pipe.ok() { Icon::Check } else { Icon::Close }, col);
            p.text(pos2(row.left() + 28.0, row.center().y), egui::Align2::LEFT_CENTER, short(&pipe.name, 26), bold(13.0), INK);
            let w = 14.0 * pipe.stages.len() as f32;
            self.stage_dots(ui.painter(), pos2(row.right() - w - 90.0, row.center().y), &pipe, t);
            ui.painter().text(pos2(row.right() - 8.0, row.center().y), egui::Align2::RIGHT_CENTER, tr(&pipe.status), reg(12.0), col);
            if resp.clicked() && let Some(u) = &pipe.url { ui::files::open(std::path::Path::new(u)); }
        }
        if self.running_pipe().is_some() { ui.ctx().request_repaint_after(Duration::from_millis(50)); }
    }

    // ---------- débit réseau ----------

    pub(crate) fn net_busy(&self) -> Option<(bool, f64)> { if self.cfg.net_spark { self.x.comps.net.busy() } else { None } }

    /// Petite courbe (30 dernières secondes) remplie en dégradé.
    pub(crate) fn sparkline(p: &egui::Painter, r: Rect, vals: &[f64], col: Color32) {
        if vals.len() < 2 { return; }
        let max = vals.iter().cloned().fold(1.0, f64::max);
        let pts: Vec<egui::Pos2> = vals.iter().enumerate().map(|(i, v)| pos2(r.left() + r.width() * i as f32 / (vals.len() - 1) as f32, r.bottom() - r.height() * (*v / max) as f32)).collect();
        for w in pts.windows(2) {
            let q = vec![w[0], w[1], pos2(w[1].x, r.bottom()), pos2(w[0].x, r.bottom())];
            p.add(egui::Shape::convex_polygon(q, col.gamma_multiply(0.18), Stroke::NONE));
        }
        p.add(egui::Shape::line(pts, Stroke::new(1.6, col)));
    }

    pub(crate) fn net_collapsed(&self, ui: &mut egui::Ui) -> bool {
        let Some((down, bps)) = self.net_busy() else { return false };
        let s = self.x.comps.net.samples();
        let vals: Vec<f64> = s.iter().rev().take(30).rev().map(|x| if down { x.0 } else { x.1 }).collect();
        let col = if down { pal().accent } else { pal().ok };
        ui.horizontal_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
            icons::paint(ui.painter(), r.shrink(1.0), Icon::Download, col);
            if !down { ui.label(rt("↑").font(bold(13.0)).color(col)); }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(rt(comps::rate(bps)).font(bold(13.0)).color(col));
                let (r, _) = ui.allocate_exact_size(vec2(90.0, 18.0), egui::Sense::hover());
                Self::sparkline(ui.painter(), r, &vals, col);
            });
        });
        true
    }
}
