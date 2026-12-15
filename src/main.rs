//! Perch (Windows Notch) — une encoche animée en haut de l'écran.
//! Repliée : un anneau qui se remplit jusqu'à la prochaine question, et la musique en cours.
//! Survolée : elle s'étire (ressort) et montre les détails et les commandes.
//! Toutes les N minutes : elle s'ouvre et demande sur quoi tu as travaillé ; la réponse part dans une file locale
//! que le Worklog Planner relève sur 127.0.0.1. Aucun accès à Jira, aucun jeton.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod ui;

use chrono::{Local, TimeZone, Timelike};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, RichText, Stroke, Vec2, pos2, vec2};
use perch::worklog::{config::{data_dir, Config}, plan::{Plans, Task}, queue::Queue, schedule::*, server};
use std::time::{Duration, Instant};
use ui::spring::Spring;
use ui::sys::{self, Battery, Media, MediaCmd, MediaWatch};

/// Fenêtre fixe et transparente ; seule la forme dessinée dedans bouge (pas de redimensionnement de fenêtre qui saccade).
const WIN: Vec2 = vec2(640.0, 280.0);
const BG: Color32 = Color32::from_rgb(10, 10, 12);
const INK: Color32 = Color32::from_rgb(236, 237, 242);
const DIM: Color32 = Color32::from_rgb(140, 144, 158);
const ACCENT: Color32 = Color32::from_rgb(94, 129, 255);
const OK: Color32 = Color32::from_rgb(74, 201, 132);
const WARN: Color32 = Color32::from_rgb(255, 170, 64);

fn now_ms() -> i64 { Local::now().timestamp_millis() }
fn hm(ms: i64) -> String { Local.timestamp_millis_opt(ms).single().map(|d| d.format("%H:%M").to_string()).unwrap_or_default() }
fn today() -> String { Local::now().format("%Y-%m-%d").to_string() }

#[derive(PartialEq, Clone, Copy)]
enum View { Collapsed, Peek, Ask, Tasks }

struct Toast { text: String, color: Color32, until: Instant }

struct App {
    cfg: Config,
    queue: Queue,
    plans: Plans,
    sched: Schedule,
    view: View,
    ask_end: i64,
    text: String,
    last_answer: String,
    history: Vec<String>,
    morning_shown: String,
    status: String,
    w: Spring,
    h: Spring,
    toast: Option<Toast>,
    hover_since: Option<Instant>,
    left_at: Option<Instant>,
    passthrough: Option<bool>,
    placed: Option<Vec2>,
    media: MediaWatch,
    last_media: Option<Media>,
    battery: Option<Battery>,
    battery_alerted: u8,
    last_pending: usize,
    last_frame: Instant,
}

