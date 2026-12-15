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
    warned: Vec<(String, i64)>,
    pub url_edit: String,
    pub token_edit: String,
}

const PREFIX: &str = "dpapi:";

fn decrypt(saved: &str) -> Option<String> {
    let raw = coder::unb64(saved.strip_prefix(PREFIX)?)?;
    String::from_utf8(ui::net::unprotect(&raw)?).ok()
}

impl Coder {
    pub fn start(cfg: &Config, ctx: &egui::Context) -> Coder {
        let creds = Arc::new(Mutex::new(None));
        if coder::url_ok(&cfg.coder_url) && let Some(t) = decrypt(&cfg.coder_token) { *creds.lock().unwrap() = Some((cfg.coder_url.trim().to_string(), t)); }
        let c = Coder { st: Default::default(), creds, kick: Arc::new(AtomicBool::new(true)), warned: Vec::new(), url_edit: cfg.coder_url.clone(), token_edit: String::new() };
        let (st, creds, kick, ctx) = (c.st.clone(), c.creds.clone(), c.kick.clone(), ctx.clone());
        let _ = std::thread::Builder::new().name("perch-coder".into()).spawn(move || {
            let mut last = Instant::now() - Duration::from_secs(3600);
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let due = kick.swap(false, Ordering::SeqCst) || last.elapsed() >= Duration::from_secs(120);
                let Some((url, token)) = creds.lock().unwrap().clone() else { continue };
                if !due { continue; }
                last = Instant::now();
                let r = ui::net::request("GET", &coder::list_url(&url), &[("Coder-Session-Token", &token), ("Accept", "application/json")], None);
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
    pub fn configured(&self) -> bool { self.creds.lock().unwrap().is_some() }

    /// +1 h (dans un fil) ; la liste est relue juste après.
    pub fn extend(&self, w: &Ws, to: i64, done: impl FnOnce(Result<(), String>) + Send + 'static) {
        let Some((url, token)) = self.creds.lock().unwrap().clone() else { return };
        let (id, kick) = (w.id.clone(), self.kick.clone());
        let _ = std::thread::spawn(move || {
            let r = ui::net::request("PUT", &coder::extend_url(&url, &id), &[("Coder-Session-Token", &token)], Some(&coder::extend_body(to)));
            kick.store(true, Ordering::SeqCst);
            done(match r { Ok((c, _)) if (200..300).contains(&c) => Ok(()), Ok((c, b)) => Err(format!("erreur {c} {}", short(&b, 60))), Err(e) => Err(e) });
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
                ui.label(RichText::new("Coder").font(bold(12.0)).color(SUB));
                if let Some(e) = &err { ui.label(RichText::new(short(e, 50)).font(reg(11.5)).color(pal().warn)); }
            });
            if ws.is_empty() && err.is_none() { ui.label(RichText::new("Aucun espace").font(reg(12.5)).color(FAINT)); }
            let mut list = ws.clone();
            list.sort_by_key(|w| !w.running());
            for w in list.iter().take(3) {
                ui.horizontal(|ui| {
                    let col = match w.status.as_str() { "running" => pal().ok, "starting" | "stopping" | "pending" => pal().warn, "failed" => pal().over, _ => FAINT };
                    let (d, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter().circle_filled(d.center(), 4.0, col);
                    ui.label(RichText::new(short(&w.name, 22)).font(reg(13.0)));
                    let when = match (w.running(), w.deadline) {
                        (true, Some(t)) => format!("jusqu'à {}", hm(t)),
                        (true, None) => "sans arrêt prévu".into(),
                        _ => status_fr(&w.status).to_string(),
                    };
                    let late = w.running() && w.deadline.is_some_and(|t| t - n < 15 * 60_000);
                    ui.label(RichText::new(when).font(reg(12.0)).color(if late { pal().warn } else { SUB }));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if w.running() && let Some(to) = w.extend_to(n) && pill(ui, "+1 h", false, true).on_hover_text(format!("Repousser l'arrêt à {}", hm(to))).clicked() {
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
        ui.horizontal(|ui| {
            ui.label(RichText::new("Coder").font(reg(13.0)).color(SUB));
            ui.add(egui::TextEdit::singleline(&mut self.coder.url_edit).hint_text(RichText::new("https://coder.exemple.com").color(FAINT)).font(reg(13.0)).desired_width(210.0));
            let has = !self.cfg.coder_token.is_empty();
            ui.add(egui::TextEdit::singleline(&mut self.coder.token_edit).password(true)
                .hint_text(RichText::new(if has { "jeton enregistré (chiffré)" } else { "jeton (coder tokens create)" }).color(FAINT)).font(reg(13.0)).desired_width(170.0));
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
