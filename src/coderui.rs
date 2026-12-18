//! Coder dans l'encoche : espaces, heure d'arrêt, « +1 h », alerte 15 min avant l'arrêt ; réglages adresse + jeton.
use super::*;
use perch::worklog::coder::{self, Ws};
use std::sync::Mutex;
use design::card;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub(crate) struct CoderSt { pub ws: Vec<Ws>, pub err: Option<String>, pub at: i64 }

pub(crate) struct Coder {
    pub st: Arc<Mutex<CoderSt>>,
    /// (adresse, jeton déchiffré) : en mémoire seulement.
    creds: Arc<Mutex<Option<(String, String)>>>,
    kick: Arc<AtomicBool>,
    /// CLI trouvé : recherché à nouveau toutes les 5 min tant qu'il manque (VS Code peut le télécharger plus tard).
    cli: Arc<Mutex<Option<Cli>>>,
    warned: Vec<(String, i64)>,
    pub url_edit: String,
    pub token_edit: String,
}

const PREFIX: &str = "dpapi:";

/// Coder CLI déjà connecté sur ce PC (installé, ou celui de l'extension Coder de VS Code). Perch le lance et lit
/// sa sortie : le jeton reste chez le CLI, Perch ne le lit jamais.
#[derive(Clone, Debug)]
pub(crate) struct Cli { pub exe: std::path::PathBuf, pub config: Option<std::path::PathBuf>, pub host: Option<String> }

fn url_host(dir: &std::path::Path) -> Option<String> {
    let u = std::fs::read_to_string(dir.join("url")).ok()?;
    let u = u.trim();
    Some(u.trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/').to_string()).filter(|h| !h.is_empty())
}

pub(crate) fn find_cli() -> Option<Cli> {
    let exe_name = if cfg!(windows) { "coder.exe" } else { "coder" };
    // 1. dans le PATH (configuration par défaut : %APPDATA%\coderv2)
    if let Some(path) = std::env::var_os("PATH") {
        for d in std::env::split_paths(&path) {
            let e = d.join(exe_name);
            if e.is_file() {
                let def = std::env::var_os("APPDATA").map(|a| std::path::PathBuf::from(a).join("coderv2"))
                    .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config/coderv2")));
                return Some(Cli { exe: e, host: def.as_deref().and_then(url_host), config: None });
            }
        }
    }
    // 2. le CLI téléchargé par l'extension Coder de VS Code, avec sa configuration (url + session) à côté
    let base = std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("Code").join("User").join("globalStorage").join("coder.coder-remote");
    let mut stack = vec![(base, 0)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_lowercase();
            if p.is_dir() { if depth < 3 { stack.push((p, depth + 1)); } continue; }
            if name.starts_with("coder-windows") && name.ends_with(".exe") {
                let bin = p.parent()?.to_path_buf();
                let cfg = [bin.clone(), bin.parent().map(|x| x.to_path_buf()).unwrap_or(bin.clone())].into_iter().find(|c| c.join("url").is_file());
                let host = cfg.as_deref().and_then(url_host);
                return Some(Cli { exe: p, config: cfg, host });
            }
        }
    }
    None
}

/// Lance le CLI sans fenêtre, 20 s au plus. Ok(sortie) si le code de retour est 0.
/// Les sorties sont lues dans des fils pendant que le CLI tourne : `coder list --output json` dépasse vite les
/// 4 Ko du tuyau Windows, et un CLI qui attend qu'on le lise ne se termine jamais.
fn run_cli(cli: &Cli, args: &[&str]) -> Result<String, String> {
    use std::io::Read;
    let mut c = std::process::Command::new(&cli.exe);
    if let Some(d) = &cli.config { c.arg("--global-config").arg(d); }
    c.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    #[cfg(windows)] { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); } // CREATE_NO_WINDOW
    let mut child = c.spawn().map_err(|e| format!("CLI Coder : {e}"))?;
    let drain = |r: Option<Box<dyn Read + Send>>| std::thread::spawn(move || { let mut b = Vec::new(); if let Some(mut r) = r { let _ = r.read_to_end(&mut b); } b });
    let out_t = drain(child.stdout.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let err_t = drain(child.stderr.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let t0 = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if t0.elapsed() > Duration::from_secs(20) => { let _ = child.kill(); let _ = child.wait(); return Err("CLI Coder : pas de réponse".into()); }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(format!("CLI Coder : {e}")),
        }
    };
    let (out, err) = (out_t.join().unwrap_or_default(), err_t.join().unwrap_or_default());
    if status.success() { Ok(String::from_utf8_lossy(&out).into_owned()) }
    else {
        let err = String::from_utf8_lossy(&err);
        let line = err.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("erreur");
        Err(if line.to_lowercase().contains("login") || line.contains("401") { "CLI Coder pas connecté : lance « coder login »".into() } else { format!("CLI Coder : {}", short(line, 80)) })
    }
}

