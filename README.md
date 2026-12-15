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

## Utiliser

- **Répondre** : tape une clé Jira et un mot (`ABC-42 export CSV`), ou du texte libre (`Réunion d'équipe`), puis Entrée.
  - une clé Jira va sur ce ticket ;
  - un texte libre va dans un bac « à classer » de l'extension ; une fois classé, la même réponse ira directement au bon ticket.
- **Même chose** reprend la réponse précédente ; **Ignorer** (Échap) ne saisit rien pour la période.
- **⏸** met en pause une heure, **✎** répond tout de suite, **☰** montre les tâches prévues du jour.
- Absent plus de 15 min (pas de clavier ni de souris) : la période s'arrête à ton dernier geste.

## Réglages

`%LOCALAPPDATA%\Perch\config.json` (créé au premier lancement, relu au démarrage) :

| clé | défaut | rôle |
|---|---|---|
| `interval_min` | 20 | minutes entre deux questions (5 à 240) |
| `port` | 47821 | port local, à reporter dans l'extension s'il change |
| `extension_id` | `""` | id de l'extension (chrome://extensions) ; vide = toute extension Chrome/Edge |
| `idle_reset_min` | 15 | inactivité qui clôt la période |
| `day_start_h` / `day_end_h` | 7 / 20 | plage horaire des questions |

Les réponses non encore relevées sont dans `queue.jsonl`, les tâches prévues dans `plan.json`, au même endroit.

## Sécurité

- Écoute uniquement sur `127.0.0.1` : invisible depuis le réseau.
- N'accepte que les requêtes de l'extension (en-tête `X-WLP` + origine `chrome-extension://`, id exact si configuré)
  et refuse tout autre hôte (protection contre le DNS rebinding). Aucune en-tête CORS : une page web ne peut rien lire.
- Ne contacte jamais Jira, ne lit ni ne stocke aucun jeton ni cookie.

## Protocole (v1)

| requête | corps | réponse |
|---|---|---|
| `GET /wlp/v1/ping` | | `{"app":"notch","version":1,"name":"Perch"}` |
| `GET /wlp/v1/entries` | | `{"entries":[{"id","start","end","text"}]}` (ms epoch) |
| `POST /wlp/v1/ack` | `{"ids":[…]}` | `{"removed":n}` |
| `POST /wlp/v1/plan` | `{"days":[{"date":"YYYY-MM-DD","tasks":[{"key","summary","sec"?,"note"?,"done"?}]}], "meetings"?:[{"start","end","title","join"?}]}` | `{"days":n,"meetings":m}` |

## Développer

```
cargo test
cargo run
```
Une Release `vX.Y.Z` est construite par GitHub Actions à chaque push sur `main` dont la version de `Cargo.toml` n'a pas encore de Release.
Le code est en deux parties : `src/worklog/` (file, planification, serveur, sans interface, testé) et `src/main.rs` (interface egui).
