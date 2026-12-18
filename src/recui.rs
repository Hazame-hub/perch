//! Enregistrer l'écran : carte du lanceur (« rec », « gif », « vidéo »), raccourci (Ctrl+Alt+R par défaut),
//! choix de la zone, compte à rebours 3-2-1 dans l'encoche, pastille rouge « REC » pendant l'enregistrement,
//! puis le fichier (Vidéos\Perch) posé sur l'étagère avec Copier / Ouvrir / Dossier.
use super::*;
use perch::worklog::rec::{self, Format};
use std::path::PathBuf;
use ui::files;
use ui::rec::{Area, Phase, Pick, Recorder};

const RED: Color32 = Color32::from_rgb(255, 69, 58);

#[derive(Default)]
pub(crate) struct Rec {
    pick: Option<Pick>,
    /// Compte à rebours avant de démarrer : début, zone.
    countdown: Option<(Instant, Area)>,
    pub cur: Option<Recorder>,
    /// Dernier fichier enregistré : chemin, taille, format, durée (s), quand.
    pub last: Option<(PathBuf, u64, Format, u64, Instant)>,
    /// Format demandé par la recherche du lanceur (« gif », « vidéo ») ; sinon celui des réglages.
    hint: Option<Format>,
}

impl Rec {
    /// Quelque chose est en cours : choix de la zone, compte à rebours, enregistrement ou sauvegarde.
    pub fn busy(&self) -> bool { self.pick.is_some() || self.countdown.is_some() || self.cur.is_some() }
    pub fn countdown_or_pick(&self) -> bool { self.pick.is_some() || self.countdown.is_some() }
}

/// Recherche du lanceur qui demande l'enregistreur ; Some(None) = sans préférence de format.
pub(crate) fn query(first: &str) -> Option<Option<Format>> {
    Some(match first {
        "gif" => Some(Format::Gif),
        "mp4" | "vidéo" | "video" | "film" => Some(Format::Mp4),
        "rec" | "record" | "enregistrer" | "enregistrement" | "capture" | "capturer" | "screen" | "écran" | "ecran" | "screencast" => None,
        _ => return None,
    })
}

impl App {
    fn rec_format(&self) -> Format { self.x.rec.hint.unwrap_or(if self.cfg.rec_format == "gif" { Format::Gif } else { Format::Mp4 }) }

    fn rec_dir(&self) -> PathBuf {
        if self.cfg.rec_dir.trim().is_empty() { rec::default_dir(ui::rec::videos_dir()) } else { PathBuf::from(self.cfg.rec_dir.trim()) }
    }

    /// Démarre : zone donnée (écran entier) ou voile de choix.
    pub(crate) fn rec_begin(&mut self, ctx: &egui::Context, area: Option<Area>) {
        if self.x.rec.busy() { return; }
        self.x.launch_q.clear();
        self.view = View::Collapsed;
        match area {
            Some(a) => self.x.rec.countdown = Some((Instant::now(), a)),
            None => { let c = ctx.clone(); self.x.rec.pick = Some(ui::rec::pick_area(move || c.request_repaint())); }
        }
    }

    pub(crate) fn rec_stop(&mut self) {
        if let Some(r) = self.x.rec.cur.as_mut() && !r.stopping() { r.stop(); }
    }

    /// Raccourci : démarre (voile de choix), annule le compte à rebours, ou arrête.
    pub(crate) fn rec_toggle(&mut self, ctx: &egui::Context) {
        if self.x.rec.countdown.take().is_some() { self.island(Icon::Close, tr("Enregistrement annulé"), SUB); return; }
        if self.x.rec.cur.is_some() { self.rec_stop(); return; }
        if self.x.rec.pick.is_none() { self.x.rec.hint = None; self.rec_begin(ctx, None); }
    }

