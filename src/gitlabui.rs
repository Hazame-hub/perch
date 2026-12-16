//! GitLab dans l'encoche : les pipelines que j'ai lancés (3 dernières heures) alimentent l'île « pipeline »
//! (un point par étape, badge vert ou rouge à la fin). Jeton `read_api` chiffré par Windows (DPAPI), lecture seule.
use super::*;
use perch::worklog::{coder, gitlab};
use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

const PREFIX: &str = "dpapi:";

#[derive(Default)]
pub(crate) struct GlSt { pub user: Option<String>, pub projects: usize, pub err: Option<String>, pub at: i64 }

pub(crate) struct Gitlab {
    pub st: Arc<Mutex<GlSt>>,
    creds: Arc<Mutex<Option<(String, String)>>>,
    kick: Arc<AtomicBool>,
    pub url_edit: String,
    pub token_edit: String,
    /// Pipelines relevés, vidés par l'interface.
    pub q: perch::worklog::notify::Notices,
}

fn decrypt(saved: &str) -> Option<String> {
    let raw = coder::unb64(saved.strip_prefix(PREFIX)?)?;
    String::from_utf8(ui::net::unprotect(&raw)?).ok()
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

impl Gitlab {
    pub fn start(cfg: &Config, ctx: &egui::Context) -> Gitlab {
        let notices = perch::worklog::notify::Notices::default();
        let creds = Arc::new(Mutex::new(None));
        if let Some(b) = gitlab::base(&cfg.gitlab_url) && let Some(t) = decrypt(&cfg.gitlab_token) { *creds.lock().unwrap() = Some((b, t)); }
        let g = Gitlab { st: Default::default(), creds, kick: Arc::new(AtomicBool::new(true)), url_edit: cfg.gitlab_url.clone(), token_edit: String::new(), q: notices.clone() };
        let (st, creds, kick, ctx, only) = (g.st.clone(), g.creds.clone(), g.kick.clone(), ctx.clone(), cfg.gitlab_projects.clone());
        let _ = std::thread::Builder::new().name("perch-gitlab".into()).spawn(move || {
            let mut last = Instant::now() - Duration::from_secs(3600);
            let mut busy = false;
            let mut projects: Vec<gitlab::Project> = Vec::new();
            let mut projects_at = Instant::now() - Duration::from_secs(7200);
            let mut user: Option<String> = None;
            let mut seen_running: HashSet<String> = HashSet::new();
            let mut reported: HashSet<String> = HashSet::new();
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let every = Duration::from_secs(if busy { 15 } else { 60 });
                let kicked = kick.swap(false, Ordering::SeqCst);
                if kicked { user = None; projects_at = Instant::now() - Duration::from_secs(7200); }
                let Some((url, token)) = creds.lock().unwrap().clone() else { continue };
                if !kicked && last.elapsed() < every { continue; }
                last = Instant::now();
                let get = |path: &str| -> Result<String, String> {
                    match ui::net::request("GET", &format!("{url}/api/v4{path}"), &[("PRIVATE-TOKEN", &token), ("Accept", "application/json")], None) {
                        Ok((200, b)) => Ok(b),
                        Ok((401, _)) | Ok((403, _)) => Err("jeton refusé (portée read_api ?)".into()),
                        Ok((code, _)) => Err(format!("erreur {code}")),
                        Err(e) => Err(e),
                    }
                };
                let round = (|| -> Result<(), String> {
                    if user.is_none() { user = gitlab::parse_user(&get("/user")?); }
                    let me = user.clone().ok_or("utilisateur illisible")?;
                    if projects_at.elapsed() > Duration::from_secs(1800) {
                        projects = if only.is_empty() {
                            gitlab::parse_projects(&get("/projects?membership=true&simple=true&order_by=last_activity_at&per_page=8")?)
                        } else {
                            only.iter().take(12).filter_map(|p| get(&format!("/projects/{}", enc(p.trim()))).ok())
                                .flat_map(|b| gitlab::parse_projects(&format!("[{b}]"))).collect()
                        };
                        projects_at = Instant::now();
                    }
                    let since = (chrono::Utc::now() - chrono::Duration::hours(3)).format("%Y-%m-%dT%H:%M:%SZ").to_string();
                    let mut any = false;
                    for p in &projects {
                        let Ok(b) = get(&format!("/projects/{}/pipelines?username={}&updated_after={since}&per_page=3", p.id, enc(&me))) else { continue };
                        for pl in gitlab::parse_pipelines(&b) {
                            let key = format!("gl:{}", pl.id);
                            let running = matches!(pl.status.as_str(), "running" | "pending" | "created" | "waiting_for_resource" | "preparing");
                            // fini : montré une seule fois, et seulement si on l'a vu tourner (pas de vieux badges au démarrage)
                            if !running && (!seen_running.contains(&key) || reported.contains(&key)) { continue; }
                            let stages = get(&format!("/projects/{}/pipelines/{}/jobs?per_page=100&include_retried=false", p.id, pl.id)).map(|b| gitlab::parse_stages(&b)).unwrap_or_default();
                            notices.push_pipe(gitlab::to_pipeline(p, &pl, stages));
                            if running { seen_running.insert(key); any = true; } else { reported.insert(key); }
                        }
                    }
                    busy = any;
                    let mut g = st.lock().unwrap();
                    g.user = Some(me); g.projects = projects.len(); g.err = None;
                    Ok(())
                })();
                let mut g = st.lock().unwrap();
                if let Err(e) = round { g.err = Some(e); }
                g.at = now_ms();
                drop(g);
                ctx.request_repaint();
            }
        });
        g
    }
}

