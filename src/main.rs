//! Perch (Windows Notch) — une encoche animée en haut de l'écran.
//! Repliée : une fine barre noire qui prolonge le haut de l'écran (tâche en cours, musique, minutes avant la question).
//! Survolée : elle s'étire avec un ressort et montre le détail : prochaine question, lecture en cours, commandes.
//! Toutes les N minutes : elle s'ouvre et demande sur quoi tu as travaillé ; la réponse part dans une file locale
//! que le Worklog Planner relève sur 127.0.0.1. Aucun accès à Jira, aucun jeton.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod region;
mod ui;

use chrono::{Local, TimeZone, Timelike};
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Rect, RichText, Stroke, Vec2, pos2, vec2};
use perch::worklog::{config::{data_dir, Config}, focus::Focus, notes::{Clip, ClipData, ClipFilter, Notes}, plan::{Meeting, Plans, Task}, queue::Queue, schedule::*, server};
use std::sync::Arc;
use std::time::{Duration, Instant};
use ui::icons::{self, Icon};
use ui::spring::Spring;
use ui::sys::{self, Battery, ClipWatch, Paste, Media, MediaCmd, MediaWatch};

/// Fenêtre fixe et transparente ; seule la forme dessinée dedans bouge (aucun redimensionnement qui saccade).
const WIN: Vec2 = vec2(680.0, 470.0);
/// Rayon des « oreilles » qui raccordent l'encoche au bord de l'écran.
const EAR: f32 = 12.0;
const BG: Color32 = Color32::from_rgb(4, 4, 6);
const INK: Color32 = Color32::from_rgb(245, 245, 247);
const SUB: Color32 = Color32::from_rgb(142, 142, 150);
const FAINT: Color32 = Color32::from_rgb(88, 88, 96);
const FIELD: Color32 = Color32::from_rgb(28, 28, 31);
const TRACK: Color32 = Color32::from_rgb(48, 48, 53);
const ACCENT: Color32 = Color32::from_rgb(126, 164, 196);
const OK: Color32 = Color32::from_rgb(88, 214, 141);
const WARN: Color32 = Color32::from_rgb(255, 176, 72);
const PINK: Color32 = Color32::from_rgb(255, 99, 146);

pub(crate) fn now_ms() -> i64 { Local::now().timestamp_millis() }
fn hm(ms: i64) -> String { Local.timestamp_millis_opt(ms).single().map(|d| d.format("%H:%M").to_string()).unwrap_or_default() }
fn today() -> String { Local::now().format("%Y-%m-%d").to_string() }
fn ago(ms: i64) -> String {
    let m = ms.max(0) / 60_000;
    if m < 1 { "à l'instant".into() } else if m < 60 { format!("il y a {m} min") } else if m < 24 * 60 { format!("il y a {} h", m / 60) } else { format!("il y a {} j", m / 1440) }
}
fn mmss(s: f64) -> String { let s = s.max(0.0) as i64; format!("{}:{:02}", s / 60, s % 60) }
fn short(s: &str, n: usize) -> String { if s.chars().count() <= n { s.to_string() } else { s.chars().take(n - 1).collect::<String>() + "…" } }
fn bold(size: f32) -> FontId { FontId::new(size, FontFamily::Name("bold".into())) }
fn reg(size: f32) -> FontId { FontId::proportional(size) }

/// Segoe UI sous Windows (Inter ailleurs) : la police d'egui par défaut fait « appli de démo ».
fn fonts(ctx: &egui::Context) {
    let pairs = [
        ("C:\\Windows\\Fonts\\segoeui.ttf", "C:\\Windows\\Fonts\\seguisb.ttf"),
        ("/usr/share/fonts/opentype/inter/Inter-Regular.otf", "/usr/share/fonts/opentype/inter/Inter-SemiBold.otf"),
    ];
    let mut f = egui::FontDefinitions::default();
    let mut bold_fam = f.families[&FontFamily::Proportional].clone();
    if let Some((r, b)) = pairs.iter().find_map(|(r, b)| Some((std::fs::read(r).ok()?, std::fs::read(b).ok()?))) {
        f.font_data.insert("ui".into(), Arc::new(egui::FontData::from_owned(r)));
        f.font_data.insert("ui-bold".into(), Arc::new(egui::FontData::from_owned(b)));
        f.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "ui".into());
        bold_fam.insert(0, "ui-bold".into());
    }
    f.families.insert(FontFamily::Name("bold".into()), bold_fam);
    ctx.set_fonts(f);
}

#[derive(PartialEq, Clone, Copy)]
enum View { Collapsed, Peek, Ask, Tasks, Meeting, Notes, Clips, Agenda }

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
    /// Vue précédente et moment du changement : les clics sont ignorés juste après une ouverture.
    shown: (View, Instant),
    /// Dernier moment où un média jouait vraiment.
    played_at: Option<Instant>,
    /// Le champ de la question doit prendre le focus (une seule fois par question).
    want_focus: bool,
    was_inside: bool,
    region: Vec<(i32, i32)>,
    hwnd: Option<isize>,
    placed: Option<Vec2>,
    media: MediaWatch,
    notes: Notes,
    note_text: String,
    clips: ClipWatch,
    clip_q: String,
    clip_filter: ClipFilter,
    clip_sel: usize,
    thumbs: std::collections::HashMap<u64, Option<egui::TextureHandle>>,
    last_media: Option<Media>,
    art: Option<(usize, egui::TextureHandle)>,
    battery: Option<Battery>,
    battery_alerted: u8,
    last_pending: usize,
    last_frame: Instant,
    focus: Focus,
    /// Réunions déjà annoncées : (début, 5 = « dans 5 min », 0 = « c'est l'heure »).
    meeting_alerts: Vec<(i64, u8)>,
    meeting_card: Option<(Meeting, Instant)>,
}