fn decrypt(saved: &str) -> Option<String> {
    let raw = coder::unb64(saved.strip_prefix(PREFIX)?)?;
    String::from_utf8(ui::net::unprotect(&raw)?).ok()
}

impl Coder {
    pub fn start(cfg: &Config, ctx: &egui::Context) -> Coder {
        let creds = Arc::new(Mutex::new(None));
        if coder::url_ok(&cfg.coder_url) && let Some(t) = decrypt(&cfg.coder_token) { *creds.lock().unwrap() = Some((cfg.coder_url.trim().to_string(), t)); }
        let cli = Arc::new(Mutex::new(find_cli()));
        let c = Coder { st: Default::default(), creds, kick: Arc::new(AtomicBool::new(true)), cli: cli.clone(), warned: Vec::new(), url_edit: cfg.coder_url.clone(), token_edit: String::new() };
        let (st, creds, kick, ctx) = (c.st.clone(), c.creds.clone(), c.kick.clone(), ctx.clone());
        let _ = std::thread::Builder::new().name("perch-coder".into()).spawn(move || {
            let mut last = Instant::now() - Duration::from_secs(3600);
            let mut searched = Instant::now();
            loop {
                std::thread::sleep(Duration::from_secs(2));
                // CLI absent (ou supprimé depuis) : on le cherche à nouveau toutes les 5 min, sans redémarrer Perch
                if searched.elapsed() >= Duration::from_secs(300) {
                    searched = Instant::now();
                    let mut g = cli.lock().unwrap();
                    if g.as_ref().is_none_or(|c| !c.exe.is_file()) { *g = find_cli(); if g.is_some() { kick.store(true, Ordering::SeqCst); } }
                }
                let cli = cli.lock().unwrap().clone();
                let due = kick.swap(false, Ordering::SeqCst) || last.elapsed() >= Duration::from_secs(120);
                let api = creds.lock().unwrap().clone();
                if !due || (api.is_none() && cli.is_none()) { continue; }
                last = Instant::now();
                // jeton saisi dans les réglages : l'API ; sinon le CLI déjà connecté
                let r = match (&api, &cli) {
                    (Some((url, token)), _) => ui::net::request("GET", &coder::list_url(url), &[("Coder-Session-Token", token), ("Accept", "application/json")], None),
                    (None, Some(c)) => run_cli(c, &["list", "--output", "json"]).map(|b| (200, b)),
                    (None, None) => continue,
                };
                let mut g = st.lock().unwrap();
                match r {
                    Ok((200, body)) => match coder::parse_workspaces(&body) { Some(ws) => { g.ws = ws; g.err = None; } None => g.err = Some("réponse illisible".into()) },
                    Ok((401, _)) | Ok((403, _)) => g.err = Some("jeton refusé".into()),
                    Ok((code, _)) => g.err = Some(format!("erreur {code}")),
                    Err(e) => g.err = Some(e),
                }
                g.at = now_ms();
                ctx.request_repaint();
            }
        });
        c
    }
    pub fn configured(&self) -> bool { self.creds.lock().unwrap().is_some() || self.cli().is_some() }
    pub fn cli(&self) -> Option<Cli> { self.cli.lock().unwrap().clone() }

