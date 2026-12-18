# Perch (Windows Notch)

Une pastille en haut de l'écran, façon encoche. Toutes les 20 minutes (réglable), elle s'ouvre et demande
**« sur quoi as-tu travaillé ? »**. Les réponses sont gardées en local puis relevées par l'extension
**Worklog Planner**, qui en fait des saisies locales. En fin de journée, tu vérifies et tu cliques sur
« Appliquer » dans l'extension : rien n'est envoyé à Jira avant.

Le matin, Perch rappelle aussi les tâches prévues pour la journée dans l'extension, et les propose en choix rapides.

![Survol](docs/survol.png)
![Minuteur et réunion](docs/minuteur.png)
![Musique](docs/musique.png)
![Réunion](docs/reunion.png)
![La question](docs/question.png)
![Tâches du jour](docs/taches.png)

## Ce qu'elle fait

- **Encoche vivante** : noir profond, grands arrondis et « oreilles » qui la raccordent au haut de l'écran. repliée, un anneau se remplit jusqu'à la prochaine question. Au survol, elle s'étire avec un
  petit rebond (animation à ressort) et montre les détails et les commandes ; elle se rétracte quand la souris s'en va.
  Hors de la forme, les clics passent aux fenêtres dessous.
- **Question périodique** et **tâches prévues** (voir plus bas).
- **Tâche en cours** : définie par ta dernière réponse ou d'un clic sur une tâche prévue (☰). Elle est proposée d'office à la
  question suivante : Entrée suffit si tu n'as pas changé de sujet.
- **Minuteur** : ▶ (libre), 25 ou 50 min sur la tâche en cours. L'encoche repliée affiche la tâche et le chrono ; à l'arrêt (■),
  la session part telle quelle dans la file du planner, et la question périodique, suspendue pendant ce temps, repart de là.
  Rappel de pause quand l'objectif est atteint.
- **Plusieurs tâches** : pendant le minuteur, ⏸ met la tâche de côté (son temps part dans la file) et ⇄ (ou un clic sur le
  ticket) passe à une autre. Les tâches en attente s'affichent sous la tâche en cours : un clic en reprend une, le clic droit
  l'oublie. Chaque morceau est saisi sur son propre ticket.