impl App {
    fn new(cc: &eframe::CreationContext, cfg: Config, queue: Queue, plans: Plans, status: String) -> Self {
        let ctx = cc.egui_ctx.clone();
        let mut style = (*ctx.global_style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.override_text_color = Some(INK);
        style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(32, 33, 40);
        style.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(46, 48, 58);
        style.visuals.extreme_bg_color = Color32::from_rgb(24, 25, 31);
        style.visuals.selection.bg_fill = ACCENT;
        ctx.set_global_style(style);
        let media = MediaWatch::start(move || ctx.request_repaint());
        let last_pending = queue.pending().len();
        Self { cfg, queue, plans, sched: Schedule::new(now_ms()), view: View::Collapsed, ask_end: 0, text: String::new(), last_answer: String::new(),
               history: Vec::new(), morning_shown: String::new(), status, w: Spring::new(180.0), h: Spring::new(30.0), toast: None,
               hover_since: None, left_at: None, passthrough: None, placed: None, media, last_media: None, battery: None, battery_alerted: 100,
               last_pending, last_frame: Instant::now() }
    }

    fn sctx(&self) -> Ctx {
        let h = Local::now().hour();
        Ctx { now: now_ms(), idle_ms: sys::idle_ms(), interval_ms: self.cfg.interval_min as i64 * 60_000,
              idle_reset_ms: self.cfg.idle_reset_min as i64 * 60_000, in_hours: h >= self.cfg.day_start_h && h < self.cfg.day_end_h }
    }
    fn toast(&mut self, text: impl Into<String>, color: Color32, secs: f32) {
        self.toast = Some(Toast { text: text.into(), color, until: Instant::now() + Duration::from_secs_f32(secs) });
    }
    fn open_ask(&mut self, end: i64) { self.ask_end = end; self.sched.asking = true; self.text.clear(); self.view = View::Ask; }

    /// Horloge de la question, rappel du matin, événements système (batterie, musique, relève par l'extension).
    fn tick(&mut self) {
        let c = self.sctx();
        match self.sched.tick(&c) {
            Action::Wait => {}
            Action::Reset { from } => self.sched.since = from,
            Action::Ask { .. } => { let end = self.sched.period_end(&c); self.open_ask(end); }
        }
        let d = today();
        if c.in_hours && self.morning_shown != d && matches!(self.view, View::Collapsed | View::Peek) {
            self.morning_shown = d.clone();
            if !self.plans.tasks(&d).is_empty() { self.view = View::Tasks; }
        }
        // l'extension a relevé des réponses
        let pending = self.queue.pending().len();
        if pending < self.last_pending { let n = self.last_pending - pending; self.toast(format!("↥ {n} réponse{} relevée{} par le planner", if n > 1 { "s" } else { "" }, if n > 1 { "s" } else { "" }), ACCENT, 3.0); }
        self.last_pending = pending;
        // batterie : alerte à 20 % et 10 %, branchement / débranchement
        if let Some(b) = sys::battery() {
            if let Some(prev) = self.battery {
                if b.charging != prev.charging { self.toast(if b.charging { format!("⚡ En charge · {} %", b.percent) } else { format!("🔋 Sur batterie · {} %", b.percent) }, if b.charging { OK } else { DIM }, 2.5); }
            }
            if b.charging { self.battery_alerted = 100; }
            else if (b.percent <= 10 && self.battery_alerted > 10) || (b.percent <= 20 && self.battery_alerted > 20) {
                self.battery_alerted = if b.percent <= 10 { 10 } else { 20 };
                self.toast(format!("🔋 Batterie faible · {} %", b.percent), WARN, 5.0);
            }
            self.battery = Some(b);
        }
        // nouveau morceau
        let m = self.media.get();
        if let Some(cur) = &m {
            if cur.playing && self.last_media.as_ref().map(|p| p.title != cur.title).unwrap_or(true) {
                let t = if cur.artist.is_empty() { cur.title.clone() } else { format!("{} — {}", cur.title, cur.artist) };
                self.toast(format!("♪ {t}"), Color32::from_rgb(255, 95, 140), 2.5);
            }
        }
        self.last_media = m;
        if self.toast.as_ref().is_some_and(|t| Instant::now() > t.until) { self.toast = None; }
    }

    fn answer(&mut self, text: Option<String>) {
        let now = now_ms();
        if let Some(t) = text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) {
            match self.queue.push(self.sched.since, self.ask_end, &t) {
                Ok(_) => { let m = format!("✓ {}–{} · {}", hm(self.sched.since), hm(self.ask_end), short(&t, 34)); self.toast(m, OK, 2.5); }
                Err(e) => self.toast(format!("⚠ {e}"), WARN, 5.0),
            }
            self.last_pending = self.queue.pending().len();
            self.history.retain(|h| !h.eq_ignore_ascii_case(&t));
            self.history.insert(0, t.clone());
            self.history.truncate(30);
            self.last_answer = t;
        }
        self.sched.since = if now - self.ask_end < 5 * 60_000 { self.ask_end } else { now };
        self.sched.asking = false;
        self.view = View::Collapsed;
    }

    fn task_label(t: &Task) -> String { if t.key.starts_with('@') { t.summary.clone() } else { format!("{} {}", t.key, t.summary) } }

