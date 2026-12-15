//! Interface en anglais (réglage `lang: "en"`) : traduction par fragments, appliquée aux textes affichés
//! (rt, pill, bulles, îles…). Les fragments les plus longs passent d'abord ; un fragment ne remplace que des
//! mots entiers. Le français reste la langue du code.
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

static EN: AtomicBool = AtomicBool::new(false);
pub fn set_lang(code: &str) { EN.store(code.eq_ignore_ascii_case("en"), Ordering::Relaxed); }
pub fn is_en() -> bool { EN.load(Ordering::Relaxed) }

/// (français, anglais) — fragments fixes des textes ; « {} » des format! est laissé hors des fragments.
const DICT: &[(&str, &str)] = &[
    // travail, question
    ("Sur quoi as-tu travaillé ?", "What did you work on?"),
    ("Sur quoi vas-tu travailler ?", "What are you going to work on?"),
    ("Pas en train de travailler", "Not working"),
    ("Aucune question tant que tu n'as pas commencé", "No questions until you start"),
    ("Mode travail lancé", "Work mode on"),
    ("Mode travail arrêté", "Work mode off"),
    ("plus de question", "no more questions"),
    ("Prochaine question à", "Next question at"),
    ("question à", "question at"),
    ("Depuis", "Since"),
    ("En pause jusqu'à", "Paused until"),
    ("En pause · reprise à", "Paused · back at"),
    ("C'est reparti", "Back on"),
    ("Pause d'une heure", "Pause for an hour"),
    ("Question suspendue pendant le minuteur", "Questions on hold during the timer"),
    ("Pas de question avant", "No question before"),
    ("Pas du travail", "Not work"),
    ("Rien à noter, et pas de question pendant 1 h", "Nothing to log, and no question for 1 h"),
    ("Rien à noter pour cette période", "Nothing to log for this period"),
    ("à noter · survole l'encoche", "to log · hover the notch"),
    ("À noter", "To log"),
    ("Noter maintenant", "Log now"),
    ("Répondre maintenant", "Answer now"),
    ("Même chose", "Same thing"),
    ("Ignorer", "Skip"),
    ("Fin du travail : plus de question (on te demande la dernière période)", "Done working: no more questions (you'll be asked about the last stretch)"),
    ("ensuite une question toutes les", "then a question every"),
    ("Choisis ta tâche ;", "Pick your task;"),
    ("Commencer sur", "Start on"),
    ("Commencer ?", "Start?"),
    ("Commencer", "Start"),
    ("Arrêter et enregistrer le temps de travail", "Stop and save the work time"),
    ("Arrêter et enregistrer", "Stop and save"),
    ("Arrêter", "Stop"),
    ("Une autre tâche…", "Another task…"),
    ("Changer de tâche", "Switch task"),
    ("Choisir une tâche…", "Pick a task…"),
    ("Tâche en cours", "Current task"),
    ("Tâches prévues aujourd'hui", "Tasks planned today"),
    ("Tâche :", "Task:"),
    ("Tâche ·", "Task ·"),
    ("Tâche", "Task"),
    ("tâches prévues", "planned tasks"),
    ("tâche prévue", "planned task"),
    ("le mode travail démarre juste après", "work mode starts right after"),
    ("le minuteur démarre juste après", "the timer starts right after"),
    ("le Pomodoro démarre juste après", "the Pomodoro starts right after"),
    ("elle sera proposée à la prochaine question", "it will be suggested at the next question"),
    ("Entrée = ligne choisie · Ctrl+Entrée = texte tel quel", "Enter = selected line · Ctrl+Enter = text as typed"),
    ("Ticket (APP-12…) ou texte libre", "Ticket (APP-12…) or free text"),
    ("ABC-123 revue de la MR, ou texte libre", "ABC-123 MR review, or free text"),
    ("Clé ou titre d'un ticket (↓ : tous mes tickets), ou texte libre", "Ticket key or title (↓: all my tickets), or free text"),
    ("↑↓ choisir · Entrée ou clic : prendre ce ticket · Ctrl+Entrée : garder le texte · Échap : fermer", "↑↓ choose · Enter or click: take this ticket · Ctrl+Enter: keep the text · Esc: close"),
    ("Mes tickets", "My tickets"),
    ("Aucun ticket Jira reçu : ouvre le Worklog Planner, synchronise Jira, puis Perch → Tester", "No Jira tickets yet: open the Worklog Planner, sync Jira, then Perch → Test"),
    ("Rien ne correspond", "No match"),
    ("dans le planner", "in the planner"),
    ("prévue", "planned"),
    ("vu", "seen"),
    ("Définir", "Set"),
    ("Annuler", "Cancel"),
    ("Confirmer", "Confirm"),
    ("Moins d'une minute : rien d'enregistré", "Under a minute: nothing saved"),
    ("Tu codes", "You're coding"),
    ("restantes", "left"),
    ("dépassé de", "over by"),
    ("plus de reste à faire", "no time left"),
    // minuteur, pomodoro
    ("Minuteur en cours", "Timer running"),
    ("Minuteur lancé", "Timer started"),
    ("Minuteur remis à zéro", "Timer reset"),
    ("Remettre à zéro", "Reset"),
    ("Remis à zéro", "Reset"),
    ("Repartir pour une phase complète", "Restart the current phase in full"),
    ("Enregistre le temps déjà fait, puis repart de zéro", "Saves the time done so far, then restarts from zero"),
    ("de travail enregistrées à l'arrêt", "of work saved when you stop"),
    ("Démarrer le minuteur", "Start the timer"),
    ("Reprendre", "Resume"),
    ("Lancer le Pomodoro", "Start the Pomodoro"),
    ("Lancer le minuteur", "Start the timer"),
    ("Lancer", "Start"),
    ("chrono libre", "free timer"),
    ("concentration", "focus"),
    ("Concentration", "Focus"),
    ("Souffle un peu", "Take a breath"),
    ("Pomodoro arrêté", "Pomodoro stopped"),
    ("Pomodoro n°", "Pomodoro #"),
    ("min de travail", "min of work"),
    ("min de concentration : pense à faire une pause", "min of focus: time for a break"),
    ("cycles faits", "cycles done"),
    ("cycle fait", "cycle done"),
    ("pause longue tous les", "long break every"),
    ("Pause longue", "Long break"),
    ("Prendre la pause", "Take the break"),
    ("Passer la pause", "Skip the break"),
    ("Fin de la pause", "Break over"),
    ("On repart pour", "Go again for"),
    ("+5 min de pause", "+5 min break"),
    ("Une pause", "A break"),
    ("Session de", "Session of"),
    ("Après le minuteur", "After the timer"),
    ("écoulé", "elapsed"),
    ("en pause", "paused"),
    ("En pause", "Paused"),
    ("Plus tard", "Later"),
    ("terminé", "done"),
    // accueil, onglets
    ("Accueil", "Home"),
    ("Agenda", "Agenda"),
    ("Fichiers", "Files"),
    ("Presse-papiers", "Clipboard"),
    ("Lanceur", "Launcher"),
    ("Miroir", "Mirror"),
    ("Réglages", "Settings"),
    ("Notes", "Notes"),
    ("Rappels", "Reminders"),
    ("Rappel", "Reminder"),
    ("Bilan ›", "Summary ›"),
    ("Bilan du jour à l'heure de fin", "Daily summary at end of day"),
    ("Bilan du jour", "Daily summary"),
    ("Bilan copié", "Summary copied"),
    ("Bilan du", "Summary for"),
    ("Bilan", "Summary"),
    ("Copier le bilan", "Copy summary"),
    ("saisies", "logged"),
    ("Aujourd'hui", "Today"),
    ("Rien de saisi aujourd'hui pour l'instant.", "Nothing logged today yet."),
    ("Rien de saisi aujourd'hui.", "Nothing logged today."),
    ("Revoir les saisies", "Review entries"),
    ("Revue de la journée", "Review of the day"),
    ("modifiable tant que le planner n'a pas relevé", "editable until the planner picks it up"),
    ("Renommer, fusionner ou supprimer avant que le planner ne relève", "Rename, merge or delete before the planner picks up"),
    ("Fusionner avec la suivante (garde ce texte)", "Merge with the next one (keeps this text)"),
    ("Déjà dans le planner : à modifier là-bas", "Already in the planner: edit it there"),
    ("Fusionné", "Merged"),
    ("Modifié", "Edited"),
    ("Supprimé", "Deleted"),
    ("relevé", "collected"),
    ("Plus de réunion aujourd'hui", "No more meetings today"),
    ("Aucune réunion connue. Le planner les envoie depuis ton agenda Outlook.", "No meetings known. The planner sends them from your Outlook calendar."),
    ("C'est l'heure", "It's time"),
    ("Rejoindre", "Join"),
    ("Réunion :", "Meeting:"),
    ("Appel en cours", "Call in progress"),
    ("Appel de", "Call of"),
    ("Infos", "Info"),
    ("Pas de VPN", "No VPN"),
    ("VPN connecté", "VPN connected"),
    ("VPN déconnecté", "VPN disconnected"),
    ("pas de réponse (VPN, pare-feu ou serveur éteint)", "no response (VPN, firewall or server down)"),
    ("nom introuvable (DNS)", "name not found (DNS)"),
    ("Batterie faible", "Low battery"),
    ("En charge", "Charging"),
    ("Sur batterie", "On battery"),
    ("Micro coupé", "Mic muted"),
    ("Micro rétabli", "Mic on"),
    ("Couper le micro", "Mute mic"),
    ("Rétablir le micro", "Unmute mic"),
    ("Lecture / pause", "Play / pause"),
    ("Morceau précédent", "Previous track"),
    ("Morceau suivant", "Next track"),
    ("Dans", "In"),
    ("dans", "in"),
    ("reste", "left"),
    ("jusqu'à", "until"),
    ("à l'instant", "just now"),
    // fichiers, presse-papiers, notes, rappels, lanceur
    ("Glisse des fichiers ici", "Drop files here"),
    ("Lâche pour poser les fichiers ici", "Release to drop the files here"),
    ("glisse des fichiers sur l'encoche pour les garder ici", "drag files onto the notch to keep them here"),
    ("Vider l'étagère", "Clear the shelf"),
    ("Capture posée sur l'étagère · glisse-la dans Jira ou Teams", "Screenshot on the shelf · drag it into Jira or Teams"),
    ("Captures d'écran sur l'étagère", "Screenshots on the shelf"),
    ("Captures d’écran", "Screenshots"),
    ("Copié : Ctrl+V pour le coller (mail, Teams, dossier…)", "Copied: Ctrl+V to paste (mail, Teams, folder…)"),
    ("Copie impossible", "Can't copy"),
    ("Tout copier", "Copy all"),
    ("Copier le réglage", "Copy the setting"),
    ("Copier", "Copy"),
    ("Copié", "Copied"),
    ("Collé", "Pasted"),
    ("Dossier", "Folder"),
    ("Retirer", "Remove"),
    ("Rechercher…", "Search…"),
    ("Aucun résultat.", "No results."),
    ("Rien encore : copie un texte ou fais une capture (Win+Maj+S), il apparaîtra ici.", "Nothing yet: copy some text or take a screenshot (Win+Shift+S), it will show up here."),
    ("Désactivé dans config.json (clipboard: false).", "Turned off in config.json (clipboard: false)."),
    ("clic = copier · Ctrl+Alt+V partout", "click = copy · Ctrl+Alt+V anywhere"),
    ("Entrée colle dans ta fenêtre", "Enter pastes into your window"),
    ("Tout effacer (sauf épinglés)", "Clear all (except pinned)"),
    ("Épingler (gardé, jamais effacé)", "Pin (kept, never cleared)"),
    ("Désépingler", "Unpin"),
    ("Épinglés", "Pinned"),
    ("épinglé", "pinned"),
    ("Images", "Images"),
    ("Texte", "Text"),
    ("Tout", "All"),
    ("Une idée, un truc à ne pas oublier… (Entrée)", "An idea, something not to forget… (Enter)"),
    ("Aucune note. Tape et Entrée : elle reste ici jusqu'à ce que tu la coches.", "No notes. Type and press Enter: it stays here until you tick it."),
    ("Fait : retirer la note", "Done: remove the note"),
    ("gardées sur ce PC", "kept on this PC"),
    ("Note copiée", "Note copied"),
    ("Note non enregistrée", "Note not saved"),
    ("Quand et quoi ?", "When and what?"),
    ("« 16h appeler Paul », « dans 10 min thé », « demain 9h revue »", "\"4pm call Paul\", \"in 10 min tea\", \"tomorrow 9am review\""),
    ("Heure ou délai non reconnu", "Time or delay not recognized"),
    ("Rappel fait", "Reminder done"),
    ("Rappel repoussé à", "Reminder moved to"),
    ("Rappel à", "Reminder at"),
    ("Ajouter", "Add"),
    ("Fait", "Done"),
    ("Scripts", "Scripts"),
    ("Dernières commandes", "Recent commands"),
    ("scripts et dernières commandes PowerShell", "scripts and recent PowerShell commands"),
    ("Aucun script ni historique. Ajoute des scripts dans config.json (clé « scripts »).", "No scripts or history. Add scripts in config.json (key \"scripts\")."),
    ("Vraiment lancer ?", "Really run?"),
    ("Cliquer pour lancer", "Click to run"),
    ("CLI Coder trouvé", "Coder CLI found"),
    ("fais glisser la règle", "drag the ruler"),
    ("Commence dans", "Starts in"),
    ("Réunion : saisir l'appel sur son ticket", "Meetings: log the call to its ticket"),
    ("Alertes Jira (statut, assigné)", "Jira alerts (status, assigned)"),
    ("Pomodoro : ne pas déranger", "Pomodoro: do not disturb"),
    ("… et celui de Windows", "… and Windows' too"),
    ("Le temps passé sur cette page comptera pour ce ticket", "Time spent on this page will count for this ticket"),
    ("Lien du calendrier : https:// ou webcal:// obligatoire", "Calendar link: https:// or webcal:// required"),
    ("Chiffrement indisponible : lien non enregistré", "Encryption unavailable: link not saved"),
    ("aucune réunion trouvée dans ce lien", "no meetings found in this link"),
    ("lien ICS publié par Outlook", "ICS link published by Outlook"),
    ("lien enregistré (chiffré)", "link saved (encrypted)"),
    ("Calendrier enregistré", "Calendar saved"),
    ("Oublier le lien", "Forget the link"),
    ("Assigné à toi", "Assigned to you"),
    ("compter pour", "count for"),
    ("Calendrier", "Calendar"),
    ("réunions", "meetings"),
    ("lecture…", "reading…"),
    ("Lier", "Link"),
    ("Arrêter le minuteur et enregistrer ce temps", "Stop the timer and log this time"),
    ("Terminer", "Finish"),
    ("Objectif", "Goal"),
    ("Réunion", "Meeting"),
    ("En cours", "In progress"),
    ("en cours", "running"),
    ("depuis", "since"),
    ("prévu", "planned"),
    ("fin", "ends"),
    ("min de concentration · lève-toi et étire-toi", "min of focus · stand up and stretch"),
    ("1 h 30 sans pause · lève-toi et étire-toi", "1 h 30 without a break · stand up and stretch"),
    ("Objectif du jour atteint", "Daily goal reached"),
    ("Pas de question ni d'alerte pendant ce temps ; les réunions et tes rappels passent quand même.", "No questions or alerts meanwhile; meetings and your reminders still come through."),
    ("Le minuteur en cours est arrêté et enregistré d'abord ; ce temps finit maintenant", "The running timer is stopped and saved first; this time ends now"),
    ("Quoi ? (ou « 16h appeler Paul »)", "What? (or \"4pm call Paul\")"),
    ("Écris d'abord quoi te rappeler", "Type what to remind you of first"),
    ("Ne pas déranger jusqu'à", "Do not disturb until"),
    ("Notifications rétablies", "Notifications back on"),
    ("Ne pas déranger", "Do not disturb"),
    ("en silence jusqu'à", "silent until"),
    ("Me le rappeler", "Remind me"),
    ("aucune pause encore", "no break yet"),
    ("pauses prises", "breaks taken"),
    ("pause prise", "break taken"),
    ("Tout enregistrer", "Log"),
    ("Fin de journée", "End of day"),
    ("il manque", "missing"),
    ("Silence", "Silence"),
    ("Activer", "Turn on"),
    ("scripts, serveurs et dernières commandes", "scripts, servers and recent commands"),
    ("Chrono libre, sans limite", "Free stopwatch, no limit"),
    ("Remettre à zéro (le temps fait est enregistré)", "Reset (time so far is saved)"),
    ("Minuteur", "Timer"),
    ("Démarrer", "Start"),
    ("Libre", "Free"),
    ("CyberArk · tape ton mot de passe et le MFA dans le terminal", "CyberArk · type your password and MFA in the terminal"),
    ("CyberArk · sessions fermées, clé retirée", "CyberArk · sessions closed, key removed"),
    ("Ferme les sessions SSH CyberArk et retire la clé de ssh-agent", "Closes CyberArk SSH sessions and removes the key from ssh-agent"),
    ("Ouvre un terminal : mot de passe puis MFA, rien ne passe par Perch", "Opens a terminal: password then MFA, nothing goes through Perch"),
    ("le MFA sera demandé à l'ouverture", "MFA will be asked when opening"),
    ("Serveurs CyberArk", "CyberArk servers"),
    ("Fermer cette session", "Close this session"),
    ("Obtenir une clé", "Get a key"),
    ("ssh-agent arrêté", "ssh-agent stopped"),
    ("Déconnecter", "Disconnect"),
    ("Déconnecté", "Disconnected"),
    ("Renouveler", "Renew"),
    ("Clé valide", "Key valid"),
    ("Clé expirée", "Key expired"),
    ("Pas de clé", "No key"),
    ("sessions ouvertes", "open sessions"),
    ("session ouverte", "open session"),
    ("clé SSH pour PSM", "SSH key for PSM"),
    ("connecté", "connected"),
    ("Connexion", "Connecting"),
    ("Ouvrir", "Open"),
    ("expire à", "expires at"),
    ("survole pour la renouveler", "hover to renew"),
    ("Clé CyberArk", "CyberArk key"),
    ("rien à configurer", "nothing to set up"),
    ("CLI Coder pas connecté : lance « coder login »", "Coder CLI not signed in: run \"coder login\""),
    ("pas de réponse", "no response"),
    ("Coder non configuré", "Coder not set up"),
    ("Rechercher un script ou une commande…", "Search a script or command…"),
    ("Chrono libre · une barre = 2 min 30", "Free timer · one bar = 2.5 min"),
    ("Chrono libre", "Free timer"),
    ("souffle un peu", "take a breath"),
    ("Lancé", "Started"),
    ("impossible d'ouvrir le terminal", "couldn't open the terminal"),
    ("aperçu de la caméra, rien n'est enregistré", "camera preview, nothing is recorded"),
    ("Ouverture de la caméra…", "Opening the camera…"),
    ("Aucune caméra trouvée", "No camera found"),
    ("Téléchargement interrompu", "Download interrupted"),
    ("Téléchargé", "Downloaded"),
    // réglages
    ("enregistrés tout de suite dans config.json", "saved right away in config.json"),
    ("Couleurs", "Colors"),
    ("Options", "Options"),
    ("Carillon avec le réveil", "Chime with the alarm"),
    ("Musique en pause pendant les appels", "Pause music during calls"),
    ("Proposer le ticket vu dans la fenêtre active", "Suggest the ticket seen in the active window"),
    ("Notifications en attente pendant un minuteur", "Hold notifications during a timer"),
    ("Voyant VPN", "VPN indicator"),
    ("Animation de charge", "Charging animation"),
    ("Se cacher en plein écran", "Hide in full screen"),
    ("Ouvrir la question tout de suite", "Open the question right away"),
    ("Lire VS Code / code-server (dossier, branche)", "Read VS Code / code-server (folder, branch)"),
    ("Proposer de commencer quand je code", "Offer to start when I'm coding"),
    ("Ne pas déranger de Windows…", "Windows Do Not Disturb…"),
    ("Guide de démarrage", "Getting started"),
    ("Serveur à tester", "Server to check"),
    ("hôte:port, ex. serveur.entreprise.org:22", "host:port, e.g. server.company.org:22"),
    ("Réglages non enregistrés", "Settings not saved"),
    ("Tester le réveil", "Test the alarm"),
    ("Tester « C'est l'heure »", "Test \"It's time\""),
    ("Interface en anglais", "English interface"),
    ("jeton enregistré (chiffré)", "token saved (encrypted)"),
    ("jeton (coder tokens create)", "token (coder tokens create)"),
    ("Oublier le jeton", "Forget the token"),
    ("Enregistrer", "Save"),
    ("Coder enregistré", "Coder saved"),
    ("Adresse Coder : https:// obligatoire", "Coder address: https:// required"),
    ("Chiffrement indisponible : jeton non enregistré", "Encryption unavailable: token not saved"),
    ("Raccourci", "Shortcut"),
    ("déjà pris par une autre appli", "already used by another app"),
    ("illisible (ex. Ctrl+Alt+Space)", "unreadable (e.g. Ctrl+Alt+Space)"),
    // coder, mises à jour, commandes
    ("Aucun espace", "No workspaces"),
    ("sans arrêt prévu", "no auto-stop"),
    ("Repousser l'arrêt à", "Push the stop to"),
    ("s'arrête à", "stops at"),
    ("survole pour +1 h", "hover for +1 h"),
    ("en marche", "running"),
    ("démarre", "starting"),
    ("s'arrête", "stopping"),
    ("arrêté", "stopped"),
    ("en échec", "failed"),
    ("en attente", "pending"),
    ("annulé", "canceled"),
    ("supprimé", "deleted"),
    ("jeton refusé", "token rejected"),
    ("réponse illisible", "unreadable response"),
    ("disponible · survole l'encoche", "available · hover the notch"),
    ("est disponible", "is available"),
    ("Mettre à jour", "Update"),
    ("Réessayer", "Retry"),
    ("Mise à jour", "Update"),
    ("Téléchargement de Perch", "Downloading Perch"),
    ("Télécharge, vérifie l'empreinte et redémarre Perch", "Downloads, checks the fingerprint and restarts Perch"),
    ("empreinte différente : mise à jour refusée", "fingerprint mismatch: update refused"),
    ("empreinte illisible", "unreadable fingerprint"),
    ("fichier reçu invalide", "invalid file received"),
    ("Terminé", "Done"),
    ("Échec", "Failed"),
    // guide
    ("Commence ta journée", "Start your day"),
    ("Survole l'encoche puis « ▶ Commencer » et choisis ton ticket. Perch te demande toutes les", "Hover the notch, click \"▶ Start\" and pick your ticket. Perch asks you every"),
    ("min sur quoi tu as travaillé ; « ■ Arrêter » quand tu as fini. Rien n'est demandé tant que tu n'as pas commencé.", "min what you worked on; \"■ Stop\" when you're done. Nothing is asked until you start."),
    ("Perch lit le titre de la fenêtre pour proposer le ticket de ta branche (feature/ABC-123-…). Pour que la branche y figure, colle ce réglage dans settings.json de VS Code et de code-server.", "Perch reads the window title to suggest the ticket from your branch (feature/ABC-123-…). To get the branch in the title, paste this setting into VS Code's and code-server's settings.json."),
    ("Relier le planner et aller vite", "Link the planner and go fast"),
    ("Dans le Worklog Planner, bouton Perch : le point « Planner » de l'accueil devient vert. Raccourcis :", "In the Worklog Planner, Perch button: the \"Planner\" dot on Home turns green. Shortcuts:"),
    ("commencer/arrêter", "start/stop"),
    ("changer de tâche", "switch task"),
    ("Réglage copié : colle-le dans settings.json", "Setting copied: paste it into settings.json"),
    ("Passer le guide", "Skip the guide"),
    ("C'est parti", "Let's go"),
    ("Suivant", "Next"),
    ("Précédent", "Previous"),
    ("Retour", "Back"),
    ("Fermer (Échap)", "Close (Esc)"),
    ("Fermer", "Close"),
    ("Supprimer", "Delete"),
    ("Bonjour", "Hello"),
    ("Erreur", "Error"),
    ("JANV", "JAN"), ("FÉVR", "FEB"), ("MARS", "MAR"), ("AVR", "APR"), ("MAI", "MAY"), ("JUIN", "JUN"), ("JUIL", "JUL"), ("AOÛT", "AUG"), ("SEPT", "SEP"), ("DÉC", "DEC"),
    ("Vif", "Vivid"), ("Néon", "Neon"), ("Doux", "Soft"),
    // météo
    ("Dégagé", "Clear"), ("Éclaircies", "Sunny spells"), ("Couvert", "Cloudy"), ("Brouillard", "Fog"), ("Bruine", "Drizzle"), ("Pluie", "Rain"), ("Neige", "Snow"), ("Orage", "Storm"),
    ("sur", "of"),
];

