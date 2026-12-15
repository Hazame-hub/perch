//! Perch (Windows Notch) — prototype du module « worklog ».
//! Une pastille en haut de l'écran ; toutes les N minutes elle s'ouvre et demande sur quoi tu as travaillé.
//! Les réponses vont dans une file locale que le Worklog Planner relève sur 127.0.0.1 (jamais Jira directement).
#![cfg_attr(windows, windows_subsystem = "windows")]

use chrono::{Local, TimeZone, Timelike};
use eframe::egui;
use std::time::Duration;
use perch::worklog::{config::{data_dir, Config}, plan::{Plans, Task}, queue::Queue, schedule::*, server};

const PILL: egui::Vec2 = egui::vec2(380.0, 40.0);
const ASK: egui::Vec2 = egui::vec2(520.0, 160.0);

fn now_ms() -> i64 { Local::now().timestamp_millis() }
fn hm(ms: i64) -> String { Local.timestamp_millis_opt(ms).single().map(|d| d.format("%H:%M").to_string()).unwrap_or_default() }
fn today() -> String { Local::now().format("%Y-%m-%d").to_string() }

/// Temps depuis le dernier geste clavier/souris (Windows) ; 0 ailleurs.
fn idle_ms() -> i64 {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::SystemInformation::GetTickCount;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
        let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if GetLastInputInfo(&mut li) != 0 { return GetTickCount().wrapping_sub(li.dwTime) as i64; }
    }
    0
}

#[derive(PartialEq)]
enum View { Pill, Ask, Tasks }

struct App {
    cfg: Config,
    queue: Queue,
    plans: Plans,
    sched: Schedule,
    view: View,
    /// Fin de la période demandée (dernier geste si l'on revient d'une absence).
    ask_end: i64,
    text: String,
    last_answer: String,
    history: Vec<String>,
    morning_shown: String,
    status: String,
    size: egui::Vec2,
}

impl App {
    fn new(cfg: Config, queue: Queue, plans: Plans, status: String) -> Self {
        Self { cfg, queue, plans, sched: Schedule::new(now_ms()), view: View::Pill, ask_end: 0, text: String::new(), last_answer: String::new(),
               history: Vec::new(), morning_shown: String::new(), status, size: egui::Vec2::ZERO }
    }
    fn ctx(&self) -> Ctx {
        let h = Local::now().hour();
        Ctx { now: now_ms(), idle_ms: idle_ms(), interval_ms: self.cfg.interval_min as i64 * 60_000,
              idle_reset_ms: self.cfg.idle_reset_min as i64 * 60_000, in_hours: h >= self.cfg.day_start_h && h < self.cfg.day_end_h }
    }
    fn tick(&mut self) {
        let c = self.ctx();
        match self.sched.tick(&c) {
            Action::Wait => {}
            Action::Reset { from } => self.sched.since = from,
            Action::Ask { .. } => { self.ask_end = self.sched.period_end(&c); self.sched.asking = true; self.text.clear(); self.view = View::Ask; }
        }
        // Rappel du matin : une fois par jour, au premier moment de la plage horaire, s'il y a des tâches prévues.
        let d = today();
        if c.in_hours && self.morning_shown != d && self.view == View::Pill {
            self.morning_shown = d.clone();
            if !self.plans.tasks(&d).is_empty() { self.view = View::Tasks; }
        }
    }
    /// Clôt la question. `text` vide = ignorer la période.
    fn answer(&mut self, text: Option<String>) {
        let now = now_ms();
        if let Some(t) = text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) {
            match self.queue.push(self.sched.since, self.ask_end, &t) {
                Ok(_) => self.status = format!("✓ {}–{} enregistré", hm(self.sched.since), hm(self.ask_end)),
                Err(e) => self.status = format!("⚠ {e}"),
            }
            self.history.retain(|h| !h.eq_ignore_ascii_case(&t));
            self.history.insert(0, t.clone());
            self.history.truncate(30);
            self.last_answer = t;
        }
        // la minute passée à répondre compte dans la période suivante, pas une longue absence
        self.sched.since = if now - self.ask_end < 5 * 60_000 { self.ask_end } else { now };
        self.sched.asking = false;
        self.view = View::Pill;
    }
    fn task_label(t: &Task) -> String {
        if t.key.starts_with('@') { t.summary.clone() } else { format!("{} {}", t.key, t.summary) }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] { [0.0, 0.0, 0.0, 0.0] }

    fn ui(&mut self, root: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        self.tick();
        ctx.request_repaint_after(Duration::from_secs(1));

        // taille et position : centré en haut de l'écran, comme une encoche
        let want = match self.view {
            View::Pill => PILL,
            View::Ask => ASK,
            View::Tasks => egui::vec2(ASK.x, 64.0 + 20.0 * self.plans.tasks(&today()).len().min(8) as f32),
        };
        if want != self.size {
            self.size = want;
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(want));
            if let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2((m.x - want.x) / 2.0, 0.0)));
            }
            if self.view != View::Pill { ctx.send_viewport_cmd(egui::ViewportCommand::Focus); }
        }

        let frame = egui::Frame::new().fill(egui::Color32::from_rgb(14, 15, 19)).corner_radius(egui::CornerRadius { nw: 0, ne: 0, sw: 18, se: 18 })
            .inner_margin(egui::Margin::symmetric(14, 8));
        egui::CentralPanel::default().frame(frame).show(root, |ui| {
            ui.visuals_mut().override_text_color = Some(egui::Color32::from_rgb(230, 232, 238));
            match self.view {
                View::Pill => self.pill(ui),
                View::Ask => self.ask(ui),
                View::Tasks => self.tasks(ui),
            }
        });
    }
}

