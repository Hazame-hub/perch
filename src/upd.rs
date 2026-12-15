//! Mise à jour en un clic depuis les Releases GitHub (vérification toutes les 6 h, si activée).
use super::*;
use perch::worklog::update::{self, Release};
use std::sync::Mutex;
use design::card;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Upd { Idle, Available(Release), Busy(String), Ready, Failed(String, Release) }

pub(crate) struct Updater { pub state: Arc<Mutex<Upd>>, pub announced: bool }

impl Updater {
    pub fn start(enabled: bool, ctx: &egui::Context) -> Updater {
        cleanup();
        let state = Arc::new(Mutex::new(Upd::Idle));
        if enabled {
            let (st, c) = (state.clone(), ctx.clone());
            let _ = std::thread::Builder::new().name("perch-update".into()).spawn(move || {
                std::thread::sleep(Duration::from_secs(20));
                loop {
                    if let Some(r) = ui::net::get(update::LATEST_URL).ok().and_then(|b| update::parse_latest(&b))
                        && update::newer(&r.version, env!("CARGO_PKG_VERSION")) {
                        let mut g = st.lock().unwrap();
                        if matches!(*g, Upd::Idle | Upd::Failed(..)) { *g = Upd::Available(r); c.request_repaint(); }
                    }
                    std::thread::sleep(Duration::from_secs(6 * 3600));
                }
            });
        }
        Updater { state, announced: false }
    }
    pub fn get(&self) -> Upd { self.state.lock().unwrap().clone() }

    /// Télécharge, vérifie l'empreinte, remplace l'exécutable ; l'appli redémarre ensuite.
    pub fn install(&self, r: Release, ctx: &egui::Context) {
        let (st, c) = (self.state.clone(), ctx.clone());
        *st.lock().unwrap() = Upd::Busy(format!("Téléchargement de Perch {}…", r.version));
        let rel = r.clone();
        let _ = std::thread::spawn(move || {
            let res = (|| -> Result<(), String> {
                let want = update::expected_sha(&ui::net::get(&r.sha_url)?).ok_or("empreinte illisible")?;
                let bytes = ui::net::get_bytes(&r.exe_url)?;
                if bytes.len() < 500_000 || !bytes.starts_with(b"MZ") { return Err("fichier reçu invalide".into()); }
                if update::sha256_hex(&bytes) != want { return Err("empreinte différente : mise à jour refusée".into()); }
                replace_exe(&bytes)
            })();
            *st.lock().unwrap() = match res { Ok(()) => Upd::Ready, Err(e) => Upd::Failed(e, rel) };
            c.request_repaint();
        });
    }
}

fn exe_paths() -> Option<(std::path::PathBuf, std::path::PathBuf, std::path::PathBuf)> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    Some((exe, dir.join("perch.new.exe"), dir.join("perch.old.exe")))
}

/// Windows permet de renommer un exécutable en cours d'exécution, pas de l'écraser.
fn replace_exe(bytes: &[u8]) -> Result<(), String> {
    let (exe, new, old) = exe_paths().ok_or("chemin de l'appli introuvable")?;
    std::fs::write(&new, bytes).map_err(|e| format!("écriture impossible : {e}"))?;
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| { let _ = std::fs::remove_file(&new); format!("remplacement impossible : {e}") })?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(format!("remplacement impossible : {e}"));
    }
    Ok(())
}

/// Restes d'une mise à jour précédente.
fn cleanup() {
    if let Some((_, new, old)) = exe_paths() { let _ = std::fs::remove_file(new); let _ = std::fs::remove_file(old); }
}

/// Relance la nouvelle version (qui attend la fermeture de celle-ci) puis quitte.
pub(crate) fn restart() {
    if let Ok(exe) = std::env::current_exe() && std::process::Command::new(exe).arg("--updated").spawn().is_ok() { std::process::exit(0); }
}

impl App {
    /// À chaque image : annonce une seule fois dans l'encoche ; redémarre quand la nouvelle version est en place.
    pub(crate) fn update_tick(&mut self) {
        let st = self.upd.get();
        if let Upd::Available(r) = &st && !self.upd.announced {
            self.upd.announced = true;
            self.island(Icon::Download, format!("Perch {} disponible · survole l'encoche", r.version), pal().accent);
        }
        if st == Upd::Ready { restart(); }
    }
    /// Bandeau de l'accueil quand une version est disponible.
    pub(crate) fn update_row(&mut self, ui: &mut egui::Ui) {
        let st = self.upd.get();
        let (text, col, action): (String, Color32, Option<&str>) = match &st {
            Upd::Idle | Upd::Ready => return,
            Upd::Available(r) => (format!("Perch {} est disponible", r.version), INK, Some("Mettre à jour")),
            Upd::Busy(t) => (t.clone(), SUB, None),
            Upd::Failed(e, _) => (format!("Mise à jour : {e}"), pal().warn, Some("Réessayer")),
        };
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
                icons::paint(ui.painter(), r, Icon::Download, pal().accent);
                ui.label(RichText::new(text).font(reg(13.0)).color(col));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let timer = self.focus.run.is_some() || self.m.pomo.is_some();
                    if let Some(a) = action {
                        let b = pill(ui, a, true, !timer).on_hover_text(if timer { "Après le minuteur" } else { "Télécharge, vérifie l'empreinte et redémarre Perch" });
                        if b.clicked() {
                            if let Upd::Available(r) | Upd::Failed(_, r) = st.clone() { self.upd.install(r, ui.ctx()); }
                        }
                    }
                });
            });
        });
    }
}