    /// À chaque image : choix terminé, fin du compte à rebours, fin de l'enregistrement.
    pub(crate) fn rec_tick(&mut self, ctx: &egui::Context) {
        if self.keys.rec.take() { self.rec_toggle(ctx); }
        if let Some(p) = &self.x.rec.pick {
            let got = p.lock().unwrap().take();
            if let Some(r) = got {
                self.x.rec.pick = None;
                match r { Some(a) => self.x.rec.countdown = Some((Instant::now(), a)), None => self.island(Icon::Close, tr("Enregistrement annulé"), SUB) }
            }
        }
        if let Some((t, a)) = self.x.rec.countdown {
            if ui::wintools::esc_down() { self.x.rec.countdown = None; self.island(Icon::Close, tr("Enregistrement annulé"), SUB); }
            else if t.elapsed() >= Duration::from_millis(3000) {
                self.x.rec.countdown = None;
                let fmt = self.rec_format();
                let path = rec::file_name(&self.rec_dir(), Local::now(), fmt);
                ui::rec::exclude_from_capture(self.hwnd, true);
                let c = ctx.clone();
                self.x.rec.cur = Some(ui::rec::start(a, fmt, path, self.cfg.rec_cursor, self.cfg.rec_gif_width, move || c.request_repaint()));
            }
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        let done = match self.x.rec.cur.as_ref().map(|r| r.phase()) { Some(Phase::Done(r)) => Some(r), _ => None };
        if let Some(res) = done {
            let r = self.x.rec.cur.take().unwrap();
            ui::rec::exclude_from_capture(self.hwnd, false);
            match res {
                Ok(p) => {
                    let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
                    let secs = r.started.elapsed().as_secs();
                    self.x.shelf.add(std::slice::from_ref(&p));
                    let what = if r.fmt == Format::Gif { "GIF enregistré" } else { "Vidéo enregistrée" };
                    self.island(Icon::Rec, format!("{} · {} · {}", tr(what), rec::clock(secs), perch::worklog::shelf::size(size)), pal().ok);
                    self.x.rec.last = Some((p, size, r.fmt, secs, Instant::now()));
                }
                Err(e) => self.toast(format!("{} : {e}", tr("Enregistrement impossible")), pal().warn, 6.0),
            }
        }
        if self.x.rec.cur.is_some() { ctx.request_repaint_after(Duration::from_millis(250)); }
    }

    /// Encoche repliée : 3-2-1, puis pastille rouge « REC » et le temps, ou « Enregistrement du fichier… ».
    pub(crate) fn rec_collapsed(&mut self, ui: &mut egui::Ui) -> bool {
        if self.x.rec.pick.is_some() {
            ui.horizontal_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
                icons::paint(ui.painter(), r, Icon::Rec, RED);
                ui.label(rt("Choisis une fenêtre ou une zone").font(reg(13.0)));
            });
            return true;
        }
        if let Some((t, _)) = self.x.rec.countdown {
            let el = t.elapsed().as_secs_f32();
            let n = (3.0 - el).ceil().max(1.0) as i32;
            let k = el.fract();
            ui.horizontal_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
                ui::anim::ring(ui.painter(), r.center(), 8.0, 1.0 - k, RED);
                ui.label(rt("Enregistrement dans").font(reg(13.0)).color(SUB));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // chaque chiffre arrive un peu gros puis se pose
                    let s = 17.0 + 8.0 * (1.0 - smooth((k / 0.35).min(1.0)));
                    ui.label(rt(n.to_string()).font(bold(s)).color(RED));
                });
            });
            ui.ctx().request_repaint();
            return true;
        }
        let Some(r) = self.x.rec.cur.as_ref() else { return false };
        let saving = r.stopping() || matches!(r.phase(), Phase::Saving);
        let secs = r.secs();
        let fmt = r.fmt;
        ui.horizontal_centered(|ui| {
            let (d, _) = ui.allocate_exact_size(vec2(14.0, 14.0), egui::Sense::hover());
            let t = ui.input(|i| i.time) as f32;
            let pulse = if saving { 1.0 } else { 0.55 + 0.45 * (t * 3.0).sin().abs() };
            ui.painter().circle_filled(d.center(), 5.0, if saving { SUB } else { RED.gamma_multiply(pulse) });
            ui.label(rt(if saving { "Enregistrement du fichier…" } else if fmt == Format::Gif { "GIF" } else { "REC" }).font(bold(13.0)).color(if saving { SUB } else { INK }));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(rt(rec::clock(secs)).font(bold(17.0)).color(if saving { SUB } else { RED }));
            });
        });
        ui.ctx().request_repaint_after(Duration::from_millis(60));
        true
    }

    /// Accueil : l'enregistrement en cours (bouton Arrêter), ou le dernier fichier pendant 10 min.
    pub(crate) fn rec_row(&mut self, ui: &mut egui::Ui) {
        if let Some(r) = self.x.rec.cur.as_ref() {
            let (secs, fmt, area, saving) = (r.secs(), r.fmt, r.area, r.stopping());
            let st = r.status.lock().unwrap().clone();
            let mut stop = false;
            design::card(ui, |ui| {
                ui.horizontal(|ui| {
                    let (b, _) = ui.allocate_exact_size(vec2(34.0, 34.0), egui::Sense::hover());
                    ui.painter().circle_filled(b.center(), 17.0, RED.gamma_multiply(0.22));
                    icons::paint(ui.painter(), b.shrink(9.0), Icon::Rec, RED);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(rt(if fmt == Format::Gif { "Enregistrement GIF" } else { "Enregistrement vidéo" }).font(bold(15.0)));
                        let dropped = if st.dropped > 0 { format!(" · {} {}", st.dropped, tr("images sautées")) } else { String::new() };
                        ui.label(rt(format!("{} · {}{dropped}", area.label(), tr(if area.window.is_some() { "fenêtre" } else { "zone" }))).font(reg(12.0)).color(SUB));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !saving && design::tint_pill(ui, "Arrêter", Some(Icon::Stop), RED, true).hover_tr(format!("{} {}", tr("ou"), self.cfg.hotkey_rec)).clicked() { stop = true; }
                        ui.label(rt(rec::clock(secs)).font(bold(22.0)).color(if saving { SUB } else { RED }));
                    });
                });
            });
            if stop { self.rec_stop(); }
            return;
        }
        let Some((p, size, fmt, secs, at)) = self.x.rec.last.clone() else { return };
        if at.elapsed() > Duration::from_secs(600) { return; }
        design::card(ui, |ui| self.rec_last(ui, &p, size, fmt, secs));
    }

    /// Ligne du dernier fichier : nom, taille, Copier / Ouvrir / Dossier.
    fn rec_last(&mut self, ui: &mut egui::Ui, p: &std::path::Path, size: u64, fmt: Format, secs: u64) {
        ui.horizontal(|ui| {
            let (b, _) = ui.allocate_exact_size(vec2(30.0, 30.0), egui::Sense::hover());
            ui.painter().circle_filled(b.center(), 15.0, pal().ok.gamma_multiply(0.22));
            icons::paint(ui.painter(), b.shrink(8.0), Icon::Rec, pal().ok);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                ui.label(rt(short(&name, 34)).font(bold(13.5)));
                ui.label(rt(format!("{} · {} · {}", if fmt == Format::Gif { "GIF" } else { "MP4" }, rec::clock(secs), perch::worklog::shelf::size(size))).font(reg(12.0)).color(SUB));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if icons::button(ui, Icon::File, 15.0, "Afficher dans le dossier").clicked() { files::reveal(p); }
                if icons::button(ui, Icon::Play, 15.0, "Ouvrir").clicked() { files::open(p); }
                if design::tint_pill(ui, "Copier", Some(Icon::Clip), pal().accent, true).hover_tr("Copier le fichier : Ctrl+V le colle dans Teams, un mail, un ticket…").clicked() {
                    if files::copy_files(&[p.to_path_buf()]) { self.island(Icon::Clip, tr("Fichier copié · Ctrl+V pour le coller"), pal().ok); }
                    else { self.toast("Copie impossible", pal().warn, 2.0); }
                }
            });
        });
    }

    /// Carte du lanceur. `hint` : format tapé (« gif », « vidéo »). Entrée = choisir une fenêtre ou une zone.
    pub(crate) fn rec_card(&mut self, ui: &mut egui::Ui, hint: Option<Format>, enter: bool) -> bool {
        self.x.rec.hint = hint;
        if self.x.rec.cur.is_some() {
            self.rec_row(ui);
            return false;
        }
        let fmt = self.rec_format();
        let ctx = ui.ctx().clone();
        let mut go: Option<Option<Area>> = None;
        ui.horizontal(|ui| {
            let (b, _) = ui.allocate_exact_size(vec2(30.0, 30.0), egui::Sense::hover());
            ui.painter().circle_filled(b.center(), 15.0, RED.gamma_multiply(0.22));
            icons::paint(ui.painter(), b.shrink(8.0), Icon::Rec, RED);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(rt("Enregistrer l'écran").font(bold(15.0)));
                ui.label(rt(format!("{} · {}", tr("Perch n'apparaît pas dans l'enregistrement"), self.cfg.hotkey_rec)).font(reg(12.0)).color(SUB));
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (f, label, tip) in [(Format::Mp4, "Vidéo MP4", "24 images/s, taille réelle, jusqu'à 1 h"), (Format::Gif, "GIF", "12 images/s, réduit à la largeur choisie, jusqu'à 5 min")] {
                let on = fmt == f;
                let b = egui::Button::new(rt(label).font(bold(12.5)).color(if on { RED } else { SUB })).fill(if on { RED.gamma_multiply(0.18) } else { FIELD }).corner_radius(12);
                if ui.add(b).hover_tr(tip).clicked() { self.cfg.rec_format = f.ext().into(); self.x.rec.hint = None; let _ = self.cfg.save(&data_dir().join("config.json")); }
            }
            ui.add_space(8.0);
            if fmt == Format::Gif {
                for wdt in [640u32, 960, 1280] {
                    let on = self.cfg.rec_gif_width == wdt;
                    let b = egui::Button::new(rt(format!("{wdt} px")).font(reg(12.0)).color(if on { INK } else { SUB })).fill(if on { Color32::from_rgb(44, 44, 50) } else { FIELD }).corner_radius(12);
                    if ui.add(b).hover_tr("Largeur maximale du GIF").clicked() { self.cfg.rec_gif_width = wdt; let _ = self.cfg.save(&data_dir().join("config.json")); }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let on = self.cfg.rec_cursor;
                let b = egui::Button::new(rt("Souris").font(reg(12.0)).color(if on { INK } else { SUB })).fill(if on { Color32::from_rgb(44, 44, 50) } else { FIELD }).corner_radius(12);
                if ui.add(b).hover_tr("Montrer le pointeur de la souris dans l'enregistrement").clicked() { self.cfg.rec_cursor = !on; let _ = self.cfg.save(&data_dir().join("config.json")); }
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if design::tint_pill(ui, "Fenêtre ou zone…", Some(Icon::Target), RED, true).hover_tr("Survole une fenêtre et clique, ou glisse pour une zone · Entrée").clicked() { go = Some(None); }
            if design::tint_pill(ui, "Tout l'écran", Some(Icon::Rec), SUB, true).hover_tr("L'écran où se trouve la souris, après 3 s").clicked() { go = Some(ui::rec::screen_under_cursor()); }
        });
        ui.add_space(4.0);
        ui.label(rt(format!("{} {}", tr("Enregistré dans"), short(&self.rec_dir().display().to_string(), 60))).font(reg(11.5)).color(FAINT));
        if let Some((p, size, f, secs, _)) = self.x.rec.last.clone() {
            ui.add_space(6.0);
            self.rec_last(ui, &p, size, f, secs);
        }
        if enter && go.is_none() { go = Some(None); }
        match go {
            Some(a) => { self.rec_begin(&ctx, a); true }
            None => false,
        }
    }
}