fn sorted() -> &'static Vec<(&'static str, &'static str)> {
    static S: OnceLock<Vec<(&str, &str)>> = OnceLock::new();
    S.get_or_init(|| { let mut v = DICT.to_vec(); v.sort_by_key(|(f, _)| std::cmp::Reverse(f.chars().count())); v })
}

fn word(c: Option<char>) -> bool { c.is_some_and(|c| c.is_alphanumeric() || c == '\'' || c == '’') }

/// Remplace chaque fragment connu (mots entiers seulement), du plus long au plus court, sans retraduire
/// ce qui vient d'être traduit.
pub fn translate(s: &str) -> String {
    let mut out: Vec<(String, bool)> = vec![(s.to_string(), false)]; // (texte, déjà traduit)
    for (fr, en) in sorted() {
        let mut next = Vec::with_capacity(out.len());
        for (t, done) in out {
            if done || !t.contains(fr) { next.push((t, done)); continue; }
            let mut rest = t.as_str();
            let mut buf = String::new();
            while let Some(i) = rest.find(fr) {
                let before = rest[..i].chars().last();
                let after = rest[i + fr.len()..].chars().next();
                let first_alpha = fr.chars().next().is_some_and(char::is_alphanumeric);
                let last_alpha = fr.chars().last().is_some_and(char::is_alphanumeric);
                if (first_alpha && word(before)) || (last_alpha && word(after)) {
                    let step = i + fr.chars().next().map(char::len_utf8).unwrap_or(1);
                    buf.push_str(&rest[..step]);
                    rest = &rest[step..];
                    continue;
                }
                buf.push_str(&rest[..i]);
                if !buf.is_empty() { next.push((std::mem::take(&mut buf), false)); }
                next.push((en.to_string(), true));
                rest = &rest[i + fr.len()..];
            }
            buf.push_str(rest);
            if !buf.is_empty() { next.push((buf, false)); }
        }
        out = next;
    }
    let s: String = out.into_iter().map(|(t, _)| t).collect();
    s.split("  ").collect::<Vec<_>>().join("  ").trim_start().to_string()
}

