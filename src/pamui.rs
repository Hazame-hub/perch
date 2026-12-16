//! CyberArk (pamssh) dans l'encoche : état de la clé SSH, « Obtenir une clé », serveurs à ouvrir, « Déconnecter ».
//! Perch ne lit que `pamssh status --json` (aucun secret) ; le mot de passe et le MFA se tapent dans la fenêtre
//! de terminal que pamssh ouvre lui-même.
use super::*;
use perch::worklog::pam::{self, Status};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use design::card;

#[derive(Default)]
pub(crate) struct PamSt { pub st: Option<Status>, pub err: Option<String>, pub exe: Option<String>, pub searched: bool }

/// Comment lancer pamssh : `pamssh.exe` du PATH, puis %LOCALAPPDATA%\Programs\pamssh, sinon `py -m pamssh.cli` (ancienne version Python).
#[derive(Clone)]
struct Cmd { exe: std::path::PathBuf, pre: Vec<&'static str> }

pub(crate) struct Pam {
    pub st: Arc<Mutex<PamSt>>,
    kick: Arc<AtomicBool>,
    cmd: Arc<Mutex<Option<Cmd>>>,
    pub msg: Arc<Mutex<Option<(bool, String)>>>,
    warned: i64,
}

fn which(name: &str) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

/// Remplace les %VARIABLES% d'un chemin du registre.
#[cfg_attr(not(windows), allow(dead_code))]
fn expand(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.split('%');
    if let Some(f) = it.next() { out.push_str(f); }
    let rest: Vec<&str> = it.collect();
    let mut i = 0;
    while i < rest.len() {
        if i + 1 < rest.len() && let Ok(v) = std::env::var(rest[i]) { out.push_str(&v); out.push_str(rest[i + 1]); i += 2; }
        else { out.push('%'); out.push_str(rest[i]); i += 1; }
    }
    out
}

/// PATH tel qu'il est enregistré maintenant (utilisateur + système) : Perch peut avoir été lancé avant
/// que pamssh soit ajouté au PATH, son propre PATH est alors périmé.
#[cfg(windows)]
fn fresh_path() -> Vec<std::path::PathBuf> {
    let mut v = Vec::new();
    for key in [r"HKCU\Environment", r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment"] {
        let mut c = std::process::Command::new("reg.exe");
        c.args(["query", key, "/v", "Path"]).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        { use std::os::windows::process::CommandExt; c.creation_flags(0x0800_0000); }
        let Ok(o) = c.output() else { continue };
        for l in String::from_utf8_lossy(&o.stdout).lines() {
            let Some(i) = l.find("REG_") else { continue };
            let val = l[i..].splitn(2, char::is_whitespace).nth(1).unwrap_or("").trim();
            v.extend(val.split(';').map(str::trim).filter(|d| !d.is_empty()).map(|d| std::path::PathBuf::from(expand(d))));
        }
    }
    v
}
#[cfg(not(windows))]
fn fresh_path() -> Vec<std::path::PathBuf> { Vec::new() }

/// Où chercher pamssh, dans l'ordre : PATH de Perch, PATH enregistré, dossier conseillé, puis les endroits
/// où on pose souvent un .exe téléchargé (profil, Téléchargements, bin).
fn candidates() -> Vec<Cmd> {
    let exe = if cfg!(windows) { "pamssh.exe" } else { "pamssh" };
    let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    dirs.extend(fresh_path());
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        let l = std::path::PathBuf::from(l);
        dirs.push(l.join("Programs").join("pamssh"));
        dirs.push(l.join("pamssh"));
    }
    if let Some(h) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
        let h = std::path::PathBuf::from(h);
        for d in ["", "bin", ".local/bin", "Downloads/pamssh", "Downloads", "Documents/pamssh", "Desktop"] { dirs.push(if d.is_empty() { h.clone() } else { h.join(d) }); }
    }
    let mut seen = std::collections::HashSet::new();
    let mut cands: Vec<Cmd> = dirs.into_iter().map(|d| d.join(exe)).filter(|p| p.is_file())
        .filter(|p| seen.insert(p.to_string_lossy().to_lowercase())).map(|e| Cmd { exe: e, pre: vec![] }).collect();
    for py in if cfg!(windows) { ["py.exe", "python.exe"] } else { ["python3", "python"] } {
        if let Some(e) = which(py) { cands.push(Cmd { exe: e, pre: vec!["-m", "pamssh.cli"] }); break; }
    }
    cands
}