impl App {
    fn new(cc: &eframe::CreationContext, cfg: Config, queue: Queue, plans: Plans, status: String) -> Self {
        let ctx = cc.egui_ctx.clone();
        fonts(&ctx);
        let mut style = (*ctx.global_style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.override_text_color = Some(INK);
        style.visuals.extreme_bg_color = FIELD;
        style.visuals.selection.bg_fill = Color32::from_rgb(70, 90, 120);
        style.visuals.selection.stroke = Stroke::new(1.0, ACCENT);
        style.visuals.text_cursor.stroke = Stroke::new(2.0, INK);
        for w in [&mut style.visuals.widgets.inactive, &mut style.visuals.widgets.hovered, &mut style.visuals.widgets.active, &mut style.visuals.widgets.open, &mut style.visuals.widgets.noninteractive] {
            w.corner_radius = CornerRadius::same(12);
            w.bg_stroke = Stroke::NONE;
        }
        style.visuals.widgets.inactive.weak_bg_fill = FIELD;
        style.visuals.widgets.inactive.bg_fill = FIELD;
        style.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(44, 44, 49);
        style.visuals.widgets.active.weak_bg_fill = Color32::from_rgb(58, 58, 64);
        style.spacing.button_padding = vec2(12.0, 6.0);
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.text_styles.insert(egui::TextStyle::Body, reg(14.0));
        style.text_styles.insert(egui::TextStyle::Button, reg(13.5));
        ctx.set_global_style(style);
        let repaint = ctx.clone();
        let media = MediaWatch::start(move || repaint.request_repaint());
        let repaint = ctx.clone();
        let clips = ClipWatch::start(cfg.clipboard, data_dir().join("clips"), move || repaint.request_repaint());
        let notes = Notes::open(data_dir().join("notes.json"));
        let last_pending = queue.pending().len();
        Self { cfg, queue, plans, sched: Schedule::new(now_ms()), view: View::Collapsed, ask_end: 0, text: String::new(), last_answer: String::new(),
               history: Vec::new(), morning_shown: String::new(), status, w: Spring::new(200.0), h: Spring::new(34.0), toast: None,
               hover_since: None, left_at: None, passthrough: None, shown: (View::Collapsed, Instant::now()), played_at: None, want_focus: false, was_inside: false, region: Vec::new(), hwnd: None, placed: None, media, last_media: None, art: None, battery: None,
               battery_alerted: 100, last_pending, last_frame: Instant::now(), focus: Focus::default(), meeting_alerts: Vec::new(), meeting_card: None, notes, note_text: String::new(), clips, clip_q: String::new(), clip_filter: ClipFilter::All, clip_sel: 0, thumbs: Default::default() }
    }

    fn sctx(&self) -> Ctx {
        let h = Local::now().hour();
        Ctx { now: now_ms(), idle_ms: sys::idle_ms(), interval_ms: self.cfg.interval_min as i64 * 60_000,
              idle_reset_ms: self.cfg.idle_reset_min as i64 * 60_000, in_hours: h >= self.cfg.day_start_h && h < self.cfg.day_end_h }
    }
    fn toast(&mut self, text: impl Into<String>, color: Color32, secs: f32) {
        self.toast = Some(Toast { text: text.into(), color, until: Instant::now() + Duration::from_secs_f32(secs) });
    }
    fn open_ask(&mut self, end: i64) {
        self.ask_end = end; self.sched.asking = true; self.view = View::Ask; self.want_focus = true;
        // la tâche en cours est proposée d'office : Entrée suffit si rien n'a changé
        self.text = self.focus.current.clone().unwrap_or_default();
    }
    fn start_run(&mut self, goal: Option<u32>) {
        if self.focus.start(now_ms(), goal) {
            let t = self.focus.current.clone().unwrap_or_default();
            self.toast(format!("Minuteur lancé · {}", short(&t, 30)), PINK, 2.0);
        }
    }
    fn stop_run(&mut self) {
        let now = now_ms();
        match self.focus.stop(now) {
            Some((a, b, t)) => match self.queue.push(a, b, &t) {
                Ok(_) => { self.toast(format!("{} min · {}", (b - a) / 60_000, short(&t, 34)), OK, 3.0); self.last_pending = self.queue.pending().len(); }
                Err(e) => self.toast(format!("Erreur : {e}"), WARN, 5.0),
            },
            None => self.toast("Moins d'une minute : rien d'enregistré", SUB, 2.0),
        }
        self.sched.since = now;
    }
    /// Le média à montrer : seulement s'il joue, ou s'il a été mis en pause il y a moins de 2 min.
    /// Un onglet ou une appli qui a juste « une session média » ouverte n'affiche rien.
    fn music(&self) -> Option<Media> {
        if !self.cfg.music { return None; }
        let recent = self.played_at.is_some_and(|t| t.elapsed() < Duration::from_secs(120));
        self.media.get().filter(|m| m.playing || recent)
    }
    fn next_at(&self) -> i64 { self.sched.since + self.cfg.interval_min as i64 * 60_000 }
    fn frac(&self) -> f32 { ((now_ms() - self.sched.since) as f32 / (self.cfg.interval_min as f32 * 60_000.0)).clamp(0.0, 1.0) }
    fn paused(&self) -> bool { now_ms() < self.sched.paused_until }
    fn planned(&self) -> Vec<Task> { self.plans.tasks(&today()) }

    /// Horloge de la question, rappel du matin, événements système (batterie, musique, relève par l'extension).
    fn tick(&mut self) {
        let now = now_ms();
        // minuteur en marche : son temps sera enregistré à l'arrêt, la question périodique attend
        if self.focus.run.is_some() { self.sched.since = now; }
        if self.focus.goal_reached(now) {
            let g = self.focus.run.as_ref().and_then(|r| r.goal_min).unwrap_or(0);
            self.toast(format!("{g} min de concentration : pense à faire une pause"), PINK, 8.0);
        }
        if let Some(m) = self.plans.next_meeting(now) {
            let until = m.start - now;
            if until > 0 && until <= 5 * 60_000 && !self.meeting_alerts.contains(&(m.start, 5)) {
                self.meeting_alerts.push((m.start, 5));
                self.toast(format!("Dans {} min · {}", (until + 59_999) / 60_000, short(&m.title, 40)), ACCENT, 6.0);
            }
            if until <= 30_000 && now < m.start + 3 * 60_000 && !self.meeting_alerts.contains(&(m.start, 0)) && matches!(self.view, View::Collapsed | View::Peek) {
                self.meeting_alerts.push((m.start, 0));
                self.meeting_card = Some((m, Instant::now()));
                self.view = View::Meeting;
            }
        }
        if self.view == View::Meeting && self.meeting_card.as_ref().is_none_or(|(_, t)| t.elapsed() > Duration::from_secs(180)) { self.view = View::Collapsed; self.meeting_card = None; }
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
        let pending = self.queue.pending().len();
        if pending < self.last_pending { let n = self.last_pending - pending; self.toast(format!("{n} réponse{} relevée{} par le planner", if n > 1 { "s" } else { "" }, if n > 1 { "s" } else { "" }), ACCENT, 3.0); }
        self.last_pending = pending;
        if let Some(b) = sys::battery() {
            if let Some(prev) = self.battery {
                if b.charging != prev.charging { self.toast(if b.charging { format!("En charge · {} %", b.percent) } else { format!("Sur batterie · {} %", b.percent) }, if b.charging { OK } else { SUB }, 2.5); }
            }
            if b.charging { self.battery_alerted = 100; }
            else if (b.percent <= 10 && self.battery_alerted > 10) || (b.percent <= 20 && self.battery_alerted > 20) {
                self.battery_alerted = if b.percent <= 10 { 10 } else { 20 };
                self.toast(format!("Batterie faible · {} %", b.percent), WARN, 5.0);
            }
            self.battery = Some(b);
        }
        let m = self.media.get();
        if m.as_ref().is_some_and(|m| m.playing) { self.played_at = Some(Instant::now()); }
        self.last_media = m;
        if self.toast.as_ref().is_some_and(|t| Instant::now() > t.until) { self.toast = None; }
    }

    fn answer(&mut self, text: Option<String>) {
        let now = now_ms();
        if let Some(t) = text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) {
            match self.queue.push(self.sched.since, self.ask_end, &t) {
                Ok(_) => { let m = format!("{}–{}  {}", hm(self.sched.since), hm(self.ask_end), short(&t, 36)); self.toast(m, OK, 2.5); }
                Err(e) => self.toast(format!("Erreur : {e}"), WARN, 5.0),
            }
            self.last_pending = self.queue.pending().len();
            self.history.retain(|h| !h.eq_ignore_ascii_case(&t));
            self.history.insert(0, t.clone());
            self.history.truncate(30);
            if !t.starts_with("Réunion : ") { self.focus.set_current(&t); }
            self.last_answer = t;
        }
        self.sched.since = if now - self.ask_end < 5 * 60_000 { self.ask_end } else { now };
        self.sched.asking = false;
        self.view = View::Collapsed;
    }