impl App {
    /// Réglages : adresse GitLab + jeton (enregistré chiffré, jamais réaffiché).
    pub(crate) fn gitlab_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let has = !self.cfg.gitlab_token.is_empty();
        ui.horizontal(|ui| {
            ui.label(rt("GitLab").font(reg(13.0)).color(SUB));
            ui.add(egui::TextEdit::singleline(&mut self.x.comps.gitlab.url_edit).hint_text(rt("https://gitlab.exemple.com").color(FAINT)).font(reg(13.0)).desired_width(210.0));
            ui.add(egui::TextEdit::singleline(&mut self.x.comps.gitlab.token_edit).password(true)
                .hint_text(rt(if has { "jeton enregistré (chiffré)" } else { "jeton personnel (read_api)" }).color(FAINT)).font(reg(13.0)).desired_width(170.0));
            if pill(ui, "Enregistrer", false, true).clicked() {
                let url = self.x.comps.gitlab.url_edit.trim().to_string();
                let b = gitlab::base(&url);
                if !url.is_empty() && b.is_none() { self.toast("Adresse GitLab : https:// obligatoire", pal().warn, 3.0); return; }
                self.cfg.gitlab_url = b.clone().unwrap_or_default();
                let tok = std::mem::take(&mut self.x.comps.gitlab.token_edit);
                if !tok.trim().is_empty() {
                    match ui::net::protect(tok.trim().as_bytes()) {
                        Some(e) => self.cfg.gitlab_token = format!("{PREFIX}{}", coder::b64(&e)),
                        None => { self.toast("Chiffrement indisponible : jeton non enregistré", pal().warn, 3.0); return; }
                    }
                }
                *self.x.comps.gitlab.creds.lock().unwrap() = b.and_then(|b| decrypt(&self.cfg.gitlab_token).map(|t| (b, t)));
                self.x.comps.gitlab.kick.store(true, Ordering::SeqCst);
                changed = true;
                self.toast("GitLab enregistré", pal().ok, 1.5);
            }
            if has && icons::button(ui, Icon::Close, 12.0, "Oublier le jeton").clicked() {
                self.cfg.gitlab_token.clear(); *self.x.comps.gitlab.creds.lock().unwrap() = None; changed = true;
            }
        });
        let st = self.x.comps.gitlab.st.lock().unwrap();
        if has || st.at > 0 {
            let (t, c) = match (&st.err, &st.user) {
                (Some(e), _) => (format!("GitLab : {e}"), pal().over),
                (None, Some(u)) => (format!("{} · {u} · {} {}", tr("connecté"), st.projects, tr("projets suivis (mes pipelines des 3 dernières heures)")), pal().ok),
                _ => (tr("connexion…"), SUB),
            };
            ui.label(rt(t).font(reg(12.0)).color(c));
        }
        changed
    }
}
