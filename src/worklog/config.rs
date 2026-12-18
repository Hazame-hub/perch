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
    /// Raccourci global qui ouvre la question tout de suite (« Ctrl+Alt+Space », « Win+Shift+J »…). Vide = aucun.
    pub hotkey: String,
    /// Raccourcis : commencer/arrêter le mode travail, changer de tâche, pause (vide = aucun).
    pub hotkey_work: String,
    pub hotkey_task: String,
    pub hotkey_pause: String,
    /// Chercher une nouvelle version sur GitHub (toutes les 6 h ; rien n'est installé sans clic).
    pub update_check: bool,
    /// Alertes « commande terminée » reçues sur 127.0.0.1:notify_port (à transférer par SSH, voir README).
    pub notify: bool,
    pub notify_port: u16,
    /// Coder : adresse https de l'instance et jeton de session chiffré par Windows (DPAPI, « dpapi:… »).
    pub coder_url: String,
    pub coder_token: String,
    /// Lien privé du calendrier publié (ICS d'Outlook), chiffré par Windows (« dpapi:… »). Vide = pas de calendrier.
    pub ics_url: String,
    /// Fin d'un appel pendant une réunion dont on connaît le ticket : saisi tout seul.
    pub call_autolog: bool,
    /// Titre de réunion (en minuscules) → ticket, appris quand on répond avec une clé après un appel.
    pub meeting_tickets: std::collections::BTreeMap<String, String>,
    /// Page Confluence (titre) → ticket : son temps compte pour ce ticket.
    pub confluence_links: std::collections::BTreeMap<String, String>,
    /// Alertes Jira reçues par l'extension : passé à un autre statut, nouveau ticket assigné.
    pub jira_alerts: bool,
    /// Pendant le travail d'un Pomodoro : « Ne pas déranger » de Perch, et celui de Windows si `windows_dnd`.
    pub pomo_dnd: bool,
    pub windows_dnd: bool,
    /// Interface en anglais (sinon français).
    pub english: bool,
    /// Guide de démarrage déjà vu.
    pub onboarded: bool,
    /// Ouvrir la grande question tout de suite (false : un petit rappel discret dans l'encoche, la question s'ouvre au survol).
    pub ask_popup: bool,
    /// Lire le titre de VS Code / code-server / Remote-SSH (dossier, branche → ticket). Rien d'autre n'est lu.
    pub ide: bool,
    /// Proposer de lancer le mode travail quand on code depuis quelques minutes sans l'avoir lancé.
    pub ide_nudge: bool,
    /// Chaque note est aussi ajoutée au fichier Markdown du jour (Documents\Perch\notes\AAAA-MM-JJ.md).
    pub notes_md: bool,
    /// Son pendant le travail d'un Pomodoro : "" (aucun), "brown", "pink" ; volume 0–100.
    pub focus_sound: String,
    pub focus_volume: u32,
    /// Lien ouvert au début d'un Pomodoro (radio lo-fi, playlist…). Vide = aucun.
    pub focus_url: String,
    /// Pastille « joignable » (port 22) à côté des serveurs CyberArk du lanceur.
    pub ssh_dots: bool,
    /// Fuseaux horaires du lanceur (« Libellé|Zone IANA »).
    pub zones: Vec<String>,
    /// 20-20-20 : toutes les 20 min d'écran, regarder au loin 20 s.
    pub eye_rest: bool,
    /// Objectifs des anneaux : minutes de concentration, pauses.
    pub focus_goal_min: u32,
    pub breaks_goal: u32,
    /// Petite courbe du débit réseau pendant un gros transfert.
    pub net_spark: bool,
    /// Mode calme : seulement ce qui me concerne (réveil, réunion, clé, alertes), pas d'animations, moins de relevés.
    pub calm: bool,
    /// Raccourci de la barre de commandes (lanceur), « Ctrl+Alt+K » par défaut.
    pub hotkey_cmd: String,
    /// GitLab : adresse https, jeton personnel `read_api` chiffré par Windows (« dpapi:… »), projets suivis
    /// (« groupe/projet » ; vide = mes 8 projets les plus actifs).
    pub gitlab_url: String,
    pub gitlab_token: String,
    pub gitlab_projects: Vec<String>,
    /// Se cacher (et différer la question) quand une appli est en plein écran ou en présentation.
    pub hide_fullscreen: bool,
    /// Appels : voyant micro/caméra, la question attend la fin de l'appel puis propose d'en saisir la durée.
    pub calls: bool,
    /// Jauges de volume et de luminosité dans l'encoche.
    pub hud: bool,
    /// Gestes sur l'encoche : molette = volume, glisser = morceau suivant/précédent, appui long = répondre.
    pub gestures: bool,
    /// Recopier les notifications Windows (Teams, Outlook…) dans l'encoche. Windows demande l'accès une fois.
    pub notifications: bool,
    /// Pastille à la connexion d'un appareil Bluetooth, avec sa batterie.
    pub bluetooth: bool,
    /// Processeur et mémoire dans le survol.
    pub stats: bool,
    /// Écran de l'encoche : "primary" (défaut), "mouse" (suit la souris) ou "1", "2"… (numéro d'écran).
    pub screen: String,
    /// Touches à tenir pour déplacer l'encoche à la souris (« Ctrl+Alt » par défaut). Vide = jamais.
    pub move_keys: String,
    /// Position choisie à la souris, pour chaque écran (clé : « 1920x1080@0,0 »). Absente = centrée en haut.
    pub positions: std::collections::BTreeMap<String, super::position::Pos>,
    /// Couleurs de l'égaliseur prises dans la pochette.
    pub album_colors: bool,
    /// Météo (open-meteo.com) : envoie ces coordonnées à ce service. null = désactivée.
    pub weather: Option<Place>,
    /// Paroles synchronisées (lrclib.net) : envoie l'artiste et le titre écoutés à ce service. Désactivé par défaut.
    pub lyrics: bool,
    /// Scripts du lanceur.
    pub scripts: Vec<super::launcher::Script>,
    /// Montrer les dernières commandes PowerShell dans le lanceur.
    pub shell_history: bool,
    /// Palette : "vif" (couleurs système iOS, défaut), "neon" ou "doux" (l'ancienne). Réglable dans l'encoche.
    pub theme: String,
    /// Petit carillon avec le réveil (réunions, rappels, Pomodoro).
    pub alarm_sound: bool,
    /// Mettre la musique en pause pendant un appel, la reprendre après.
    pub pause_music_in_calls: bool,
    /// Proposer le ticket Jira vu dans le titre de la fenêtre active (Jira, branche Git dans l'éditeur…).
    pub detect_ticket: bool,
    /// Pendant un minuteur : les notifications Windows recopiées attendent la fin (résumé à l'arrêt).
    pub focus_quiet: bool,
    /// Captures d'écran (Win+Maj+S, Impr. écran) posées aussi sur l'étagère de fichiers.
    pub screenshots_to_shelf: bool,
    /// Bilan du jour proposé à l'heure de fin (`day_end_h`), et objectif quotidien en minutes.
    pub day_summary: bool,
    pub day_goal_min: u32,
    /// Pomodoro : travail, pause courte, pause longue (minutes) et une pause longue tous les N cycles.
    pub pomodoro_min: u32,
    pub break_min: u32,
    pub long_break_min: u32,
    pub long_break_every: u32,
    /// VPN : voyant d'après les cartes réseau ; et, si renseigné, un serveur à tester (« hôte:port », ex. un serveur SSH).
    pub vpn: bool,
    pub vpn_check: String,
    /// Animation de charge quand on branche le portable.
    pub charge_animation: bool,
    /// Enregistrement de l'écran : format (« mp4 » ou « gif »), pointeur visible, largeur maximale d'un GIF,
    /// dossier (vide = Vidéos\Perch) et raccourci (démarrer / arrêter).
    pub rec_format: String,
    pub rec_cursor: bool,
    pub rec_gif_width: u32,
    pub rec_dir: String,
    pub hotkey_rec: String,
}