/// Lance pamssh sans fenêtre (30 s au plus) : (code de retour, sortie).
fn run(c: &Cmd, args: &[&str]) -> Result<(i32, String, String), String> {
    let mut p = std::process::Command::new(&c.exe);
    p.args(&c.pre).args(args).env("PYTHONIOENCODING", "utf-8")
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    #[cfg(windows)] { use std::os::windows::process::CommandExt; p.creation_flags(0x0800_0000); } // CREATE_NO_WINDOW
    let mut child = p.spawn().map_err(|e| format!("pamssh : {e}"))?;
    // la sortie est lue pendant que pamssh tourne : avec des centaines de serveurs, le JSON dépasse le tampon
    // du tube (4 Ko sous Windows) et pamssh resterait bloqué à écrire si on attendait la fin pour la lire
    let reader = |r: Option<Box<dyn std::io::Read + Send>>| {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let (b, done) = (buf.clone(), Arc::new(AtomicBool::new(r.is_none())));
        let d = done.clone();
        if let Some(mut r) = r {
            std::thread::spawn(move || {
                let mut chunk = [0u8; 8192];
                while let Ok(n) = r.read(&mut chunk) { if n == 0 { break; } b.lock().unwrap().extend_from_slice(&chunk[..n]); }
                d.store(true, Ordering::SeqCst);
            });
        }
        (buf, done)
    };
    use std::io::Read;
    let (out, out_done) = reader(child.stdout.take().map(|x| Box::new(x) as Box<dyn std::io::Read + Send>));
    let (err, err_done) = reader(child.stderr.take().map(|x| Box::new(x) as Box<dyn std::io::Read + Send>));
    let t0 = Instant::now();
    let code = loop {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? { break st.code().unwrap_or(-1); }
        if t0.elapsed() > Duration::from_secs(45) { let _ = child.kill(); return Err("pamssh : pas de réponse".into()); }
        std::thread::sleep(Duration::from_millis(100));
    };
    // un processus lancé par pamssh (son agent) peut garder le tube ouvert : on n'attend pas la fin du tube plus de 2 s
    let t1 = Instant::now();
    while !(out_done.load(Ordering::SeqCst) && err_done.load(Ordering::SeqCst)) && t1.elapsed() < Duration::from_secs(2) { std::thread::sleep(Duration::from_millis(20)); }
    let text = |b: &Arc<Mutex<Vec<u8>>>| String::from_utf8_lossy(&b.lock().unwrap()).into_owned();
    Ok((code, text(&out), text(&err)))
}

fn first_line(s: &str) -> String { s.lines().map(str::trim).rfind(|l| !l.is_empty()).map(|l| short(l.trim_start_matches("pamssh:").trim(), 80)).unwrap_or_else(|| "erreur".into()) }