    /// +1 h (dans un fil) ; la liste est relue juste après.
    pub fn extend(&self, w: &Ws, to: i64, done: impl FnOnce(Result<(), String>) + Send + 'static) {
        let api = self.creds.lock().unwrap().clone();
        let cli = self.cli();
        if api.is_none() && cli.is_none() { return; }
        let (id, name, kick) = (w.id.clone(), w.name.clone(), self.kick.clone());
        let _ = std::thread::spawn(move || {
            let res = match (api, cli) {
                (Some((url, token)), _) => match ui::net::request("PUT", &coder::extend_url(&url, &id), &[("Coder-Session-Token", &token)], Some(&coder::extend_body(to))) {
                    Ok((c, _)) if (200..300).contains(&c) => Ok(()), Ok((c, b)) => Err(format!("erreur {c} {}", short(&b, 60))), Err(e) => Err(e) },
                (None, Some(c)) => run_cli(&c, &["schedule", "extend", &name, &coder::extend_arg(now_ms(), to)]).map(|_| ()),
                (None, None) => Err("Coder non configuré".into()),
            };
            kick.store(true, Ordering::SeqCst);
            done(res);
        });
    }
}

fn status_fr(s: &str) -> &str {
    match s { "running" => "en marche", "starting" => "démarre", "stopping" => "s'arrête", "stopped" => "arrêté", "failed" => "en échec",
              "pending" => "en attente", "canceling" | "canceled" => "annulé", "deleting" | "deleted" => "supprimé", x => x }
}

impl App {
    /// Alerte 15 min avant l'arrêt automatique d'un espace en marche (une fois par heure d'arrêt).
    pub(crate) fn coder_tick(&mut self) {
        let n = now_ms();
        let soon: Vec<Ws> = self.coder.st.lock().unwrap().ws.iter().filter(|w| w.running() && w.deadline.is_some_and(|d| d > n && d - n <= 15 * 60_000)).cloned().collect();
        for w in soon {
            let key = (w.id.clone(), w.deadline.unwrap_or(0));
            if self.coder.warned.contains(&key) { continue; }
            self.coder.warned.push(key);
            self.badge(Icon::Terminal, format!("Coder · {} s'arrête à {} · survole pour +1 h", w.name, hm(w.deadline.unwrap_or(n))), pal().warn, 9.0);
        }
        // le résultat d'un « +1 h » revient par ce canal
        let msg = self.coder_msg.lock().unwrap().take();
        if let Some((ok, t)) = msg { self.island(Icon::Terminal, t, if ok { pal().ok } else { pal().warn }); }
    }

