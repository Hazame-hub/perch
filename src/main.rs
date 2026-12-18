//! Perch (Windows Notch) — une encoche animée en haut de l'écran.
//! Repliée : une fine barre noire qui prolonge le haut de l'écran (tâche en cours, musique, minutes avant la question).
//! Survolée : elle s'étire avec un ressort et montre le détail : prochaine question, lecture en cours, commandes.
//! Toutes les N minutes : elle s'ouvre et demande sur quoi tu as travaillé ; la réponse part dans une file locale
//! que le Worklog Planner relève sur 127.0.0.1. Aucun accès à Jira, aucun jeton.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod region;
mod ui;
mod extras;
mod more;
mod design;
mod boost;
mod upd;
mod coderui;
mod pamui;
mod integr;
mod toolsui;
mod compsui;
mod gitlabui;
mod polish;
mod moveui;
mod recui;
mod pairui;

use chrono::{Datelike, Local, TimeZone, Timelike};
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Rect, RichText, Stroke, Vec2, pos2, vec2};
use perch::worklog::{config::{data_dir, Config}, focus::Focus, notes::{Clip, ClipData, ClipFilter, Notes}, plan::{Meeting, Plans, Task, Ticket}, queue::Queue, schedule::*, server};
use std::sync::Arc;
use std::time::{Duration, Instant};
use ui::icons::{self, Icon};
use ui::spring::Spring;
use ui::sys::{self, Battery, ClipWatch, Hotkey, Paste, Media, MediaCmd, MediaWatch};

/// Fenêtre fixe et transparente ; seule la forme dessinée dedans bouge (aucun redimensionnement qui saccade).
const WIN: Vec2 = vec2(680.0, 470.0);
/// Rayon des « oreilles » qui raccordent l'encoche au bord de l'écran.
const EAR: f32 = 12.0;
const BG: Color32 = Color32::from_rgb(4, 4, 6);
const INK: Color32 = Color32::from_rgb(245, 245, 247);
const SUB: Color32 = Color32::from_rgb(142, 142, 150);
const FAINT: Color32 = Color32::from_rgb(88, 88, 96);
const FIELD: Color32 = Color32::from_rgb(28, 28, 31);
/// Palette réglable (config « theme », vue Réglages) : vif (iOS), néon ou doux.
#[derive(Clone, Copy)]
struct Pal { accent: Color32, ok: Color32, warn: Color32, pink: Color32, over: Color32 }
const PALETTES: [(&str, &str, Pal); 3] = [
    ("vif", "Vif", Pal { accent: Color32::from_rgb(10, 132, 255), ok: Color32::from_rgb(48, 209, 88), warn: Color32::from_rgb(255, 159, 10), pink: Color32::from_rgb(255, 55, 95), over: Color32::from_rgb(255, 69, 58) }),
    ("neon", "Néon", Pal { accent: Color32::from_rgb(61, 169, 255), ok: Color32::from_rgb(43, 245, 154), warn: Color32::from_rgb(255, 194, 51), pink: Color32::from_rgb(255, 63, 210), over: Color32::from_rgb(255, 77, 77) }),
    ("doux", "Doux", Pal { accent: Color32::from_rgb(126, 164, 196), ok: Color32::from_rgb(88, 214, 141), warn: Color32::from_rgb(255, 176, 72), pink: Color32::from_rgb(255, 99, 146), over: Color32::from_rgb(255, 110, 110) }),
];
static THEME: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
fn pal() -> Pal { PALETTES[THEME.load(std::sync::atomic::Ordering::Relaxed).min(PALETTES.len() - 1)].2 }
fn set_theme(name: &str) { THEME.store(PALETTES.iter().position(|p| p.0 == name).unwrap_or(0), std::sync::atomic::Ordering::Relaxed); }
const TRACK: Color32 = Color32::from_rgb(48, 48, 53);
/// Sélecteur de ticket : hauteur d'une ligne et lignes visibles avant défilement.
const ROW_H: f32 = 30.0;
const ROWS: usize = 5;

pub(crate) fn now_ms() -> i64 { Local::now().timestamp_millis() }
fn hm(ms: i64) -> String { Local.timestamp_millis_opt(ms).single().map(|d| d.format("%H:%M").to_string()).unwrap_or_default() }
fn today() -> String { Local::now().format("%Y-%m-%d").to_string() }
fn ago(ms: i64) -> String {
    let m = ms.max(0) / 60_000;
    if ui::lang::is_en() { return if m < 1 { "just now".into() } else if m < 60 { format!("{m} min ago") } else if m < 24 * 60 { format!("{} h ago", m / 60) } else { format!("{} d ago", m / 1440) }; }
    if m < 1 { "à l'instant".into() } else if m < 60 { format!("il y a {m} min") } else if m < 24 * 60 { format!("il y a {} h", m / 60) } else { format!("il y a {} j", m / 1440) }
}
fn mmss(s: f64) -> String { let s = s.max(0.0) as i64; format!("{}:{:02}", s / 60, s % 60) }
/// Courbe d'animation qui dépasse un peu puis revient (≈ 10 %), pour un « pop ».
fn back_out(t: f32) -> f32 { let (c1, c3) = (1.70158f32, 2.70158f32); 1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2) }
fn smooth(t: f32) -> f32 { t * t * (3.0 - 2.0 * t) }
/// 5400 → « 1h30 », 2700 → « 45m ».
fn dur(sec: i64) -> String {
    let m = (sec.max(0) + 59) / 60;
    match (m / 60, m % 60) { (0, mm) => format!("{mm}m"), (h, 0) => format!("{h}h"), (h, mm) => format!("{h}h{mm:02}") }
}
/// Suivi du temps d'un ticket : dépassement en rouge, reste à faire sinon (orange à zéro).
fn est_badge(t: &Ticket) -> Option<(String, Color32)> {
    if let Some(o) = t.over.filter(|o| *o > 0) { return Some((format!("+{}", dur(o)), pal().over)); }
    t.rem.map(|r| if r <= 0 { ("reste 0".to_string(), pal().warn) } else { (format!("reste {}", dur(r)), SUB) })
}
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
enum View { Guide, Review, Collapsed, Peek, Ask, Tasks, Meeting, Notes, Clips, Agenda, Shelf, Launcher, Mirror, Settings, Remind, Summary, NewTask, Reminder, Timer, PomoEnd, Activity, Breathe, Health }

/// Message dans l'encoche repliée. Avec une icône, c'est une « action » façon île dynamique : l'encoche se
/// rétracte en pastille, un badge rond surgit avec un rebond, puis le texte glisse à côté.
struct Toast { text: String, color: Color32, until: Instant, icon: Option<Icon>, born: Instant }