impl App {
    fn pill(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            let next = self.sched.since + self.cfg.interval_min as i64 * 60_000;
            let paused = now_ms() < self.sched.paused_until;
            let label = if paused { format!("⏸ en pause jusqu'à {}", hm(self.sched.paused_until)) }
                        else { format!("◷ depuis {} · question à {}", hm(self.sched.since), hm(next)) };
            ui.label(egui::RichText::new(label).size(13.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("✎").on_hover_text("Répondre maintenant").clicked() {
                    self.ask_end = now_ms(); self.sched.asking = true; self.text.clear(); self.view = View::Ask;
                }
                let n = self.plans.tasks(&today()).iter().filter(|t| !t.done).count();
                if n > 0 && ui.small_button(format!("☰ {n}")).on_hover_text("Tâches prévues aujourd'hui").clicked() { self.view = View::Tasks; }
                if paused { if ui.small_button("▶").on_hover_text("Reprendre").clicked() { self.sched.paused_until = 0; self.sched.since = now_ms(); } }
                else if ui.small_button("⏸").on_hover_text("Pause 1 h").clicked() { self.sched.paused_until = now_ms() + 3_600_000; }
            });
        });
    }

    fn ask(&mut self, ui: &mut egui::Ui) {
        let mins = ((self.ask_end - self.sched.since) / 60_000).max(0);
        ui.label(egui::RichText::new(format!("{}–{} ({mins} min) · sur quoi as-tu travaillé ?", hm(self.sched.since), hm(self.ask_end))).strong().size(14.0));
        ui.add_space(4.0);
        let r = ui.add(egui::TextEdit::singleline(&mut self.text).hint_text("ABC-123 revue de la MR, ou texte libre").desired_width(f32::INFINITY));
        r.request_focus();
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));

        // choix rapides : tâches prévues du jour, puis réponses récentes
        let mut pick: Option<String> = None;
        let planned: Vec<String> = self.plans.tasks(&today()).iter().filter(|t| !t.done).map(App::task_label).collect();
        let recent: Vec<String> = self.queue.recent_texts(&self.history, 6).into_iter().filter(|t| !planned.contains(t)).collect();
        ui.add_space(4.0);
        egui::ScrollArea::vertical().max_height(48.0).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for t in &planned { if ui.button(egui::RichText::new(format!("☰ {t}")).size(12.0)).on_hover_text("Prévu aujourd'hui").clicked() { pick = Some(t.clone()); } }
                for t in &recent { if ui.button(egui::RichText::new(t).size(12.0)).clicked() { pick = Some(t.clone()); } }
            });
        });
        if let Some(t) = pick { self.text = t; }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let save = ui.add_enabled(!self.text.trim().is_empty(), egui::Button::new("Enregistrer ⏎")).clicked();
            let same = !self.last_answer.is_empty() && ui.button("Même chose").on_hover_text(&self.last_answer).clicked();
            let skip = ui.button("Ignorer").on_hover_text("Rien à saisir pour cette période (Échap)").clicked();
            if (save || enter) && !self.text.trim().is_empty() { let t = self.text.clone(); self.answer(Some(t)); }
            else if same { let t = self.last_answer.clone(); self.answer(Some(t)); }
            else if skip || esc { self.answer(None); }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(&self.status).size(11.0).weak());
            });
        });
    }

    fn tasks(&mut self, ui: &mut egui::Ui) {
        let d = today();
        ui.label(egui::RichText::new("Prévu aujourd'hui").strong().size(14.0));
        egui::ScrollArea::vertical().max_height(170.0).show(ui, |ui| {
            for t in self.plans.tasks(&d) {
                let dur = t.sec.map(|s| format!(" · {}h{:02}", s / 3600, (s % 3600) / 60)).unwrap_or_default();
                let txt = format!("{} {}{dur}", if t.done { "✓" } else { "○" }, App::task_label(&t));
                ui.label(if t.done { egui::RichText::new(txt).weak().strikethrough() } else { egui::RichText::new(txt) });
                if let Some(n) = t.note.filter(|n| !n.is_empty()) { ui.label(egui::RichText::new(format!("   {n}")).size(11.0).weak()); }
            }
        });
        if ui.button("OK").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape) || i.key_pressed(egui::Key::Enter)) { self.view = View::Pill; }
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
        viewport: egui::ViewportBuilder::default().with_title("Perch").with_decorations(false).with_transparent(true)
            .with_always_on_top().with_taskbar(false).with_resizable(false).with_inner_size(PILL).with_position(egui::pos2(600.0, 0.0)),
        ..Default::default()
    };
    eframe::run_native("Perch", opts, Box::new(move |_| Ok(Box::new(App::new(cfg, queue, plans, status)))))
}
