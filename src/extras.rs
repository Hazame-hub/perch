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

pub(crate) struct Extras {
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
    /// Une appli est en plein écran : l'encoche est cachée et la question attend.
    pub hidden: bool,
    fs_at: Instant,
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
}

impl Extras {
    pub fn new(cfg: &Config, ctx: &egui::Context, progress: Progress) -> Extras {
        let w = |c: &egui::Context| { let c = c.clone(); move || c.request_repaint() };
        Extras {
            audio: Audio::start(w(ctx)),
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
            hidden: false,
            fs_at: Instant::now(),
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
            if self.cfg.stats { self.x.stats = self.x.sampler.sample().or(self.x.stats); }
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        // plein écran (vidéo, diaporama, jeu) : on se cache, sauf si une question ou une réunion est à l'écran
        if self.cfg.hide_fullscreen && self.x.fs_at.elapsed() >= Duration::from_millis(400) {
            self.x.fs_at = Instant::now();
            let fs = display::fullscreen() && !matches!(self.view, View::Ask | View::Meeting);
            if fs != self.x.hidden {
                self.x.hidden = fs;
                if fs { self.view = View::Collapsed; ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos2(-30000.0, -30000.0))); }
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
                bluetooth::Event::Connected(d) => {
                    let b = d.battery.map(|b| format!(" · {b} %")).unwrap_or_default();
                    self.badge(Icon::Headset, format!("{} connecté{b}", short(&d.name, 30)), pal().accent, 4.0);
                }
                bluetooth::Event::Disconnected(d) => self.badge(Icon::Headset, format!("{} déconnecté", short(&d.name, 30)), SUB, 3.0),
            }
        }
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
        if let Some(d) = self.x.demo.take() { self.demo_alert(d == "reunion"); }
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
    pub(crate) fn in_call(&self) -> bool { self.cfg.calls && self.x.calls.current(now_ms()).is_some() }

    fn call_ended(&mut self, c: Call) {
        let mins = (c.end - c.start) / 60_000;
        // une réunion de l'agenda recouvre l'appel : son titre ; sinon « Appel Teams »
        let label = self.plans.meetings_between(c.start, c.end).into_iter().next().map(|m| format!("Réunion : {}", m.title))
            .unwrap_or_else(|| format!("Appel {}", c.app));
        self.open_ask(c.end.max(now_ms() - 60_000));
        self.text = label;
        self.list_hidden = true;
        self.toast(format!("Appel de {mins} min terminé"), pal().accent, 3.0);
    }