    fn target(&self, ctx: &egui::Context) -> Vec2 {
        let media = self.media.get().is_some();
        match self.view {
            View::Ask => vec2(560.0, 136.0),
            View::Tasks => vec2(470.0, 50.0 + 20.0 * self.plans.tasks(&today()).len().clamp(1, 8) as f32),
            View::Peek => vec2(440.0, if media { 100.0 } else { 58.0 }),
            View::Collapsed => match &self.toast {
                Some(t) => {
                    let w = ctx.fonts_mut(|f| f.layout_no_wrap(t.text.clone(), egui::FontId::proportional(13.0), INK).size().x);
                    vec2((w + 64.0).clamp(200.0, 600.0), 36.0)
                }
                None => vec2(if media { 230.0 } else { 180.0 }, 30.0),
            },
        }
    }
}

fn short(s: &str, n: usize) -> String { if s.chars().count() <= n { s.to_string() } else { s.chars().take(n - 1).collect::<String>() + "…" } }

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] { [0.0, 0.0, 0.0, 0.0] }

    fn ui(&mut self, root: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        let dt = self.last_frame.elapsed().as_secs_f32();
        self.last_frame = Instant::now();
        self.tick();

        // fenêtre en haut au centre de l'écran (une fois, et si l'écran change)
        if let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
            if self.placed != Some(m) { self.placed = Some(m); ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos2((m.x - WIN.x) / 2.0, 0.0))); }
        }

        // forme animée
        let t = self.target(&ctx);
        self.w.target = t.x; self.h.target = t.y;
        let moving = self.w.step(dt) | self.h.step(dt);
        let (w, h) = (self.w.value.max(60.0), self.h.value.max(20.0));
        let shape = Rect::from_min_size(pos2((WIN.x - w) / 2.0, 0.0), vec2(w, h));

        // survol : le curseur global (Windows) décide aussi si les clics traversent la fenêtre
        let ppp = ctx.pixels_per_point();
        let global = sys::cursor().zip(ctx.input(|i| i.viewport().outer_rect));
        let inside = match global {
            Some(((x, y), outer)) => shape.expand(4.0).contains(pos2(x / ppp - outer.min.x, y / ppp - outer.min.y)),
            None => ctx.input(|i| i.pointer.hover_pos()).is_some_and(|p| shape.expand(4.0).contains(p)),
        };
        // clics transmis aux fenêtres dessous hors de la forme ; seulement si l'on voit le curseur global (Windows),
        // sinon la fenêtre ne recevrait plus jamais le survol
        let pass = global.is_some() && !inside && !matches!(self.view, View::Ask);
        if self.passthrough != Some(pass) { self.passthrough = Some(pass); ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(pass)); }
        if inside {
            self.left_at = None;
            let since = *self.hover_since.get_or_insert_with(Instant::now);
            if self.view == View::Collapsed && since.elapsed() > Duration::from_millis(120) { self.view = View::Peek; }
        } else {
            self.hover_since = None;
            if self.view == View::Peek {
                let l = *self.left_at.get_or_insert_with(Instant::now);
                if l.elapsed() > Duration::from_millis(350) { self.view = View::Collapsed; self.left_at = None; }
            }
        }

        let painter = root.painter().clone();
        let r = (h * 0.5).min(22.0) as u8;
        painter.rect_filled(shape, CornerRadius { nw: 0, ne: 0, sw: r, se: r }, BG);
        // ombre légère sous l'encoche ouverte
        if h > 40.0 { painter.rect_stroke(shape, CornerRadius { nw: 0, ne: 0, sw: r, se: r }, Stroke::new(1.0, Color32::from_white_alpha(14)), egui::StrokeKind::Outside); }

        // le contenu apparaît quand la forme a presque atteint sa taille (fondu)
        let settle = 1.0 - ((t.x - w).abs() / 60.0 + (t.y - h).abs() / 30.0).min(1.0);
        let inner = shape.shrink2(vec2(16.0, 6.0));
        let mut child = root.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_opacity(settle);
        child.set_clip_rect(shape);
        if settle > 0.05 {
            match self.view {
                View::Collapsed => self.collapsed(&mut child),
                View::Peek => self.peek(&mut child),
                View::Ask => self.ask(&mut child),
                View::Tasks => self.tasks(&mut child),
            }
        }

        let playing = self.media.get().is_some_and(|m| m.playing);
        if moving || settle < 1.0 { ctx.request_repaint(); }
        else if playing && self.view != View::Ask { ctx.request_repaint_after(Duration::from_millis(80)); }
        else { ctx.request_repaint_after(Duration::from_millis(500)); }
    }
}

