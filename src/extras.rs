//! Fonctions « île dynamique » ajoutées autour de la question : appels (voyant micro/caméra, la question attend),
//! plein écran, jauges volume/luminosité, gestes, étagère de fichiers, lanceur de commandes, miroir, notifications
//! Windows, Bluetooth, téléchargements Chrome, couleurs de pochette, météo, paroles, processeur et mémoire.
use super::*;
use perch::worklog::{call::{Call, CallTracker}, launcher, palette, progress::{self, Progress}, shelf::{self, Shelf}, web};
use std::path::PathBuf;
use std::sync::Mutex;
use ui::{audio::Audio, bluetooth::{self, Bluetooth}, camera::Camera, display::{self, Brightness}, files, net, notifs::{Access, Notifs}, privacy::{self, Usage}, stats::{Sampler, Stats}};

/// Jauge de volume ou de luminosité : visible tant de temps après un changement.
const HUD_SECS: f32 = 1.6;

impl Extras {
    pub fn press_reset(&mut self) { self.press = None; }
    pub fn screen_pos(&self) -> Option<(i32, i32)> { self.screen }
    pub fn set_screen_pos(&mut self, p: Option<(i32, i32)>) { self.screen = p; }
    /// La place vient d'être choisie à la main : pas de recalcul tout de suite.
    pub fn replace_soon(&mut self) { self.screen_at = Instant::now(); }
    /// Recalculer la place à la prochaine image.
    pub fn replace_now(&mut self) { self.screen = None; self.screen_at = Instant::now() - Duration::from_secs(5); }
    /// PERCH_DEMO=deplacer : le voile « déplacer » est montré sans tenir de touche (captures).
    pub fn demo_move(&self) -> bool { std::env::var("PERCH_DEMO").is_ok_and(|d| d == "deplacer") }
}

pub(crate) struct Extras {
    /// Extension refusée déjà signalée (une pastille par extension).
    pub pair_seen: Option<String>,
    pub audio: Audio,
    pub bright: Brightness,
    pub bt: Bluetooth,
    pub notifs: Notifs,
    pub notif_told: bool,
    pub shelf: Shelf,
    pub progress: Progress,
    sampler: Sampler,
    pub stats: Option<Stats>,
    slow_at: Instant,
    pub usage: Usage,
    pub calls: CallTracker,
    /// Appel fini pas encore proposé (l'encoche était occupée).
    pending_call: Option<Call>,
    /// Réunion de l'appel qu'on vient de demander (pour apprendre son ticket à la réponse).
    pub call_meeting: Option<String>,
    /// Une appli est en plein écran : l'encoche est cachée et la question attend.
    pub hidden: bool,
    fs_at: Instant,
    /// Depuis quand le plein écran est vu sans interruption (on ne se cache qu'après 1,5 s).
    fs_since: Option<Instant>,
    camera: Option<Camera>,
    mirror: Option<egui::TextureHandle>,
    weather: Arc<Mutex<Option<web::Weather>>>,
    weather_at: Option<Instant>,
    lyrics: Arc<Mutex<(String, Vec<(u32, String)>)>>,
    lyrics_key: String,
    /// Couleur dominante de la pochette en cours (clé de la pochette, couleur).
    pub art_color: Option<(usize, Color32)>,
    cmds: Vec<String>,
    /// Commande « armée » par un premier clic : un second clic dans les 4 s la lance.
    armed: Option<(String, Instant)>,
    pub launch_q: String,
    press: Option<Instant>,
    swipe: f32,
    screen: Option<(i32, i32)>,
    screen_at: Instant,
    /// Dernière salve de sonnerie qui a fait sursauter l'encoche (pour ne sursauter qu'une fois par salve).
    kick: Option<(Instant, u32)>,
    demo: Option<String>,
    pub tools: crate::toolsui::Tools,
    /// enregistrement de l'écran (vidéo ou GIF)
    pub rec: crate::recui::Rec,
    pub comps: crate::compsui::Comps,
    /// Teams vu par l'accessibilité : micro coupé dans Teams, fenêtre de la réunion
    pub teams: ui::teams::Teams,
    /// début de la réunion de l'agenda qu'on a rejointe (annoncée une fois)
    pub joined: Option<i64>,
    /// réunion choisie quand plusieurs se chevauchent (début, titre) ; None = Perch devine
    pub chosen_meeting: Option<(i64, String)>,
    /// tâche liée à l'appel en cours (« Lier une tâche ») : le temps de l'appel y va à la fin
    pub call_task: Option<String>,
    pub undo: Option<crate::polish::Undo>,
    /// agenda : jour affiché (0 = aujourd'hui) et ligne « ajouter du temps » ouverte
    pub agenda_day: i64,
    pub agenda_add: Option<String>,
    pub settings_q: String,
    /// souris / claviers USB ; dernière annonce d'appareil (genre, connecté, quand) ; animation en cours
    pub hid: ui::devices::Hid,
    /// déplacer l'encoche à la souris (Ctrl+Alt + glisser)
    pub mv: crate::moveui::Move,
    pub dev_last: Option<(ui::devices::Kind, bool, Instant)>,
    pub dev_anim: Option<(ui::devices::Kind, Option<u8>, bool)>,
}

impl Extras {
    pub fn new(cfg: &Config, ctx: &egui::Context, progress: Progress) -> Extras {
        let w = |c: &egui::Context| { let c = c.clone(); move || c.request_repaint() };
        Extras { pair_seen: None,
            audio: Audio::start(w(ctx)),
            teams: ui::teams::Teams::start(w(ctx)),
            joined: None,
            chosen_meeting: None,
            call_task: None,
            undo: None,
            agenda_day: 0,
            agenda_add: None,
            settings_q: String::new(),
            hid: if cfg.bluetooth { ui::devices::Hid::start(w(ctx)) } else { ui::devices::Hid::start(|| {}) },
            dev_last: None,
            mv: Default::default(),
            rec: Default::default(),
            dev_anim: None,
            bright: Brightness::start(w(ctx)),
            bt: if cfg.bluetooth { Bluetooth::start(w(ctx)) } else { Bluetooth::start(|| {}) },
            notifs: Notifs::start(cfg.notifications, w(ctx)),
            notif_told: false,
            shelf: Shelf::open(data_dir().join("shelf.json")),
            progress,
            sampler: Sampler::default(),
            stats: None,
            slow_at: Instant::now(),
            usage: Usage::default(),
            calls: CallTracker::default(),
            pending_call: None,
            call_meeting: None,
            hidden: false,
            fs_at: Instant::now(),
            fs_since: None,
            camera: None,
            mirror: None,
            weather: Default::default(),
            weather_at: None,
            lyrics: Default::default(),
            lyrics_key: String::new(),
            art_color: None,
            cmds: Vec::new(),
            armed: None,
            launch_q: String::new(),
            press: None,
            swipe: 0.0,
            screen: None,
            screen_at: Instant::now() - Duration::from_secs(5),
            kick: None,
            demo: std::env::var("PERCH_DEMO").ok(),
            tools: Default::default(),
            comps: crate::compsui::Comps::new(cfg, ctx),
        }
    }
}