    /// Réunion qui commence dans moins de 15 min (ou en cours).
    fn soon(&self) -> Option<Meeting> { let n = now_ms(); self.plans.next_meeting(n).filter(|m| m.start - n <= 15 * 60_000) }

    fn task_label(t: &Task) -> String { if t.key.starts_with('@') { t.summary.clone() } else { format!("{} {}", t.key, t.summary) } }

    fn target(&self, ctx: &egui::Context) -> Vec2 {
        let media = self.music().is_some();
        match self.view {
            View::Ask => vec2(580.0, 178.0),
            View::Tasks => vec2(480.0, 84.0 + 30.0 * self.planned().len().clamp(1, 7) as f32),
            View::Peek => {
                let meeting = self.plans.next_meeting(now_ms()).is_some_and(|m| m.start - now_ms() < 12 * 3_600_000);
                vec2(500.0, 24.0 + 50.0 + if meeting { 50.0 } else { 0.0 } + if media { 160.0 } else { 0.0 } + 56.0 + 44.0)
            }
            View::Meeting => vec2(470.0, 104.0),
            View::Notes => vec2(500.0, 116.0 + 30.0 * self.notes.list().len().min(5) as f32),
            View::Clips => {
                let st = self.clips.store.lock().unwrap();
                let v = st.view(&self.clip_q, self.clip_filter);
                let rows: f32 = v.iter().take(10).map(|c| if c.is_image() { 72.0 } else { 36.0 }).sum();
                vec2(620.0, (150.0 + rows).clamp(200.0, 440.0))
            }
            View::Agenda => vec2(500.0, 74.0 + 34.0 * self.agenda().len().clamp(1, 8) as f32),
            View::Collapsed => match &self.toast {
                Some(t) => {
                    let w = ctx.fonts_mut(|f| f.layout_no_wrap(t.text.clone(), reg(13.5), INK).size().x);
                    vec2((w + 70.0).clamp(220.0, 620.0), 38.0)
                }
                None if self.focus.run.is_some() || self.soon().is_some() => vec2(320.0, 34.0),
                None => vec2(if media { 250.0 } else { 220.0 }, 34.0),
            },
        }
    }

    fn art_texture(&mut self, ctx: &egui::Context, m: &Media) -> Option<egui::TextureHandle> {
        let bytes = m.art.as_ref()?;
        let key = Arc::as_ptr(bytes) as usize;
        if self.art.as_ref().map(|(k, _)| *k) != Some(key) {
            let img = image::load_from_memory(bytes).ok()?.to_rgba8();
            let (w, h) = img.dimensions();
            let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
            self.art = Some((key, ctx.load_texture("art", ci, egui::TextureOptions::LINEAR)));
        }
        self.art.as_ref().map(|(_, t)| t.clone())
    }
}

/// Forme de l'encoche : bloc noir collé au haut de l'écran, grands arrondis en bas, et deux « oreilles » concaves
/// qui le raccordent au bord, comme s'il sortait de l'écran.
fn notch_radius(r: Rect) -> f32 { (r.height() * 0.42).min(30.0).floor() }

fn paint_notch(p: &egui::Painter, r: Rect) {
    let rad = notch_radius(r) as u8;
    p.rect_filled(r, CornerRadius { nw: 0, ne: 0, sw: rad, se: rad }, BG);
    let e = EAR.min(r.height() * 0.5);
    for (x, d) in [(r.left(), -1.0f32), (r.right(), 1.0)] {
        let corner = pos2(x, r.top());
        let centre = pos2(x + d * e, r.top() + e);
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(corner, BG);
        let n = 12;
        for i in 0..=n {
            let a = std::f32::consts::FRAC_PI_2 * i as f32 / n as f32;
            let pt = centre + vec2(-d * e * a.cos(), -e * a.sin());
            mesh.colored_vertex(pt, BG);
        }
        for i in 1..=n as u32 { mesh.add_triangle(0, i, i + 1); }
        p.add(egui::Shape::mesh(mesh));
    }
}

/// Fine barre de progression arrondie.
fn progress(ui: &mut egui::Ui, frac: f32, color: Color32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), egui::Sense::hover());
    let bar = Rect::from_center_size(rect.center(), vec2(width, 4.0));
    ui.painter().rect_filled(bar, 2, TRACK);
    let mut fill = bar;
    fill.set_width(bar.width() * frac.clamp(0.0, 1.0));
    if fill.width() > 0.5 { ui.painter().rect_filled(fill, 2, color); }
}

/// Anneau de progression jusqu'à la prochaine question.
fn ring(ui: &mut egui::Ui, d: f32, frac: f32, color: Color32) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(d, d), egui::Sense::hover());
    let c = rect.center();
    let r = d * 0.42;
    let w = (d * 0.12).max(2.0);
    let p = ui.painter();
    p.circle_stroke(c, r, Stroke::new(w, TRACK));
    let n = 48;
    let pts: Vec<_> = (0..=((n as f32 * frac.clamp(0.0, 1.0)) as usize)).map(|i| {
        let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / n as f32;
        c + vec2(a.cos(), a.sin()) * r
    }).collect();
    if pts.len() > 1 { p.add(egui::Shape::line(pts, Stroke::new(w, color))); }
    rect
}

/// Égaliseur animé quand la musique joue.
fn bars(ui: &mut egui::Ui, playing: bool, h: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(h * 1.2, h), egui::Sense::hover());
    let t = ui.input(|i| i.time) as f32;
    let n = 4;
    let bw = rect.width() / (n as f32 * 1.7);
    for k in 0..n {
        let amp = if playing { 0.3 + 0.7 * (0.5 + 0.5 * (t * (4.3 + k as f32 * 1.9) + k as f32 * 1.3).sin()) } else { 0.22 };
        let hh = rect.height() * amp;
        let x = rect.left() + k as f32 * bw * 1.7;
        ui.painter().rect_filled(Rect::from_min_max(pos2(x, rect.center().y - hh / 2.0), pos2(x + bw, rect.center().y + hh / 2.0)), bw / 2.0, color);
    }
}