struct App {
    cfg: Config,
    queue: Queue,
    plans: Plans,
    sched: Schedule,
    view: View,
    ask_end: i64,
    text: String,
    last_answer: String,
    /// Ligne surlignée dans le sélecteur de ticket (↑/↓ pour changer, Entrée, Tab ou clic pour la choisir).
    sugg_sel: usize,
    /// Liste des tickets ouverte alors que le champ est vide (↓ ou « Mes tickets »).
    list_open: bool,
    /// Liste fermée (Échap, ou texte proposé d'office) jusqu'à la prochaine frappe.
    list_hidden: bool,
    /// Hauteur de ce qui est sous le champ de la question (liste, ticket choisi ou choix rapides) : la forme suit.
    ask_below: f32,
    hotkey: Hotkey,
    keys: boost::Keys,
    upd: upd::Updater,
    coder: coderui::Coder,
    pam: pamui::Pam,
    ics: integr::Ics,
    coder_msg: Arc<std::sync::Mutex<Option<(bool, String)>>>,
    notices: perch::worklog::notify::Notices,
    guide_step: usize,
    review_edit: std::collections::HashMap<(i64, i64), String>,
    /// Appels, plein écran, jauges, étagère, lanceur, miroir… (voir extras.rs)
    x: extras::Extras,
    /// Réglages, Pomodoro, rappels, bilan, VPN… (voir more.rs)
    m: more::More,
    history: Vec<String>,
    morning_shown: String,
    status: String,
    w: Spring,
    h: Spring,
    toast: Option<Toast>,
    hover_since: Option<Instant>,
    /// Question en attente (fin de période) : un rappel discret, elle s'ouvre au survol.
    ask_waiting: Option<i64>,
    /// Mode travail : la question « sur quoi as-tu travaillé ? » ne tourne que quand il est lancé.
    working: bool,
    /// La question ouverte vient du rappel et n'a pas été touchée : elle se replie si la souris s'en va.
    ask_soft: bool,
    /// Pendant une animation d'action, le survol ne rouvre pas l'encoche.
    hold_peek: Option<Instant>,
    /// La souris est entrée dans la vue affichée depuis son ouverture. Une vue plus petite que la précédente peut
    /// s'ouvrir sous un curseur qui se retrouve dehors : elle ne se referme pas avant qu'on y soit entré (ou 2,5 s).
    entered: bool,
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
    fn new(cc: &eframe::CreationContext, cfg: Config, queue: Queue, plans: Plans, progress: perch::worklog::progress::Progress, status: String) -> Self {
        let ctx = cc.egui_ctx.clone();
        fonts(&ctx);
        let mut style = (*ctx.global_style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.override_text_color = Some(INK);
        style.visuals.extreme_bg_color = FIELD;
        style.visuals.selection.bg_fill = Color32::from_rgb(70, 90, 120);
        style.visuals.selection.stroke = Stroke::new(1.0, pal().accent);
        style.visuals.text_cursor.stroke = Stroke::new(2.0, INK);
        style.visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
        style.interaction.selectable_labels = false; // un libellé cliquable montre la main, pas le curseur texte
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
        let repaint = cc.egui_ctx.clone();
        let hotkey = Hotkey::start(&cfg.hotkey, move || repaint.request_repaint());
        let keys = boost::Keys::start(&cfg, &cc.egui_ctx);
        let upd = upd::Updater::start(cfg.update_check, &cc.egui_ctx);
        let coder = coderui::Coder::start(&cfg, &cc.egui_ctx);
        let pam = pamui::Pam::start(&cc.egui_ctx);
        let ics = integr::Ics::start(&cfg, plans.clone(), &cc.egui_ctx);
        let notices = perch::worklog::notify::Notices::default();
        if cfg.notify {
            let c = cc.egui_ctx.clone();
            if let Err(e) = perch::worklog::notify::start(cfg.notify_port, notices.clone(), move || c.request_repaint()) {
                eprintln!("alertes de commandes : port {} indisponible ({e})", cfg.notify_port);
            }
        }
        let first_view = if cfg.onboarded { View::Collapsed } else { View::Guide };
        let x = extras::Extras::new(&cfg, &cc.egui_ctx, progress);
        let m = more::More::new(&cfg, &data_dir(), clips.store.lock().unwrap().items.iter().map(|c| c.id).max().unwrap_or(0));
        let notes = Notes::open(data_dir().join("notes.json"));
        let last_pending = queue.pending().len();
        Self { cfg, queue, plans, sched: Schedule::new(now_ms()), view: first_view, ask_end: 0, text: String::new(), last_answer: String::new(), sugg_sel: 0, list_open: false, list_hidden: false, ask_below: 34.0, hotkey, keys, upd, coder, pam, ics, coder_msg: Default::default(), notices, guide_step: 0, review_edit: Default::default(), x, m,
               history: Vec::new(), morning_shown: String::new(), status, w: Spring::new(200.0), h: Spring::new(34.0), toast: None,
               hover_since: None, ask_waiting: None, working: work_state_load(), ask_soft: false, hold_peek: None, entered: false, left_at: None, passthrough: None, shown: (View::Collapsed, Instant::now()), played_at: None, want_focus: false, was_inside: false, region: Vec::new(), hwnd: None, placed: None, media, last_media: None, art: None, battery: None,
               battery_alerted: 100, last_pending, last_frame: Instant::now(), focus: Focus::default(), meeting_alerts: Vec::new(), meeting_card: None, notes, note_text: String::new(), clips, clip_q: String::new(), clip_filter: ClipFilter::All, clip_sel: 0, thumbs: Default::default() }
    }

    fn sctx(&self) -> Ctx {
        let h = Local::now().hour();
        Ctx { now: now_ms(), idle_ms: sys::idle_ms(), interval_ms: self.cfg.interval_min as i64 * 60_000,
              idle_reset_ms: self.cfg.idle_reset_min as i64 * 60_000, in_hours: h >= self.cfg.day_start_h && h < self.cfg.day_end_h }
    }
    /// Retour d'un bouton : l'encoche se replie en pastille animée, et ne se rouvre pas sous la souris tant que
    /// l'animation n'est pas finie.
    fn island(&mut self, icon: Icon, text: impl Into<String>, color: Color32) {
        let now = Instant::now();
        self.toast = Some(Toast { text: tr(text), color, until: now + Duration::from_millis(1900), icon: Some(icon), born: now });
        // une question ou une carte de réunion ouverte n'est jamais fermée par une animation
        if matches!(self.view, View::Collapsed | View::Peek) {
            self.view = View::Collapsed;
            self.hold_peek = Some(now + Duration::from_millis(1900));
        }
    }
    /// Événement de fond (réunion, objectif atteint) : même pastille animée, montrée dès que l'encoche est repliée.
    fn badge(&mut self, icon: Icon, text: impl Into<String>, color: Color32, secs: f32) {
        if icon != Icon::Alarm && self.dnd_on() { return; }
        if !self.calm_allows(icon, color) { return; }
        let now = Instant::now();
        let text = tr(text);
        // une autre alerte est encore à l'écran : celle-ci attend son tour (sauf si c'est la même)
        if let Some(t) = &self.toast && t.icon.is_some() && t.until > now + Duration::from_millis(400) && t.text != text {
            if self.m.queue.len() < 6 && !self.m.queue.iter().any(|q| q.1 == text) { self.m.queue.push_back((icon, text, color, secs)); }
            return;
        }
        if icon == Icon::Alarm { self.ring(); }
        self.toast = Some(Toast { text: text.into(), color, until: now + Duration::from_secs_f32(secs), icon: Some(icon), born: now });
    }
    fn toast(&mut self, text: impl Into<String>, color: Color32, secs: f32) {
        self.toast = Some(Toast { text: tr(text), color, until: Instant::now() + Duration::from_secs_f32(secs), icon: None, born: Instant::now() });
    }
    fn set_working(&mut self, on: bool) {
        if on == self.working { return; }
        let now = now_ms();
        if on {
            self.working = true;
            self.sched.since = now; self.sched.paused_until = 0;
            self.island(Icon::Play, format!("Mode travail lancé · question à {}", hm(self.next_at())), pal().accent);
        } else {
            // on demande ce qui a été fait depuis la dernière réponse avant d'arrêter (si ça vaut le coup)
            let pending = self.ask_waiting.is_some() || now - self.sched.since >= 5 * 60_000;
            self.working = false;
            if pending { self.open_ask(now); } else { self.ask_waiting = None; self.sched.asking = false; }
            self.island(Icon::Stop, "Mode travail arrêté · plus de question".to_string(), SUB);
        }
        work_state_save(self.working);
    }
    fn open_ask(&mut self, end: i64) {
        self.ask_end = end; self.sched.asking = true; self.view = View::Ask; self.want_focus = true; self.ask_waiting = None; self.ask_soft = false;
        // la tâche en cours est proposée d'office : Entrée suffit si rien n'a changé (la liste attend une frappe)
        self.text = self.focus.current.clone().or_else(|| self.best_guess(self.sched.since, end)).unwrap_or_default();
        self.sugg_sel = 0; self.list_open = false; self.list_hidden = !self.text.is_empty();
    }
    fn start_run(&mut self, goal: Option<u32>) {
        if self.focus.run.is_none() && self.focus.current.is_none() { self.ask_task(more::After::Timer(goal)); return; }
        if self.focus.run.is_none() && !self.working { self.set_working(true); }
        if self.focus.start(now_ms(), goal) {
            let t = self.focus.current.clone().unwrap_or_default();
            self.island(Icon::Target, format!("Minuteur lancé · {}", short(&t, 30)), pal().pink);
        }
    }
    /// Enregistre un morceau de minuteur terminé (mise de côté, changement de tâche).
    fn log_segment(&mut self, seg: Option<(i64, i64, String)>) {
        if let Some((a, b, t)) = seg {
            match self.queue.push(a, b, &t) {
                Ok(_) => { self.logged(a, b, &t); self.last_pending = self.queue.pending().len(); }
                Err(e) => self.toast(format!("Erreur : {e}"), pal().warn, 5.0),
            }
            self.sched.since = b;
        }
    }
    /// Met la tâche en cours de côté pour la reprendre plus tard (son temps est enregistré).
    pub(crate) fn park_task(&mut self) {
        let seg = self.focus.park(now_ms());
        let t = self.focus.parked.first().map(|p| p.text.clone()).unwrap_or_default();
        self.log_segment(seg);
        self.island(Icon::Pause, format!("En attente · {}", short(&t, 32)), pal().warn);
    }
    /// Passe à une autre tâche (nouvelle ou en attente) : l'actuelle est mise de côté, le minuteur repart sur la nouvelle.
    pub(crate) fn switch_to(&mut self, text: &str) {
        if !self.working { self.set_working(true); }
        let seg = self.focus.switch(now_ms(), text);
        self.log_segment(seg);
        self.island(Icon::Next, format!("Reprise · {}", short(text, 32)), pal().pink);
    }
    /// Tâches en attente : un clic reprend, clic droit oublie.
    pub(crate) fn parked_row(&mut self, ui: &mut egui::Ui) {
        let parked = self.focus.parked.clone();
        if parked.is_empty() { return; }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            ui.label(rt("En attente").font(reg(11.5)).color(SUB));
            for p in &parked {
                let mins = p.done_ms / 60_000;
                let lab = if mins > 0 { format!("{} · {}", short(&p.text, 24), dur(mins * 60)) } else { short(&p.text, 28) };
                let b = ui.add(egui::Button::new(rt(lab).font(reg(12.5))).fill(FIELD).corner_radius(12)).hover_tr("Reprendre (clic droit : oublier)");
                if b.clicked() { self.switch_to(&p.text); }
                if b.secondary_clicked() { self.focus.forget_parked(&p.text); }
            }
        });
    }
    fn stop_run(&mut self) {
        let now = now_ms();
        match self.focus.stop(now) {
            Some((a, b, t)) => match self.queue.push(a, b, &t) {
                Ok(_) => { self.logged(a, b, &t); self.island(Icon::Check, format!("{} min · {}", (b - a) / 60_000, short(&t, 34)), pal().ok); self.last_pending = self.queue.pending().len(); }
                Err(e) => self.toast(format!("Erreur : {e}"), pal().warn, 5.0),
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
            self.badge(Icon::Stretch, format!("{g} min de concentration · lève-toi et étire-toi"), ui::anim::STAND, 9.0);
        }
        if let Some(m) = self.plans.next_meeting(now) {
            let until = m.start - now;
            if until > 0 && until <= 5 * 60_000 && !self.meeting_alerts.contains(&(m.start, 5)) {
                self.meeting_alerts.push((m.start, 5));
                self.badge(Icon::Alarm, format!("Dans {} min · {}", (until + 59_999) / 60_000, short(&m.title, 40)), pal().warn, 7.5);
            }
            if until > 30_000 && until <= 60_000 && !self.meeting_alerts.contains(&(m.start, 1)) {
                self.meeting_alerts.push((m.start, 1));
                self.badge(Icon::Alarm, format!("Dans 1 min · {}", short(&m.title, 40)), pal().warn, 6.0);
            }
            if until <= 30_000 && now < m.start + 3 * 60_000 && !self.meeting_alerts.contains(&(m.start, 0)) && matches!(self.view, View::Collapsed | View::Peek) {
                self.meeting_alerts.push((m.start, 0));
                self.meeting_card = Some((m, Instant::now()));
                self.view = View::Meeting;
                self.ring();
            }
        }
        if self.view == View::Meeting && self.meeting_card.as_ref().is_none_or(|(_, t)| t.elapsed() > Duration::from_secs(180)) { self.view = View::Collapsed; self.meeting_card = None; }
        let c = self.sctx();
        // pendant un appel, pas de clavier ni de souris n'est pas de l'absence : la période continue
        // hors mode travail : aucune question, la période repart de maintenant
        if !self.working && !self.sched.asking { self.sched.since = now_ms(); }
        let action = if self.in_call() || !self.working { Action::Wait } else { self.sched.tick(&c) };
        match action {
            Action::Wait => {}
            Action::Reset { from } => self.sched.since = from,
            // plein écran : la question attendra (elle revient au tick suivant, une fois l'écran libéré)
            Action::Ask { .. } if self.busy() || self.dnd_on() => {}
            Action::Ask { .. } => {
                let end = self.sched.period_end(&c);
                if self.cfg.ask_popup { self.open_ask(end); }
                else if self.ask_waiting.is_none() {
                    // pas de grand panneau qui surgit : un rappel discret, la question s'ouvre quand on survole
                    self.sched.asking = true;
                    self.ask_waiting = Some(end);
                    self.island(Icon::Edit, format!("{} min à noter · survole l'encoche", ((end - self.sched.since) / 60_000).max(1)), pal().accent);
                }
            }
        }
        let d = today();
        if c.in_hours && self.morning_shown != d && !self.busy() && matches!(self.view, View::Collapsed | View::Peek) {
            self.morning_shown = d.clone();
            if !self.plans.tasks(&d).is_empty() { self.view = View::Tasks; }
        }
        let pending = self.queue.pending().len();
        if pending < self.last_pending {
            let n = self.last_pending - pending;
            // la pastille « Enregistré » est encore là : elle s'allonge pour dire que le planner l'a déjà
            if let Some(t) = self.toast.as_mut().filter(|t| t.icon.is_some() && Instant::now() < t.until) {
                if !t.text.ends_with("dans le planner") { t.text += " · dans le planner"; }
                t.until = t.until.max(Instant::now() + Duration::from_millis(1200));
            } else {
                self.badge(Icon::Check, format!("{n} réponse{} reçue{} par le planner", if n > 1 { "s" } else { "" }, if n > 1 { "s" } else { "" }), pal().accent, 3.0);
            }
        }
        let hotkey_err = self.hotkey.error.lock().unwrap().take();
        if let Some(e) = hotkey_err { self.toast(e, pal().warn, 6.0); }
        self.last_pending = pending;
        if let Some(b) = sys::battery() {
            if let Some(prev) = self.battery {
                if b.charging && !prev.charging && self.cfg.charge_animation { self.badge(Icon::Bolt, format!("En charge · {} %", b.percent), pal().ok, 3.0); }
                else if b.charging != prev.charging { self.toast(if b.charging { format!("En charge · {} %", b.percent) } else { format!("Sur batterie · {} %", b.percent) }, if b.charging { pal().ok } else { SUB }, 2.5); }
            }
            if b.charging { self.battery_alerted = 100; }
            else if (b.percent <= 10 && self.battery_alerted > 10) || (b.percent <= 20 && self.battery_alerted > 20) {
                self.battery_alerted = if b.percent <= 10 { 10 } else { 20 };
                self.toast(format!("Batterie faible · {} %", b.percent), pal().warn, 5.0);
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
        let mut done: Option<String> = None;
        if let Some(t) = text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) {
            match self.queue.push(self.sched.since, self.ask_end, &t) {
                Ok(_) => { self.logged(self.sched.since, self.ask_end, &t); done = Some(format!("{}–{} · {}", hm(self.sched.since), hm(self.ask_end), short(&t, 36))); }
                Err(e) => self.toast(format!("Erreur : {e}"), pal().warn, 5.0),
            }
            self.last_pending = self.queue.pending().len();
            self.history.retain(|h| !h.eq_ignore_ascii_case(&t));
            self.history.insert(0, t.clone());
            self.history.truncate(30);
            self.learn_meeting(&t);
            if !t.starts_with("Réunion : ") { self.focus.set_current(&t); }
            self.last_answer = t;
        }
        self.sched.since = if now - self.ask_end < 5 * 60_000 { self.ask_end } else { now };
        self.sched.asking = false;
        self.ask_waiting = None; self.ask_soft = false;
        self.view = View::Collapsed;
        if let Some(m) = done { self.island(Icon::Check, m, pal().ok); }
    }

    /// Réunion qui commence dans moins de 15 min (ou en cours).
    fn soon(&self) -> Option<Meeting> { let n = now_ms(); self.plans.next_meeting(n).filter(|m| m.start - n <= 15 * 60_000) }

    fn task_label(t: &Task) -> String { if t.key.starts_with('@') { t.summary.clone() } else { format!("{} {}", t.key, t.summary) } }

    fn target(&self, ctx: &egui::Context) -> Vec2 {
        let t = self.target_inner(ctx);
        // jamais plus haute que la fenêtre : sinon le bas de l'encoche est coupé net (sans arrondis)
        let t = vec2(t.x, t.y.min(WIN.y - 2.0 - if design::is_tab(self.view) && !matches!(self.view, View::Peek | View::Timer) { design::TAB_H } else { 0.0 }));
        // les onglets (sauf Accueil et Minuteur, déjà mesurés) ont la barre d'onglets en plus
        if design::is_tab(self.view) && !matches!(self.view, View::Peek | View::Timer) { vec2(t.x.max(540.0), t.y + design::TAB_H) } else { t }
    }
    fn target_inner(&self, ctx: &egui::Context) -> Vec2 {
        let media = self.music().is_some();
        match self.view {
            View::Ask => vec2(580.0, 144.0 + self.ask_below),
            View::Tasks => vec2(480.0, 84.0 + 30.0 * self.planned().len().clamp(1, 7) as f32),
            View::Peek => {
                let meeting = self.plans.next_meeting(now_ms()).is_some_and(|m| m.start - now_ms() < 12 * 3_600_000);
                let est = 24.0 + 50.0 + if meeting { 50.0 } else { 0.0 } + if media { 180.0 } else { 0.0 } + 300.0;
                vec2(540.0, self.measured(View::Peek, est))
            }
            View::Meeting => vec2(470.0, 104.0),
            View::Notes => vec2(500.0, if self.cfg.notes_md { 140.0 } else { 116.0 } + 30.0 * self.notes.list().len().min(5) as f32),
            View::Clips => {
                let st = self.clips.store.lock().unwrap();
                let v = st.view(&self.clip_q, self.clip_filter);
                let rows: f32 = v.iter().take(10).map(|c| if c.is_image() { 72.0 } else { 36.0 }).sum();
                vec2(620.0, (150.0 + rows).clamp(200.0, 440.0))
            }
            View::Agenda => vec2(560.0, self.agenda_h()),
            View::Health => vec2(600.0, 440.0),
            View::Shelf => vec2(560.0, self.shelf_h()),
            View::Launcher => vec2(620.0, self.launcher_h()),
            View::Mirror => vec2(520.0, 420.0),
            View::Settings => vec2(660.0, 478.0),
            View::Remind => vec2(540.0, self.remind_h()),
            View::Summary => vec2(520.0, self.summary_h()),
            View::NewTask => vec2(560.0, self.new_task_h()),
            View::Reminder => vec2(470.0, 104.0),
            View::Timer => vec2(560.0, self.measured(View::Timer, 240.0)),
            View::PomoEnd => vec2(500.0, 104.0),
            View::Activity => vec2(540.0, self.measured(View::Activity, 360.0)),
            View::Breathe => vec2(520.0, self.measured(View::Breathe, 240.0)),
            View::Guide => vec2(560.0, 160.0),
            View::Review => vec2(640.0, self.review_h()),
            View::Collapsed if self.hud().is_some() => vec2(300.0, 36.0),
            View::Collapsed => match &self.toast {
                Some(t) if t.icon.is_some() => {
                    let w = ctx.fonts_mut(|f| f.layout_no_wrap(t.text.clone(), bold(14.0), INK).size().x);
                    vec2((w + 78.0).clamp(220.0, 620.0), 46.0)
                }
                Some(t) => {
                    let w = ctx.fonts_mut(|f| f.layout_no_wrap(t.text.clone(), reg(13.5), INK).size().x);
                    vec2((w + 70.0).clamp(220.0, 620.0), 38.0)
                }
                None if self.x.rec.busy() => vec2(if self.x.rec.countdown_or_pick() { 340.0 } else { 300.0 }, 34.0),
                None if self.focus.run.is_some() || self.m.pomo.is_some() || self.soon().is_some() || self.running_pipe().is_some() || self.net_busy().is_some() || self.in_call() || !self.x.progress.active().is_empty() || self.dnd_on() => vec2(320.0 + self.minis().len() as f32 * App::MINI_W, 34.0),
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
            self.learn_art(key, img.as_raw());
            self.art = Some((key, ctx.load_texture("art", ci, egui::TextureOptions::LINEAR)));
        }
        self.art.as_ref().map(|(_, t)| t.clone())
    }
}

/// Forme de l'encoche : bloc noir collé au haut de l'écran, grands arrondis en bas, et deux « oreilles » concaves
/// qui le raccordent au bord, comme s'il sortait de l'écran.
/// Mode travail du jour (`work.json`) : relancé tout seul si Perch redémarre le même jour.
fn work_state_load() -> bool {
    std::fs::read_to_string(data_dir().join("work.json")).ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .is_some_and(|v| v["on"].as_bool() == Some(true) && v["date"].as_str() == Some(today().as_str()))
}
fn work_state_save(on: bool) {
    let _ = std::fs::write(data_dir().join("work.json"), serde_json::json!({ "date": today(), "on": on }).to_string());
}

fn notch_radius(r: Rect) -> f32 { (r.height() * 0.42).min(30.0).floor() }

fn paint_notch(p: &egui::Painter, r: Rect) {
    let rad = notch_radius(r) as u8;
    p.rect_filled(r, CornerRadius { nw: 0, ne: 0, sw: rad, se: rad }, BG);
    // noir pur, sans reflet ni liseré (le trait clair en haut se voyait sur le bord de l'écran)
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

/// Jour du mois et mois abrégé (heure locale) d'un instant en ms.
fn day_month(ms: i64) -> (u32, &'static str) {
    use chrono::Datelike;
    const M: [&str; 12] = ["JANV", "FÉVR", "MARS", "AVR", "MAI", "JUIN", "JUIL", "AOÛT", "SEPT", "OCT", "NOV", "DÉC"];
    match chrono::Local.timestamp_millis_opt(ms).single() { Some(d) => (d.day(), M[d.month0() as usize]), None => (1, "") }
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
    let text = &tr(text);
    let galley = ui.painter().layout_no_wrap(text.to_string(), reg(13.0), INK);
    let size = vec2(if text.is_empty() { 38.0 } else { galley.size().x + 44.0 }, 30.0);
    let (r, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let t = ui.ctx().animate_bool(resp.id, resp.hovered());
    let press = ui.ctx().animate_bool_with_time(resp.id.with("appui"), resp.is_pointer_button_down_on(), 0.08);
    let r = r.shrink2(r.size() * 0.03 * press);
    ui.painter().rect_filled(r, 15, Color32::from_rgb((28.0 + 16.0 * t) as u8, (28.0 + 16.0 * t) as u8, (31.0 + 18.0 * t) as u8));
    icons::paint(ui.painter(), Rect::from_center_size(pos2(r.left() + 19.0, r.center().y), vec2(16.0, 16.0)), icon, INK);
    ui.painter().galley(pos2(r.left() + 34.0, r.center().y - galley.size().y / 2.0), galley, INK);
    resp
}

/// Texte affiché (traduit si l'interface est en anglais).
fn rt(s: impl Into<String>) -> RichText { RichText::new(ui::lang::tr(s)) }
fn tr(s: impl Into<String>) -> String { ui::lang::tr(s) }
/// Bulle d'aide traduite.
trait HoverTr { fn hover_tr(self, t: impl Into<String>) -> Self; }
impl HoverTr for egui::Response { fn hover_tr(self, t: impl Into<String>) -> Self { self.on_hover_text(tr(t)) } }

/// Petite main sur tout ce qui se clique (boutons, pastilles, tuiles, liens), sauf si un widget a déjà choisi
/// son curseur (texte, glisser).
fn hand_cursor(ctx: &egui::Context) {
    // « Text » : un libellé cliquable (lien « Bilan › »…) ; un champ de saisie, lui, se glisse aussi
    let text = match ctx.output(|o| o.cursor_icon) { egui::CursorIcon::Default => false, egui::CursorIcon::Text => true, _ => return };
    let hovered: Vec<egui::Id> = ctx.interaction_snapshot(|s| s.hovered.iter().copied().collect());
    if hovered.iter().any(|id| ctx.read_response(*id).is_some_and(|r| r.sense.senses_click() && r.enabled() && !(text && r.sense.senses_drag()))) {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

fn pill(ui: &mut egui::Ui, text: &str, primary: bool, enabled: bool) -> egui::Response {
    let (fg, bg) = if primary { (Color32::BLACK, INK) } else { (INK, FIELD) };
    let b = egui::Button::new(rt(text).font(if primary { bold(13.5) } else { reg(13.5) }).color(fg)).fill(bg).corner_radius(16).min_size(vec2(0.0, 30.0));
    ui.add_enabled(enabled, b)
}

impl eframe::App for App {
    /// En quittant : rendre à Windows son « Ne pas déranger » s'il a été allumé par le Pomodoro.
    fn on_exit(&mut self) { if self.m.win_dnd { ui::winx::set_windows_dnd(false); } }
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
        // raccourci global : la question s'ouvre tout de suite et prend le clavier
        if self.hotkey.take() {
            if self.view != View::Ask { self.open_ask(now_ms()); }
            self.want_focus = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        self.keys_tick(&ctx);
        self.command_hotkey(&ctx);
        self.undo_keys(&ctx);
        self.extras_tick(&ctx);
        self.more_tick(&ctx);
        self.drops(&ctx);
        if self.clips.summoned.swap(false, std::sync::atomic::Ordering::SeqCst) {
            self.view = View::Clips; self.want_focus = true; self.clip_q.clear(); self.clip_sel = 0;
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }

        // écran choisi dans la config (Windows) ; sinon l'écran courant, centré
        if !self.place(&ctx) && let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
            if self.placed != Some(m) { self.placed = Some(m); ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos2((m.x - WIN.x) / 2.0, 0.0))); }
        }

        let t = self.target(&ctx);
        self.attention();
        self.w.target = t.x; self.h.target = t.y;
        let moving = self.w.step(dt) | self.h.step(dt);
        let (w, h) = (self.w.value.max(80.0), self.h.value.max(24.0));
        let shape = Rect::from_min_size(pos2((WIN.x - w) / 2.0, 0.0), vec2(w, h));

        let ppp = ctx.pixels_per_point();
        let global = sys::cursor().zip(ctx.input(|i| i.viewport().outer_rect));
        let hit = shape.expand2(vec2(EAR, 4.0));
        let cursor = match global {
            Some(((x, y), outer)) => Some(pos2(x / ppp - outer.min.x, y / ppp - outer.min.y)),
            None => ctx.input(|i| i.pointer.hover_pos()),
        };
        let inside = !self.x.hidden && cursor.is_some_and(|p| hit.contains(p));
        // dans la forme finale de la vue (pas celle, encore en mouvement, de l'animation)
        let in_final = cursor.is_some_and(|p| Rect::from_min_size(pos2((WIN.x - t.x) / 2.0, 0.0), t).expand2(vec2(EAR, 4.0)).contains(p));
        // Windows : la fenêtre est découpée à la forme de l'encoche (région), donc hors de la forme
        // il n'y a rien : ni fond blanc, ni clic intercepté. Ailleurs : transparence + clics traversants.
        if cfg!(windows) {
            if let Some(h) = &self.hwnd {
                self.region = if self.x.hidden { region::hide(*h, std::mem::take(&mut self.region)) }
                    else { region::apply(*h, shape, EAR, notch_radius(shape), ppp, std::mem::take(&mut self.region)) };
            }
        } else {
            let pass = global.is_some() && !inside && !matches!(self.view, View::Ask);
            if self.passthrough != Some(pass) { self.passthrough = Some(pass); ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(pass)); }
        }
        // Ctrl+Alt tenu sur l'encoche : glisser la déplace (rien ne s'ouvre, les boutons ne reçoivent pas le clic)
        let moving_mode = self.move_tick(&ctx, inside);
        if moving_mode { ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::PointerButton { .. }))); }
        // la question ne prend le clavier que quand on vient sur l'encoche
        if inside && !self.was_inside && self.view == View::Ask { ctx.send_viewport_cmd(egui::ViewportCommand::Focus); }
        self.was_inside = inside;
        // clic droit sur l'encoche : quitter Perch
        if inside && ctx.input(|i| i.pointer.secondary_clicked()) { ctx.send_viewport_cmd(egui::ViewportCommand::Close); }
        if inside {
            self.left_at = None;
            if moving_mode { self.hover_since = Some(Instant::now()); }
            if in_final { self.entered = true; }
            let since = *self.hover_since.get_or_insert_with(Instant::now);
            // survol volontaire seulement : un passage de souris vers les onglets du navigateur n'ouvre rien
            let held = self.hold_peek.is_some_and(|t| Instant::now() < t);
            if !held { self.hold_peek = None; }
            if held && self.view == View::Collapsed { self.hover_since = Some(Instant::now()); ctx.request_repaint_after(Duration::from_millis(50)); }
            else if self.view == View::Collapsed && since.elapsed() > Duration::from_millis(280) {
                match self.ask_waiting {
                    // la période compte jusqu'à maintenant si l'on répond en retard
                    Some(e) => { self.open_ask(e.max(now_ms() - 60_000)); self.ask_soft = true; }
                    None => self.view = View::Peek,
                }
            }
            else if self.view == View::Collapsed { ctx.request_repaint_after(Duration::from_millis(50)); }
        } else {
            self.hover_since = None;
            if self.view == View::Ask && self.ask_soft && !self.x.hidden {
                let l = *self.left_at.get_or_insert_with(Instant::now);
                if l.elapsed() > Duration::from_millis(700) { self.ask_waiting = Some(self.ask_end); self.ask_soft = false; self.view = View::Collapsed; self.left_at = None; }
                else { ctx.request_repaint_after(Duration::from_millis(50)); }
            }
            let dragging = ctx.input(|i| !i.raw.hovered_files.is_empty());
            if (matches!(self.view, View::Peek | View::Timer | View::Agenda | View::Mirror | View::Settings | View::Activity) || (self.view == View::Summary && self.entered)
                || (self.view == View::Remind && self.m.remind_text.is_empty()) || (self.view == View::Shelf && !dragging) || (self.view == View::Launcher && self.x.launch_q.is_empty())
                || (self.view == View::Clips && !self.clips.has_target() && self.clip_q.is_empty())) && !self.x.hidden
                && (self.entered || self.shown.1.elapsed() > Duration::from_millis(2500)) {
                let l = *self.left_at.get_or_insert_with(Instant::now);
                if l.elapsed() > Duration::from_millis(400) { self.view = View::Collapsed; self.left_at = None; }
                else { ctx.request_repaint_after(Duration::from_millis(50)); }
            }
        }
        if self.shown.0 != self.view { self.shown = (self.view, Instant::now()); self.entered = in_final; }
        // juste après l'ouverture, les clics sont ignorés : un clic destiné à la fenêtre dessous
        // ne doit jamais tomber sur ⏯ ou sur un bouton qui vient d'apparaître sous le curseur
        if self.shown.1.elapsed() < Duration::from_millis(500) {
            ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::PointerButton { .. })));
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        if !moving_mode { self.gestures(root, shape, inside); } else { self.x.press_reset(); }
        self.tab_keys(&ctx, inside);
        paint_notch(root.painter(), shape);
        self.attention_outline(root.painter(), shape, 1.0);

        // le contenu arrive en fondu quand la forme approche de sa taille
        let settle = 1.0 - ((t.x - w).abs() / 70.0 + (t.y - h).abs() / 36.0).min(1.0);
        // dans la question, la liste qui s'ouvre ou se ferme change seulement la hauteur : le contenu reste affiché
        // (la forme le dévoile en grandissant). Le masquer ferait perdre le focus au champ, donc les lettres tapées.
        let settle = if self.view == View::Ask && self.shown.1.elapsed() > Duration::from_millis(450) { 1.0 } else { settle };
        let pad = if self.view == View::Collapsed { vec2(16.0, 0.0) } else { vec2(22.0, 12.0) };
        let inner = Rect::from_min_max(shape.min + pad, shape.max - pad);
        let mut child = root.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_opacity(settle * settle);
        child.set_clip_rect(shape);
        // pendant le déplacement, les boutons sous le voile ne réagissent pas
        if moving_mode { child.disable(); }
        let measure = matches!(self.view, View::Peek | View::Timer | View::Activity | View::Breathe);
        if settle > 0.05 || measure {
            let top = child.cursor().top();
            if design::is_tab(self.view) { self.tab_strip(&mut child); }
            match self.view {
                View::Collapsed => self.collapsed(&mut child),
                View::Peek => {
                    // trop de cartes pour la fenêtre : l'accueil défile au lieu d'être coupé
                    let room = WIN.y - 2.0 - 24.0 - (child.cursor().top() - top);
                    // zone à la hauteur permise (et non à celle, encore petite, de la forme qui s'anime)
                    let r = Rect::from_min_size(child.cursor().min, vec2(child.available_width(), room.max(80.0)));
                    child.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
                        egui::ScrollArea::vertical().id_salt("accueil-defile").max_height(room.max(80.0)).auto_shrink([false, true])
                            .show(ui, |ui| self.home(ui));
                    });
                }
                View::Timer => self.timer_tab(&mut child),
                View::PomoEnd => self.pomo_end_view(&mut child),
                View::Ask => self.ask(&mut child),
                View::Tasks => self.tasks(&mut child),
                View::Meeting => self.meeting(&mut child),
                View::Notes => self.notes_view(&mut child),
                View::Clips => self.clips_view(&mut child),
                View::Agenda => self.agenda_view(&mut child),
                View::Shelf => self.shelf_view(&mut child),
                View::Launcher => self.launcher_view(&mut child),
                View::Mirror => self.mirror_view(&mut child),
                View::Settings => self.settings_view(&mut child),
                View::Remind => self.remind_view(&mut child),
                View::Summary => self.summary_view(&mut child),
                View::NewTask => self.new_task_view(&mut child),
                View::Reminder => self.reminder_view(&mut child),
                View::Guide => self.guide_view(&mut child),
                View::Review => self.review_view(&mut child),
                View::Activity => self.activity_view(&mut child),
                View::Breathe => self.breathe_view(&mut child),
                View::Health => self.health_view(&mut child),
            }
            if measure { self.m.measured = Some((self.view, child.min_rect().bottom() - top)); }
        }
        self.inline_toast(&ctx, shape);
        self.move_overlay(&ctx, root.painter(), shape);
        self.day_line(&root.painter().with_clip_rect(shape), shape);
        hand_cursor(&ctx);

        let playing = self.music().is_some_and(|m| m.playing) || self.focus.run.is_some();
        if moving || settle < 1.0 { ctx.request_repaint(); }
        else if playing && self.view != View::Ask { ctx.request_repaint_after(Duration::from_millis(if self.cfg.calm { 250 } else { 60 })); }
        else { ctx.request_repaint_after(Duration::from_millis(if self.cfg.calm { 1500 } else { 500 })); }
    }
}