impl App {
    /// À chaque image, après `tick` : relevés périodiques, événements de fond, plein écran, caméra.
    pub(crate) fn extras_tick(&mut self, ctx: &egui::Context) {
        let now = now_ms();
        // ~1 fois par seconde : micro/caméra, appels, processeur
        if self.x.slow_at.elapsed() >= Duration::from_secs(1) {
            self.x.slow_at = Instant::now();
            if self.cfg.calls {
                self.x.usage = privacy::usage();
                if let Some(call) = self.x.calls.feed(now, &self.x.usage.mic) { self.x.pending_call = Some(call); }
            }
            // Teams n'est relevé que pendant un appel ou autour d'une réunion de l'agenda
            let near = self.meeting_now(now).is_some_and(|m| m.start - now <= 10 * 60_000);
            self.x.teams.watch(self.cfg.calls && (near || !self.x.usage.mic.is_empty()));
            self.joined_tick(now);
            if self.cfg.stats { self.x.stats = self.x.sampler.sample().or(self.x.stats); }
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        // plein écran (vidéo, diaporama, jeu) : on se cache, sauf si une question ou une réunion est à l'écran
        if self.cfg.hide_fullscreen && self.x.fs_at.elapsed() >= Duration::from_millis(400) {
            self.x.fs_at = Instant::now();
            let seen = display::fullscreen() && !matches!(self.view, View::Ask | View::Meeting);
            // un plein écran bref (dialogue, notification, fenêtre qui s'agrandit) ne cache rien
            self.x.fs_since = if seen { Some(self.x.fs_since.unwrap_or_else(Instant::now)) } else { None };
            let fs = seen && self.x.fs_since.is_some_and(|t| t.elapsed() >= Duration::from_millis(1500));
            if fs != self.x.hidden {
                self.x.hidden = fs;
                if fs { self.view = View::Collapsed; }
                // Windows : la fenêtre reste en place, sa région devient vide (voir main.rs) ; la boucle d'affichage
                // continue donc de tourner et l'encoche revient dès la fin du plein écran.
                // Ailleurs : on la sort de l'écran.
                if !cfg!(windows) && fs { ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos2(-30000.0, -30000.0))); }
                self.placed = None;
                self.x.screen = None;
            }
            ctx.request_repaint_after(Duration::from_millis(400));
        }
        // fin d'appel : proposer de le saisir dès que l'encoche est libre
        if let Some(call) = self.x.pending_call.clone() && !self.x.hidden && matches!(self.view, View::Collapsed | View::Peek) {
            self.x.pending_call = None;
            self.call_ended(call);
        }
        for e in self.x.bt.take() {
            match e {
                bluetooth::Event::Connected(d) => self.device_badge(ui::devices::kind(&d.name), Some(&d.name), d.battery, true),
                bluetooth::Event::Disconnected(d) => self.device_badge(ui::devices::kind(&d.name), Some(&d.name), None, false),
            }
        }
        for (k, on) in self.x.hid.take() { self.device_badge(k, None, None, on); }
        if let Access::Denied(why) = self.x.notifs.access() && !self.x.notif_told {
            self.x.notif_told = true;
            self.toast(format!("Notifications Windows indisponibles : {}", short(&why, 70)), SUB, 6.0);
        }
        if !self.x.hidden {
            if let Some(n) = self.x.notifs.take().into_iter().last() { self.notif_arrived(n); }
        }
        for d in self.x.progress.take_done() {
            if d.state == "complete" { self.badge(Icon::Download, format!("Téléchargé · {}", short(&d.name, 40)), pal().ok, 3.0); }
            else { self.badge(Icon::Download, format!("Téléchargement interrompu · {}", short(&d.name, 30)), pal().warn, 4.0); }
        }
        if !self.x.progress.active().is_empty() { ctx.request_repaint_after(Duration::from_millis(500)); }
        // démos v0.16 : santé, agenda:<jour>, reglages:<recherche>, appareil:<nom>[:batterie] (badge ~4,2 s après le lancement)
        if let Some(d) = self.x.demo.clone() {
            static T0: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
            let t0 = *T0.get_or_init(Instant::now);
            // enregistrement de l'écran (image de synthèse hors Windows) ; « enregistrement:accueil » ouvre l'accueil
            if let Some(rest) = d.strip_prefix("enregistrement") {
                if self.x.rec.cur.is_none() && self.x.rec.last.is_none() {
                    let a = ui::rec::Area { x: 0, y: 0, w: 1280, h: 720, window: None };
                    let p = std::env::temp_dir().join("perch-demo.gif");
                    let c = ctx.clone();
                    self.x.rec.cur = Some(ui::rec::start(a, perch::worklog::rec::Format::Gif, p, true, 640, move || c.request_repaint()));
                }
                if rest == ":accueil" { self.view = View::Peek; self.entered = false; self.left_at = None; }
                if rest == ":fin" && self.x.rec.cur.as_ref().is_some_and(|r| r.secs() >= 3) { self.rec_stop(); }
                if rest == ":fin" && self.x.rec.last.is_some() { self.view = View::Peek; self.entered = false; self.left_at = None; }
                return;
            }
            if d == "sante" { self.view = View::Health; self.entered = false; self.left_at = None; return; }
            if let Some(n) = d.strip_prefix("agenda:") { self.x.agenda_day = n.parse().unwrap_or(0); self.view = View::Agenda; self.entered = false; self.left_at = None; return; }
            if let Some(q) = d.strip_prefix("reglages:") { self.x.settings_q = q.to_string(); self.view = View::Settings; self.entered = false; self.left_at = None; return; }
            if let Some(n) = d.strip_prefix("appareil:") {
                let wait: f32 = std::env::var("PERCH_DEMO_AT").ok().and_then(|v| v.parse().ok()).unwrap_or(4.2);
                if self.x.dev_last.is_none() && t0.elapsed().as_secs_f32() > wait {
                    let mut it = n.split(':');
                    let name = it.next().unwrap_or("").to_string();
                    let bat = it.next().and_then(|b| b.parse().ok());
                    self.device_badge(ui::devices::kind(&name), Some(&name), bat, true);
                }
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
        }
        // démos des captures : PERCH_DEMO=lanceur:<recherche> ou minuteur (la vue reste ouverte)
        if let Some(d) = self.x.demo.clone() && (d.starts_with("lanceur") || d == "minuteur" || d == "chrono" || d == "activite" || d == "respirer" || d == "reglages" || d == "accueil") {
            if d == "accueil" { self.view = View::Peek; self.entered = false; self.left_at = None; return; }
            if d == "reglages" { self.view = View::Settings; self.entered = false; self.left_at = None; return; }
            let d = d.as_str();
            if d == "activite" {
                if self.x.comps.day.focus_ms == 0 {
                    self.x.comps.day.focus_ms = 95 * 60_000; self.x.comps.day.breaks = 4;
                    let day = 86_400_000i64; let now = now_ms();
                    for k in 1..80i64 { let wd = (Local::now() - chrono::Duration::days(k)).weekday().num_days_from_monday(); if wd >= 5 { continue; } let len = 60 + (k * 37 % 7) * 55; self.m.journal.items.push(perch::worklog::journal::Logged { start: now - k * day, end: now - k * day + len * 60_000, text: "ABC-1".into() }); }
                    self.m.journal.items.push(perch::worklog::journal::Logged { start: now - 330 * 60_000, end: now - 10 * 60_000, text: "ABC-1".into() });
                    self.x.comps.bursts[2] = Some(Instant::now());
                }
                self.view = View::Activity; self.entered = false; self.left_at = None;
                return;
            }
            if d == "respirer" { if self.view != View::Breathe { self.open_breathe(); } self.entered = false; self.left_at = None; return; }
            if d == "chrono" && self.focus.run.is_none() {
                self.focus.set_current("ABC-123 Écran de connexion"); self.m.timer_mode = 2; self.start_run(None);
                for (k, t) in [(1, 252_000i64), (2, 498_000), (3, 790_000), (4, 1_020_000)] { let _ = k; self.x.comps.laps.push((t, Instant::now() - Duration::from_secs(5))); }
            }
            if d == "minuteur" || d == "chrono" {
                if self.focus.current.is_none() { self.focus.set_current("ABC-123 Écran de connexion"); self.m.timer_mode = 1; self.m.timer_min = 40; }
                self.view = View::Timer;
            } else {
                if self.view != View::Launcher { self.x.launch_q = d.strip_prefix("lanceur:").unwrap_or("").to_string(); }
                self.view = View::Launcher;
            }
            self.entered = false; self.left_at = None;
        } else if let Some(d) = self.x.demo.take() {
            if d == "pomo" { self.demo_pomo(); } else if d == "etirement" { self.badge(Icon::Stretch, "1 h 30 sans pause · lève-toi et étire-toi", ui::anim::STAND, 60.0); }
            else if d == "objectif" { self.m.confetti = Some(Instant::now()); self.badge(Icon::Check, "Objectif du jour atteint · 7h30", pal().ok, 60.0); }
            else if d == "silence" { self.m.dnd_until = now_ms() + 3_600_000; }
            else if d == "cafe" { self.sched.paused_until = now_ms() + 3_600_000; }
            else if d == "timer" { self.focus.set_current("ABC-123 Écran de connexion"); self.start_run(Some(25)); } else if d != "pipeline" && d != "reseau" { self.demo_alert(d == "reunion"); }
        }
        self.weather_refresh();
        self.lyrics_refresh();
        // miroir : la caméra n'est ouverte que tant que la vue est affichée
        if self.view == View::Mirror {
            if self.x.camera.is_none() { let c = ctx.clone(); self.x.camera = Some(Camera::open(move || c.request_repaint())); }
            if let Some(f) = self.x.camera.as_ref().and_then(|c| c.frame()) {
                let img = egui::ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.rgba);
                match &mut self.x.mirror { Some(t) => t.set(img, egui::TextureOptions::LINEAR), None => self.x.mirror = Some(ctx.load_texture("miroir", img, egui::TextureOptions::LINEAR)) }
            }
        } else if self.x.camera.is_some() { self.x.camera = None; self.x.mirror = None; }
    }

    /// La question attend pendant un appel (micro utilisé depuis plus d'une minute) et en plein écran.
    pub(crate) fn busy(&self) -> bool { self.x.hidden || (self.cfg.calls && self.x.calls.current(now_ms()).is_some()) }
    /// Pendant un appel, l'inactivité clavier/souris ne remet pas la période à zéro.
    /// Réunions en cours ou qui commencent dans les 45 min (plusieurs quand elles se chevauchent).
    pub(crate) fn meetings_now(&self, now: i64) -> Vec<perch::worklog::plan::Meeting> {
        self.plans.meetings_between(now, now + 45 * 60_000)
    }
    /// LA réunion du moment : celle choisie à la main, sinon celle dont Teams montre la fenêtre, sinon la première.
    pub(crate) fn meeting_now(&self, now: i64) -> Option<perch::worklog::plan::Meeting> {
        let list = self.meetings_now(now);
        if let Some((s, t)) = &self.x.chosen_meeting && let Some(m) = list.iter().find(|m| m.start == *s && &m.title == t) { return Some(m.clone()); }
        let wins = self.x.teams.seen().windows;
        list.iter().find(|m| wins.iter().any(|w| perch::worklog::call::window_is_meeting(w, &m.title))).cloned().or_else(|| list.into_iter().next())
    }
    /// Réunion à laquelle rattacher un appel [start, end] : la réunion choisie si elle le recouvre,
    /// sinon celle qui le recouvre le plus.
    pub(crate) fn meeting_for_call(&self, start: i64, end: i64) -> Option<perch::worklog::plan::Meeting> {
        let list = self.plans.meetings_between(start, end);
        if let Some((s, t)) = &self.x.chosen_meeting && let Some(m) = list.iter().find(|m| m.start == *s && &m.title == t) { return Some(m.clone()); }
        list.into_iter().max_by_key(|m| m.end.min(end) - m.start.max(start))
    }
    /// Choisir la réunion où l'on est (plusieurs à la même heure).
    pub(crate) fn choose_meeting(&mut self, m: &perch::worklog::plan::Meeting) {
        let prev = self.x.chosen_meeting.clone();
        self.push_undo(format!("{} : {}", tr("Réunion choisie"), short(&m.title, 30)), crate::polish::UndoOp::Meeting(prev));
        self.x.chosen_meeting = Some((m.start, m.title.clone()));
        self.x.joined = None;
    }
    /// Réunion de l'agenda rejointe : une fenêtre Teams porte son titre, ou (pour la réunion du moment) un appel
    /// a commencé au plus 10 min avant son début.
    pub(crate) fn meeting_joined(&self, m: &perch::worklog::plan::Meeting) -> bool {
        let n = now_ms();
        if m.start - n > 10 * 60_000 || m.end <= n { return false; }
        if self.x.teams.seen().windows.iter().any(|w| perch::worklog::call::window_is_meeting(w, &m.title)) { return true; }
        // plusieurs réunions à la fois : un appel ne dit pas laquelle, seulement la réunion du moment
        if self.meeting_now(n).is_none_or(|x| x.start != m.start || x.title != m.title) { return false; }
        self.x.calls.current(n).is_some_and(|(s, _)| s >= m.start - 10 * 60_000 && s < m.end)
    }
    /// Annonce une fois « Réunion rejointe » et range la carte d'alerte de la réunion.
    fn joined_tick(&mut self, now: i64) {
        if self.x.chosen_meeting.as_ref().is_some_and(|(s, _)| self.meetings_now(now).iter().all(|m| m.start != *s)) { self.x.chosen_meeting = None; }
        let Some(m) = self.meeting_now(now).filter(|m| m.start - now <= 10 * 60_000) else { return };
        if self.x.joined == Some(m.start) || !self.meeting_joined(&m) { return; }
        self.x.joined = Some(m.start);
        if self.view == View::Meeting { self.view = View::Collapsed; self.meeting_card = None; }
        self.island(Icon::Headset, format!("{} · {}", tr("Réunion rejointe"), short(&m.title, 40)), pal().ok);
    }
    pub(crate) fn in_call(&self) -> bool { self.cfg.calls && self.x.calls.current(now_ms()).is_some() }

    fn call_ended(&mut self, c: Call) {
        if self.call_autolog(c.start, c.end) { return; }
        let mins = (c.end - c.start) / 60_000;
        // une réunion de l'agenda recouvre l'appel : son titre ; sinon « Appel Teams »
        let label = self.meeting_for_call(c.start, c.end).map(|m| format!("Réunion : {}", m.title))
            .unwrap_or_else(|| format!("Appel {}", c.app));
        self.open_ask(c.end.max(now_ms() - 60_000));
        self.text = label;
        self.list_hidden = true;
        self.toast(format!("Appel de {mins} min terminé"), pal().accent, 3.0);
    }

    /// Écran de l'encoche (config `screen`) : position en points pour OuterPosition. None = on garde le comportement
    /// d'origine (écran courant, hors Windows).
    pub(crate) fn place(&mut self, ctx: &egui::Context) -> bool {
        if self.x.hidden || self.x.mv.dragging() { return true; }
        if self.x.screen_at.elapsed() < Duration::from_millis(500) { return self.x.screen.is_some(); }
        self.x.screen_at = Instant::now();
        let screens = display::screens();
        if screens.is_empty() { return false; }
        let want = self.cfg.screen.trim().to_ascii_lowercase();
        let s = match want.as_str() {
            "mouse" | "souris" => sys::cursor().and_then(|(x, y)| display::screen_at(x as i32, y as i32)),
            n => n.parse::<usize>().ok().and_then(|i| screens.get(i.saturating_sub(1)).copied()),
        }.or_else(|| screens.iter().find(|s| s.primary).copied()).unwrap_or(screens[0]);
        let ppp = ctx.pixels_per_point();
        let (x, y) = self.spot(ctx, s);
        if self.x.screen != Some((x, y)) {
            self.x.screen = Some((x, y));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos2(x as f32 / ppp, y as f32 / ppp)));
        }
        true
    }

    /// Gestes sur l'encoche repliée ou survolée : molette = volume, glisser = morceau, appui long = répondre.
    pub(crate) fn gestures(&mut self, root: &mut egui::Ui, shape: Rect, inside: bool) {
        if !self.cfg.gestures || !matches!(self.view, View::Collapsed | View::Peek) { self.x.press = None; return; }
        let bg = root.interact(shape, root.scope_id().with("notch-fond"), egui::Sense::click());
        if bg.is_pointer_button_down_on() {
            let t = *self.x.press.get_or_insert_with(Instant::now);
            if t.elapsed() > Duration::from_millis(650) { self.x.press = None; self.open_ask(now_ms()); return; }
            root.ctx().request_repaint_after(Duration::from_millis(50));
        } else { self.x.press = None; }
        if !inside { self.x.swipe = 0.0; return; }
        // clic molette : couper / rétablir le son
        if root.ctx().input(|i| i.pointer.button_clicked(egui::PointerButton::Middle)) { self.x.audio.toggle_mute(); }
        let d = root.ctx().input(|i| i.smooth_scroll_delta);
        if d.y.abs() > 0.1 && let Some(l) = self.x.audio.level() { self.x.audio.set_volume(l.volume + d.y * 0.0015); }
        if self.view == View::Collapsed { self.x.swipe += d.x; }
        if self.x.swipe.abs() > 90.0 && self.music().is_some() {
            self.media.send(if self.x.swipe < 0.0 { MediaCmd::Next } else { MediaCmd::Prev });
            let next = self.x.swipe < 0.0;
            self.x.swipe = 0.0;
            self.badge(if next { Icon::Next } else { Icon::Prev }, if next { "Morceau suivant" } else { "Morceau précédent" }, pal().accent, 1.2);
        } else if d.x == 0.0 { self.x.swipe *= 0.9; }
    }

    /// Fichiers glissés sur l'encoche : l'étagère s'ouvre pendant le survol, les fichiers y vont au lâcher.
    pub(crate) fn drops(&mut self, ctx: &egui::Context) {
        let (hovering, dropped): (bool, Vec<PathBuf>) = ctx.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect()));
        if hovering && matches!(self.view, View::Collapsed | View::Peek) { self.view = View::Shelf; }
        if !dropped.is_empty() {
            let n = self.x.shelf.add(&dropped);
            self.view = View::Shelf;
            self.toast(format!("{n} fichier{} sur l'étagère", if n > 1 { "s" } else { "" }), pal().ok, 2.0);
        }
    }

    // ---------- jauges et repliée ----------

    /// Jauge à montrer : (icône, valeur 0–1, couleur) si le volume ou la luminosité vient de changer.
    pub(crate) fn hud(&self) -> Option<(Icon, f32, Color32)> {
        if !self.cfg.hud { return None; }
        let fresh = |t: Option<Instant>| t.filter(|t| t.elapsed().as_secs_f32() < HUD_SECS);
        let v = fresh(self.x.audio.changed()).zip(self.x.audio.level());
        let b = fresh(self.x.bright.changed()).zip(self.x.bright.get());
        match (v, b) {
            (Some((tv, l)), Some((tb, _))) if tv >= tb => Some((if l.muted { Icon::Mute } else { Icon::Volume }, if l.muted { 0.0 } else { l.volume }, INK)),
            (_, Some((_, br))) => Some((Icon::Sun, br as f32 / 100.0, pal().warn)),
            (Some((_, l)), None) => Some((if l.muted { Icon::Mute } else { Icon::Volume }, if l.muted { 0.0 } else { l.volume }, INK)),
            _ => None,
        }
    }

    pub(crate) fn hud_view(&self, ui: &mut egui::Ui, icon: Icon, v: f32, color: Color32) {
        ui.horizontal_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
            icons::paint(ui.painter(), r, icon, color);
            ui.add_space(4.0);
            let w = ui.available_width() - 44.0;
            let (bar, _) = ui.allocate_exact_size(vec2(w.max(40.0), 6.0), egui::Sense::hover());
            // la barre suit la valeur avec douceur
            let shown = ui.ctx().animate_value_with_time(ui.scope_id().with("hud"), v, 0.12);
            ui.painter().rect_filled(bar, 3.0, FIELD);
            ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * shown.clamp(0.0, 1.0), bar.height())), 3.0, color);
            ui.label(rt(format!("{:.0}", v * 100.0)).font(bold(12.5)).color(SUB));
        });
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }

    /// Repliée pendant un appel : point qui pulse, appli, durée, micro coupé ou non.
    pub(crate) fn call_collapsed(&self, ui: &mut egui::Ui) -> bool {
        let Some((start, app)) = self.x.calls.current(now_ms()) else { return false };
        let el = (now_ms() - start) as f64 / 1000.0;
        let muted = self.x.audio.mic_muted() == Some(true);
        ui.horizontal_centered(|ui| {
            let (d, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
            let pulse = 0.55 + 0.45 * (ui.input(|i| i.time) as f32 * 2.5).sin().abs();
            ui.painter().circle_filled(d.center(), 4.5, pal().ok.gamma_multiply(pulse));
            ui.label(rt(format!("Appel {}", short(app, 18))).font(reg(13.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(rt(mmss(el)).font(bold(13.0)).color(pal().ok));
                let (m, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                icons::paint(ui.painter(), m, if muted { Icon::MicOff } else { Icon::Mic }, if muted { pal().over } else { SUB });
            });
        });
        ui.ctx().request_repaint_after(Duration::from_millis(100));
        true
    }

    /// Repliée pendant un téléchargement : nom et avancement.
    pub(crate) fn download_collapsed(&self, ui: &mut egui::Ui) -> bool {
        let Some(d) = self.x.progress.active().into_iter().next() else { return false };
        ui.horizontal_centered(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
            icons::paint(ui.painter(), r, Icon::Download, pal().accent);
            ui.label(rt(short(&d.name, 22)).font(reg(12.5)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let f = progress::frac(&d);
                ui.label(rt(f.map(|f| format!("{:.0} %", f * 100.0)).unwrap_or_else(|| shelf::size(d.received))).font(bold(12.0)).color(pal().accent));
                if let Some(f) = f { progress(ui, f, pal().accent, 50.0); }
            });
        });
        true
    }

    /// Petits voyants micro (orange) et caméra (vert) à droite de l'encoche repliée, comme sur iPhone.
    pub(crate) fn privacy_dots(&self, ui: &mut egui::Ui) {
        if !self.cfg.calls { return; }
        if !self.x.usage.cam.is_empty() { let (d, _) = ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover()); ui.painter().circle_filled(d.center(), 3.5, pal().ok); }
        if !self.x.usage.mic.is_empty() { let (d, _) = ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover()); ui.painter().circle_filled(d.center(), 3.5, pal().warn); }
    }

    /// Couleur de l'égaliseur : celle de la pochette si activé.
    pub(crate) fn music_color(&self, fallback: Color32) -> Color32 {
        if !self.cfg.album_colors { return fallback; }
        self.x.art_color.map(|(_, c)| c).unwrap_or(fallback)
    }
    /// Appelé quand une nouvelle pochette est décodée.
    pub(crate) fn learn_art(&mut self, key: usize, rgba: &[u8]) {
        if let Some([r, g, b]) = palette::dominant(rgba) { self.x.art_color = Some((key, Color32::from_rgb(r, g, b))); }
    }

    // ---------- survol ----------

    /// Ligne « appel / micro » dans le survol : qui utilise le micro et un bouton pour le couper.
    pub(crate) fn call_row(&mut self, ui: &mut egui::Ui) {
        if !self.cfg.calls || (self.x.usage.mic.is_empty() && self.x.usage.cam.is_empty()) { return; }
        // le micro coupé dans Teams compte (Windows ne le voit pas) ; sinon celui de Windows
        let teams = self.x.teams.seen().mic_muted;
        let muted = teams.unwrap_or(false) || self.x.audio.mic_muted() == Some(true);
        let mut link = false;
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
            let only_cam = self.x.usage.mic.is_empty();
            icons::paint(ui.painter(), r, if only_cam { Icon::Cam } else if muted { Icon::MicOff } else { Icon::Mic }, if only_cam { pal().ok } else if muted { pal().over } else { pal().warn });
            let mut who = Vec::new();
            if !self.x.usage.mic.is_empty() { who.push(format!("Micro : {}", self.x.usage.mic.join(", "))); }
            if !self.x.usage.cam.is_empty() { who.push(format!("Caméra : {}", self.x.usage.cam.join(", "))); }
            let t = match self.x.calls.current(now_ms()) { Some((s, _)) => format!("Appel en cours · {}", mmss((now_ms() - s) as f64 / 1000.0)), None => who.join(" · ") };
            ui.label(rt(short(&t, if self.in_call() { 30 } else { 48 })).font(reg(13.0)).color(INK));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.in_call() && pill(ui, if self.x.call_task.is_some() { "Changer la tâche" } else { "Lier une tâche" }, false, true)
                    .hover_tr("Choisis le ticket de cet appel, ou tape le nom d'une nouvelle tâche : le temps de l'appel y sera saisi à la fin").clicked() { link = true; }
                if (teams.is_some() || self.x.audio.mic_muted().is_some()) && pill(ui, if muted { "Rétablir le micro" } else { "Couper le micro" }, muted, true).clicked() {
                    // Teams présent : on appuie sur son bouton micro ; le micro de Windows n'est rétabli que s'il était coupé
                    let win_muted = self.x.audio.mic_muted() == Some(true);
                    if muted {
                        if teams == Some(true) { self.x.teams.toggle_mic(); }
                        if win_muted { self.x.audio.toggle_mic(); }
                    } else if teams.is_some() { self.x.teams.toggle_mic(); } else { self.x.audio.toggle_mic(); }
                    self.island(if muted { Icon::Mic } else { Icon::MicOff }, if muted { "Micro rétabli" } else { "Micro coupé" }, if muted { pal().ok } else { pal().over });
                }
            });
        });
        if link { self.ask_task(crate::more::After::Call); }
        if let Some(t) = self.x.call_task.clone().filter(|_| self.in_call()) {
            ui.label(rt(format!("{} {}", tr("Lié à"), short(&t, 50))).font(reg(12.0)).color(pal().ok));
        }
        ui.add_space(4.0);
    }


    /// Météo en une ligne (« 7° Nuageux Paris »), si activée et reçue.
    pub(crate) fn weather_now(&self) -> Option<String> {
        let w = self.x.weather.lock().unwrap().clone()?;
        let place = self.cfg.weather.as_ref().map(|p| p.name.clone()).unwrap_or_default();
        Some(format!("{:.0}° {} {}", w.temp, web::weather_label(w.code).1, place).trim().to_string())
    }

    /// Paroles : ligne en cours sous le titre (si activé et trouvées).
    pub(crate) fn lyric_line(&self, ui: &mut egui::Ui, m: &Media) {
        if !self.cfg.lyrics { return; }
        let g = self.x.lyrics.lock().unwrap();
        if g.0 != lyrics_key(m) || g.1.is_empty() { return; }
        let (cur, next) = web::lyric_at(&g.1, (m.position(now_ms()) * 1000.0) as u32);
        ui.vertical_centered(|ui| {
            ui.label(rt(cur.unwrap_or("♪")).font(bold(14.0)).color(INK));
            if let Some(n) = next { ui.label(rt(short(n, 60)).font(reg(12.0)).color(FAINT)); }
        });
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }

    fn weather_refresh(&mut self) {
        let Some(p) = self.cfg.weather.clone() else { return };
        if self.x.weather_at.is_some_and(|t| t.elapsed() < Duration::from_secs(15 * 60)) { return; }
        self.x.weather_at = Some(Instant::now());
        let slot = self.x.weather.clone();
        let _ = std::thread::Builder::new().name("perch-meteo".into()).spawn(move || {
            if let Ok(body) = net::get(&web::weather_url(p.lat, p.lon)) { *slot.lock().unwrap() = web::parse_weather(&body); }
        });
    }
    fn lyrics_refresh(&mut self) {
        if !self.cfg.lyrics { return; }
        let Some(m) = self.music() else { return };
        let key = lyrics_key(&m);
        if key == self.x.lyrics_key || m.title.is_empty() { return; }
        self.x.lyrics_key = key.clone();
        let slot = self.x.lyrics.clone();
        let url = web::lyrics_url(&m.artist, &m.title, (m.dur > 0.0).then_some(m.dur.round() as u32));
        let _ = std::thread::Builder::new().name("perch-paroles".into()).spawn(move || {
            let lines = net::get(&url).map(|b| web::parse_lyrics(&b)).unwrap_or_default();
            *slot.lock().unwrap() = (key, lines);
        });
    }

    // ---------- vues ----------

    pub(crate) fn shelf_view(&mut self, ui: &mut egui::Ui) {
        let list = self.x.shelf.list();
        self.header(ui, "Fichiers", "glisse des fichiers sur l'encoche pour les garder ici");
        ui.add_space(6.0);
        let hovering = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
        if list.is_empty() || hovering {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 74.0), egui::Sense::hover());
            let col = if hovering { pal().accent } else { FAINT };
            ui.painter().rect_stroke(r, 14.0, Stroke::new(1.5, col), egui::StrokeKind::Inside);
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, tr(if hovering { "Lâche pour poser les fichiers ici" } else { "Glisse des fichiers ici" }), reg(14.0), col);
            if list.is_empty() { return; }
            ui.add_space(6.0);
        }
        let mut remove = None;
        egui::ScrollArea::vertical().id_salt("etagere").max_height(5.0 * 34.0).auto_shrink([false, true]).show(ui, |ui| {
            for p in &list {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                    icons::paint(ui.painter(), r, Icon::File, SUB);
                    ui.label(rt(short(&shelf::describe(p), 44)).font(reg(13.5)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::button(ui, Icon::Close, 11.0, "Retirer (Ctrl+Z la remet)").clicked() { remove = Some(p.clone()); }
                        if pill(ui, "Dossier", false, true).clicked() { files::reveal(p); }
                        if pill(ui, "Ouvrir", false, true).clicked() { files::open(p); }
                        if pill(ui, "Copier", true, true).clicked() {
                            if files::copy_files(std::slice::from_ref(p)) { self.toast("Copié : Ctrl+V pour le coller (mail, Teams, dossier…)", pal().ok, 2.5); }
                            else { self.toast("Copie impossible", pal().warn, 2.0); }
                        }
                    });
                });
            }
        });
        if let Some(p) = remove { self.x.shelf.remove(&p); self.push_undo(format!("{} : {}", tr("Retiré de l'étagère"), short(&shelf::describe(&p), 30)), crate::polish::UndoOp::Shelf(p)); }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if pill(ui, &format!("Tout copier ({})", list.len()), false, true).clicked() && files::copy_files(&list) {
                self.toast(format!("{} fichiers copiés : Ctrl+V pour les coller", list.len()), pal().ok, 2.5);
            }
            if pill(ui, "Vider l'étagère", false, true).clicked() { self.x.shelf.clear(); }
        });
    }
    pub(crate) fn shelf_h(&self) -> f32 { let n = self.x.shelf.list().len(); if n == 0 { 150.0 } else { 120.0 + 34.0 * n.min(5) as f32 } }

    pub(crate) fn open_launcher(&mut self) {
        self.view = View::Launcher;
        self.want_focus = true;
        self.x.launch_q.clear();
        self.x.armed = None;
        self.x.cmds = if self.cfg.shell_history {
            files::ps_history_path().and_then(|p| std::fs::read_to_string(p).ok()).map(|h| launcher::recent_commands(&h, 30)).unwrap_or_default()
        } else { Vec::new() };
    }

    pub(crate) fn launcher_view(&mut self, ui: &mut egui::Ui) {
        self.header(ui, "Lanceur", "scripts, serveurs, commandes et outils");
        ui.add_space(6.0);
        let r = ui.add(egui::TextEdit::singleline(&mut self.x.launch_q).hint_text(rt("Rechercher un script, une commande, ou taper une IP…").color(FAINT))
            .font(reg(14.0)).desired_width(f32::INFINITY).margin(vec2(12.0, 8.0)));
        if self.want_focus { r.request_focus(); self.want_focus = false; }
        let q = perch::worklog::plan::fold(&self.x.launch_q);
        let hit = |s: &str| q.split_whitespace().all(|w| perch::worklog::plan::fold(s).contains(w));
        let scripts: Vec<launcher::Script> = self.cfg.scripts.iter().filter(|s| hit(&s.name) || hit(&s.command)).cloned().collect();
        let cmds: Vec<String> = self.x.cmds.iter().filter(|c| hit(c)).take(30).cloned().collect();
        // Entrée : le premier résultat (deux fois, comme un double clic, pour confirmer)
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(6.0);
        // outils (IP, ping, port, UUID, mot de passe, décodage, réseau, pipette) : pastilles, ou carte selon la recherche
        if self.x.launch_q.trim().is_empty() {
            let top = ui.cursor().top();
            self.tool_chips(ui);
            ui.add_space(4.0);
            self.x.tools.chips_h = ui.cursor().top() - top;
        }
        if self.command_row(ui, enter) { return; }
        let took = self.tools_card(ui, enter);
        if took { r.request_focus(); }
        if self.x.tools.card_h > 0.0 { ui.add_space(4.0); }
        let enter = enter && !took;
        let mut run: Option<(String, String, Option<String>)> = None;
        let mut copy: Option<String> = None;
        if enter {
            let first = scripts.first().map(|s| (format!("script:{}", s.name), (s.command.clone(), s.shell.clone().unwrap_or_default(), s.cwd.clone())))
                .or_else(|| cmds.first().map(|c| (format!("cmd:{c}"), (c.clone(), String::new(), None))));
            if let Some((id, x)) = first {
                if self.x.armed.as_ref().is_some_and(|(a, t)| *a == id && t.elapsed() < Duration::from_secs(4)) { run = Some(x); }
                else { self.x.armed = Some((id, Instant::now())); r.request_focus(); }
            }
        }
        egui::ScrollArea::vertical().id_salt("lanceur").max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
            if scripts.is_empty() && cmds.is_empty() && self.pam_hosts_h() == 0.0 && self.x.tools.card_h == 0.0 {
                ui.add_space(10.0);
                ui.vertical_centered(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::hover());
                    icons::paint(ui.painter(), r, Icon::Terminal, FAINT);
                    ui.label(rt(if self.cfg.scripts.is_empty() && self.x.cmds.is_empty() {
                        "Aucun script ni historique. Ajoute des scripts dans config.json (clé « scripts »)."
                    } else { "Rien ne correspond" }).font(reg(12.5)).color(FAINT));
                });
            }
            // scripts : tuiles, trois par ligne
            if !scripts.is_empty() {
                ui.label(rt("Scripts").font(bold(12.0)).color(SUB));
                let w = (ui.available_width() - 16.0) / 3.0;
                for row in scripts.chunks(3) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        for s in row {
                            let id = format!("script:{}", s.name);
                            match self.launch_tile(ui, w, &id, &s.name, &s.command) {
                                Some(true) => run = Some((s.command.clone(), s.shell.clone().unwrap_or_default(), s.cwd.clone())),
                                Some(false) => copy = Some(s.command.clone()),
                                None => {}
                            }
                        }
                    });
                    ui.add_space(4.0);
                }
            }
            self.pam_hosts(ui, &hit);
            self.pam_rdp(ui, &hit);
            if !cmds.is_empty() {
                ui.add_space(4.0);
                ui.label(rt("Dernières commandes").font(bold(12.0)).color(SUB));
                for c in &cmds {
                    let id = format!("cmd:{c}");
                    match self.launch_row(ui, &id, c) { Some(true) => run = Some((c.clone(), String::new(), None)), Some(false) => copy = Some(c.clone()), None => {} }
                }
            }
        });
        if let Some(c) = copy && self.clips.copy(Paste::Text(c.clone()), false) { self.toast(format!("Copié · {}", short(&c, 40)), pal().ok, 1.5); }
        if let Some((cmd, shell, cwd)) = run {
            match files::run_in_terminal(&cmd, if shell.is_empty() { "powershell" } else { &shell }, cwd.as_deref().map(std::path::Path::new)) {
                Ok(()) => self.island(Icon::Terminal, format!("Lancé · {}", short(&cmd, 40)), pal().ok),
                Err(e) => self.toast(e, pal().warn, 4.0),
            }
            self.x.armed = None;
        }
        if self.x.armed.is_some() { ui.ctx().request_repaint_after(Duration::from_millis(250)); }
    }

    fn armed(&self, id: &str) -> bool { self.x.armed.as_ref().is_some_and(|(a, t)| a == id && t.elapsed() < Duration::from_secs(4)) }

    /// Tuile de script : clic = prêt (« Cliquer pour lancer »), second clic = lancer ; icône copier dans le coin.
    fn launch_tile(&mut self, ui: &mut egui::Ui, w: f32, id: &str, name: &str, cmd: &str) -> Option<bool> {
        let armed = self.armed(id);
        let risky = launcher::risky(cmd);
        let (r, resp) = ui.allocate_exact_size(vec2(w, 58.0), egui::Sense::click());
        let t = ui.ctx().animate_bool(resp.id, resp.hovered());
        let p = ui.painter();
        let edge = if armed { if risky { pal().over } else { pal().ok } } else { Color32::from_rgb(40, 40, 46) };
        p.rect_filled(r, 14.0, Color32::from_rgb((24.0 + 10.0 * t) as u8, (24.0 + 10.0 * t) as u8, (28.0 + 10.0 * t) as u8));
        p.rect_stroke(r, 14.0, Stroke::new(if armed { 1.5 } else { 1.0 }, edge), egui::StrokeKind::Inside);
        let ic = Rect::from_min_size(r.min + vec2(10.0, 13.0), vec2(32.0, 32.0));
        p.rect_filled(ic, 9.0, if risky { pal().warn.gamma_multiply(0.25) } else { pal().accent.gamma_multiply(0.22) });
        icons::paint(p, ic.shrink(8.0), Icon::Terminal, if risky { pal().warn } else { pal().accent });
        let tx = ic.right() + 10.0;
        let room = ((r.right() - tx - 26.0) / 7.0).max(6.0) as usize;
        p.text(pos2(tx, r.top() + 20.0), egui::Align2::LEFT_CENTER, short(name, room), bold(13.0), INK);
        let second = if armed { tr(if risky { "Vraiment lancer ?" } else { "Cliquer pour lancer" }) } else { short(cmd.lines().next().unwrap_or(cmd), room) };
        p.text(pos2(tx, r.top() + 39.0), egui::Align2::LEFT_CENTER, second, if armed { bold(11.5) } else { egui::FontId::monospace(11.0) }, if armed { edge } else { FAINT });
        // copier, au survol
        let cp = Rect::from_center_size(pos2(r.right() - 16.0, r.top() + 16.0), vec2(22.0, 22.0));
        let over_copy = resp.hover_pos().is_some_and(|h| cp.contains(h));
        if t > 0.0 { icons::paint(p, cp.shrink(4.0), Icon::Clip, if over_copy { INK } else { SUB.gamma_multiply(t) }); }
        let resp = resp.hover_tr(cmd);
        if resp.clicked() {
            if over_copy { return Some(false); }
            if armed { return Some(true); }
            self.x.armed = Some((id.to_string(), Instant::now()));
        }
        None
    }

    /// Ligne de commande récente : texte à chasse fixe, ▶ et copier au survol. Some(true) = lancer, Some(false) = copier.
    fn launch_row(&mut self, ui: &mut egui::Ui, id: &str, cmd: &str) -> Option<bool> {
        let mut out = None;
        let armed = self.armed(id);
        let risky = launcher::risky(cmd);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), egui::Sense::hover());
        let hov = ui.ctx().animate_bool(resp.id, resp.hovered() || armed);
        if hov > 0.0 { ui.painter().rect_filled(r, 9.0, Color32::from_white_alpha((10.0 * hov) as u8)); }
        let one = cmd.lines().next().unwrap_or(cmd);
        ui.painter().text(pos2(r.left() + 10.0, r.center().y), egui::Align2::LEFT_CENTER, short(one, 62), egui::FontId::monospace(12.5), if risky { pal().warn } else { INK });
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(vec2(6.0, 2.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
        child.spacing_mut().item_spacing.x = 4.0;
        if armed {
            let b = egui::Button::new(rt(if risky { "Vraiment lancer ?" } else { "Confirmer" }).font(bold(12.0)).color(Color32::WHITE))
                .fill(if risky { pal().over.gamma_multiply(0.7) } else { pal().ok.gamma_multiply(0.55) }).corner_radius(11);
            if child.add(b).clicked() { out = Some(true); }
        } else if hov > 0.05 {
            if icons::button(&mut child, Icon::Play, 12.0, "Lancer").clicked() { self.x.armed = Some((id.to_string(), Instant::now())); }
            if icons::button(&mut child, Icon::Clip, 12.0, "Copier").clicked() { out = Some(false); }
        }
        resp.hover_tr(cmd);
        out
    }

    /// Hauteur du lanceur : tuiles de scripts (3 par ligne) + lignes de commandes, 320 px de liste au plus.
    pub(crate) fn launcher_h(&self) -> f32 {
        let (a, b) = (self.cfg.scripts.len(), self.x.cmds.len().min(30));
        let rows = a.div_ceil(3) as f32 * 62.0 + b as f32 * 30.0 + if a > 0 { 22.0 } else { 0.0 } + if b > 0 { 26.0 } else { 0.0 };
        let tools = if self.x.launch_q.trim().is_empty() { self.x.tools.chips_h.max(40.0) } else { self.x.tools.card_h };
        128.0 + tools + (rows + self.pam_hosts_h()).clamp(if self.x.tools.card_h > 0.0 { 0.0 } else { 60.0 }, 320.0)
    }

    pub(crate) fn mirror_view(&mut self, ui: &mut egui::Ui) {
        self.header(ui, "Miroir", "aperçu de la caméra, rien n'est enregistré");
        ui.add_space(6.0);
        match (&self.x.mirror, self.x.camera.as_ref().and_then(|c| c.error())) {
            (_, Some(e)) => { ui.label(rt(e).font(reg(13.0)).color(pal().warn)); }
            (Some(t), _) => {
                let w = ui.available_width();
                let s = t.resolution_vec2();
                ui.add(egui::Image::new(t).fit_to_exact_size(vec2(w, w * s.y / s.x.max(1.0))).corner_radius(14));
            }
            (None, None) => { ui.label(rt("Ouverture de la caméra…").font(reg(13.0)).color(SUB)); }
        }
    }
}