/// Anneau de progression jusqu'à la prochaine question.
fn ring(ui: &mut egui::Ui, frac: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
    let c = rect.center();
    let p = ui.painter();
    p.circle_stroke(c, 6.5, Stroke::new(2.0, Color32::from_white_alpha(30)));
    let n = 40;
    let pts: Vec<Pos2> = (0..=((n as f32 * frac.clamp(0.0, 1.0)) as usize)).map(|i| {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / n as f32;
        c + vec2(a.cos(), a.sin()) * 6.5
    }).collect();
    if pts.len() > 1 { p.add(egui::Shape::line(pts, Stroke::new(2.0, color))); }
}

/// Égaliseur animé quand la musique joue.
fn bars(ui: &mut egui::Ui, playing: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(16.0, 14.0), egui::Sense::hover());
    let t = ui.input(|i| i.time) as f32;
    for k in 0..3 {
        let hgt = if playing { 4.0 + 9.0 * (0.5 + 0.5 * (t * (5.0 + k as f32 * 1.7) + k as f32).sin()) } else { 3.0 };
        let x = rect.left() + 2.0 + k as f32 * 5.0;
        ui.painter().rect_filled(Rect::from_min_max(pos2(x, rect.bottom() - hgt), pos2(x + 3.0, rect.bottom())), 1.5, Color32::from_rgb(255, 95, 140));
    }
}

impl App {
    fn frac(&self) -> f32 { ((now_ms() - self.sched.since) as f32 / (self.cfg.interval_min as f32 * 60_000.0)).clamp(0.0, 1.0) }
    fn paused(&self) -> bool { now_ms() < self.sched.paused_until }