/// Petit bouton d'outil : icône + libellé, fond gris discret.
fn tool_chip(ui: &mut egui::Ui, icon: Icon, text: &str) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), reg(13.0), INK);
    let size = vec2(galley.size().x + 44.0, 30.0);
    let (r, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let t = ui.ctx().animate_bool(resp.id, resp.hovered());
    ui.painter().rect_filled(r, 15, Color32::from_rgb((28.0 + 16.0 * t) as u8, (28.0 + 16.0 * t) as u8, (31.0 + 18.0 * t) as u8));
    icons::paint(ui.painter(), Rect::from_center_size(pos2(r.left() + 19.0, r.center().y), vec2(16.0, 16.0)), icon, INK);
    ui.painter().galley(pos2(r.left() + 34.0, r.center().y - galley.size().y / 2.0), galley, INK);
    resp
}

fn pill(ui: &mut egui::Ui, text: &str, primary: bool, enabled: bool) -> egui::Response {
    let (fg, bg) = if primary { (Color32::BLACK, INK) } else { (INK, FIELD) };
    let b = egui::Button::new(RichText::new(text).font(if primary { bold(13.5) } else { reg(13.5) }).color(fg)).fill(bg).corner_radius(16).min_size(vec2(0.0, 30.0));
    ui.add_enabled(enabled, b)
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        // Windows : fenêtre opaque découpée (pas de transparence, qui peut s'afficher en blanc selon la carte graphique)
        if cfg!(windows) { BG.to_normalized_gamma_f32() } else { [0.0, 0.0, 0.0, 0.0] }
    }

    fn ui(&mut self, root: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        if cfg!(windows) && self.hwnd.is_none() { self.hwnd = region::hwnd(frame); }
        let dt = self.last_frame.elapsed().as_secs_f32();
        self.last_frame = Instant::now();
        self.tick();
        if self.clips.summoned.swap(false, std::sync::atomic::Ordering::SeqCst) {
            self.view = View::Clips; self.want_focus = true; self.clip_q.clear(); self.clip_sel = 0;
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }

        if let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
            if self.placed != Some(m) { self.placed = Some(m); ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos2((m.x - WIN.x) / 2.0, 0.0))); }
        }

        let t = self.target(&ctx);
        self.w.target = t.x; self.h.target = t.y;
        let moving = self.w.step(dt) | self.h.step(dt);
        let (w, h) = (self.w.value.max(80.0), self.h.value.max(24.0));
        let shape = Rect::from_min_size(pos2((WIN.x - w) / 2.0, 0.0), vec2(w, h));

        let ppp = ctx.pixels_per_point();
        let global = sys::cursor().zip(ctx.input(|i| i.viewport().outer_rect));
        let hit = shape.expand2(vec2(EAR, 4.0));
        let inside = match global {
            Some(((x, y), outer)) => hit.contains(pos2(x / ppp - outer.min.x, y / ppp - outer.min.y)),
            None => ctx.input(|i| i.pointer.hover_pos()).is_some_and(|p| hit.contains(p)),
        };
        // Windows : la fenêtre est découpée à la forme de l'encoche (région), donc hors de la forme
        // il n'y a rien : ni fond blanc, ni clic intercepté. Ailleurs : transparence + clics traversants.
        if cfg!(windows) {
            if let Some(h) = &self.hwnd { self.region = region::apply(*h, shape, EAR, notch_radius(shape), ppp, std::mem::take(&mut self.region)); }
        } else {
            let pass = global.is_some() && !inside && !matches!(self.view, View::Ask);
            if self.passthrough != Some(pass) { self.passthrough = Some(pass); ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(pass)); }
        }
        // la question ne prend le clavier que quand on vient sur l'encoche
        if inside && !self.was_inside && self.view == View::Ask { ctx.send_viewport_cmd(egui::ViewportCommand::Focus); }
        self.was_inside = inside;
        // clic droit sur l'encoche : quitter Perch
        if inside && ctx.input(|i| i.pointer.secondary_clicked()) { ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
        if inside {
            self.left_at = None;
            let since = *self.hover_since.get_or_insert_with(Instant::now);
            // survol volontaire seulement : un passage de souris vers les onglets du navigateur n'ouvre rien
            if self.view == View::Collapsed && since.elapsed() > Duration::from_millis(280) { self.view = View::Peek; }
            else if self.view == View::Collapsed { ctx.request_repaint_after(Duration::from_millis(50)); }
        } else {
            self.hover_since = None;
            if matches!(self.view, View::Peek | View::Agenda) || (self.view == View::Clips && !self.clips.has_target() && self.clip_q.is_empty()) {
                let l = *self.left_at.get_or_insert_with(Instant::now);
                if l.elapsed() > Duration::from_millis(400) { self.view = View::Collapsed; self.left_at = None; }
                else { ctx.request_repaint_after(Duration::from_millis(50)); }
            }
        }
        if self.shown.0 != self.view { self.shown = (self.view, Instant::now()); }
        // juste après l'ouverture, les clics sont ignorés : un clic destiné à la fenêtre dessous
        // ne doit jamais tomber sur ⏯ ou sur un bouton qui vient d'apparaître sous le curseur
        if self.shown.1.elapsed() < Duration::from_millis(500) {
            ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::PointerButton { .. })));
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        paint_notch(root.painter(), shape);

        // le contenu arrive en fondu quand la forme approche de sa taille
        let settle = 1.0 - ((t.x - w).abs() / 70.0 + (t.y - h).abs() / 36.0).min(1.0);
        let pad = if self.view == View::Collapsed { vec2(16.0, 0.0) } else { vec2(22.0, 12.0) };
        let inner = Rect::from_min_max(shape.min + pad, shape.max - pad);
        let mut child = root.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_opacity(settle * settle);
        child.set_clip_rect(shape);
        if settle > 0.05 {
            match self.view {
                View::Collapsed => self.collapsed(&mut child),
                View::Peek => self.peek(&mut child),
                View::Ask => self.ask(&mut child),
                View::Tasks => self.tasks(&mut child),
                View::Meeting => self.meeting(&mut child),
                View::Notes => self.notes_view(&mut child),
                View::Clips => self.clips_view(&mut child),
                View::Agenda => self.agenda_view(&mut child),
            }
        }

        let playing = self.music().is_some_and(|m| m.playing) || self.focus.run.is_some();
        if moving || settle < 1.0 { ctx.request_repaint(); }
        else if playing && self.view != View::Ask { ctx.request_repaint_after(Duration::from_millis(60)); }
        else { ctx.request_repaint_after(Duration::from_millis(500)); }
    }
}