impl Pam {
    pub fn start(ctx: &egui::Context) -> Pam {
        let p = Pam { st: Default::default(), kick: Arc::new(AtomicBool::new(true)), cmd: Default::default(), msg: Default::default(), warned: 0 };
        let (st, kick, cmd, ctx) = (p.st.clone(), p.kick.clone(), p.cmd.clone(), ctx.clone());
        let _ = std::thread::Builder::new().name("perch-pamssh".into()).spawn(move || {
            // pamssh installé ? On le cherche au démarrage puis chaque minute tant qu'il n'est pas trouvé
            // (installation ou PATH changé en cours de journée) ; rien ne s'affiche s'il ne l'est pas.
            let mut found: Option<Cmd> = None;
            let mut last = Instant::now() - Duration::from_secs(3600);
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let due = kick.swap(false, Ordering::SeqCst) || last.elapsed() >= Duration::from_secs(60);
                if !due { continue; }
                last = Instant::now();
                if found.as_ref().is_some_and(|c| !c.exe.is_file()) { found = None; }
                if found.is_none() {
                    let mut why = None;
                    for c in candidates() {
                        match run(&c, &["status", "--json"]) {
                            Ok((_, out, _)) if pam::parse_status(&out).is_some() => { found = Some(c); break; }
                            Ok((_, out, err)) if c.pre.is_empty() => why = Some(format!("{} : {}", c.exe.display(), first_line(if err.trim().is_empty() { &out } else { &err }))),
                            Err(e) if c.pre.is_empty() => why = Some(e),
                            _ => {}
                        }
                    }
                    let mut g = st.lock().unwrap();
                    g.searched = true;
                    g.exe = found.as_ref().map(|c| c.exe.display().to_string());
                    if found.is_none() { g.st = None; g.err = why; ctx.request_repaint(); continue; }
                    *cmd.lock().unwrap() = found.clone();
                }
                let Some(c) = &found else { continue };
                let r = run(c, &["status", "--json"]);
                let mut g = st.lock().unwrap();
                match r {
                    Ok((_, out, err)) => match pam::parse_status(&out) { Some(s) => { g.st = Some(s); g.err = None; } None => g.err = Some(first_line(&err)) },
                    Err(e) => g.err = Some(e),
                }
                ctx.request_repaint();
            }
        });
        p
    }
    pub fn status(&self) -> Option<Status> { self.st.lock().unwrap().st.clone() }
    /// Relance la recherche de pamssh (bouton des réglages).
    pub fn rescan(&self) { self.kick.store(true, Ordering::SeqCst); }

    /// Lance `pamssh <args>` dans un fil ; relit l'état juste après (et encore 8 s plus tard, le temps du MFA).
    pub fn act(&self, args: Vec<String>, ok_text: String) {
        let Some(c) = self.cmd.lock().unwrap().clone() else { return };
        let (kick, msg) = (self.kick.clone(), self.msg.clone());
        let _ = std::thread::spawn(move || {
            let a: Vec<&str> = args.iter().map(String::as_str).collect();
            let r = run(&c, &a);
            *msg.lock().unwrap() = Some(match r {
                Ok((0, _, _)) => (true, ok_text),
                Ok((_, out, err)) => (false, format!("pamssh · {}", first_line(if err.trim().is_empty() { &out } else { &err }))),
                Err(e) => (false, e),
            });
            kick.store(true, Ordering::SeqCst);
            std::thread::sleep(Duration::from_secs(8));
            kick.store(true, Ordering::SeqCst);
        });
    }
}

fn left(ms: i64) -> String {
    let m = (ms / 60_000).max(0);
    if m >= 60 { format!("{} h {:02}", m / 60, m % 60) } else { format!("{m} min") }
}

impl App {
    /// Résultats des commandes + alerte 15 min avant la fin de la clé (une fois par clé).
    pub(crate) fn pam_tick(&mut self) {
        let msg = self.pam.msg.lock().unwrap().take();
        if let Some((ok, t)) = msg { self.island(Icon::Lock, t, if ok { pal().ok } else { pal().warn }); }
        let Some(s) = self.pam.status() else { return };
        let n = now_ms();
        if s.valid && let Some(e) = s.expires && e > n && e - n <= 15 * 60_000 && self.pam.warned != e {
            self.pam.warned = e;
            self.badge(Icon::Lock, format!("Clé CyberArk · expire à {} · survole pour la renouveler", hm(e)), pal().warn, 9.0);
        }
    }