    fn collapsed(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            if let Some(t) = &self.toast {
                ui.label(RichText::new(&t.text).size(13.0).color(t.color));
                return;
            }
            ring(ui, self.frac(), if self.paused() { DIM } else { ACCENT });
            ui.label(RichText::new(if self.paused() { "pause".into() } else { hm(self.sched.since + self.cfg.interval_min as i64 * 60_000) }).size(12.0).color(DIM));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(m) = self.media.get() { bars(ui, m.playing); }
                if let Some(b) = self.battery.filter(|b| !b.charging && b.percent <= 20) { ui.label(RichText::new(format!("{} %", b.percent)).size(12.0).color(WARN)); }
            });
        });
    }

    fn peek(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ring(ui, self.frac(), if self.paused() { DIM } else { ACCENT });
            let label = if self.paused() { format!("En pause jusqu'à {}", hm(self.sched.paused_until)) }
                        else { format!("Depuis {} · question à {}", hm(self.sched.since), hm(self.sched.since + self.cfg.interval_min as i64 * 60_000)) };
            ui.label(RichText::new(label).size(13.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("✎").on_hover_text("Répondre maintenant").clicked() { self.open_ask(now_ms()); }
                let n = self.plans.tasks(&today()).iter().filter(|t| !t.done).count();
                if n > 0 && ui.button(format!("☰ {n}")).on_hover_text("Tâches prévues aujourd'hui").clicked() { self.view = View::Tasks; }
                if self.paused() { if ui.button("▶").on_hover_text("Reprendre").clicked() { self.sched.paused_until = 0; self.sched.since = now_ms(); } }
                else if ui.button("⏸").on_hover_text("Pause 1 h").clicked() { self.sched.paused_until = now_ms() + 3_600_000; }
                if let Some(b) = self.battery { ui.label(RichText::new(format!("{}{} %", if b.charging { "⚡" } else { "" }, b.percent)).size(12.0).color(DIM)); }
            });
        });
        if let Some(m) = self.media.get() {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                bars(ui, m.playing);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(RichText::new(short(&m.title, 40)).size(13.0).strong());
                    ui.label(RichText::new(short(&[m.artist.as_str(), m.app.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" · "), 50)).size(11.0).color(DIM));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("⏭").clicked() { self.media.send(MediaCmd::Next); }
                    if ui.button(if m.playing { "⏸" } else { "▶" }).clicked() { self.media.send(MediaCmd::Toggle); }
                    if ui.button("⏮").clicked() { self.media.send(MediaCmd::Prev); }
                });
            });
        }
    }

    fn ask(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        let mins = ((self.ask_end - self.sched.since) / 60_000).max(0);
        ui.horizontal(|ui| {
            ring(ui, 1.0, ACCENT);
            ui.label(RichText::new(format!("{}–{} · {mins} min", hm(self.sched.since), hm(self.ask_end))).size(12.0).color(DIM));
            ui.label(RichText::new("Sur quoi as-tu travaillé ?").strong().size(14.0));
        });
        ui.add_space(4.0);
        let r = ui.add(egui::TextEdit::singleline(&mut self.text).hint_text("ABC-123 revue de la MR, ou texte libre").desired_width(f32::INFINITY).margin(vec2(8.0, 6.0)));
        if !r.has_focus() { r.request_focus(); ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus); }
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));

        let mut pick: Option<String> = None;
        let planned: Vec<String> = self.plans.tasks(&today()).iter().filter(|t| !t.done).map(App::task_label).collect();
        let recent: Vec<String> = self.queue.recent_texts(&self.history, 6).into_iter().filter(|t| !planned.contains(t)).collect();
        ui.add_space(4.0);
        egui::ScrollArea::vertical().max_height(52.0).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for t in &planned { if ui.button(RichText::new(format!("☰ {}", short(t, 40))).size(12.0)).on_hover_text("Prévu aujourd'hui").clicked() { pick = Some(t.clone()); } }
                for t in &recent { if ui.button(RichText::new(short(t, 40)).size(12.0).color(DIM)).clicked() { pick = Some(t.clone()); } }
            });
        });
        if let Some(t) = pick { self.text = t; }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let save = ui.add_enabled(!self.text.trim().is_empty(), egui::Button::new(RichText::new("Enregistrer ⏎").color(Color32::WHITE)).fill(ACCENT)).clicked();
            let same = !self.last_answer.is_empty() && ui.button("Même chose").on_hover_text(&self.last_answer).clicked();
            let skip = ui.button("Ignorer").on_hover_text("Rien à saisir pour cette période (Échap)").clicked();
            if (save || enter) && !self.text.trim().is_empty() { let t = self.text.clone(); self.answer(Some(t)); }
            else if same { let t = self.last_answer.clone(); self.answer(Some(t)); }
            else if skip || esc { self.answer(None); }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(RichText::new(&self.status).size(11.0).color(DIM)); });
        });
    }

    fn tasks(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Prévu aujourd'hui").strong().size(14.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("OK").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Enter)) { self.view = View::Collapsed; }
            });
        });
        for t in self.plans.tasks(&today()).into_iter().take(8) {
            let dur = t.sec.map(|s| format!("  {}h{:02}", s / 3600, (s % 3600) / 60)).unwrap_or_default();
            let txt = format!("{}  {}{dur}", if t.done { "✓" } else { "○" }, short(&App::task_label(&t), 52));
            ui.label(if t.done { RichText::new(txt).color(DIM).strikethrough() } else { RichText::new(txt) });
        }
    }
}

fn main() -> eframe::Result {
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let cfg = Config::load_or_create(&dir.join("config.json"));
    let queue = Queue::open(dir.join("queue.jsonl"));
    let plans = Plans::open(dir.join("plan.json"));
    let status = match server::start(cfg.port, queue.clone(), plans.clone(), server::Opts { extension_id: cfg.extension_id.clone(), name: "Perch".into() }) {
        Ok(s) => format!("relève sur {}", s.addr),
        Err(e) => format!("⚠ port {} indisponible : {e}", cfg.port),
    };
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Perch").with_decorations(false).with_transparent(true).with_has_shadow(false)
            .with_always_on_top().with_taskbar(false).with_resizable(false).with_inner_size(WIN).with_position(pos2(400.0, 0.0)),
        ..Default::default()
    };
    eframe::run_native("Perch", opts, Box::new(move |cc| Ok(Box::new(App::new(cc, cfg, queue, plans, status)))))
}