- **Réunions** : envoyées par le planner depuis ton agenda (Outlook ou .ics). Compte à rebours dans l'encoche 15 min avant,
  rappel 5 min avant, carte « C'est l'heure » avec **Rejoindre** (lien Teams/Zoom/Meet si l'agenda le fournit). La réunion est
  proposée en choix rapide à la question qui la couvre.
- **Musique en cours** (Spotify, navigateur, Teams…, via les contrôles multimédias de Windows) : égaliseur animé quand
  ça joue ; au survol pochette, titre, artiste, position du morceau et ⏮ ⏯ ⏭.
- **Notifications dans l'encoche** : réponse enregistrée, réponses relevées par le planner, nouveau morceau,
  branchement/débranchement du chargeur, batterie faible (20 % et 10 %).

## Installer

1. Télécharge `perch.exe` depuis la dernière [Release](../../releases/latest).
   Le fichier n'est pas signé : Windows SmartScreen peut afficher « Windows a protégé votre ordinateur » → *Informations
   complémentaires* → *Exécuter quand même*.
2. Lance-le. La pastille apparaît en haut au centre de l'écran.
3. Pour qu'il démarre avec Windows : `Win + R` → `shell:startup` → colle un raccourci vers `perch.exe`.
4. Dans le Worklog Planner : bouton **○ Notch** → *Activer* → *Tester*.

## VS Code, code-server et Remote-SSH

Perch lit **seulement le titre** de la fenêtre active (rien sur le dépôt ni sur la machine distante) :

- reconnaît VS Code local, VS Code **Remote-SSH** (`[SSH: hôte]`, espaces Coder compris), WSL / Dev Containers, et **code-server** ouvert dans Edge ou Chrome ;
- tire le ticket du **nom de branche** (`feature/ABC-123-login` → ABC-123) et le propose dans la question et dans « Sur quoi vas-tu travailler ? » ;
- mode travail arrêté : l'accueil propose **▶ Commencer sur ABC-123** en un clic ; après 3 min de code sans mode travail, l'encoche affiche discrètement « ABC-123 · Commencer ? » (au plus toutes les 2 h, désactivable).

Pour que la branche apparaisse dans le titre, ajouter dans `settings.json` de VS Code (et de code-server) :

```json
"window.title": "${activeEditorShort}${separator}${rootName}${separator}${activeRepositoryBranchName}${separator}${remoteName}${separator}${appName}"
```

## English interface

Settings → « Interface en anglais » switches the whole notch to English (option `english` in config.json).

## Coder

Si le CLI Coder est déjà connecté sur le PC (`coder login`, ou celui que télécharge l'extension Coder de VS Code),
Perch l'utilise tout seul : rien à configurer, et Perch ne lit jamais sa session (il lance `coder list -o json` et
`coder schedule extend` sans fenêtre). Sinon : Réglages → Coder, adresse https + jeton API (chiffré par Windows).
La carte de l'accueil montre les espaces, leur heure d'arrêt et un bouton « +1 h » ; alerte 15 min avant l'arrêt.

## Clés SSH CyberArk (pamssh)

Si pamssh est installé (`pamssh` dans le PATH, ou `py -m pamssh.cli`), l'accueil montre l'état de la
clé SSH (valide, jusqu'à quelle heure, sessions ouvertes) avec « Obtenir une clé » / « Renouveler » et « Déconnecter »
(ferme les sessions et retire la clé de ssh-agent). Le Lanceur liste les serveurs : un clic ouvre la session, ✕ la ferme.
Alerte 15 min avant l'expiration. Perch ne lit que `pamssh status --json` : le mot de passe et le MFA se tapent dans
le terminal que pamssh ouvre, ils ne passent jamais par Perch.

## Revue de fin de journée

Bilan du jour → « Revoir les saisies » : renommer, fusionner deux périodes qui se suivent ou supprimer une saisie, tant que le planner ne l'a pas relevée.

## Commande terminée (machine distante)

Une longue commande (build, tests…) finie depuis plus de 30 s s'affiche dans l'encoche : « Terminé · cargo build · 1:35 · devbox » ou « Échec (101) · cargo test ».

1. **Windows** : dans `%USERPROFILE%\.ssh\config`, pour l'hôte utilisé par VS Code Remote-SSH (ou `Host coder.*` pour les espaces Coder) :
   ```
   RemoteForward 47822 127.0.0.1:47822
   ```
   Seul le port 47822 est transféré : il n'accepte que `POST /notify`, la relève du planner (47821) reste locale.
2. **Machine distante** : copier [`scripts/perch-notify.sh`](scripts/perch-notify.sh) puis ajouter `source ~/perch-notify.sh` à `~/.bashrc` ou `~/.zshrc`.

## Mises à jour

Perch regarde toutes les 6 h s'il existe une Release plus récente sur GitHub (désactivable : `update_check`). L'accueil propose alors « Mettre à jour » : Perch télécharge `perch.exe`, vérifie son SHA-256 avec `perch.exe.sha256`, remplace l'exécutable et redémarre. Rien n'est installé sans clic, ni pendant un minuteur.

## Nouveautés v0.17 (enregistrer l'écran)
- **Vidéo MP4 ou GIF animé** : `rec`, `gif` ou `vidéo` dans le lanceur (Ctrl+Alt+K), pastille « Enregistrer l'écran », ou **Ctrl+Alt+R** (`hotkey_rec`).
- **Fenêtre ou zone** : un voile couvre l'écran ; survoler surligne une fenêtre (clic = cette fenêtre, suivie si elle bouge), glisser dessine une zone, Entrée = l'écran entier, Échap = annuler. « Tout l'écran » : l'écran où est la souris.
- Compte à rebours 3-2-1 dans l'encoche, puis pastille rouge et temps ; Ctrl+Alt+R ou « Arrêter » (accueil) termine. Un fin cadre rouge entoure la zone ; ni lui ni Perch n'apparaissent dans l'enregistrement (Windows 10 2004+).
- MP4 : H.264 par Media Foundation (intégré à Windows), 24 images/s, taille réelle, 1 h max. GIF : 12 images/s, largeur 640/960/1280 px, seules les parties qui changent sont écrites, 5 min max.
- Fichiers dans `Vidéos\Perch` (`rec_dir`), posés sur l'étagère ; « Copier » met le fichier dans le presse-papiers (Ctrl+V dans Teams, un mail, un ticket). Réglages : `rec_format`, `rec_cursor`, `rec_gif_width`. Rien n'est envoyé nulle part. Pas de son.

## Nouveautés v0.16.1 (déplacer l'encoche)

- **Déplacer Perch** : tiens `Ctrl+Alt` sur l'encoche (elle affiche « Glisser pour déplacer »), puis clique-glisse. Aimants au centre et contre le haut ; la fenêtre reste toujours entière dans l'écran. Lâchée sur un autre écran, l'encoche y reste.
- La position est retenue **pour chaque écran** (`positions` dans config.json) et survit aux redémarrages.
- **Revenir au centre** : `Ctrl+Alt` + double-clic sur l'encoche, `recentrer` dans la barre de commandes, ou « Au centre » dans Réglages › Affichage.
- Touches réglables avec `move_keys` (« Ctrl+Alt », « Alt », « Shift+Alt », « Win+Alt » ; vide = jamais).

## Nouveautés v0.16 (clavier d'abord, annuler, agenda, calme)

- **Barre de commandes** : `Ctrl+Alt+K` ouvre Perch, tape puis Entrée. `30 ABC-123 revue` (saisir 30 min), `timer 25`, `pomo`, `note …`, `ssh <serveur>`, `hier` / `demain` / `agenda -3`, `réglages`, `santé`, `calme`, `annuler`, `start ABC-123`, `stop`.
- **Annuler partout** (2 min) : saisie rapide, note supprimée, lien d'appel, fichier de l'étagère, choix de réunion, saisie supprimée dans l'agenda. `Ctrl+Z` ou la ligne « Annuler » de l'accueil. Une saisie déjà relevée par le planner se corrige dans le planner.
- **Agenda des autres jours** : ‹ › ou ←/→, réunions du jour avec « Saisir », temps saisi ce jour-là, « + Ajouter du temps ce jour » (`09:00 10:30 ABC-123 revue`).
- **Mode calme** : moins d'images par seconde, pas d'animations décoratives, seules les alertes utiles passent (réveil, réunion, clé, batterie, erreurs).
- **Réglages** : recherche en haut, sections regroupées (Question, Réunions et appels, Concentration, Affichage et calme, Raccourcis, Intégrations).
- **Page Santé** (un peu cachée : lien « Santé › » en bas des réglages, ou `santé`) : planner, file des saisies, agenda ICS, pamssh, GitLab, Coder, notifications, Teams, mise à jour, avec un bouton pour réparer.
- **Appareils** : petite animation quand une souris, un clavier, des AirPods, un casque, une enceinte, un téléphone, une manette ou une montre se connecte (anneau de batterie si connu). Souris et claviers USB détectés aussi.

## Nouveautés v0.14 (GitLab)

- **Pipelines GitLab** : Réglages › GitLab, l'adresse (https://…) et un jeton personnel avec la portée `read_api` (enregistré chiffré par Windows, jamais réaffiché ; lecture seule). Perch suit **mes** pipelines des 3 dernières heures sur mes 8 projets les plus actifs (ou ceux de `gitlab_projects`, « groupe/projet ») : île repliée avec un point par étape, carte sur l'accueil (clic = ouvrir dans GitLab), badge vert ou rouge à la fin. Relevé toutes les 60 s, 15 s quand un pipeline tourne.

## Nouveautés v0.13 (petits composants)

- **Anneaux d'activité** (accueil › Activité, ou Bilan › Activité) : saisi / objectif, concentration (minuteur et Pomodoro) / `focus_goal_min`, pauses / `breaks_goal`. Un anneau qui se ferme lâche une petite gerbe. Compteurs dans `rings.json`.
- **Carte de chaleur** : 12 semaines de temps saisi par jour (survol = total du jour). Le journal garde maintenant 100 jours.
- **Respirer** : une minute de respiration carrée (fleur qui s'ouvre et se referme). Proposé après une réunion de 45 min ou plus ; compte comme une pause.
- **20-20-20** : toutes les 20 min d'écran en mode travail, « regarde à 6 m pendant 20 s » (pas pendant un appel, le plein écran ou Ne pas déranger). Option `eye_rest`.
- **Fuseaux horaires** (lanceur › Fuseaux, ou `heure`) : une règle d'heures à faire glisser, l'heure de chaque ville (`zones`, « Libellé|Zone IANA »), point vert pendant les heures de bureau. Entrée copie la ligne.
- **Chrono libre : tours** : bouton « Tour », les tours glissent sous le temps, le meilleur en vert, le pire en rouge.
- **Pipelines** : `POST http://127.0.0.1:47822/pipeline` (même garde que `/notify` : en-tête `X-WLP: 1`) avec `{"name","status","stages":[{"name","status"}],"url"?,"id"?}`. Pendant l'exécution : île repliée avec un point par étape ; à la fin, badge vert ou rouge. Exemple :
  `curl -s -H "X-WLP: 1" -d '{"name":"deploy","status":"running","stages":[{"name":"build","status":"success"},{"name":"test","status":"running"}]}' http://127.0.0.1:47822/pipeline`
- **Débit réseau** : pendant un gros transfert (> 1,5 Mo/s), l'encoche repliée montre une petite courbe et le débit. Option `net_spark`.

## Nouveautés v0.12 (saisie rapide et outils)

- **Saisie rapide** (onglet Minuteur) : fais glisser la règle sur une durée puis **Entrée** (ou « Saisir ») : ce temps, fini maintenant, part sur la tâche du moment par la même file que les réponses (l'extension le relève). Sans tâche choisie, Perch la demande d'abord.
- **Outils du lanceur** : pastilles ou recherche directe.
  - `10.0.0.5/24`, `10.0.0.5 255.255.255.0`, `2001:db8::/48` : calculatrice IP (réseau, masque, diffusion, plage d'hôtes, nombre d'hôtes ; IPv6 aussi). Clic sur une ligne = copier.
  - `ping hôte`, `port hôte:443` : joignable ? (temps en ms). `réseau` : nom du PC, IP locale, Wi-Fi (SSID, signal), VPN, IP publique sur clic (api.ipify.org).
  - `uuid`, `mdp` : UUID v4 et mot de passe (aléa du système, copié **hors historique** du presse-papiers, celui de Perch comme celui de Windows).
  - `decode` : décode le dernier texte copié (JWT avec dates d'émission et d'expiration, JSON mis en forme, Base64, horodatage Unix, date ISO). Coller un JWT ou du JSON dans la recherche marche aussi.
  - `pipette` : couleur sous le curseur en direct ; un clic n'importe où copie `#RRGGBB`, Échap annule.
- **Serveurs CyberArk** : pastille « port SSH joignable » à côté de chaque serveur (test TCP toutes les 2 min, lanceur ouvert seulement).
- **Notes** : chaque note est aussi ajoutée à `Documents\Perch\notes\AAAA-MM-JJ.md` (option `notes_md`).
- **Son de concentration** : bruit brun ou pluie (bruit rose) généré par Perch pendant le travail d'un Pomodoro, coupé pendant les pauses ; lien facultatif (radio lo-fi) ouvert au début. Réglages : `focus_sound` (`""`, `brown`, `pink`), `focus_volume`, `focus_url`.

## Nouveautés v0.8 (design)

- **Survol en onglets** : Accueil · Minuteur · Agenda · Fichiers · Presse-papiers · Lanceur. La pastille de l'onglet glisse ;
  **Ctrl+1…6** ou glisser à deux doigts sur l'encoche pour changer d'onglet (repliée, glisser change toujours de morceau).
- **Accueil en cartes** : tâche et question, musique, Agenda (prochaine réunion), Infos (météo, CPU/RAM, VPN, point du
  planner), puis Notes · Rappel · Bilan · Miroir · ⚙. L'encoche prend la hauteur exacte de son contenu.
- **Onglet Minuteur** : grand anneau, Pomodoro / 50 min / libre, contrôles, temps saisi aujourd'hui.
- **Fin de Pomodoro** : l'encoche s'ouvre et demande — *Prendre la pause / +5 min / Passer la pause*, puis à la fin de
  la pause *Reprendre / +5 min de pause / Arrêter*.
- **Plusieurs activités dans l'encoche repliée** : la principale à gauche, jusqu'à deux autres à droite (minuteur,
  réunion, appel, téléchargement, musique), par ordre d'importance.
- **Noir pur** : ni reflet ni liseré, l'encoche se fond dans le bord de l'écran.
- **Anneau de réunion** : pendant une réunion, un anneau se remplit et l'encoche affiche le temps restant.

## Nouveautés v0.7 (finitions)

- **Plus de « réponds d'abord à une question »** : Pomodoro, minuteur ou « Choisir une tâche… » sans tâche ouvrent tout de
  suite **Sur quoi vas-tu travailler ?** (ticket vu dans la fenêtre, tâches prévues, tickets Jira, ou texte libre) ; Entrée
  choisit, et le Pomodoro ou le minuteur démarre aussitôt.
- **Pomodoro dans le survol** : anneau qui se vide, n° du cycle, **pause / reprise** (la pause n'est pas saisie), **+5 min**.
- **Messages dans la vue ouverte** : une confirmation ou une erreur s'affiche en bas de l'encoche ouverte, sans attendre
  qu'elle se replie.
- **File d'alertes** : réunion, rappel, notification… passent l'une après l'autre au lieu de s'écraser.
- **Rappels en carte** : le réveil sonne, avec **Fait**, **+10 min**, **+1 h**.
- Boutons du survol qui s'enfoncent légèrement au clic.

## Nouveautés v0.6

- **Réglages dans l'encoche** (⚙ dans le survol) : palette **Vif** (couleurs iOS, défaut), **Néon** ou **Doux**, et les options
  ci-dessous en cases à cocher ; enregistré tout de suite dans `config.json`.
- **Ticket détecté** : la clé Jira vue dans le titre de la fenêtre active (onglet Jira, branche Git dans l'éditeur) est
  proposée en premier dans la question (« ◎ APP-12 · 12 min »).
- **Bilan du jour** : temps saisi par ticket et objectif (`day_goal_min`, 7 h 30 par défaut), proposé à l'heure de fin ; bouton
  « Copier le bilan ».
- **VPN** : « VPN connecté » / « Pas de VPN » dans le survol, pastille quand il se connecte ou se coupe ; et, si tu renseignes
  un **serveur à tester** (ex. `serveur.entreprise.org:22`), Perch dit s'il est joignable.
- **Appels** : la musique se met en pause pendant un appel et repart après.
- **Concentration** : pendant un minuteur, les notifications recopiées attendent (résumé à l'arrêt) ; bouton vers le
  « Ne pas déranger » de Windows.
- **Pomodoro** : 25/5 (ou 50/10), pause longue tous les 4 cycles, temps restant dans l'encoche, réveil à chaque fin.
- **Rappels** : « 16h appeler Paul », « dans 10 min thé », « demain 9h30 revue » → le réveil sonne à l'heure.
- **Captures d'écran** (Win+Maj+S, Impr. écran) posées automatiquement sur l'étagère de fichiers.
- **Carillon** doux avec le réveil ; **animation de charge** quand tu branches le portable.
- Liaison planner : un simple point (gris = jamais vu, vert = relié, orange = pas vu depuis 3 min).

## Autour de l'encoche (v0.5)

- **Réunions** : 5 min puis 1 min avant, un **réveil qui sonne** (il se balance, l'encoche sursaute à chaque salve) ;
  à l'heure, une **page de calendrier** qui se tourne, avec un contour qui pulse et **Rejoindre** si le lien est connu.
  Aperçu : boutons « Tester » dans la vue Agenda.
- **Appels** : quand une appli utilise le micro plus d'une minute (Teams, Zoom, Meet…), l'encoche montre l'appel et sa durée,
  la question attend, et l'inactivité ne coupe pas la période. À la fin, Perch propose de saisir l'appel (titre de la
  réunion de l'agenda s'il y en a une). Voyants **micro** (orange) et **caméra** (vert) à droite de l'encoche ; dans le
  survol, **Couper le micro** (pour toutes les applis).
- **Plein écran** : vidéo, diaporama ou jeu en plein écran → l'encoche se cache et la question attend.
- **Jauges** volume et luminosité (portables) dans l'encoche quand elles changent. **Gestes** : molette = volume,
  glisser à gauche/droite = morceau suivant/précédent, clic molette = couper le son, appui long = répondre.
- **Fichiers** : glisse des fichiers sur l'encoche pour les garder sous la main ; **Copier** les met dans le
  presse-papiers comme l'explorateur (Ctrl+V dans un mail, Teams, un dossier), **Ouvrir**, **Dossier**.
- **Lanceur** : tes scripts (`scripts` dans la config) et tes dernières commandes PowerShell, avec recherche ; **Lancer**
  ouvre un terminal (Windows Terminal s'il est là). Il faut **deux clics** pour lancer, et la confirmation est en rouge pour
  une commande qui supprime, force ou arrête quelque chose.
- **Miroir** : aperçu de la webcam avant une visio (rien n'est enregistré, la caméra s'éteint en quittant la vue).
- **Notifications Windows** (Teams, Outlook…) recopiées dans l'encoche, si Windows l'autorise (voir plus bas).
- **Bluetooth** : pastille à la connexion d'un casque, avec sa batterie quand Windows la connaît.
- **Téléchargements Chrome** : nom et avancement dans l'encoche (option dans le Worklog Planner, Perch → téléchargements).
- **Musique** : l'égaliseur prend la couleur de la pochette ; **paroles synchronisées** en option.
- **Météo** (en option), **processeur et mémoire** dans le survol. **Plusieurs écrans** : choisis celui de l'encoche.

## Utiliser

- **Répondre** : tape une clé Jira et un mot (`ABC-42 export CSV`), ou du texte libre (`Réunion d'équipe`), puis Entrée.
  - une clé Jira va sur ce ticket ;
  - un texte libre va dans un bac « à classer » de l'extension ; une fois classé, la même réponse ira directement au bon ticket.
- **Choisir un ticket** : tape la clé ou des mots du titre (`reu equ`, dans n'importe quel ordre, accents ignorés) et la liste
  de tes tickets Jira se filtre sous le champ ; champ vide, **↓** ou **☰ Mes tickets** montre toute la liste (ceux où tu as
  saisi du temps ces 30 derniers jours, puis ceux qui te sont assignés et pas terminés). **↑/↓** pour choisir, **Entrée**,
  **Tab** ou clic pour prendre le ticket, puis ajoute un commentaire si tu veux et **Entrée** pour enregistrer.
  **Ctrl+Entrée** enregistre le texte tel quel, **Échap** ferme la liste. À droite de chaque ticket : le reste à faire Jira,
  en orange à zéro, et le dépassement en rouge. La liste vient du Worklog Planner : Perch ne contacte pas Jira.
- **Raccourci global** `Ctrl+Alt+Espace` (réglable, clé `hotkey`) : ouvre la question tout de suite, où que tu sois.
- **Confirmations animées** dans l'encoche : réponse enregistrée (puis « dans le planner » dès qu'il l'a reçue), minuteur,
  pause et reprise, réunion qui approche.
- **Même chose** reprend la réponse précédente ; **Ignorer** (Échap) ne saisit rien pour la période.
- **⏸** met en pause une heure, **✎** répond tout de suite, **☰** montre les tâches prévues du jour.
- Absent plus de 15 min (pas de clavier ni de souris) : la période s'arrête à ton dernier geste.

## Réglages

`%LOCALAPPDATA%\Perch\config.json` (créé au premier lancement, relu au démarrage) :

| clé | défaut | rôle |
|---|---|---|
| `interval_min` | 20 | minutes entre deux questions (5 à 240) |
| `port` | 47821 | port local, à reporter dans l'extension s'il change |
| `extension_id` | `""` | extensions reliées, ids séparés par des virgules (Chrome : id de chrome://extensions ; Firefox : UUID interne de about:debugging). Vide = la première extension qui appelle Perch est retenue ; une autre est refusée jusqu'à « Autoriser » dans l'encoche. « Oublier » dans Réglages → Intégrations remet à zéro |
| `idle_reset_min` | 15 | inactivité qui clôt la période |
| `day_start_h` / `day_end_h` | 7 / 20 | plage horaire des questions |
| `hotkey` | `"Ctrl+Alt+Space"` | raccourci global de la question (Ctrl, Alt, Shift, Win + Space, A–Z, 0–9, F1–F24) ; `""` = aucun |
| `hide_fullscreen` | `true` | se cacher en plein écran / présentation |
| `calls` | `true` | appels, voyants micro et caméra |
| `hud` / `gestures` | `true` / `true` | jauges volume-luminosité / gestes sur l'encoche |
| `notifications` / `bluetooth` / `stats` | `true` | notifications Windows / Bluetooth / processeur et mémoire |
| `screen` | `"primary"` | écran de l'encoche : `"primary"`, `"mouse"` (suit la souris) ou `"1"`, `"2"`… |
| `album_colors` | `true` | couleur de l'égaliseur prise dans la pochette |
| `scripts` | `[]` | lanceur : `[{"name":"Déployer","command":"./deploy.ps1","cwd":"C:\\app","shell":"powershell"}]` |
| `shell_history` | `true` | montrer les dernières commandes PowerShell dans le lanceur |
| `weather` | `null` | météo : `{"name":"Paris","lat":48.857,"lon":2.352}` — **envoie ces coordonnées à open-meteo.com** |
| `lyrics` | `false` | paroles : **envoie l'artiste et le titre écoutés à lrclib.net** |

Les réponses non encore relevées sont dans `queue.jsonl`, les tâches prévues dans `plan.json`, au même endroit.

## Sécurité

- Écoute uniquement sur `127.0.0.1` : invisible depuis le réseau.
- N'accepte que les requêtes de l'extension (en-tête `X-WLP` + origine `chrome-extension://` ou `moz-extension://`, id exact si configuré)
  et refuse tout autre hôte (protection contre le DNS rebinding). Aucune en-tête CORS : une page web ne peut rien lire.
- Ne contacte jamais Jira, ne lit ni ne stocke aucun jeton ni cookie.
- Ne contacte rien d'autre sur Internet, sauf la météo et les paroles si tu les actives (voir Réglages).
- Notifications : Windows réserve souvent cet accès aux applis installées depuis un paquet ; si l'accès est refusé,
  Perch l'indique une fois et continue sans.

## Protocole (v1)

| requête | corps | réponse |
|---|---|---|
| `GET /wlp/v1/ping` | | `{"app":"notch","version":1,"name":"Perch"}` |
| `GET /wlp/v1/entries` | | `{"entries":[{"id","start","end","text"}]}` (ms epoch) |
| `POST /wlp/v1/ack` | `{"ids":[…]}` | `{"removed":n}` |
| `POST /wlp/v1/plan` | `{"days":[{"date":"YYYY-MM-DD","tasks":[{"key","summary","sec"?,"note"?,"done"?}]}], "meetings"?:[{"start","end","title","join"?}], "tickets"?:[{"key","summary","status"?}]}` | `{"days":n,"meetings":m,"tickets":t}` |

## Développer

```
cargo test
cargo run
```
Une Release `vX.Y.Z` est construite par GitHub Actions à chaque push sur `main` dont la version de `Cargo.toml` n'a pas encore de Release.
Le code est en deux parties : `src/worklog/` (file, planification, serveur, sans interface, testé) et `src/main.rs` (interface egui).