/// Texte affiché : traduit si l'interface est en anglais (avec un petit cache).
pub fn tr(s: impl Into<String>) -> String {
    let s = s.into();
    if !is_en() || s.is_empty() || s.is_ascii() && !s.chars().any(|c| c.is_alphabetic()) { return s; }
    thread_local! { static CACHE: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new()); }
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(v) = c.get(&s) { return v.clone(); }
        if c.len() > 4000 { c.clear(); }
        let v = translate(&s);
        c.insert(s, v.clone());
        v
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fragments() {
        assert_eq!(translate("Prochaine question à 19:56"), "Next question at 19:56");
        assert_eq!(translate("Depuis 09:00 · question à 09:20"), "Since 09:00 · question at 09:20");
        assert_eq!(translate("Pause d'une heure"), "Pause for an hour");
        assert_eq!(translate("▶  Commencer sur ABC-123"), "▶  Start on ABC-123");
        assert_eq!(translate("Aujourd'hui · 2h10 sur 7h30"), "Today · 2h10 of 7h30");
        // mots entiers : « Dans » ne touche pas « Dansons », « à » ne touche pas « état »
        assert_eq!(translate("Dansons"), "Dansons");
        assert_eq!(translate("état"), "état");
        assert_eq!(translate("ABC-123 Refonte du login"), "ABC-123 Refonte du login");
    }
}
