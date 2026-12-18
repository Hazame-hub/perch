//! Appairage avec l'extension : Perch retient la première extension qui l'appelle ; une autre (nouvelle version
//! dézippée ailleurs, Firefox…) est refusée jusqu'à ce qu'on l'autorise ici, d'un clic.
use super::*;
use design::card;
use std::sync::OnceLock;

/// Partagé avec le serveur local (créé dans `main`).
pub(crate) static PAIRING: OnceLock<server::Pairing> = OnceLock::new();

fn short_id(id: &str) -> String { if id.chars().count() > 12 { format!("{}…", id.chars().take(10).collect::<String>()) } else { id.to_string() } }

impl App {
    /// Enregistre la liste quand elle change ; une fois par extension refusée, une pastille.
    pub(crate) fn pair_tick(&mut self) {
        let Some(p) = PAIRING.get() else { return };
        if let Some(ids) = p.take_changed() && ids != self.cfg.extension_id {
            self.cfg.extension_id = ids;
            let _ = self.cfg.save(&data_dir().join("config.json"));
        }
        let pending = p.0.lock().unwrap().pending.clone();
        if pending != self.x.pair_seen {
            if pending.is_some() { self.badge(Icon::Lock, tr("Une autre extension veut se relier à Perch · survole pour répondre"), pal().warn, 8.0); }
            self.x.pair_seen = pending;
        }
    }

    /// Carte de l'accueil, seulement quand une extension inconnue attend.
    pub(crate) fn pair_card(&mut self, ui: &mut egui::Ui) {
        let Some(p) = PAIRING.get() else { return };
        let Some(id) = p.0.lock().unwrap().pending.clone() else { return };
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), egui::Sense::hover());
                icons::paint(ui.painter(), r, Icon::Lock, pal().warn);
                ui.label(rt("Autre extension").font(bold(12.0)).color(SUB));
                ui.label(rt(short_id(&id)).font(reg(11.5)).color(FAINT));
            });
            ui.label(rt("Nouvelle version du planner, ou autre navigateur ? Autorise-la seulement si c'est la tienne.").font(reg(12.5)));
            ui.horizontal(|ui| {
                if pill(ui, "Autoriser", true, true).clicked() { p.answer(true); self.island(Icon::Check, tr("Extension reliée"), pal().ok); }
                if pill(ui, "Refuser", false, true).clicked() { p.answer(false); }
            });
        });
    }

    /// Réglages : extensions reliées, et « Oublier » pour en relier une autre.
    pub(crate) fn pair_settings(&mut self, ui: &mut egui::Ui) {
        let Some(p) = PAIRING.get() else { return };
        let ids = p.0.lock().unwrap().ids.clone();
        ui.horizontal(|ui| {
            ui.label(rt("Extension").font(reg(13.0)).color(SUB));
            if ids.is_empty() { ui.label(rt("pas encore reliée : la première qui appelle Perch sera retenue").font(reg(13.0)).color(FAINT)); }
            else {
                ui.label(rt(format!("{} {}", tr("reliée"), ids.iter().map(|i| short_id(i)).collect::<Vec<_>>().join(", "))).font(reg(13.0)));
                if pill(ui, "Oublier", false, true).hover_tr("La prochaine extension qui appelle Perch sera reliée à la place").clicked() { p.forget(); }
            }
        });
    }
}