/// Lieu de la météo : `{"name": "Paris", "lat": 48.857, "lon": 2.352}`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Place { pub name: String, pub lat: f64, pub lon: f64 }

impl Default for Config {
    fn default() -> Self {
        Self { interval_min: 20, port: super::DEFAULT_PORT, extension_id: String::new(), idle_reset_min: 15, day_start_h: 7, day_end_h: 20, music: true, clipboard: true, hotkey: "Ctrl+Alt+Space".into(), hotkey_work: "Ctrl+Alt+W".into(), hotkey_task: "Ctrl+Alt+T".into(), hotkey_pause: "Ctrl+Alt+P".into(), onboarded: false, english: false, coder_url: String::new(), coder_token: String::new(), update_check: true, notify: true, notify_port: super::notify::DEFAULT_PORT, ask_popup: false, ide: true, ide_nudge: true,
               notes_md: true, focus_sound: String::new(), focus_volume: 35, focus_url: String::new(), ssh_dots: true,
               zones: super::comps::default_zones(), eye_rest: true, focus_goal_min: 120, breaks_goal: 4, net_spark: true, calm: false, hotkey_cmd: "Ctrl+Alt+K".into(),
               gitlab_url: String::new(), gitlab_token: String::new(), gitlab_projects: Vec::new(),
               hide_fullscreen: true, calls: true, hud: true, gestures: true, notifications: true, bluetooth: true, stats: true,
               screen: "primary".into(), move_keys: "Ctrl+Alt".into(), positions: Default::default(), album_colors: true, weather: None, lyrics: false, scripts: Vec::new(), shell_history: true,
               theme: "vif".into(), alarm_sound: true, pause_music_in_calls: true, detect_ticket: true, focus_quiet: true, screenshots_to_shelf: true,
               day_summary: true, day_goal_min: 450, pomodoro_min: 25, break_min: 5, long_break_min: 15, long_break_every: 4, vpn: true, vpn_check: String::new(),
               charge_animation: true, ics_url: String::new(), call_autolog: true, meeting_tickets: Default::default(), confluence_links: Default::default(),
               jira_alerts: true, pomo_dnd: true, windows_dnd: true,
               rec_format: "mp4".into(), rec_cursor: true, rec_gif_width: 960, rec_dir: String::new(), hotkey_rec: "Ctrl+Alt+R".into() }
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

/// « Ctrl+Alt+Space » → (modificateurs RegisterHotKey, code de touche virtuelle Windows). None = illisible ou vide.
/// Modificateurs : Ctrl, Alt, Shift, Win (au moins un). Touches : Space, A–Z, 0–9, F1–F24.
pub fn parse_hotkey(spec: &str) -> Option<(u32, u32)> {
    let (mut mods, mut vk) = (0u32, None);
    for part in spec.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods |= 0x2,
            "alt" => mods |= 0x1,
            "shift" | "maj" => mods |= 0x4,
            "win" | "windows" | "super" => mods |= 0x8,
            "space" | "espace" => vk = Some(0x20),
            k if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()) => vk = Some(k.to_ascii_uppercase().as_bytes()[0] as u32),
            k if k.starts_with('f') && k[1..].parse::<u32>().is_ok_and(|n| (1..=24).contains(&n)) => vk = Some(0x6F + k[1..].parse::<u32>().unwrap()),
            _ => return None,
        }
    }
    if mods == 0 { return None; }
    vk.map(|v| (mods, v))
}