impl App {
    fn collapsed(&mut self, ui: &mut egui::Ui) {
        if let Some(t) = &self.toast {
            let (text, color) = (t.text.clone(), t.color);
            ui.horizontal_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, color);
                ui.label(RichText::new(text).font(reg(13.5)).color(INK));
            });
            return;
        }
        if let Some(r) = self.focus.run.clone() {
            let el = self.focus.elapsed_ms(now_ms()) as f64 / 1000.0;
            ui.horizontal_centered(|ui| {
                let (d, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
                let pulse = 0.6 + 0.4 * (ui.input(|i| i.time) as f32 * 3.0).sin().abs();
                ui.painter().circle_filled(d.center(), 4.5, PINK.gamma_multiply(pulse));
                ui.label(RichText::new(short(&r.text, 26)).font(reg(13.0)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(RichText::new(mmss(el)).font(bold(13.0)).color(PINK)); });
            });
            return;
        }
        if let Some(m) = self.soon() {
            let until = (m.start - now_ms()) / 60_000;
            ui.horizontal_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                icons::paint(ui.painter(), r, Icon::Calendar, ACCENT);
                ui.label(RichText::new(short(&m.title, 24)).font(reg(13.0)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(if until > 0 { format!("dans {until} min") } else { "en cours".into() }).font(bold(12.5)).color(ACCENT));
                });
            });
            return;
        }
        let media = self.music().filter(|m| m.playing);
        let art = media.as_ref().and_then(|m| self.art_texture(ui.ctx(), m));
        let frac = self.frac();
        let paused = self.paused();
        let mins = ((self.next_at() - now_ms()) / 60_000).max(0);
        ui.horizontal_centered(|ui| {
            match (&media, art) {
                (Some(_), Some(tex)) => { ui.add(egui::Image::new(&tex).fit_to_exact_size(vec2(20.0, 20.0)).corner_radius(5)); }
                _ => { ring(ui, 18.0, frac, if paused { FAINT } else { ACCENT }); }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                match &media {
                    Some(m) => bars(ui, m.playing, 14.0, PINK),
                    None => { ui.label(RichText::new(if paused { "pause".to_string() } else { format!("{mins} min") }).font(reg(12.5)).color(SUB)); }
                }
                if let Some(b) = self.battery.filter(|b| !b.charging && b.percent <= 20) { ui.label(RichText::new(format!("{} %", b.percent)).font(bold(12.5)).color(WARN)); }
            });
        });
    }

    /// Bloc « question » : anneau, prochaine échéance, actions, barre fine.
    fn worklog_block(&mut self, ui: &mut egui::Ui, compact: bool) {
        let paused = self.paused();
        let n = self.planned().iter().filter(|t| !t.done).count();
        ui.horizontal(|ui| {
            ring(ui, if compact { 22.0 } else { 34.0 }, self.frac(), if paused { FAINT } else { ACCENT });
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let title = if self.focus.run.is_some() { "Question suspendue pendant le minuteur".to_string() }
                    else if paused { format!("En pause jusqu'à {}", hm(self.sched.paused_until)) } else { format!("Prochaine question à {}", hm(self.next_at())) };
                ui.label(RichText::new(title).font(bold(if compact { 13.5 } else { 16.0 })));
                if !compact {
                    let mut sub = format!("Depuis {}", hm(self.sched.since));
                    if n > 0 { sub += &format!(" · {n} tâche{} prévue{}", if n > 1 { "s" } else { "" }, if n > 1 { "s" } else { "" }); }
                    if !self.last_answer.is_empty() { sub += &format!(" · {}", short(&self.last_answer, 26)); }
                    ui.label(RichText::new(sub).font(reg(13.0)).color(SUB));
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let s = if compact { 15.0 } else { 18.0 };
                if paused { if icons::button(ui, Icon::Play, s, "Reprendre").clicked() { self.sched.paused_until = 0; self.sched.since = now_ms(); } }
                else if icons::button(ui, Icon::Break, s, "Pause d'une heure").clicked() { self.sched.paused_until = now_ms() + 3_600_000; }
                if n > 0 && icons::button(ui, Icon::List, s, "Tâches prévues aujourd'hui").clicked() { self.view = View::Tasks; }
                if icons::button(ui, Icon::Edit, s, "Répondre maintenant").clicked() { self.open_ask(now_ms()); }
            });
        });
        if !compact {
            ui.add_space(8.0);
            let w = ui.available_width();
            progress(ui, self.frac(), if paused { FAINT } else { ACCENT }, w);
            ui.horizontal(|ui| {
                ui.label(RichText::new(hm(self.sched.since)).font(reg(11.5)).color(FAINT));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(RichText::new(hm(self.next_at())).font(reg(11.5)).color(FAINT)); });
            });
        }
    }

    /// Tâche en cours et minuteur.
    fn focus_block(&mut self, ui: &mut egui::Ui) {
        let running = self.focus.run.clone();
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), egui::Sense::hover());
            icons::paint(ui.painter(), r, Icon::Target, if running.is_some() { PINK } else { SUB });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new(if running.is_some() { "Minuteur" } else { "Tâche en cours" }).font(reg(11.5)).color(SUB));
                match running.as_ref().map(|r| r.text.clone()).or_else(|| self.focus.current.clone()) {
                    Some(t) => { ui.label(RichText::new(short(&t, 36)).font(bold(15.0))); }
                    None => {
                        let has = !self.planned().is_empty();
                        let l = ui.add(egui::Label::new(RichText::new(if has { "Choisir parmi les tâches prévues" } else { "Réponds à une question pour la définir" }).font(reg(14.0)).color(FAINT)).sense(egui::Sense::click()));
                        if has && l.clicked() { self.view = View::Tasks; }
                    }
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if running.is_some() {
                    if icons::button(ui, Icon::Stop, 18.0, "Arrêter et enregistrer").clicked() { self.stop_run(); }
                    ui.label(RichText::new(mmss(self.focus.elapsed_ms(now_ms()) as f64 / 1000.0)).font(bold(20.0)).color(PINK));
                } else if self.focus.current.is_some() {
                    if icons::button(ui, Icon::Play, 18.0, "Démarrer le minuteur").clicked() { self.start_run(None); }
                    for g in [50u32, 25] {
                        if ui.add(egui::Button::new(RichText::new(format!("{g}")).font(reg(12.5))).fill(FIELD).corner_radius(12)).on_hover_text(format!("Session de {g} min")).clicked() { self.start_run(Some(g)); }
                    }
                }
            });
        });
    }

    /// Prochaine réunion du jour.
    fn meeting_row(&mut self, ui: &mut egui::Ui) {
        let now = now_ms();
        let Some(m) = self.plans.next_meeting(now).filter(|m| m.start - now < 12 * 3_600_000) else { return };
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), egui::Sense::hover());
            icons::paint(ui.painter(), r, Icon::Calendar, ACCENT);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                let until = (m.start - now) / 60_000;
                let when = if until <= 0 { "en cours".to_string() } else if until < 60 { format!("dans {until} min") } else { format!("dans {}h{:02}", until / 60, until % 60) };
                ui.label(RichText::new(format!("{} – {} · {when}", hm(m.start), hm(m.end))).font(reg(11.5)).color(SUB));
                ui.label(RichText::new(short(&m.title, 36)).font(bold(15.0)));
            });
            if let Some(url) = m.join.clone() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { if pill(ui, "Rejoindre", true, true).clicked() { sys::open_url(&url); } });
            }
        });
    }

    fn peek(&mut self, ui: &mut egui::Ui) {
        self.focus_block(ui);
        self.meeting_row(ui);
        ui.add_space(6.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
        ui.painter().rect_filled(r, 0, Color32::from_rgb(26, 26, 30));
        ui.add_space(6.0);
        if let Some(m) = self.music() { self.media_block(ui, &m); }
        self.worklog_block(ui, true);
        ui.add_space(4.0);
        let w = ui.available_width();
        progress(ui, self.frac(), if self.paused() { FAINT } else { ACCENT }, w);
        ui.add_space(8.0);
        self.shelf(ui);
    }

    /// Rangée d'outils en bas du survol : notes, presse-papiers, agenda.
    fn shelf(&mut self, ui: &mut egui::Ui) {
        let notes = self.notes.list().len();
        let clips = self.clips.store.lock().unwrap().items.len();
        let meets = self.agenda().len();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (icon, label, n, view) in [(Icon::Note, "Notes", notes, View::Notes), (Icon::Clip, "Presse-papiers", clips, View::Clips), (Icon::Calendar, "Agenda", meets, View::Agenda)] {
                let text = if n > 0 { format!("{label} · {n}") } else { label.to_string() };
                if tool_chip(ui, icon, &text).clicked() { self.view = view; self.want_focus = true; self.clip_q.clear(); self.clip_sel = 0; self.clips.forget_target(); }
            }
            // liaison avec le planner : dernier passage de l'extension
            let last = server::LAST_OK.load(std::sync::atomic::Ordering::Relaxed);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (txt, col) = if last == 0 { ("Planner pas encore vu".to_string(), FAINT) }
                    else if now_ms() - last < 3 * 60_000 { ("Planner relié".to_string(), OK) }
                    else { (format!("Planner vu {}", ago(now_ms() - last)), SUB) };
                ui.label(RichText::new(txt).font(reg(11.5)).color(col));
                let (d, _) = ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover());
                ui.painter().circle_filled(d.center(), 3.5, col);
            });
        });
    }

    /// Réunions d'aujourd'hui (connues par le planner), dans l'ordre.
    fn agenda(&self) -> Vec<Meeting> {
        let d = Local::now().date_naive();
        let a = Local.from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap()).single().map(|t| t.timestamp_millis()).unwrap_or(0);
        let mut v = self.plans.meetings_between(a, a + 86_400_000);
        v.sort_by_key(|m| m.start);
        v
    }

    fn header(&mut self, ui: &mut egui::Ui, title: &str, sub: &str) {
        ui.horizontal(|ui| {
            if icons::button(ui, Icon::Back, 14.0, "Retour").clicked() { self.view = View::Peek; }
            ui.label(RichText::new(title).font(bold(17.0)));
            ui.label(RichText::new(sub).font(reg(12.5)).color(SUB));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::button(ui, Icon::Close, 13.0, "Fermer (Échap)").clicked() { self.view = View::Collapsed; }
            });
        });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) { self.view = View::Collapsed; }
    }

    fn notes_view(&mut self, ui: &mut egui::Ui) {
        self.header(ui, "Notes", "gardées sur ce PC");
        ui.add_space(4.0);
        let r = ui.add(egui::TextEdit::singleline(&mut self.note_text).hint_text(RichText::new("Une idée, un truc à ne pas oublier… (Entrée)").color(FAINT))
            .font(reg(15.0)).desired_width(f32::INFINITY).margin(vec2(12.0, 8.0)));
        if self.want_focus { r.request_focus(); self.want_focus = false; ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus); }
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.note_text.trim().is_empty() {
            let t = std::mem::take(&mut self.note_text);
            match self.notes.add(now_ms(), &t) { Ok(_) => {} Err(e) => self.toast(format!("Note non enregistrée : {e}"), WARN, 4.0) }
            r.request_focus();
        }
        ui.add_space(4.0);
        let list = self.notes.list();
        if list.is_empty() { ui.label(RichText::new("Aucune note. Tape et Entrée : elle reste ici jusqu'à ce que tu la coches.").font(reg(13.0)).color(FAINT)); }
        for n in list.into_iter().take(5) {
            ui.horizontal(|ui| {
                if icons::button(ui, Icon::Circle, 14.0, "Fait : retirer la note").clicked() { let _ = self.notes.remove(n.id); }
                ui.label(RichText::new(short(&n.text, 52)).font(reg(14.0))).on_hover_text(&n.text);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::button(ui, Icon::Clip, 13.0, "Copier").clicked() && self.clips.copy(Paste::Text(n.text.clone()), false) { self.toast("Note copiée", OK, 1.5); }
                    ui.label(RichText::new(hm(n.at)).font(reg(11.5)).color(FAINT));
                });
            });
        }
    }

    fn thumb(&mut self, ctx: &egui::Context, c: &Clip) -> Option<egui::TextureHandle> {
        if let Some(t) = self.thumbs.get(&c.id) { return t.clone(); }
        let path = self.clips.store.lock().unwrap().image_path(c);
        let tex = path.and_then(|p| std::fs::read(p).ok()).and_then(|b| image::load_from_memory(&b).ok()).map(|im| {
            let im = im.thumbnail(320, 180).to_rgba8();
            let ci = egui::ColorImage::from_rgba_unmultiplied([im.width() as usize, im.height() as usize], im.as_raw());
            ctx.load_texture(format!("clip{}", c.id), ci, egui::TextureOptions::LINEAR)
        });
        self.thumbs.insert(c.id, tex.clone());
        tex
    }

    /// Historique du presse-papiers : recherche, filtres, épingles ; Entrée ou clic = recopier
    /// (et coller dans la fenêtre d'avant si on est venu par Ctrl+Alt+V).
    fn clips_view(&mut self, ui: &mut egui::Ui) {
        let paste = self.clips.has_target();
        self.header(ui, "Presse-papiers", if paste { "Entrée colle dans ta fenêtre" } else { "clic = copier · Ctrl+Alt+V partout" });
        if !self.cfg.clipboard {
            ui.label(RichText::new("Désactivé dans config.json (clipboard: false).").font(reg(13.0)).color(FAINT));
            return;
        }
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.clip_q).hint_text(RichText::new("Rechercher…").color(FAINT))
                .font(reg(14.0)).desired_width(220.0).margin(vec2(10.0, 6.0)));
            if self.want_focus { r.request_focus(); self.want_focus = false; }
            if r.changed() { self.clip_sel = 0; }
            ui.add_space(4.0);
            for (f, label) in [(ClipFilter::All, "Tout"), (ClipFilter::Text, "Texte"), (ClipFilter::Images, "Images"), (ClipFilter::Pinned, "Épinglés")] {
                let on = self.clip_filter == f;
                let b = egui::Button::new(RichText::new(label).font(reg(12.5)).color(if on { Color32::BLACK } else { SUB })).fill(if on { INK } else { FIELD }).corner_radius(13);
                if ui.add(b).clicked() { self.clip_filter = f; self.clip_sel = 0; }
            }
        });
        ui.add_space(4.0);
        let list = self.clips.store.lock().unwrap().view(&self.clip_q, self.clip_filter);
        if list.is_empty() {
            ui.label(RichText::new(if self.clip_q.is_empty() { "Rien encore : copie un texte ou fais une capture (Win+Maj+S), il apparaîtra ici." } else { "Aucun résultat." }).font(reg(13.0)).color(FAINT));
            return;
        }
        let n = list.len();
        let (up, down, enter) = ui.input(|i| (i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::Enter)));
        if down { self.clip_sel = (self.clip_sel + 1).min(n - 1); }
        if up { self.clip_sel = self.clip_sel.saturating_sub(1); }
        self.clip_sel = self.clip_sel.min(n - 1);
        let mut pick: Option<Clip> = None;
        let mut pin: Option<(u64, bool)> = None;
        let mut del: Option<u64> = None;
        let now = now_ms();
        egui::ScrollArea::vertical().id_salt("clips").max_height(ui.available_height() - 40.0).auto_shrink([false, false]).show(ui, |ui| {
            for (i, c) in list.iter().enumerate() {
                let sel = i == self.clip_sel;
                let thumb = if c.is_image() { self.thumb(ui.ctx(), c) } else { None };
                let row = ui.horizontal(|ui| {
                    ui.set_min_height(if c.is_image() { 64.0 } else { 30.0 });
                    match &c.data {
                        ClipData::Image { w, h, .. } => {
                            match thumb {
                                Some(t) => { ui.add(egui::Image::new(&t).max_size(vec2(110.0, 60.0)).corner_radius(6)); }
                                None => { ui.label(RichText::new("🖼").font(reg(20.0))); }
                            }
                            ui.vertical(|ui| {
                                ui.add_space(10.0);
                                ui.label(RichText::new("Image").font(bold(14.0)));
                                ui.label(RichText::new(format!("{w} × {h}")).font(reg(12.0)).color(SUB));
                            });
                        }
                        ClipData::Text { text } => {
                            let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
                            let lines = text.lines().count();
                            ui.label(RichText::new(short(&one, 58)).font(reg(14.0))).on_hover_text(short(text, 600));
                            if lines > 1 { ui.label(RichText::new(format!("{lines} lignes")).font(reg(11.5)).color(FAINT)); }
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if icons::button(ui, Icon::Close, 10.0, "Retirer").clicked() { del = Some(c.id); }
                        let pin_tip = if c.pinned { "Désépingler" } else { "Épingler (gardé, jamais effacé)" };
                        if icons::button(ui, Icon::Target, 13.0, pin_tip).clicked() { pin = Some((c.id, !c.pinned)); }
                        if c.pinned { ui.label(RichText::new("épinglé").font(reg(11.5)).color(ACCENT)); }
                        else { ui.label(RichText::new(ago(now - c.at)).font(reg(11.5)).color(FAINT)); }
                    });
                }).response;
                let row = ui.interact(row.rect, ui.scope_id().with(("clip", c.id)), egui::Sense::click());
                if row.hovered() { self.clip_sel = i; }
                if sel || row.hovered() { ui.painter().rect_filled(row.rect.expand2(vec2(6.0, 2.0)), 8, Color32::from_white_alpha(12)); }
                if sel && (up || down) { row.scroll_to_me(None); }
                if row.clicked() { pick = Some(c.clone()); }
            }
        });
        if enter && pick.is_none() { pick = list.get(self.clip_sel).cloned(); }
        if let Some((id, p)) = pin { self.clips.store.lock().unwrap().set_pinned(id, p); }
        if let Some(id) = del { self.clips.store.lock().unwrap().remove(id); self.thumbs.remove(&id); }
        if let Some(c) = pick {
            let what = match &c.data {
                ClipData::Text { text } => Paste::Text(text.clone()),
                ClipData::Image { .. } => match self.clips.store.lock().unwrap().image_path(&c) { Some(p) => Paste::Png(p), None => return },
            };
            let label = c.text().map(|t| short(t, 30)).unwrap_or_else(|| "image".into());
            if self.clips.copy(what, paste) { self.toast(if paste { format!("Collé · {label}") } else { format!("Copié · {label}") }, OK, 1.5); self.view = View::Collapsed; }
            else { self.toast("Copie impossible", WARN, 2.0); }
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{n} élément{} · ↑↓ puis Entrée", if n > 1 { "s" } else { "" })).font(reg(11.5)).color(FAINT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if pill(ui, "Tout effacer (sauf épinglés)", false, true).clicked() { self.clips.store.lock().unwrap().clear(); self.thumbs.clear(); }
            });
        });
    }

    fn agenda_view(&mut self, ui: &mut egui::Ui) {
        let list = self.agenda();
        let now = now_ms();
        let left = list.iter().filter(|m| m.end > now).count();
        self.header(ui, "Aujourd'hui", &format!("{left} réunion{} à venir", if left > 1 { "s" } else { "" }));
        ui.add_space(4.0);
        if list.is_empty() { ui.label(RichText::new("Aucune réunion connue. Le planner les envoie depuis ton agenda Outlook.").font(reg(13.0)).color(FAINT)); }
        for m in list.into_iter().take(8) {
            let past = m.end <= now;
            let live = m.start <= now && now < m.end;
            ui.horizontal(|ui| {
                ui.set_min_height(28.0);
                let col = if past { FAINT } else if live { PINK } else { ACCENT };
                let (d, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter().circle_filled(d.center(), 4.0, col);
                ui.label(RichText::new(format!("{} – {}", hm(m.start), hm(m.end))).font(reg(13.0)).color(if past { FAINT } else { SUB }));
                ui.label(RichText::new(short(&m.title, 34)).font(if past { reg(14.0) } else { bold(14.0) }).color(if past { FAINT } else { INK }));
                if let (false, Some(url)) = (past, m.join.clone()) {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { if pill(ui, "Rejoindre", live, true).clicked() { sys::open_url(&url); } });
                }
            });
        }
    }

    fn media_block(&mut self, ui: &mut egui::Ui, m: &Media) {
        let m = m.clone();
        let art = self.art_texture(ui.ctx(), &m);
        // lecture en cours
        ui.horizontal(|ui| {
            match art {
                Some(tex) => { ui.add(egui::Image::new(&tex).fit_to_exact_size(vec2(58.0, 58.0)).corner_radius(12)); }
                None => {
                    let (r, _) = ui.allocate_exact_size(vec2(58.0, 58.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 12, FIELD);
                    bars(&mut ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(r.center(), vec2(26.0, 22.0)))), m.playing, 22.0, PINK);
                }
            }
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.add_space(8.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(short(&m.title, 34)).font(bold(16.0)));
                let sub: Vec<&str> = [m.artist.as_str(), m.app.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
                ui.label(RichText::new(short(&sub.join(" · "), 44)).font(reg(13.5)).color(SUB));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| bars(ui, m.playing, 18.0, SUB));
        });
        ui.add_space(6.0);
        let pos = m.position(now_ms());
        ui.horizontal(|ui| {
            ui.label(RichText::new(mmss(pos)).font(reg(11.5)).color(SUB));
            let w = ui.available_width() - 44.0;
            progress(ui, if m.dur > 0.0 { (pos / m.dur) as f32 } else { 0.0 }, ACCENT, w.max(40.0));
            ui.label(RichText::new(if m.dur > 0.0 { format!("-{}", mmss(m.dur - pos)) } else { String::new() }).font(reg(11.5)).color(SUB));
        });
        // commandes, centrées
        ui.add_space(2.0);
        let row = ui.available_width();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            ui.add_space((row - 3.0 * 36.0 - 2.0 * 18.0 - 10.0) / 2.0);
            if icons::button(ui, Icon::Prev, 22.0, "Précédent").clicked() { self.media.send(MediaCmd::Prev); }
            if icons::button(ui, if m.playing { Icon::Pause } else { Icon::Play }, 26.0, "Lecture / pause").clicked() { self.media.send(MediaCmd::Toggle); }
            if icons::button(ui, Icon::Next, 22.0, "Suivant").clicked() { self.media.send(MediaCmd::Next); }
        });
        ui.add_space(4.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
        ui.painter().rect_filled(r, 0, Color32::from_rgb(26, 26, 30));
        ui.add_space(6.0);
    }

    fn meeting(&mut self, ui: &mut egui::Ui) {
        let Some((m, _)) = self.meeting_card.clone() else { self.view = View::Collapsed; return };
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(36.0, 36.0), egui::Sense::hover());
            icons::paint(ui.painter(), r, Icon::Calendar, ACCENT);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new(format!("C'est l'heure · {} – {}", hm(m.start), hm(m.end))).font(reg(12.5)).color(SUB));
                ui.label(RichText::new(short(&m.title, 34)).font(bold(17.0)));
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if let Some(url) = &m.join { if pill(ui, "Rejoindre", true, true).clicked() { sys::open_url(url); self.view = View::Collapsed; self.meeting_card = None; } }
            if pill(ui, "Plus tard", false, true).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) { self.view = View::Collapsed; self.meeting_card = None; }
        });
    }

    fn ask(&mut self, ui: &mut egui::Ui) {
        let mins = ((self.ask_end - self.sched.since) / 60_000).max(0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Sur quoi as-tu travaillé ?").font(bold(17.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("{} → {} · {mins} min", hm(self.sched.since), hm(self.ask_end))).font(reg(13.0)).color(SUB));
            });
        });
        ui.add_space(6.0);
        let r = ui.add(egui::TextEdit::singleline(&mut self.text).hint_text(RichText::new("ABC-123 revue de la MR, ou texte libre").color(FAINT))
            .font(reg(15.0)).desired_width(f32::INFINITY).margin(vec2(12.0, 8.0)));
        // le champ prend le focus une fois ; la fenêtre ne vole pas le clavier : elle le prend quand on survole l'encoche
        if self.want_focus { r.request_focus(); self.want_focus = false; }
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));

        let mut pick: Option<String> = None;
        let planned: Vec<String> = self.planned().iter().filter(|t| !t.done).map(App::task_label).collect();
        let mut recent: Vec<String> = self.plans.meetings_between(self.sched.since, self.ask_end).into_iter().map(|m| format!("Réunion : {}", m.title)).collect();
        recent.extend(self.queue.recent_texts(&self.history, 6).into_iter().filter(|t| !planned.contains(t)));
        ui.add_space(4.0);
        egui::ScrollArea::horizontal().id_salt("chips").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().button_padding = vec2(10.0, 4.0);
                for t in &planned {
                    if ui.add(egui::Button::new(RichText::new(short(t, 34)).font(reg(12.5))).fill(Color32::from_rgb(30, 38, 48)).corner_radius(14)).on_hover_text("Prévu aujourd'hui").clicked() { pick = Some(t.clone()); }
                }
                for t in &recent {
                    if ui.add(egui::Button::new(RichText::new(short(t, 30)).font(reg(12.5)).color(SUB)).fill(FIELD).corner_radius(14)).clicked() { pick = Some(t.clone()); }
                }
            });
        });
        if let Some(t) = pick { self.text = t; }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let save = pill(ui, "Enregistrer", true, !self.text.trim().is_empty()).clicked();
            let same = !self.last_answer.is_empty() && pill(ui, "Même chose", false, true).on_hover_text(&self.last_answer).clicked();
            let skip = pill(ui, "Ignorer", false, true).on_hover_text("Rien à saisir pour cette période (Échap)").clicked();
            if (save || enter) && !self.text.trim().is_empty() { let t = self.text.clone(); self.answer(Some(t)); }
            else if same { let t = self.last_answer.clone(); self.answer(Some(t)); }
            else if skip || esc { self.answer(None); }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(RichText::new(&self.status).font(reg(11.5)).color(FAINT)); });
        });
    }

    fn tasks(&mut self, ui: &mut egui::Ui) {
        let list = self.planned();
        let left = list.iter().filter(|t| !t.done).count();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new("Aujourd'hui").font(bold(17.0)));
                ui.label(RichText::new(format!("{left} à faire sur {} · clique une tâche pour la mettre en cours", list.len())).font(reg(13.0)).color(SUB));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if pill(ui, "OK", true, true).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Enter)) { self.view = View::Collapsed; }
            });
        });
        ui.add_space(6.0);
        for t in list.into_iter().take(7) {
            let label = App::task_label(&t);
            let row = ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::hover());
                icons::paint(ui.painter(), r, if t.done { Icon::Check } else { Icon::Circle }, if t.done { OK } else { SUB });
                if !t.key.starts_with('@') { ui.label(RichText::new(&t.key).font(bold(13.5)).color(if t.done { FAINT } else { ACCENT })); }
                let s = RichText::new(short(&t.summary, 44)).font(reg(14.0));
                ui.label(if t.done { s.color(FAINT).strikethrough() } else { s });
                if let Some(sec) = t.sec {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("{}h{:02}", sec / 3600, (sec % 3600) / 60)).font(reg(13.0)).color(SUB));
                    });
                }
            }).response;
            let row = ui.interact(row.rect, ui.scope_id().with(("tache", &label)), egui::Sense::click());
            if row.hovered() { ui.painter().rect_filled(row.rect.expand2(vec2(8.0, 1.0)), 8, Color32::from_white_alpha(10)); }
            if row.clicked() && !t.done {
                self.focus.set_current(&label);
                self.toast(format!("En cours : {}", short(&label, 36)), ACCENT, 2.0);
                self.view = View::Collapsed;
            }
        }
    }
}

fn main() -> eframe::Result {
    if !region::first_instance() { return Ok(()); }
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let cfg = Config::load_or_create(&dir.join("config.json"));
    let queue = Queue::open(dir.join("queue.jsonl"));
    let plans = Plans::open(dir.join("plan.json"));
    let status = match server::start(cfg.port, queue.clone(), plans.clone(), server::Opts { extension_id: cfg.extension_id.clone(), name: "Perch".into() }) {
        Ok(s) => format!("relève sur {}", s.addr),
        Err(e) => format!("port {} indisponible : {e}", cfg.port),
    };
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Perch").with_decorations(false).with_transparent(!cfg!(windows)).with_has_shadow(false)
            .with_always_on_top().with_taskbar(false).with_resizable(false).with_inner_size(WIN).with_position(pos2(400.0, 0.0)),
        ..Default::default()
    };
    eframe::run_native("Perch", opts, Box::new(move |cc| Ok(Box::new(App::new(cc, cfg, queue, plans, status)))))
}