/// Sonnerie du réveil : salves de 0,75 s toutes les 1,5 s ; renvoie (inclinaison, force des ondes, n° de salve).
pub(crate) fn ringing(age: f32) -> Option<(f32, f32, u32)> {
    let age = age - 0.15;
    if age < 0.0 { return None; }
    let n = (age / 1.5) as u32;
    let t = age - n as f32 * 1.5;
    if t > 0.75 { return Some((0.0, 0.0, n)); }
    let env = (t / 0.75 * std::f32::consts::PI).sin();
    Some(((t * 42.0).sin() * 0.38 * env, env, n))
}

impl App {
    /// Avant le pas des ressorts : à chaque salve du réveil ou à l'ouverture de la carte « C'est l'heure »,
    /// l'encoche fait un petit sursaut (on pousse la vitesse du ressort, il rebondit tout seul).
    pub(crate) fn attention(&mut self) {
        let alarm = self.toast.as_ref().filter(|t| t.icon == Some(Icon::Alarm) && Instant::now() < t.until).map(|t| t.born);
        let card = self.meeting_card.as_ref().filter(|_| self.view == View::Meeting).map(|(_, t)| *t)
            .or(self.m.pomo_end.filter(|_| self.view == View::PomoEnd).map(|(_, t)| t));
        let (born, n) = match (alarm, card) {
            (Some(b), _) if self.view == View::Collapsed => (b, ringing(b.elapsed().as_secs_f32()).map(|r| r.2)),
            // la carte : un sursaut à l'ouverture puis toutes les 4 s
            (_, Some(b)) => (b, (b.elapsed().as_secs_f32() > 0.25).then(|| ((b.elapsed().as_secs_f32() - 0.25) / 4.0) as u32)),
            _ => { self.x.kick = None; return; }
        };
        let Some(n) = n else { return };
        if self.x.kick.is_some_and(|(b, k)| b == born && k == n) { return; }
        self.x.kick = Some((born, n));
        self.w.velocity += 420.0;
        self.h.velocity += 140.0;
    }