    pub(crate) fn pam_key(&mut self) { self.pam.act(vec!["open".into(), "--key".into()], tr("CyberArk · tape ton mot de passe et le MFA dans le terminal")); }
    pub(crate) fn pam_open(&mut self, alias: &str) {
        if !pam::alias_ok(alias) { return; }
        self.pam.act(vec!["open".into(), alias.into()], format!("{} · {alias}", tr("Connexion")));
    }
    pub(crate) fn pam_disconnect(&mut self, alias: Option<&str>) {
        let mut a = vec!["disconnect".to_string()];
        if let Some(x) = alias { if !pam::alias_ok(x) { return; } a.push(x.into()); }
        let t = match alias { Some(x) => format!("{} · {x}", tr("Déconnecté")), None => tr("CyberArk · sessions fermées, clé retirée") };
        self.pam.act(a, t);
    }

    /// Carte de l'accueil (seulement si pamssh est installé et configuré).
    pub(crate) fn pam_card(&mut self, ui: &mut egui::Ui) {
        let Some(s) = self.pam.status() else { return };
        let n = now_ms();
        let (mut key, mut disc) = (false, false);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let (col, text, sub) = match (s.agent || s.own_agent, s.valid, s.expires) {
                    (false, _, _) => (pal().over, tr("ssh-agent arrêté"), String::new()),
                    (_, true, Some(e)) => (if e - n < 15 * 60_000 { pal().warn } else { pal().ok }, format!("{} · {}", tr("Clé valide"), left(e - n)), format!("{} {}", tr("jusqu'à"), hm(e))),
                    (_, true, None) => (pal().ok, tr("Clé valide"), String::new()),
                    (_, false, _) if s.loaded => (pal().warn, tr("Clé expirée"), String::new()),
                    _ => (FAINT, tr("Pas de clé"), String::new()),
                };
                let k = s.sessions.len();
                let sub = [sub, if k > 0 { format!("{k} {}", tr(if k > 1 { "sessions ouvertes" } else { "session ouverte" })) } else { String::new() }]
                    .into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
                let (d, _) = ui.allocate_exact_size(vec2(10.0, 30.0), egui::Sense::hover());
                ui.painter().circle_filled(d.center(), 4.0, col);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(rt(format!("CyberArk · {text}")).font(bold(13.5)));
                    let l = ui.label(rt(if sub.is_empty() { tr("clé SSH pour PSM") } else { sub }).font(reg(12.0)).color(SUB));
                    if k > 0 { l.on_hover_text(s.sessions.iter().map(|x| x.alias.as_str()).collect::<Vec<_>>().join(", ")); }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if (s.loaded || k > 0) && pill(ui, "Déconnecter", false, true).hover_tr("Ferme les sessions SSH CyberArk et retire la clé de ssh-agent").clicked() { disc = true; }
                    let label = if s.valid { "Renouveler" } else { "Obtenir une clé" };
                    if pill(ui, label, !s.valid, s.agent || s.own_agent).hover_tr("Ouvre un terminal : mot de passe puis MFA, rien ne passe par Perch").clicked() { key = true; }
                });
            });
            if let Some(e) = self.pam.st.lock().unwrap().err.clone() { ui.label(rt(short(&e, 80)).font(reg(11.5)).color(pal().warn)); }
        });
        if key { self.pam_key(); }
        if disc { self.pam_disconnect(None); }
    }

    /// Lanceur : serveurs pamssh correspondant à la recherche (un clic ouvre, ✕ déconnecte ce serveur).
    pub(crate) fn pam_hosts(&mut self, ui: &mut egui::Ui, hit: &dyn Fn(&str) -> bool) {
        let Some(s) = self.pam.status() else { return };
        let hosts: Vec<_> = s.hosts.iter().filter(|h| hit(&h.alias) || hit(&h.target)).take(40).cloned().collect();
        if hosts.is_empty() { return; }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(rt("Serveurs CyberArk").font(bold(12.0)).color(SUB));
            if !s.valid { ui.label(rt("· le MFA sera demandé à l'ouverture").font(reg(11.5)).color(FAINT)); }
        });
        let (mut open, mut close) = (None, None);
        for h in &hosts {
            let on = s.connected(&h.alias);
            let dot = if on { None } else { self.ssh_dot(&ui.ctx().clone(), &h.target) };
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), egui::Sense::click());
            let p = ui.painter();
            if resp.hovered() { p.rect_filled(r, 8.0, Color32::from_white_alpha(10)); }
            let dc = if on { pal().ok } else { dot.as_ref().map(|d| d.0).unwrap_or(Color32::from_white_alpha(40)) };
            p.circle_filled(egui::pos2(r.left() + 10.0, r.center().y), 4.0, dc);
            if !on && dot.is_some() { p.circle_filled(egui::pos2(r.left() + 10.0, r.center().y), 7.0, dc.gamma_multiply(0.18)); }
            let resp = match &dot { Some((_, tip)) => resp.on_hover_text(tip), None => resp };
            let g = p.layout_no_wrap(h.alias.clone(), bold(13.0), INK);
            let gw = g.size().x;
            p.galley(egui::pos2(r.left() + 22.0, r.center().y - g.size().y / 2.0), g, INK);
            let sub = if h.account.is_empty() { h.target.clone() } else { format!("{} · {}", h.account, h.target) };
            p.text(egui::pos2(r.left() + 34.0 + gw, r.center().y), egui::Align2::LEFT_CENTER, short(&sub, 50), egui::FontId::monospace(11.5), FAINT);
            let right = if on { tr("connecté") } else if resp.hovered() { tr("Ouvrir") } else { String::new() };
            let x = r.right() - if on { 34.0 } else { 10.0 };
            p.text(egui::pos2(x, r.center().y), egui::Align2::RIGHT_CENTER, right, reg(12.0), if on { pal().ok } else { SUB });
            if on {
                let b = Rect::from_center_size(egui::pos2(r.right() - 14.0, r.center().y), vec2(22.0, 22.0));
                let br = ui.interact(b, ui.scope_id().with(("pam-x", &h.alias)), egui::Sense::click()).hover_tr("Fermer cette session");
                if br.hovered() { ui.painter().rect_filled(b, 6.0, Color32::from_white_alpha(18)); }
                icons::paint(ui.painter(), b.shrink(6.0), Icon::Close, if br.hovered() { pal().over } else { SUB });
                if br.clicked() { close = Some(h.alias.clone()); continue; }
            }
            if resp.clicked() { open = Some(h.alias.clone()); }
        }
        if let Some(a) = open { self.pam_open(&a); }
        if let Some(a) = close { self.pam_disconnect(Some(&a)); }
    }

    /// Lanceur : bureaux à distance (RDP) de pamssh 0.8+ ; un clic ouvre le terminal de pamssh (MFA à chaque fois).
    pub(crate) fn pam_rdp(&mut self, ui: &mut egui::Ui, hit: &dyn Fn(&str) -> bool) {
        let Some(s) = self.pam.status() else { return };
        let list: Vec<_> = s.rdp.iter().filter(|h| hit(&h.alias) || hit(&h.target)).take(40).cloned().collect();
        if list.is_empty() { return; }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(rt("Bureaux à distance").font(bold(12.0)).color(SUB));
            match s.signin.filter(|e| *e > now_ms()) {
                Some(e) if e < i64::MAX => { ui.label(rt(format!("· {} {}", tr("prêt sans MFA jusqu'à"), hm(e))).font(reg(11.5)).color(pal().ok)); }
                Some(_) => { ui.label(rt("· prêt sans MFA").font(reg(11.5)).color(pal().ok)); }
                None => { ui.label(rt("· MFA à l'ouverture").font(reg(11.5)).color(FAINT)); }
            }
        });
        let mut open = None;
        for h in &list {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), egui::Sense::click());
            let p = ui.painter();
            if resp.hovered() { p.rect_filled(r, 8.0, Color32::from_white_alpha(10)); }
            icons::paint(p, Rect::from_center_size(egui::pos2(r.left() + 10.0, r.center().y), vec2(13.0, 13.0)), Icon::Mirror, SUB);
            let g = p.layout_no_wrap(h.alias.clone(), bold(13.0), INK);
            let gw = g.size().x;
            p.galley(egui::pos2(r.left() + 24.0, r.center().y - g.size().y / 2.0), g, INK);
            let kind = tr(if h.workstation { "poste Windows" } else { "serveur Windows" });
            let sub = [kind, h.account.clone(), h.target.clone()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
            p.text(egui::pos2(r.left() + 36.0 + gw, r.center().y), egui::Align2::LEFT_CENTER, short(&sub, 50), egui::FontId::monospace(11.5), FAINT);
            if resp.hovered() { p.text(egui::pos2(r.right() - 10.0, r.center().y), egui::Align2::RIGHT_CENTER, tr("Ouvrir en RDP"), reg(12.0), SUB); }
            if resp.clicked() { open = Some(h.alias.clone()); }
        }
        if let Some(a) = open && pam::alias_ok(&a) {
            self.pam.act(vec!["open".into(), "--rdp".into(), a.clone()], format!("{} · {a} · {}", tr("Bureau à distance"), tr("MFA dans le terminal")));
        }
    }

    pub(crate) fn pam_hosts_h(&self) -> f32 {
        self.pam.status().map(|s| {
            let k = s.hosts.len().min(40); let r = s.rdp.len().min(40);
            (if k == 0 { 0.0 } else { 26.0 + 28.0 * k as f32 }) + (if r == 0 { 0.0 } else { 26.0 + 28.0 * r as f32 })
        }).unwrap_or(0.0)
    }
}