    /// Carte de l'accueil (seulement si Coder est configuré).
    pub(crate) fn coder_card(&mut self, ui: &mut egui::Ui) {
        if !self.coder.configured() { return; }
        let (ws, err) = { let g = self.coder.st.lock().unwrap(); (g.ws.clone(), g.err.clone()) };
        let n = now_ms();
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(rt("Coder").font(bold(12.0)).color(SUB));
                if let Some(e) = &err { ui.label(rt(short(e, 50)).font(reg(11.5)).color(pal().warn)); }
            });
            if ws.is_empty() && err.is_none() { ui.label(rt("Aucun espace").font(reg(12.5)).color(FAINT)); }
            let mut list = ws.clone();
            list.sort_by_key(|w| !w.running());
            for w in list.iter().take(3) {
                ui.horizontal(|ui| {
                    let col = match w.status.as_str() { "running" => pal().ok, "starting" | "stopping" | "pending" => pal().warn, "failed" => pal().over, _ => FAINT };
                    let (d, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter().circle_filled(d.center(), 4.0, col);
                    ui.label(rt(short(&w.name, 22)).font(reg(13.0)));
                    let when = match (w.running(), w.deadline) {
                        (true, Some(t)) => format!("jusqu'à {}", hm(t)),
                        (true, None) => "sans arrêt prévu".into(),
                        _ => status_fr(&w.status).to_string(),
                    };
                    let late = w.running() && w.deadline.is_some_and(|t| t - n < 15 * 60_000);
                    ui.label(rt(when).font(reg(12.0)).color(if late { pal().warn } else { SUB }));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if w.running() && let Some(to) = w.extend_to(n) && pill(ui, "+1 h", false, true).hover_tr(format!("Repousser l'arrêt à {}", hm(to))).clicked() {
                            let (msg, name) = (self.coder_msg.clone(), w.name.clone());
                            self.coder.extend(w, to, move |r| {
                                *msg.lock().unwrap() = Some(match r { Ok(()) => (true, format!("Coder · {name} jusqu'à {}", hm(to))), Err(e) => (false, format!("Coder · {e}")) });
                            });
                        }
                    });
                });
            }
        });
    }

    /// Réglages : adresse https + jeton (chiffré par Windows, jamais affiché).
    pub(crate) fn coder_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let has_token = !self.cfg.coder_token.is_empty();
        if let Some(c) = &self.coder.cli() && !has_token {
            ui.horizontal(|ui| {
                ui.label(rt("Coder").font(reg(13.0)).color(SUB));
                let (d, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter().circle_filled(d.center(), 4.0, pal().ok);
                ui.label(rt(format!("CLI Coder trouvé{} : rien à configurer", c.host.as_ref().map(|h| format!(" · {h}")).unwrap_or_default())).font(reg(13.0)));
            });
            return false;
        }
        ui.horizontal(|ui| {
            ui.label(rt("Coder").font(reg(13.0)).color(SUB));
            ui.add(egui::TextEdit::singleline(&mut self.coder.url_edit).hint_text(rt("https://coder.exemple.com").color(FAINT)).font(reg(13.0)).desired_width(210.0));
            let has = !self.cfg.coder_token.is_empty();
            ui.add(egui::TextEdit::singleline(&mut self.coder.token_edit).password(true)
                .hint_text(rt(if has { "jeton enregistré (chiffré)" } else { "jeton (coder tokens create)" }).color(FAINT)).font(reg(13.0)).desired_width(170.0));
            if pill(ui, "Enregistrer", false, true).clicked() {
                let url = self.coder.url_edit.trim().to_string();
                if !url.is_empty() && !coder::url_ok(&url) { self.toast("Adresse Coder : https:// obligatoire", pal().warn, 3.0); return; }
                self.cfg.coder_url = url.clone();
                let tok = std::mem::take(&mut self.coder.token_edit);
                if !tok.trim().is_empty() {
                    match ui::net::protect(tok.trim().as_bytes()) {
                        Some(enc) => self.cfg.coder_token = format!("{PREFIX}{}", coder::b64(&enc)),
                        None => { self.toast("Chiffrement indisponible : jeton non enregistré", pal().warn, 3.0); return; }
                    }
                }
                let creds = if url.is_empty() { None } else { decrypt(&self.cfg.coder_token).map(|t| (url, t)) };
                *self.coder.creds.lock().unwrap() = creds;
                self.coder.kick.store(true, Ordering::SeqCst);
                changed = true;
                self.toast("Coder enregistré", pal().ok, 1.5);
            }
            if has && icons::button(ui, Icon::Close, 12.0, "Oublier le jeton").clicked() {
                self.cfg.coder_token.clear(); *self.coder.creds.lock().unwrap() = None; self.coder.st.lock().unwrap().ws.clear(); changed = true;
            }
        });
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Une sortie bien plus grosse que le tuyau (4 Ko sous Windows, 64 Ko sous Linux) ne bloque pas le CLI.
    #[test]
    fn grosse_sortie_sans_blocage() {
        #[cfg(windows)] let (exe, args) = ("powershell", vec!["-NoProfile", "-Command", "[Console]::Out.Write('a' * 300000)"]);
        #[cfg(not(windows))] let (exe, args) = ("sh", vec!["-c", "head -c 300000 /dev/zero | tr '\\0' a"]);
        let cli = Cli { exe: exe.into(), config: None, host: None };
        let t0 = Instant::now();
        let out = run_cli(&cli, &args).unwrap();
        assert!(out.len() >= 300_000, "{}", out.len());
        assert!(t0.elapsed() < Duration::from_secs(15));
    }
}