impl App {
    fn collapsed(&mut self, ui: &mut egui::Ui) {
        if let Some((icon, v, c)) = self.hud() { self.hud_view(ui, icon, v, c); return; }
        if let Some(t) = &self.toast && t.icon == Some(Icon::Bolt) {
            let (text, color, age) = (t.text.clone(), t.color, t.born.elapsed().as_secs_f32());
            self.charge_badge(ui, &text, color, age);
            return;
        }
        if let Some(t) = &self.toast && let Some(icon) = t.icon {
            let (text, color, age) = (t.text.clone(), t.color, t.born.elapsed().as_secs_f32());
            ui.horizontal_centered(|ui| {
                // badge : surgit avec un léger dépassement (courbe « back-out »), comme les icônes de l'île dynamique
                let pop = back_out(((age - 0.18) / 0.42).clamp(0.0, 1.0));
                let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), egui::Sense::hover());
                let p = ui.painter();
                // halo qui s'élargit et s'efface une fois
                let wave = ((age - 0.25) / 0.7).clamp(0.0, 1.0);
                if wave > 0.0 && wave < 1.0 { p.circle_stroke(r.center(), 13.0 + 10.0 * wave, Stroke::new(2.0, color.gamma_multiply(0.6 * (1.0 - wave)))); }
                p.circle_filled(r.center(), 13.0 * pop, color.gamma_multiply(0.22 + 0.1 * pop.min(1.0)));
                match extras::ringing(age).filter(|_| icon == Icon::Alarm) {
                    Some((tilt, ring, _)) => icons::alarm(p, Rect::from_center_size(r.center(), vec2(21.0, 21.0) * pop), color, tilt, ring),
                    // petites animations : le bonhomme s'étire, le café fume
                    None if icon == Icon::Stretch => ui::anim::stretch(p, Rect::from_center_size(r.center(), vec2(24.0, 24.0) * pop), age, color),
                    None if icon == Icon::Break => ui::anim::coffee(p, Rect::from_center_size(r.center(), vec2(22.0, 22.0) * pop), age, 0.0, color),
                    // appareil qui se connecte : petit dessin animé (souris qui bouge, touches qui s'allument…), anneau de batterie
                    None if ui::anim::kind_of(icon).is_some() || icon == Icon::Headset && self.x.dev_anim.is_some() => {
                        let (k, bat, on) = self.x.dev_anim.unwrap_or((ui::anim::kind_of(icon).unwrap_or(ui::devices::Kind::Headphones), None, true));
                        let t = if on && !self.cfg.calm { age - 0.18 } else { 10.0 };
                        // batterie faible : petit tremblement, deux fois
                        let shake = if bat.is_some_and(|b| b < 15) && on && (0.5..1.3).contains(&age) { ((age - 0.5) * 25.0).sin() * 2.0 } else { 0.0 };
                        let ir = Rect::from_center_size(r.center() + vec2(shake, 0.0), vec2(18.0, 18.0) * pop);
                        ui::anim::device(p, ir, k, t.max(0.0), color, bat);
                        if let (Some(b), true) = (bat, on) { ui::anim::battery_ring(p, r.center(), 15.5, b, (age - 0.4).max(0.0)); }
                    }
                    None => icons::paint(p, Rect::from_center_size(r.center(), vec2(14.0, 14.0) * pop), icon, color),
                }
                if icon == Icon::Check && self.m.confetti.is_some_and(|c| c.elapsed() < Duration::from_secs(20)) { ui::anim::confetti(&p.with_clip_rect(ui.ctx().content_rect()), r.center(), age - 0.2, &[pal().ok, pal().warn, pal().pink, pal().accent, design::peach()]); }
                // texte : glisse de la gauche en fondu, juste après le badge
                let k = smooth(((age - 0.32) / 0.35).clamp(0.0, 1.0));
                ui.add_space(6.0 - 14.0 * (1.0 - k));
                ui.scope(|ui| { ui.set_opacity(k); ui.label(rt(text).font(bold(14.0)).color(INK)); });
            });
            if age < 1.3 || (age < 3.4 && ui::anim::kind_of(icon).is_some() && !self.cfg.calm) || matches!(icon, Icon::Alarm | Icon::Stretch | Icon::Break) || (icon == Icon::Check && self.m.confetti.is_some() && age < 2.0) { ui.ctx().request_repaint(); }
            return;
        }
        if let Some(t) = &self.toast {
            let (text, color) = (t.text.clone(), t.color);
            ui.horizontal_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, color);
                ui.label(rt(text).font(reg(13.5)).color(INK));
            });
            return;
        }
        if let Some(r) = self.paint_minis(ui) {
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::top_down(egui::Align::Min)));
            self.collapsed_main(&mut c);
            return;
        }
        self.collapsed_main(ui);
    }

    /// Activité principale de l'encoche repliée.
    fn collapsed_main(&mut self, ui: &mut egui::Ui) {
        if self.rec_collapsed(ui) { return; }
        if self.call_collapsed(ui) { return; }
        if self.pomo_collapsed(ui) { return; }
        if let Some(end) = self.ask_waiting {
            let mins = ((end.max(now_ms()) - self.sched.since) / 60_000).max(1);
            ui.horizontal_centered(|ui| {
                let (d, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
                let pulse = 0.55 + 0.45 * (ui.input(|i| i.time) as f32 * 2.0).sin().abs();
                ui.painter().circle_filled(d.center(), 4.5, pal().accent.gamma_multiply(pulse));
                ui.label(rt("À noter").font(reg(13.0)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(rt(format!("{mins} min")).font(bold(13.0)).color(pal().accent)); });
            });
            ui.ctx().request_repaint_after(Duration::from_millis(80));
            return;
        }
        if self.m.nudge.is_some() && !self.working && let Some((_, task)) = self.code_hint() {
            ui.horizontal_centered(|ui| {
                let (d, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
                ui.painter().circle_filled(d.center(), 4.0, pal().accent.gamma_multiply(0.8));
                ui.label(rt(short(&task, 24)).font(reg(13.0)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(rt("Commencer ?").font(bold(12.5)).color(pal().accent)); });
            });
            return;
        }
        if let Some(r) = self.focus.run.clone() {
            let n = now_ms();
            let el = self.focus.elapsed_ms(n);
            let paused = self.focus.is_paused();
            // temps affiché et part restante : Pomodoro, objectif, ou chrono libre (une heure par tour)
            let (time, left) = match (self.m.pomo.as_ref().filter(|p| p.phase == perch::worklog::pomodoro::Phase::Work), r.goal_min) {
                (Some(p), _) => (mmss(p.left_ms(n) as f64 / 1000.0), 1.0 - p.frac(n)),
                (None, Some(g)) => { let g = g as i64 * 60_000; (mmss((g - el).max(0) as f64 / 1000.0), 1.0 - el as f32 / g as f32) }
                (None, None) => (mmss(el as f64 / 1000.0), (el % 3_600_000) as f32 / 3_600_000.0),
            };
            let col = if paused { SUB } else { design::peach() };
            // façon île dynamique : anneau à gauche, grand temps orange à droite
            ui.horizontal_centered(|ui| {
                let (b, _) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
                ui::anim::ring(ui.painter(), b.center(), 7.5, left, col);
                ui.add_space(2.0);
                ui.label(rt(short(&r.text, 22)).font(reg(13.0)).color(SUB));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(rt(if paused { "en pause".to_string() } else { time }).font(bold(17.0)).color(col));
                });
            });
            return;
        }
        if let Some(m) = self.soon() {
            let until = (m.start - now_ms()) / 60_000;
            ui.horizontal_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                let n = now_ms();
                // pendant la réunion, un anneau se remplit au fil du temps
                if m.start <= n { design::meeting_ring(ui.painter(), r.center(), 6.5, (n - m.start) as f32 / (m.end - m.start).max(1) as f32); }
                else { icons::paint(ui.painter(), r, Icon::Calendar, pal().accent); }
                ui.label(rt(short(&m.title, 24)).font(reg(13.0)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(rt(if until > 0 { format!("dans {until} min") } else { format!("reste {} min", (m.end - n) / 60_000 + 1) }).font(bold(12.5)).color(pal().accent));
                });
            });
            return;
        }
        if self.download_collapsed(ui) { return; }
        if self.pipe_collapsed(ui) { return; }
        if self.net_collapsed(ui) { return; }
        // ne pas déranger : la lune violette des modes de concentration
        if self.dnd_on() && self.music().is_none_or(|m| !m.playing) {
            let until = self.m.dnd_until;
            ui.horizontal_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
                icons::paint(ui.painter(), r.shrink(2.0), Icon::Moon, ui::anim::FOCUS);
                ui.label(rt("Ne pas déranger").font(reg(13.0)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(rt(format!("{} {}", tr("jusqu'à"), hm(until))).font(bold(13.5)).color(ui::anim::FOCUS));
                });
            });
            return;
        }
        let media = self.music().filter(|m| m.playing);
        let art = media.as_ref().and_then(|m| self.art_texture(ui.ctx(), m));
        let mc = self.music_color(pal().pink);
        let frac = self.frac();
        let paused = self.paused() || !self.working;
        // arrondi au supérieur : 20 min pile reste « 20 min », sans clignoter avec 19
        let mins = ((self.next_at() - now_ms() + 59_999) / 60_000).max(0);
        ui.horizontal_centered(|ui| {
            match (&media, art) {
                (Some(_), Some(tex)) => { ui.add(egui::Image::new(&tex).fit_to_exact_size(vec2(20.0, 20.0)).corner_radius(5)); }
                // hors mode travail : une invitation, pas un anneau vide
                _ if !self.working => { let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover()); icons::paint(ui.painter(), r.shrink(3.0), Icon::Play, SUB); }
                _ => { ring(ui, 18.0, frac, if paused { FAINT } else { pal().accent }); }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                match &media {
                    Some(m) => bars(ui, m.playing, 14.0, mc),
                    None => { ui.label(rt(if !self.working { "Commencer".to_string() } else if paused { "pause".to_string() } else { format!("{mins} min") }).font(reg(12.5)).color(SUB)); }
                }
                if let Some(b) = self.battery.filter(|b| !b.charging && b.percent <= 20) { ui.label(rt(format!("{} %", b.percent)).font(bold(12.5)).color(pal().warn)); }
                self.privacy_dots(ui);
            });
        });
    }

    /// Bloc « question » : anneau, prochaine échéance, actions, barre fine.
    fn worklog_block(&mut self, ui: &mut egui::Ui, compact: bool) {
        let big = if compact { 15.0 } else { 16.0 };
        if !self.working {
            let hint = self.code_hint();
            ui.horizontal(|ui| {
                ring(ui, if compact { 22.0 } else { 34.0 }, 0.0, FAINT);
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(rt("Pas en train de travailler").font(bold(big)));
                    match &hint {
                        Some((place, task)) => { ui.label(rt(format!("{place} · {}", short(task, 34))).font(reg(12.5)).color(SUB)); }
                        None => { ui.label(rt("Aucune question tant que tu n'as pas commencé").font(reg(12.5)).color(SUB)); }
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let tip = format!("ensuite une question toutes les {} min", self.cfg.interval_min);
                    match &hint {
                        // ce qu'on code : un clic suffit ; « … » pour une autre tâche
                        Some((_, task)) => {
                            let k = task.split_whitespace().next().filter(|k| perch::worklog::plan::is_key(k)).unwrap_or_else(|| task.split(" · ").next().unwrap_or(task));
                            if pill(ui, &format!("▶  Commencer sur {}", short(k, 18)), true, true).hover_tr(format!("Tâche : {task} ; {tip}")).clicked() { self.start_on_code(); }
                            if icons::button(ui, Icon::Edit, 15.0, "Une autre tâche…").clicked() { self.ask_task(more::After::Work); }
                        }
                        None => if pill(ui, "▶  Commencer", true, true).hover_tr(format!("Choisis ta tâche ; {tip}")).clicked() { self.ask_task(more::After::Work); },
                    }
                });
            });
            return;
        }
        let paused = self.paused();
        let n = self.planned().iter().filter(|t| !t.done).count();
        ui.horizontal(|ui| {
            if paused {
                // en pause : un café qui fume ; un clic fait tourbillonner la vapeur
                let d = if compact { 22.0 } else { 34.0 };
                let (r, resp) = ui.allocate_exact_size(vec2(d, d), egui::Sense::click());
                if resp.clicked() { self.m.coffee_click = Some(Instant::now()); }
                let sw = self.m.coffee_click.map(|c| (1.0 - c.elapsed().as_secs_f32() / 1.8).max(0.0)).unwrap_or(0.0);
                ui::anim::coffee(ui.painter(), r, self.m.anim_t(), sw * sw, pal().warn);
                ui.ctx().request_repaint_after(Duration::from_millis(33));
            } else { ring(ui, if compact { 22.0 } else { 34.0 }, self.frac(), pal().accent); }
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                // la tâche en cours est le titre ; un clic pour en changer
                let task = self.focus.current.clone();
                let l = ui.add(egui::Label::new(rt(short(task.as_deref().unwrap_or("Choisir une tâche…"), 34)).font(bold(big))
                    .color(if task.is_some() { INK } else { pal().accent })).sense(egui::Sense::click())).hover_tr("Changer de tâche");
                if l.clicked() { self.ask_task(more::After::Nothing); }
                let mut sub = if self.focus.run.is_some() { "Question suspendue pendant le minuteur".to_string() }
                    else if paused { format!("En pause jusqu'à {}", hm(self.sched.paused_until)) } else { format!("Depuis {} · question à {}", hm(self.sched.since), hm(self.next_at())) };
                let left = self.ticket_left();
                if !compact && n > 0 { sub += &format!(" · {n} tâche{} prévue{}", if n > 1 { "s" } else { "" }, if n > 1 { "s" } else { "" }); }
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.label(rt(sub).font(reg(12.5)).color(SUB));
                    if let Some((t, over)) = left { ui.label(rt(format!(" · {t}")).font(reg(12.5)).color(if over { pal().warn } else { SUB })); }
                });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let s = if compact { 15.0 } else { 18.0 };
                if pill(ui, "■  Arrêter", false, true).hover_tr("Fin du travail : plus de question (on te demande la dernière période)").clicked() { self.set_working(false); }
                if paused {
                    if icons::button(ui, Icon::Play, s, "Reprendre").clicked() {
                        self.sched.paused_until = 0; self.sched.since = now_ms();
                        self.island(Icon::Play, format!("C'est reparti · question à {}", hm(self.next_at())), pal().accent);
                    }
                } else if icons::button(ui, Icon::Break, s, "Pause d'une heure").clicked() {
                    self.sched.paused_until = now_ms() + 3_600_000;
                    self.island(Icon::Break, format!("En pause · reprise à {}", hm(self.sched.paused_until)), pal().warn);
                }
                if icons::button(ui, Icon::Edit, s, "Noter maintenant").clicked() { self.open_ask(now_ms()); }
                if n > 0 && icons::button(ui, Icon::List, s, "Tâches prévues aujourd'hui").clicked() { self.view = View::Tasks; }
            });
        });
        if !compact {
            ui.add_space(8.0);
            let w = ui.available_width();
            progress(ui, self.frac(), if paused { FAINT } else { pal().accent }, w);
            ui.horizontal(|ui| {
                ui.label(rt(hm(self.sched.since)).font(reg(11.5)).color(FAINT));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(rt(hm(self.next_at())).font(reg(11.5)).color(FAINT)); });
            });
        }
    }

    /// Tâche en cours et minuteur.
    fn focus_block(&mut self, ui: &mut egui::Ui) {
        if self.pomo_block(ui) { return; }
        if self.focus.run.is_some() { self.live_timer(ui); return; }
        let running = self.focus.run.clone();
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), egui::Sense::hover());
            icons::paint(ui.painter(), r, Icon::Target, if running.is_some() { pal().pink } else { SUB });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(rt(if running.is_some() { "Minuteur" } else { "Tâche en cours" }).font(reg(11.5)).color(SUB));
                match running.as_ref().map(|r| r.text.clone()).or_else(|| self.focus.current.clone()) {
                    Some(t) => { ui.label(rt(short(&t, 36)).font(bold(15.0))); }
                    None => {
                        // pas de tâche : un clic ouvre « Sur quoi vas-tu travailler ? » tout de suite
                        let l = ui.add(egui::Label::new(rt("Choisir une tâche…").font(reg(14.0)).color(pal().accent)).sense(egui::Sense::click()));
                        if l.clicked() { self.ask_task(more::After::Nothing); }
                    }
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if running.is_some() {
                    if icons::button(ui, Icon::Stop, 18.0, "Arrêter et enregistrer").clicked() { self.stop_run(); }
                    ui.label(rt(mmss(self.focus.elapsed_ms(now_ms()) as f64 / 1000.0)).font(bold(20.0)).color(pal().pink));
                } else {
                    if icons::button(ui, Icon::Play, 18.0, "Démarrer le minuteur").clicked() { self.start_run(None); }
                    for g in [50u32, 25] {
                        if ui.add(egui::Button::new(rt(format!("{g}")).font(reg(12.5))).fill(FIELD).corner_radius(12)).hover_tr(format!("Session de {g} min")).clicked() { self.start_run(Some(g)); }
                    }
                }
            });
        });
    }




    /// Réunions d'aujourd'hui (connues par le planner), dans l'ordre.
    fn header(&mut self, ui: &mut egui::Ui, title: &str, sub: &str) {
        ui.horizontal(|ui| {
            if icons::button(ui, Icon::Back, 14.0, "Retour").clicked() { self.view = View::Peek; }
            ui.label(rt(title).font(bold(17.0)));
            ui.label(rt(sub).font(reg(12.5)).color(SUB));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icons::button(ui, Icon::Close, 13.0, "Fermer (Échap)").clicked() { self.view = View::Collapsed; }
            });
        });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) { self.view = View::Collapsed; }
    }

    fn notes_view(&mut self, ui: &mut egui::Ui) {
        self.header(ui, "Notes", if self.cfg.notes_md { "gardées sur ce PC · copiées dans le fichier du jour (Markdown)" } else { "gardées sur ce PC" });
        if self.cfg.notes_md {
            let day = perch::worklog::notes::markdown_dir().join(format!("{}.md", Local::now().format("%Y-%m-%d")));
            ui.horizontal(|ui| {
                let l = ui.add(egui::Label::new(rt(if day.exists() { "Ouvrir le fichier du jour ›" } else { "Le fichier du jour sera créé à la première note" }).font(bold(12.0))
                    .color(if day.exists() { pal().accent } else { FAINT })).sense(egui::Sense::click()));
                if day.exists() && l.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { ui::files::open(&day); }
                if day.exists() && ui.add(egui::Label::new(rt("Dossier").font(reg(12.0)).color(SUB)).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { ui::files::reveal(&day); }
            });
        }
        ui.add_space(4.0);
        let r = ui.add(egui::TextEdit::singleline(&mut self.note_text).hint_text(rt("Une idée, un truc à ne pas oublier… (Entrée)").color(FAINT))
            .font(reg(15.0)).desired_width(f32::INFINITY).margin(vec2(12.0, 8.0)));
        if self.want_focus { r.request_focus(); self.want_focus = false; ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus); }
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.note_text.trim().is_empty() {
            let t = std::mem::take(&mut self.note_text);
            match self.notes.add(now_ms(), &t) { Ok(_) => {} Err(e) => self.toast(format!("Note non enregistrée : {e}"), pal().warn, 4.0) }
            if self.cfg.notes_md && let Err(e) = perch::worklog::notes::append_markdown(&perch::worklog::notes::markdown_dir(), now_ms(), &t) {
                self.toast(format!("Fichier du jour : {e}"), pal().warn, 4.0);
            }
            r.request_focus();
        }
        ui.add_space(4.0);
        let list = self.notes.list();
        if list.is_empty() { ui.label(rt("Aucune note. Tape et Entrée : elle reste ici jusqu'à ce que tu la coches.").font(reg(13.0)).color(FAINT)); }
        for n in list.into_iter().take(5) {
            ui.horizontal(|ui| {
                if icons::button(ui, Icon::Circle, 14.0, "Fait : retirer la note").clicked() { let _ = self.notes.remove(n.id); self.push_undo(format!("{} : {}", tr("Note retirée"), short(&n.text, 30)), polish::UndoOp::Note { at: n.at, text: n.text.clone() }); }
                ui.label(rt(short(&n.text, 52)).font(reg(14.0))).hover_tr(&n.text);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::button(ui, Icon::Clip, 13.0, "Copier").clicked() && self.clips.copy(Paste::Text(n.text.clone()), false) { self.toast("Note copiée", pal().ok, 1.5); }
                    ui.label(rt(hm(n.at)).font(reg(11.5)).color(FAINT));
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
            ui.label(rt("Désactivé dans config.json (clipboard: false).").font(reg(13.0)).color(FAINT));
            return;
        }
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.clip_q).hint_text(rt("Rechercher…").color(FAINT))
                .font(reg(14.0)).desired_width(220.0).margin(vec2(10.0, 6.0)));
            if self.want_focus { r.request_focus(); self.want_focus = false; }
            if r.changed() { self.clip_sel = 0; }
            ui.add_space(4.0);
            for (f, label) in [(ClipFilter::All, "Tout"), (ClipFilter::Text, "Texte"), (ClipFilter::Images, "Images"), (ClipFilter::Pinned, "Épinglés")] {
                let on = self.clip_filter == f;
                let b = egui::Button::new(rt(label).font(reg(12.5)).color(if on { Color32::BLACK } else { SUB })).fill(if on { INK } else { FIELD }).corner_radius(13);
                if ui.add(b).clicked() { self.clip_filter = f; self.clip_sel = 0; }
            }
        });
        ui.add_space(4.0);
        let list = self.clips.store.lock().unwrap().view(&self.clip_q, self.clip_filter);
        if list.is_empty() {
            ui.label(rt(if self.clip_q.is_empty() { "Rien encore : copie un texte ou fais une capture (Win+Maj+S), il apparaîtra ici." } else { "Aucun résultat." }).font(reg(13.0)).color(FAINT));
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
                                None => { ui.label(rt("🖼").font(reg(20.0))); }
                            }
                            ui.vertical(|ui| {
                                ui.add_space(10.0);
                                ui.label(rt("Image").font(bold(14.0)));
                                ui.label(rt(format!("{w} × {h}")).font(reg(12.0)).color(SUB));
                            });
                        }
                        ClipData::Text { text } => {
                            let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
                            let lines = text.lines().count();
                            ui.label(rt(short(&one, 58)).font(reg(14.0))).hover_tr(short(text, 600));
                            if lines > 1 { ui.label(rt(format!("{lines} lignes")).font(reg(11.5)).color(FAINT)); }
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if icons::button(ui, Icon::Close, 10.0, "Retirer").clicked() { del = Some(c.id); }
                        let pin_tip = if c.pinned { "Désépingler" } else { "Épingler (gardé, jamais effacé)" };
                        if icons::button(ui, Icon::Target, 13.0, pin_tip).clicked() { pin = Some((c.id, !c.pinned)); }
                        if c.pinned { ui.label(rt("épinglé").font(reg(11.5)).color(pal().accent)); }
                        else { ui.label(rt(ago(now - c.at)).font(reg(11.5)).color(FAINT)); }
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
            if self.clips.copy(what, paste) { self.toast(if paste { format!("Collé · {label}") } else { format!("Copié · {label}") }, pal().ok, 1.5); self.view = View::Collapsed; }
            else { self.toast("Copie impossible", pal().warn, 2.0); }
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(rt(format!("{n} élément{} · ↑↓ puis Entrée", if n > 1 { "s" } else { "" })).font(reg(11.5)).color(FAINT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if pill(ui, "Tout effacer (sauf épinglés)", false, true).clicked() { self.clips.store.lock().unwrap().clear(); self.thumbs.clear(); }
            });
        });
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
                    bars(&mut ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(r.center(), vec2(26.0, 22.0)))), m.playing, 22.0, self.music_color(pal().pink));
                }
            }
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.add_space(8.0);
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(rt(short(&m.title, 34)).font(bold(16.0)));
                let sub: Vec<&str> = [m.artist.as_str(), m.app.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
                ui.label(rt(short(&sub.join(" · "), 44)).font(reg(13.5)).color(SUB));
            });
            let mc = self.music_color(SUB);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| bars(ui, m.playing, 18.0, mc));
        });
        self.lyric_line(ui, &m);
        ui.add_space(6.0);
        let pos = m.position(now_ms());
        ui.horizontal(|ui| {
            ui.label(rt(mmss(pos)).font(reg(11.5)).color(SUB));
            let w = ui.available_width() - 44.0;
            progress(ui, if m.dur > 0.0 { (pos / m.dur) as f32 } else { 0.0 }, pal().accent, w.max(40.0));
            ui.label(rt(if m.dur > 0.0 { format!("-{}", mmss(m.dur - pos)) } else { String::new() }).font(reg(11.5)).color(SUB));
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
        let Some((m, born)) = self.meeting_card.clone() else { self.view = View::Collapsed; return };
        let age = born.elapsed().as_secs_f32();
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), egui::Sense::hover());
            // la page d'hier s'envole (0,2–0,8 s), puis un petit saut toutes les 4 s avec une onde
            let flip = smooth(((age - 0.2) / 0.6).clamp(0.0, 1.0));
            let beat = ((age - 0.25).max(0.0) % 4.0) / 0.5;
            let hop = if beat < 1.0 { (beat * std::f32::consts::PI).sin() * 5.0 } else { 0.0 };
            let p = ui.painter();
            if beat < 1.6 { let w = beat / 1.6; p.circle_stroke(r.center(), 20.0 + 14.0 * w, Stroke::new(2.0, pal().accent.gamma_multiply(0.7 * (1.0 - w)))); }
            let (day, month) = day_month(m.start);
            icons::calendar_day(p, r.translate(vec2(0.0, -hop)), pal().accent, day, month, flip);
            ui.ctx().request_repaint();
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(rt(format!("C'est l'heure · {} – {}", hm(m.start), hm(m.end))).font(reg(12.5)).color(SUB));
                ui.label(rt(short(&m.title, 34)).font(bold(17.0)));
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
            ui.label(rt("Sur quoi as-tu travaillé ?").font(bold(17.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(rt(format!("{} → {} · {mins} min", hm(self.sched.since), hm(self.ask_end))).font(reg(13.0)).color(SUB));
            });
        });
        ui.add_space(6.0);
        // Sélecteur de ticket (tickets Jira envoyés par le planner) : on tape la clé ou des mots du titre et la liste
        // se filtre ; champ vide, ↓ ou « Mes tickets » montre toute la liste. Les touches sont prises avant le champ,
        // sinon Entrée l'enverrait et Tab ferait passer le focus au bouton suivant.
        let chosen = self.plans.chosen(&self.text);
        let typing = !self.text.trim().is_empty();
        let tickets = self.plans.has_tickets();
        let show_list = tickets && chosen.is_none() && !self.list_hidden && (typing || self.list_open);
        let list = if show_list { self.plans.suggest(&self.text, 60) } else { vec![] };
        self.sugg_sel = self.sugg_sel.min(list.len().saturating_sub(1));
        let (mut accept, mut keep_text, mut moved) = (None::<usize>, false, false);
        ui.input_mut(|i| {
            if i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter) { keep_text = true; }
            if !list.is_empty() {
                let n = list.len();
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) { self.sugg_sel = (self.sugg_sel + 1) % n; moved = true; }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) { self.sugg_sel = (self.sugg_sel + n - 1) % n; moved = true; }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::Tab) || i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) { accept = Some(self.sugg_sel); }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) { self.list_hidden = true; self.list_open = false; }
            } else if tickets && chosen.is_none() && i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                self.list_open = true; self.list_hidden = false; self.sugg_sel = 0;
            }
        });
        let hint = if tickets { "Clé ou titre d'un ticket (↓ : tous mes tickets), ou texte libre" } else { "ABC-123 revue de la MR, ou texte libre" };
        let r = ui.add(egui::TextEdit::singleline(&mut self.text).hint_text(rt(hint).color(FAINT))
            .font(reg(15.0)).desired_width(f32::INFINITY).margin(vec2(12.0, 8.0)));
        if r.changed() { self.sugg_sel = 0; self.list_hidden = false; self.ask_soft = false; }
        // le champ prend le focus une fois ; la fenêtre ne vole pas le clavier : elle le prend quand on survole l'encoche
        if self.want_focus { r.request_focus(); self.want_focus = false; }
        let enter = keep_text || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        ui.add_space(4.0);

        let mut pick: Option<String> = None;
        if let Some(t) = &chosen {
            // ticket choisi : son titre et son suivi du temps, pour vérifier d'un coup d'œil
            ui.horizontal(|ui| {
                let (d, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                icons::paint(ui.painter(), d.shrink(2.0), Icon::Check, pal().ok);
                ui.label(rt(&t.key).font(bold(12.5)).color(SUB));
                ui.label(rt(short(&t.summary, 44)).font(reg(13.0)).color(INK));
                if let Some((b, c)) = est_badge(t) {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(rt(b).font(bold(12.0)).color(c)); });
                }
            });
            self.ask_below = 28.0;
        } else if !list.is_empty() {
            let w = ui.available_width();
            egui::ScrollArea::vertical().id_salt("tickets").max_height(ROWS as f32 * ROW_H).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (i, t) in list.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(vec2(w - 8.0, ROW_H), egui::Sense::click());
                    let sel = i == self.sugg_sel;
                    let p = ui.painter();
                    if sel || resp.hovered() {
                        p.rect_filled(rect.shrink2(vec2(0.0, 1.5)), 8.0, if sel { Color32::from_rgb(34, 44, 56) } else { FIELD });
                    }
                    let y = rect.center().y;
                    p.text(pos2(rect.left() + 10.0, y), egui::Align2::LEFT_CENTER, &t.key, bold(12.5), if sel { pal().accent } else { SUB });
                    let badge = est_badge(t);
                    let room = if badge.is_some() { 36 } else { 46 };
                    p.text(pos2(rect.left() + 118.0, y), egui::Align2::LEFT_CENTER, short(&t.summary, room), reg(13.5), INK);
                    if let Some((b, c)) = badge { p.text(pos2(rect.right() - 10.0, y), egui::Align2::RIGHT_CENTER, tr(b), bold(12.0), c); }
                    if sel && moved { resp.scroll_to_me(None); }
                    if resp.clicked() { accept = Some(i); }
                }
            });
            ui.label(rt("↑↓ choisir · Entrée ou clic : prendre ce ticket · Ctrl+Entrée : garder le texte · Échap : fermer").font(reg(11.0)).color(FAINT));
            self.ask_below = list.len().min(ROWS) as f32 * ROW_H + 24.0;
        } else {
            let planned: Vec<String> = self.planned().iter().filter(|t| !t.done).map(App::task_label).collect();
            let mut recent: Vec<String> = self.plans.meetings_between(self.sched.since, self.ask_end).into_iter().map(|m| format!("Réunion : {}", m.title)).collect();
            recent.extend(self.queue.recent_texts(&self.history, 6).into_iter().filter(|t| !planned.contains(t)));
            let mut open_list = false;
            egui::ScrollArea::horizontal().id_salt("chips").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().button_padding = vec2(10.0, 4.0);
                    if typing && !tickets {
                        ui.label(rt("Aucun ticket Jira reçu : ouvre le Worklog Planner, synchronise Jira, puis Perch → Tester").font(reg(11.5)).color(FAINT));
                        return;
                    }
                    for (k, mins) in self.detected(self.sched.since) {
                        let label = self.key_label(&k);
                        if ui.add(egui::Button::new(rt(format!("◎ {} · {mins} min", short(&label, 30))).font(bold(12.5)).color(Color32::WHITE)).fill(pal().accent.gamma_multiply(0.55)).corner_radius(14)).clicked() { pick = Some(label); }
                    }
                    if tickets && ui.add(egui::Button::new(rt("☰  Mes tickets").font(bold(12.5))).fill(Color32::from_rgb(34, 44, 56)).corner_radius(14)).clicked() { open_list = true; }
                    for t in &planned {
                        if ui.add(egui::Button::new(rt(short(t, 34)).font(reg(12.5))).fill(Color32::from_rgb(30, 38, 48)).corner_radius(14)).clicked() { pick = Some(t.clone()); }
                    }
                    for t in &recent {
                        if ui.add(egui::Button::new(rt(short(t, 30)).font(reg(12.5)).color(SUB)).fill(FIELD).corner_radius(14)).clicked() { pick = Some(t.clone()); }
                    }
                });
            });
            if open_list { self.list_open = true; self.list_hidden = false; self.sugg_sel = 0; self.want_focus = true; }
            self.ask_below = 34.0;
        }
        if let Some(t) = pick { self.text = t; self.list_hidden = true; self.want_focus = true; }
        if let Some(t) = accept.and_then(|i| list.get(i)) {
            // « CLÉ » puis un espace, curseur à la fin : il reste à écrire ce qu'on a fait (ou Entrée tout de suite)
            self.text = format!("{} ", t.key);
            self.sugg_sel = 0; self.list_open = false;
            if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), r.id) {
                let end = egui::text::CCursor::new(self.text.chars().count());
                st.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
                st.store(ui.ctx(), r.id);
            }
            r.request_focus();
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let save = pill(ui, "Enregistrer", true, !self.text.trim().is_empty()).clicked();
            let same = !self.last_answer.is_empty() && pill(ui, "Même chose", false, true).clicked();
            let skip = pill(ui, "Ignorer", false, true).hover_tr("Rien à noter pour cette période").clicked();
            let off = pill(ui, "Pas du travail", false, true).hover_tr("Rien à noter, et pas de question pendant 1 h").clicked();
            if (save || enter) && !self.text.trim().is_empty() { let t = self.text.clone(); self.answer(Some(t)); }
            else if same { let t = self.last_answer.clone(); self.answer(Some(t)); }
            else if off {
                self.answer(None);
                self.sched.paused_until = now_ms() + 3_600_000;
                self.island(Icon::Pause, format!("Pas de question avant {}", hm(self.sched.paused_until)), pal().warn);
            }
            else if skip || esc { self.answer(None); }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { 
                let n = self.plans.ticket_count();
                let st = if n > 0 { format!("{n} tickets Jira · {}", self.status) } else { self.status.clone() };
                ui.label(rt(st).font(reg(11.5)).color(FAINT));
            });
        });
    }

    fn tasks(&mut self, ui: &mut egui::Ui) {
        let list = self.planned();
        let left = list.iter().filter(|t| !t.done).count();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(rt("Aujourd'hui").font(bold(17.0)));
                ui.label(rt(format!("{left} à faire sur {} · clique une tâche pour la mettre en cours", list.len())).font(reg(13.0)).color(SUB));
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
                icons::paint(ui.painter(), r, if t.done { Icon::Check } else { Icon::Circle }, if t.done { pal().ok } else { SUB });
                if !t.key.starts_with('@') { ui.label(rt(&t.key).font(bold(13.5)).color(if t.done { FAINT } else { pal().accent })); }
                let s = rt(short(&t.summary, 44)).font(reg(14.0));
                ui.label(if t.done { s.color(FAINT).strikethrough() } else { s });
                if let Some(sec) = t.sec {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(rt(format!("{}h{:02}", sec / 3600, (sec % 3600) / 60)).font(reg(13.0)).color(SUB));
                    });
                }
            }).response;
            let row = ui.interact(row.rect, ui.scope_id().with(("tache", &label)), egui::Sense::click());
            if row.hovered() { ui.painter().rect_filled(row.rect.expand2(vec2(8.0, 1.0)), 8, Color32::from_white_alpha(10)); }
            if row.clicked() && !t.done {
                self.focus.set_current(&label);
                self.toast(format!("En cours : {}", short(&label, 36)), pal().accent, 2.0);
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
    set_theme(&cfg.theme);
    ui::lang::set_lang(if cfg.english { "en" } else { "fr" });
    let queue = Queue::open(dir.join("queue.jsonl"));
    let plans = Plans::open(dir.join("plan.json"));
    let progress = perch::worklog::progress::Progress::default();
    let pairing = server::Pairing::new(&cfg.extension_id);
    let _ = pairui::PAIRING.set(pairing.clone());
    let status = match server::start(cfg.port, queue.clone(), plans.clone(), server::Opts { extension_id: cfg.extension_id.clone(), name: "Perch".into(), progress: progress.clone(), pairing }) {
        Ok(s) => format!("relève sur {}", s.addr),
        Err(e) => format!("port {} indisponible : {e}", cfg.port),
    };
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Perch").with_decorations(false).with_transparent(!cfg!(windows)).with_has_shadow(false)
            .with_always_on_top().with_taskbar(false).with_resizable(false).with_inner_size(WIN).with_position(pos2(400.0, 0.0)).with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native("Perch", opts, Box::new(move |cc| Ok(Box::new(App::new(cc, cfg, queue, plans, progress, status)))))
}

#[cfg(test)]
mod anim_tests {
    use super::*;
    #[test]
    fn pop_depasse_puis_revient() {
        assert_eq!(back_out(0.0).abs() < 1e-6, true);
        assert!((back_out(1.0) - 1.0).abs() < 1e-6);
        let max = (0..=100).map(|i| back_out(i as f32 / 100.0)).fold(0f32, f32::max);
        assert!(max > 1.05 && max < 1.15, "dépassement {max}");
        assert_eq!((smooth(0.0), smooth(1.0)), (0.0, 1.0));
    }
}