impl App {
    /// Réglages : où Perch a trouvé pamssh (ou pourquoi il ne le voit pas) + « Chercher ».
    pub(crate) fn pam_settings(&mut self, ui: &mut egui::Ui) {
        let (exe, err, searched, ok) = { let g = self.pam.st.lock().unwrap(); (g.exe.clone(), g.err.clone(), g.searched, g.st.is_some()) };
        ui.horizontal(|ui| {
            ui.label(rt("CyberArk").font(reg(13.0)).color(SUB));
            let (d, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
            ui.painter().circle_filled(d.center(), 4.0, if ok { pal().ok } else if searched { pal().warn } else { FAINT });
            let t = match (&exe, searched) {
                (Some(p), _) => format!("{} · {}", tr("pamssh trouvé"), short(p, 60)),
                (None, true) => tr("pamssh introuvable : mets pamssh.exe dans %LOCALAPPDATA%\\Programs\\pamssh"),
                (None, false) => tr("recherche de pamssh…"),
            };
            ui.label(rt(t).font(reg(13.0)));
            if pill(ui, "Chercher", false, true).hover_tr("Cherche pamssh.exe dans le PATH, %LOCALAPPDATA%\\Programs\\pamssh, ton profil et Téléchargements").clicked() { self.pam.rescan(); }
        });
        if let Some(e) = err.filter(|_| !ok) { ui.label(rt(short(&e, 110)).font(reg(11.5)).color(pal().warn)); }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn grosse_sortie() {
        // 300 Ko sur la sortie : ne doit pas bloquer pamssh (tube plein)
        let c = Cmd { exe: "/bin/sh".into(), pre: vec!["-c", "head -c 300000 /dev/zero | tr '\\\\0' x; echo; echo fin >&2"] };
        let (code, out, err) = run(&c, &[]).unwrap();
        assert_eq!(code, 0);
        assert_eq!(out.trim().len(), 300_000);
        assert_eq!(err.trim(), "fin");
    }
}