    /// Aperçu des alertes de réunion (bouton de l'agenda, ou PERCH_DEMO=reveil|reunion au démarrage).
    pub(crate) fn demo_alert(&mut self, card: bool) {
        let n = now_ms();
        let next = self.plans.next_meeting(n).filter(|m| m.start - n < 12 * 3_600_000);
        let title = next.as_ref().map(|m| m.title.clone()).unwrap_or_else(|| "Daily de l'équipe".into());
        if card {
            let m = perch::worklog::plan::Meeting { start: n, end: n + 30 * 60_000, title, join: next.and_then(|m| m.join) };
            self.meeting_card = Some((m, Instant::now()));
            self.view = View::Meeting;
        } else {
            self.view = View::Collapsed;
            self.hold_peek = Some(Instant::now() + Duration::from_millis(2500));
            self.badge(Icon::Alarm, format!("Dans 5 min · {}", short(&title, 40)), pal().warn, 7.5);
        }
    }

    /// Contour qui pulse autour de l'encoche pendant la carte de réunion.
    pub(crate) fn attention_outline(&self, p: &egui::Painter, shape: Rect, t: f32) {
        let Some((_, born)) = self.meeting_card.as_ref().filter(|_| self.view == View::Meeting) else { return };
        let a = born.elapsed().as_secs_f32();
        let pulse = 0.35 + 0.65 * (0.5 + 0.5 * (a * 3.2).sin());
        let rad = notch_radius(shape) as u8;
        p.rect_stroke(shape.shrink(1.0), egui::CornerRadius { nw: 0, ne: 0, sw: rad, se: rad }, Stroke::new(1.6, pal().accent.gamma_multiply(pulse * t)), egui::StrokeKind::Inside);
    }
}

fn lyrics_key(m: &Media) -> String { format!("{}|{}", m.artist, m.title) }
