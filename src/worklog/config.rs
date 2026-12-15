use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Réglages, dans `%LOCALAPPDATA%\Perch\config.json` (créé au premier lancement).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Minutes entre deux questions.
    pub interval_min: u32,
    pub port: u16,
    /// Id de l'extension autorisée (chrome://extensions). Vide = toute extension Chrome/Edge locale.
    pub extension_id: String,
    /// Au-delà de ce temps sans clavier ni souris, la période en cours est abandonnée (pause, réunion hors PC…).
    pub idle_reset_min: u32,
    /// Plage horaire où l'on pose la question (heures locales, fin exclue).
    pub day_start_h: u32,
    pub day_end_h: u32,
    /// Afficher le lecteur de musique (seulement quand quelque chose joue). false = jamais.
    pub music: bool,
    /// Historique du presse-papiers (textes seulement, en mémoire, jamais écrit sur disque). false = désactivé.
    pub clipboard: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { interval_min: 20, port: super::DEFAULT_PORT, extension_id: String::new(), idle_reset_min: 15, day_start_h: 7, day_end_h: 20, music: true, clipboard: true }
    }
}

impl Config {
    pub fn load_or_create(path: &Path) -> Config {
        match std::fs::read_to_string(path) {
            Ok(s) => serde_json::from_str::<Config>(&s).map(|c| c.sane()).unwrap_or_default(),
            Err(_) => {
                let c = Config::default();
                if let Some(d) = path.parent() { let _ = std::fs::create_dir_all(d); }
                let _ = std::fs::write(path, serde_json::to_string_pretty(&c).unwrap());
                c
            }
        }
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        std::fs::write(path, serde_json::to_string_pretty(self).unwrap())
    }
    fn sane(mut self) -> Self {
        self.interval_min = self.interval_min.clamp(5, 240);
        if self.port < 1024 { self.port = super::DEFAULT_PORT; }
        self.idle_reset_min = self.idle_reset_min.max(1);
        self.day_end_h = self.day_end_h.clamp(1, 24);
        self.day_start_h = self.day_start_h.min(self.day_end_h - 1);
        self
    }
}

/// `%LOCALAPPDATA%\Perch` (ou `~/.local/share/perch` hors Windows, pour les tests).
pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PERCH_DIR") { return PathBuf::from(d); }
    if let Some(d) = std::env::var_os("LOCALAPPDATA") { return PathBuf::from(d).join("Perch"); }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join(".local/share/perch")
}