    /// Écran de l'encoche (config `screen`) : position en points pour OuterPosition. None = on garde le comportement
    /// d'origine (écran courant, hors Windows).
    pub(crate) fn place(&mut self, ctx: &egui::Context) -> bool {
        if self.x.hidden { return true; }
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
        let x = s.x + ((s.w as f32 - WIN.x * ppp) / 2.0) as i32;
        if self.x.screen != Some((x, s.y)) {
            self.x.screen = Some((x, s.y));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos2(x as f32 / ppp, s.y as f32 / ppp)));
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
        self.x.swipe += d.x;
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
            ui.label(RichText::new(format!("{:.0}", v * 100.0)).font(bold(12.5)).color(SUB));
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
            ui.label(RichText::new(format!("Appel {}", short(app, 18))).font(reg(13.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(mmss(el)).font(bold(13.0)).color(pal().ok));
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
            ui.label(RichText::new(short(&d.name, 22)).font(reg(12.5)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let f = progress::frac(&d);
                ui.label(RichText::new(f.map(|f| format!("{:.0} %", f * 100.0)).unwrap_or_else(|| shelf::size(d.received))).font(bold(12.0)).color(pal().accent));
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
        let muted = self.x.audio.mic_muted() == Some(true);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
            let only_cam = self.x.usage.mic.is_empty();
            icons::paint(ui.painter(), r, if only_cam { Icon::Cam } else if muted { Icon::MicOff } else { Icon::Mic }, if only_cam { pal().ok } else if muted { pal().over } else { pal().warn });
            let mut who = Vec::new();
            if !self.x.usage.mic.is_empty() { who.push(format!("Micro : {}", self.x.usage.mic.join(", "))); }
            if !self.x.usage.cam.is_empty() { who.push(format!("Caméra : {}", self.x.usage.cam.join(", "))); }
            let t = match self.x.calls.current(now_ms()) { Some((s, _)) => format!("Appel en cours · {}", mmss((now_ms() - s) as f64 / 1000.0)), None => who.join(" · ") };
            ui.label(RichText::new(short(&t, 48)).font(reg(13.0)).color(INK));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.x.audio.mic_muted().is_some() && pill(ui, if muted { "Rétablir le micro" } else { "Couper le micro" }, muted, true).clicked() {
                    self.x.audio.toggle_mic();
                    self.island(if muted { Icon::Mic } else { Icon::MicOff }, if muted { "Micro rétabli" } else { "Micro coupé" }, if muted { pal().ok } else { pal().over });
                }
            });
        });
        ui.add_space(4.0);
    }
    pub(crate) fn call_row_h(&self) -> f32 { if self.cfg.calls && (!self.x.usage.mic.is_empty() || !self.x.usage.cam.is_empty()) { 34.0 } else { 0.0 } }

    /// Deuxième rangée d'outils du survol : fichiers, lanceur, miroir ; à droite météo, processeur, mémoire.
    pub(crate) fn tools_row(&mut self, ui: &mut egui::Ui) {
        let files = self.x.shelf.list().len();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let ftxt = if files > 0 { format!("Fichiers · {files}") } else { "Fichiers".into() };
            if tool_chip(ui, Icon::File, &ftxt).clicked() { self.view = View::Shelf; }
            if tool_chip(ui, Icon::Terminal, "Lanceur").clicked() { self.open_launcher(); }
            if tool_chip(ui, Icon::Mirror, "Miroir").clicked() { self.view = View::Mirror; }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut parts = Vec::new();
                if let Some(w) = self.x.weather.lock().unwrap().clone() {
                    let place = self.cfg.weather.as_ref().map(|p| p.name.clone()).unwrap_or_default();
                    parts.push(format!("{:.0}° {} {}", w.temp, web::weather_label(w.code).1, place));
                }
                if let Some(s) = self.x.stats { parts.push(format!("CPU {:.0} % · RAM {:.0} %", s.cpu, s.ram)); }
                ui.label(RichText::new(parts.join(" · ")).font(reg(11.5)).color(FAINT));
            });
        });
    }

    /// Paroles : ligne en cours sous le titre (si activé et trouvées).
    pub(crate) fn lyric_line(&self, ui: &mut egui::Ui, m: &Media) {
        if !self.cfg.lyrics { return; }
        let g = self.x.lyrics.lock().unwrap();
        if g.0 != lyrics_key(m) || g.1.is_empty() { return; }
        let (cur, next) = web::lyric_at(&g.1, (m.position(now_ms()) * 1000.0) as u32);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(cur.unwrap_or("♪")).font(bold(14.0)).color(INK));
            if let Some(n) = next { ui.label(RichText::new(short(n, 60)).font(reg(12.0)).color(FAINT)); }
        });
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }
    pub(crate) fn lyric_h(&self, m: Option<&Media>) -> f32 {
        let Some(m) = m.filter(|_| self.cfg.lyrics) else { return 0.0 };
        let g = self.x.lyrics.lock().unwrap();
        if g.0 == lyrics_key(m) && !g.1.is_empty() { 44.0 } else { 0.0 }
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
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, if hovering { "Lâche pour poser les fichiers ici" } else { "Glisse des fichiers ici" }, reg(14.0), col);
            if list.is_empty() { return; }
            ui.add_space(6.0);
        }
        let mut remove = None;
        egui::ScrollArea::vertical().id_salt("etagere").max_height(5.0 * 34.0).auto_shrink([false, true]).show(ui, |ui| {
            for p in &list {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), egui::Sense::hover());
                    icons::paint(ui.painter(), r, Icon::File, SUB);
                    ui.label(RichText::new(short(&shelf::describe(p), 44)).font(reg(13.5)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::button(ui, Icon::Close, 11.0, "Retirer").clicked() { remove = Some(p.clone()); }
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
        if let Some(p) = remove { self.x.shelf.remove(&p); }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if pill(ui, &format!("Tout copier ({})", list.len()), false, true).clicked() && files::copy_files(&list) {
                self.toast(format!("{} fichiers copiés : Ctrl+V pour les coller", list.len()), pal().ok, 2.5);
            }
            if pill(ui, "Vider l'étagère", false, true).clicked() { self.x.shelf.clear(); }
        });
    }
    pub(crate) fn shelf_h(&self) -> f32 { let n = self.x.shelf.list().len(); if n == 0 { 150.0 } else { 120.0 + 34.0 * n.min(5) as f32 } }

    fn open_launcher(&mut self) {
        self.view = View::Launcher;
        self.want_focus = true;
        self.x.launch_q.clear();
        self.x.armed = None;
        self.x.cmds = if self.cfg.shell_history {
            files::ps_history_path().and_then(|p| std::fs::read_to_string(p).ok()).map(|h| launcher::recent_commands(&h, 30)).unwrap_or_default()
        } else { Vec::new() };
    }

    pub(crate) fn launcher_view(&mut self, ui: &mut egui::Ui) {
        self.header(ui, "Lanceur", "scripts et dernières commandes PowerShell");
        ui.add_space(6.0);
        let r = ui.add(egui::TextEdit::singleline(&mut self.x.launch_q).hint_text(RichText::new("Rechercher…").color(FAINT))
            .font(reg(14.0)).desired_width(f32::INFINITY).margin(vec2(10.0, 6.0)));
        if self.want_focus { r.request_focus(); self.want_focus = false; }
        let q = perch::worklog::plan::fold(&self.x.launch_q);
        let hit = |s: &str| q.split_whitespace().all(|w| perch::worklog::plan::fold(s).contains(w));
        let scripts: Vec<launcher::Script> = self.cfg.scripts.iter().filter(|s| hit(&s.name) || hit(&s.command)).cloned().collect();
        let cmds: Vec<String> = self.x.cmds.iter().filter(|c| hit(c)).cloned().collect();
        ui.add_space(4.0);
        let mut run: Option<(String, String, Option<String>)> = None;
        let mut copy: Option<String> = None;
        egui::ScrollArea::vertical().id_salt("lanceur").max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
            if scripts.is_empty() && cmds.is_empty() {
                ui.label(RichText::new(if self.cfg.scripts.is_empty() && self.x.cmds.is_empty() {
                    "Aucun script ni historique. Ajoute des scripts dans config.json (clé « scripts »)."
                } else { "Rien ne correspond" }).font(reg(12.5)).color(FAINT));
            }
            if !scripts.is_empty() { ui.label(RichText::new("Scripts").font(bold(12.0)).color(SUB)); }
            for s in &scripts {
                let id = format!("script:{}", s.name);
                if let Some(a) = self.launch_row(ui, &id, &s.name, &s.command) {
                    if a { run = Some((s.command.clone(), s.shell.clone().unwrap_or_default(), s.cwd.clone())); } else { copy = Some(s.command.clone()); }
                }
            }
            if !cmds.is_empty() { ui.add_space(4.0); ui.label(RichText::new("Dernières commandes").font(bold(12.0)).color(SUB)); }
            for c in &cmds {
                let id = format!("cmd:{c}");
                if let Some(a) = self.launch_row(ui, &id, "", c) { if a { run = Some((c.clone(), String::new(), None)); } else { copy = Some(c.clone()); } }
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
    }

    /// Une ligne du lanceur. Renvoie Some(true) = lancer (second clic), Some(false) = copier.
    fn launch_row(&mut self, ui: &mut egui::Ui, id: &str, name: &str, cmd: &str) -> Option<bool> {
        let mut out = None;
        let armed = self.x.armed.as_ref().is_some_and(|(a, t)| a == id && t.elapsed() < Duration::from_secs(4));
        let risky = launcher::risky(cmd);
        ui.horizontal(|ui| {
            let one = cmd.lines().next().unwrap_or(cmd);
            if name.is_empty() { ui.label(RichText::new(short(one, 50)).font(egui::FontId::monospace(12.5)).color(INK)).on_hover_text(cmd); }
            else {
                ui.label(RichText::new(short(name, 22)).font(bold(13.0)));
                ui.label(RichText::new(short(one, 30)).font(egui::FontId::monospace(11.5)).color(FAINT));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if armed { if risky { "Vraiment lancer ?" } else { "Confirmer" } } else { "Lancer" };
                let b = ui.add(egui::Button::new(RichText::new(label).font(bold(12.0)).color(if armed && risky { Color32::WHITE } else { INK }))
                    .fill(if armed { if risky { pal().over.gamma_multiply(0.7) } else { pal().accent.gamma_multiply(0.45) } } else { FIELD }).corner_radius(12));
                if b.clicked() {
                    if armed { out = Some(true); } else { self.x.armed = Some((id.to_string(), Instant::now())); }
                }
                if ui.add(egui::Button::new(RichText::new("Copier").font(reg(12.0)).color(SUB)).fill(FIELD).corner_radius(12)).clicked() { out = Some(false); }
                if risky { ui.label(RichText::new("⚠").font(bold(12.0)).color(pal().warn)); }
            });
        });
        if armed { ui.ctx().request_repaint_after(Duration::from_millis(250)); }
        out
    }

    /// Hauteur du lanceur : suit le nombre de lignes (scripts, titres de section, commandes), 300 px de liste au plus.
    pub(crate) fn launcher_h(&self) -> f32 {
        let (a, b) = (self.cfg.scripts.len(), self.x.cmds.len());
        let rows = (a + b) as f32 * 30.0 + if a > 0 { 22.0 } else { 0.0 } + if b > 0 { 26.0 } else { 0.0 };
        122.0 + rows.clamp(30.0, 300.0)
    }

    pub(crate) fn mirror_view(&mut self, ui: &mut egui::Ui) {
        self.header(ui, "Miroir", "aperçu de la caméra, rien n'est enregistré");
        ui.add_space(6.0);
        match (&self.x.mirror, self.x.camera.as_ref().and_then(|c| c.error())) {
            (_, Some(e)) => { ui.label(RichText::new(e).font(reg(13.0)).color(pal().warn)); }
            (Some(t), _) => {
                let w = ui.available_width();
                let s = t.resolution_vec2();
                ui.add(egui::Image::new(t).fit_to_exact_size(vec2(w, w * s.y / s.x.max(1.0))).corner_radius(14));
            }
            (None, None) => { ui.label(RichText::new("Ouverture de la caméra…").font(reg(13.0)).color(SUB)); }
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
        let card = self.meeting_card.as_ref().filter(|_| self.view == View::Meeting).map(|(_, t)| *t);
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
