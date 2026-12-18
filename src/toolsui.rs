//! Outils du lanceur (hors Jira) : calculatrice IP, ping et port, UUID, mot de passe, décodage de ce qui est copié,
//! infos réseau, pipette. On tape dans la recherche du lanceur (« 10.0.0.0/24 », « ping hôte », « port hôte:443 »,
//! « uuid », « mdp », « decode », « réseau », « pipette ») ou on clique une pastille. Plus le son de concentration
//! du Pomodoro et les pastilles « joignable » des serveurs CyberArk.
use super::*;
use perch::worklog::{ipcalc, pomodoro, tools};
use std::collections::HashMap;
use std::sync::Mutex;
use ui::wintools;

#[derive(Clone)]
enum Res { Running, Done(Result<String, String>, Instant) }

pub(crate) struct Tools {
    jobs: Arc<Mutex<HashMap<String, Res>>>,
    /// Hauteur de la carte d'outils à la dernière image (pour la taille du lanceur).
    pub card_h: f32,
    pub chips_h: f32,
    uuid: String,
    pwd: String,
    pwd_len: usize,
    pwd_sym: bool,
    /// Pipette en cours : début, souris relâchée depuis, couleur sous le curseur.
    picker: Option<(Instant, bool)>,
    colors: Vec<[u8; 3]>,
    /// Son de concentration qui joue.
    sound: Option<wintools::Sound>,
    sound_off_until_stop: bool,
    url_opened_for: Option<i64>,
}

impl Default for Tools {
    fn default() -> Self {
        Tools { jobs: Arc::default(), card_h: 0.0, chips_h: 0.0, uuid: tools::uuid_v4(), pwd: tools::password(20, true), pwd_len: 20, pwd_sym: true,
                picker: None, colors: Vec::new(), sound: None, sound_off_until_stop: false, url_opened_for: None }
    }
}

impl Tools {
    /// Lance `f` dans un fil si le résultat manque ou a plus de `ttl` ; renvoie l'état connu.
    fn job(&self, key: &str, ttl: Duration, ctx: &egui::Context, f: impl FnOnce() -> Result<String, String> + Send + 'static) -> Res {
        let mut j = self.jobs.lock().unwrap();
        let cur = j.get(key).cloned();
        let stale = match &cur { None => true, Some(Res::Running) => false, Some(Res::Done(_, at)) => at.elapsed() > ttl };
        if stale {
            j.insert(key.to_string(), Res::Running);
            let (jobs, key, ctx) = (self.jobs.clone(), key.to_string(), ctx.clone());
            std::thread::spawn(move || {
                let r = f();
                jobs.lock().unwrap().insert(key, Res::Done(r, Instant::now()));
                ctx.request_repaint();
            });
        }
        cur.unwrap_or(Res::Running)
    }
    fn peek(&self, key: &str) -> Option<Res> { self.jobs.lock().unwrap().get(key).cloned() }
    fn forget(&self, key: &str) { self.jobs.lock().unwrap().remove(key); }
}

/// Ce que la recherche du lanceur demande.
enum Q { Rec(Option<perch::worklog::rec::Format>), Ip(ipcalc::Calc), Hint(Icon, &'static str, &'static str), Ping(String), Port(String, u16), Uuid, Pwd, Decode(Option<String>, bool), Net, Picker, Zones }

fn parse_q(q: &str, clip: impl FnOnce() -> Option<String>) -> Option<Q> {
    let t = q.trim();
    if t.is_empty() { return None; }
    let lower = t.to_lowercase();
    let (first, rest) = match lower.split_once(char::is_whitespace) { Some((a, b)) => (a.to_string(), b.trim().to_string()), None => (lower.clone(), String::new()) };
    let rest_raw = t.split_once(char::is_whitespace).map(|x| x.1.trim().to_string()).unwrap_or_default();
    if let Some(f) = crate::recui::query(&first) { return Some(Q::Rec(f)); }
    Some(match first.as_str() {
        "ip" | "cidr" | "subnet" | "sous-réseau" => match ipcalc::parse(&rest) {
            Some(c) => Q::Ip(c),
            None => Q::Hint(Icon::Globe, "Calculatrice IP", "Tape une adresse : 192.168.1.0/24, 10.0.0.5 255.255.255.0 ou 2001:db8::/48"),
        },
        "ping" => if rest.is_empty() { Q::Hint(Icon::Bolt, "Ping", "ping suivi d'un nom d'hôte ou d'une adresse") } else { Q::Ping(rest) },
        "port" | "tcp" | "nc" | "telnet" => match tools::host_port(&rest) {
            Some((h, p)) => Q::Port(h, p),
            None => Q::Hint(Icon::Bolt, "Port ouvert ?", "port hôte:443 ou port hôte 22"),
        },
        "uuid" | "guid" => Q::Uuid,
        "mdp" | "pwd" | "password" | "pass" | "passwd" | "mot" => Q::Pwd,
        "decode" | "décoder" | "decoder" | "jwt" | "b64" | "base64" | "json" | "epoch" | "timestamp" =>
            if rest_raw.is_empty() { Q::Decode(clip(), true) } else { Q::Decode(Some(rest_raw), false) },
        "net" | "réseau" | "reseau" | "wifi" | "wi-fi" | "vpn" | "myip" => Q::Net,
        "pipette" | "color" | "colour" | "couleur" | "picker" => Q::Picker,
        "heure" | "heures" | "tz" | "fuseau" | "fuseaux" | "zones" | "time" | "world" => Q::Zones,
        _ => {
            if let Some(c) = ipcalc::parse(t) { Q::Ip(c) }
            else if tools::decode(t, now_ms()).is_some() { Q::Decode(Some(t.to_string()), false) }
            else { return None }
        }
    })
}

const CHIPS: [(Icon, &str, &str); 10] = [
    (Icon::Rec, "Enregistrer l'écran", "rec"),
    (Icon::Globe, "IP", "ip "), (Icon::Bolt, "Ping", "ping "), (Icon::Lock, "Port", "port "), (Icon::Key, "Mot de passe", "mdp"),
    (Icon::Plus, "UUID", "uuid"), (Icon::Clip, "Décoder", "decode"), (Icon::Wifi, "Réseau", "réseau"), (Icon::Drop, "Pipette", "pipette"),
    (Icon::Clock, "Fuseaux", "fuseaux"),
];

fn hex(c: [u8; 3]) -> String { format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]) }

/// Badge rond façon île dynamique : icône blanche sur pastille teintée.
fn badge(ui: &mut egui::Ui, icon: Icon, col: Color32, size: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
    ui.painter().circle_filled(r.center(), size / 2.0, col.gamma_multiply(0.22));
    icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(size * 0.5, size * 0.5)), icon, col);
}

fn ping_cmd(host: &str) -> Result<String, String> {
    if host.starts_with('-') || host.contains(char::is_whitespace) { return Err("hôte invalide".into()); }
    #[cfg(windows)] let out = wintools::run_hidden("ping", &["-n", "1", "-w", "1500", host], Duration::from_secs(6))?;
    #[cfg(not(windows))] let out = wintools::run_hidden("ping", &["-c", "1", "-W", "2", host], Duration::from_secs(6))?;
    match tools::ping_ms(&out) {
        Some(ms) => Ok(if ms < 1.0 { "< 1 ms".into() } else { format!("{ms:.0} ms") }),
        None => Err(if out.to_lowercase().contains("could not find") || out.contains("introuvable") || out.contains("Name or service") { "nom inconnu".into() } else { "pas de réponse".into() }),
    }
}

fn port_check(host: &str, port: u16) -> Result<String, String> {
    use std::net::ToSocketAddrs;
    let addrs: Vec<_> = (host, port).to_socket_addrs().map_err(|_| "nom inconnu".to_string())?.collect();
    let t0 = Instant::now();
    for a in addrs.iter().take(3) {
        if std::net::TcpStream::connect_timeout(a, Duration::from_millis(2500)).is_ok() {
            return Ok(format!("ouvert · {} ms · {}", t0.elapsed().as_millis(), a.ip()));
        }
    }
    Err("fermé ou filtré".into())
}

fn local_ip() -> Option<String> {
    // aucune donnée n'est envoyée : « connect » en UDP choisit seulement l'interface de sortie
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:53").ok()?;
    Some(s.local_addr().ok()?.ip().to_string())
}

impl App {
    fn copy_text(&mut self, v: &str) {
        if self.clips.copy(Paste::Text(v.to_string()), false) { self.island(Icon::Check, format!("{} · {}", tr("Copié"), short(v.lines().next().unwrap_or(v), 40)), pal().ok); }
    }

    /// Ligne « libellé · valeur » ; un clic copie la valeur.
    fn tool_row(&mut self, ui: &mut egui::Ui, label: &str, value: &str) { self.tool_row_col(ui, label, value, INK) }
    fn tool_row_col(&mut self, ui: &mut egui::Ui, label: &str, value: &str, vcol: Color32) {
        if value.contains('\n') {
            ui.horizontal(|ui| {
                ui.label(rt(label).font(reg(12.0)).color(SUB));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icons::button(ui, Icon::Clip, 12.0, "Copier").clicked() { self.copy_text(value); }
                });
            });
            egui::Frame::new().fill(Color32::from_rgb(12, 12, 15)).corner_radius(10).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt(("outil-bloc", label)).max_height(120.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.add(egui::Label::new(rt(value).font(egui::FontId::monospace(11.5)).color(INK)).wrap());
                });
            });
            return;
        }
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), egui::Sense::click());
        let t = ui.ctx().animate_bool(resp.id, resp.hovered());
        let p = ui.painter();
        if t > 0.0 { p.rect_filled(r, 8.0, Color32::from_white_alpha((12.0 * t) as u8)); }
        p.text(pos2(r.left() + 8.0, r.center().y), egui::Align2::LEFT_CENTER, tr(label), reg(12.5), SUB);
        p.text(pos2(r.left() + 172.0, r.center().y), egui::Align2::LEFT_CENTER, short(value, 56), egui::FontId::monospace(13.0), vcol);
        if t > 0.05 { icons::paint(p, Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(12.0, 12.0)), Icon::Clip, SUB.gamma_multiply(t)); }
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { self.copy_text(value); }
    }

    /// En-tête de carte : badge, titre, sous-titre ; `right` dessine à droite.
    fn tool_head(&mut self, ui: &mut egui::Ui, icon: Icon, col: Color32, title: &str, sub: &str, right: impl FnOnce(&mut Self, &mut egui::Ui)) {
        ui.horizontal(|ui| {
            badge(ui, icon, col, 34.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(rt(title).font(bold(15.0)).color(INK));
                if !sub.is_empty() { ui.label(rt(sub).font(reg(12.0)).color(SUB)); }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| right(self, ui));
        });
        ui.add_space(4.0);
    }

    /// Pastilles d'outils (recherche vide) ; un clic remplit la recherche.
    pub(crate) fn tool_chips(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (icon, label, q) in CHIPS {
                let g = ui.painter().layout_no_wrap(tr(label), bold(12.5), INK);
                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 40.0, 30.0), egui::Sense::click());
                let t = ui.ctx().animate_bool(resp.id, resp.hovered());
                let p = ui.painter();
                p.rect_filled(r, 15.0, Color32::from_rgb((26.0 + 12.0 * t) as u8, (26.0 + 12.0 * t) as u8, (30.0 + 12.0 * t) as u8));
                p.circle_filled(pos2(r.left() + 15.0, r.center().y), 10.0, pal().accent.gamma_multiply(0.22));
                icons::paint(p, Rect::from_center_size(pos2(r.left() + 15.0, r.center().y), vec2(11.0, 11.0)), icon, pal().accent);
                p.galley(pos2(r.left() + 30.0, r.center().y - g.size().y / 2.0), g, INK);
                if resp.clicked() { self.x.launch_q = q.to_string(); self.want_focus = true; }
            }
        });
    }

    /// Carte d'outil pour la recherche du lanceur. Renvoie true si l'outil a pris la touche Entrée.
    pub(crate) fn tools_card(&mut self, ui: &mut egui::Ui, enter: bool) -> bool {
        let top = ui.cursor().top();
        let clip = || self.clips.store.lock().unwrap().view("", ClipFilter::Text).first().and_then(|c| c.text().map(str::to_string));
        let Some(q) = parse_q(&self.x.launch_q.clone(), clip) else {
            self.x.tools.card_h = 0.0;
            if !matches!(self.x.tools.picker, None) { self.x.tools.picker = None; }
            return false;
        };
        if !matches!(q, Q::Picker) { self.x.tools.picker = None; }
        let mut took = false;
        let ctx = ui.ctx().clone();
        egui::Frame::new().fill(Color32::from_rgb(19, 19, 23)).stroke(Stroke::new(1.0, Color32::from_rgb(36, 36, 42))).corner_radius(18)
            .inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical().id_salt("outil-carte").max_height(270.0).auto_shrink([false, true]).show(ui, |ui| {
            match q {
                Q::Hint(icon, title, text) => self.tool_head(ui, icon, pal().accent, title, text, |_, _| {}),
                Q::Ip(c) => {
                    self.tool_head(ui, Icon::Globe, pal().accent, &c.title, "clic sur une ligne = copier · Entrée copie le réseau", |_, _| {});
                    for (l, v) in &c.rows { self.tool_row(ui, l, v); }
                    if enter { if let Some((_, v)) = c.rows.first() { self.copy_text(v); } took = true; }
                }
                Q::Ping(host) => {
                    let key = format!("ping:{host}");
                    if enter { self.x.tools.forget(&key); took = true; }
                    let h = host.clone();
                    let r = self.x.tools.job(&key, Duration::from_secs(3600), &ctx, move || ping_cmd(&h));
                    self.net_result(ui, &format!("ping {host}"), r, &key);
                }
                Q::Port(host, port) => {
                    let key = format!("port:{host}:{port}");
                    if enter { self.x.tools.forget(&key); took = true; }
                    let h = host.clone();
                    let r = self.x.tools.job(&key, Duration::from_secs(3600), &ctx, move || port_check(&h, port));
                    self.net_result(ui, &format!("{host} · port {port}"), r, &key);
                }
                Q::Uuid => {
                    self.tool_head(ui, Icon::Plus, pal().accent, "UUID v4", "aléatoire, généré sur ce PC · Entrée copie", |s, ui| {
                        if design::tint_pill(ui, "Nouveau", Some(Icon::Reset), SUB, true).clicked() { s.x.tools.uuid = tools::uuid_v4(); }
                    });
                    let u = self.x.tools.uuid.clone();
                    self.tool_row(ui, "Minuscules", &u);
                    self.tool_row(ui, "Majuscules", &u.to_uppercase());
                    self.tool_row(ui, "Sans tirets", &u.replace('-', ""));
                    if enter { self.copy_text(&u); self.x.tools.uuid = tools::uuid_v4(); took = true; }
                }
                Q::Pwd => {
                    self.tool_head(ui, Icon::Key, pal().ok, "Mot de passe", "aléa du système · copié hors historique du presse-papiers", |s, ui| {
                        if design::tint_pill(ui, "Nouveau", Some(Icon::Reset), SUB, true).clicked() { s.x.tools.pwd = tools::password(s.x.tools.pwd_len, s.x.tools.pwd_sym); }
                    });
                    let pw = self.x.tools.pwd.clone();
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), egui::Sense::click());
                    let t = ui.ctx().animate_bool(resp.id, resp.hovered());
                    ui.painter().rect_filled(r, 12.0, Color32::from_rgb((12.0 + 14.0 * t) as u8, (12.0 + 14.0 * t) as u8, (15.0 + 14.0 * t) as u8));
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, &pw, egui::FontId::monospace(19.0), INK);
                    let copy = resp.on_hover_cursor(egui::CursorIcon::PointingHand).hover_tr("Copier").clicked() || enter;
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for n in [12usize, 16, 20, 32] {
                            let on = self.x.tools.pwd_len == n;
                            let b = egui::Button::new(rt(format!("{n}")).font(reg(12.5)).color(if on { pal().ok } else { SUB })).fill(if on { pal().ok.gamma_multiply(0.18) } else { FIELD }).corner_radius(12);
                            if ui.add(b).clicked() { self.x.tools.pwd_len = n; self.x.tools.pwd = tools::password(n, self.x.tools.pwd_sym); }
                        }
                        let on = self.x.tools.pwd_sym;
                        let b = egui::Button::new(rt("Symboles").font(reg(12.5)).color(if on { pal().ok } else { SUB })).fill(if on { pal().ok.gamma_multiply(0.18) } else { FIELD }).corner_radius(12);
                        if ui.add(b).clicked() { self.x.tools.pwd_sym = !on; self.x.tools.pwd = tools::password(self.x.tools.pwd_len, !on); }
                        ui.label(rt(format!("{} {}", pw.len(), tr("caractères"))).font(reg(12.0)).color(FAINT));
                    });
                    if copy {
                        if ui::sys::clip_write_secret(&pw) { self.island(Icon::Key, tr("Mot de passe copié · hors historique"), pal().ok); }
                        else { self.toast("Copie impossible", pal().warn, 2.0); }
                        self.x.tools.pwd = tools::password(self.x.tools.pwd_len, self.x.tools.pwd_sym);
                        took = true;
                    }
                }
                Q::Decode(text, from_clip) => {
                    let d = text.as_deref().and_then(|t| tools::decode(t, now_ms()));
                    match d {
                        Some(d) => {
                            let sub = if from_clip { "le dernier texte copié" } else { "le texte tapé" };
                            self.tool_head(ui, Icon::Clip, pal().accent, &format!("{} {}", tr("Décodé ·"), d.kind), sub, |_, _| {});
                            for (l, v) in &d.rows { self.tool_row(ui, l, v); }
                            if enter && let Some((_, v)) = d.rows.iter().find(|r| r.1.contains('\n')).or(d.rows.first()) { self.copy_text(v); took = true; }
                        }
                        None => self.tool_head(ui, Icon::Clip, SUB, "Rien à décoder",
                            "Copie un JWT, du JSON, du Base64 ou un horodatage Unix, puis reviens ici (ou colle-le après « decode »)", |_, _| {}),
                    }
                }
                Q::Net => { self.net_card(ui, &ctx); }
                Q::Picker => { self.picker_card(ui); }
                Q::Rec(f) => { took = self.rec_card(ui, f, enter); }
                Q::Zones => { took = self.zones_card(ui, enter); }
            }
            });
        });
        self.x.tools.card_h = ui.cursor().top() - top + 6.0;
        took
    }

    fn net_result(&mut self, ui: &mut egui::Ui, title: &str, r: Res, key: &str) {
        let (sub, col, icon) = match &r {
            Res::Running => (tr("en cours…"), SUB, Icon::Bolt),
            Res::Done(Ok(s), _) => (s.clone(), pal().ok, Icon::Check),
            Res::Done(Err(e), _) => (e.clone(), pal().over, Icon::Close),
        };
        let mut again = false;
        self.tool_head(ui, icon, col, title, &sub, |_, ui| {
            if design::tint_pill(ui, "Relancer", Some(Icon::Reset), SUB, true).hover_tr("ou Entrée").clicked() { again = true; }
        });
        if matches!(r, Res::Running) { ui.ctx().request_repaint_after(Duration::from_millis(200)); }
        if again { self.x.tools.forget(key); }
    }

    fn net_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let wifi = match self.x.tools.job("wifi", Duration::from_secs(10), ctx, || {
            let out = wintools::run_hidden("netsh", &["wlan", "show", "interfaces"], Duration::from_secs(4))?;
            tools::wifi(&out).map(|(s, q)| format!("{q}|{s}")).ok_or_else(|| "pas de Wi-Fi (câble ?)".to_string())
        }) { Res::Done(Ok(s), _) => s.split_once('|').map(|(q, s)| (q.parse::<u8>().unwrap_or(0), s.to_string())), _ => None };
        let (vpn, vcol) = self.vpn_text();
        self.tool_head(ui, Icon::Wifi, pal().accent, "Réseau", "rafraîchi toutes les 10 s", |_, ui| {
            if let Some((q, _)) = &wifi {
                // quatre barres façon iPhone
                let (r, _) = ui.allocate_exact_size(vec2(30.0, 18.0), egui::Sense::hover());
                for i in 0..4 {
                    let h = 5.0 + 4.0 * i as f32;
                    let x = r.left() + 2.0 + i as f32 * 7.0;
                    let lit = *q as f32 >= 25.0 * i as f32 + 1.0;
                    ui.painter().rect_filled(Rect::from_min_max(pos2(x, r.bottom() - h), pos2(x + 4.5, r.bottom())), 1.5, if lit { INK } else { Color32::from_white_alpha(40) });
                }
            }
        });
        let host = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_default();
        if !host.is_empty() { self.tool_row(ui, "Nom du PC", &host); }
        if let Some(ip) = local_ip() { self.tool_row(ui, "IP locale", &ip); }
        if let Some((q, s)) = &wifi { self.tool_row(ui, "Wi-Fi", &format!("{s} · {q} %")); } else { self.tool_row(ui, "Wi-Fi", "—"); }
        if !vpn.is_empty() { self.tool_row_col(ui, "VPN", &vpn, vcol); }
        match self.x.tools.peek("pubip") {
            Some(Res::Done(Ok(ip), _)) => self.tool_row(ui, "IP publique", &ip),
            Some(Res::Running) => { ui.label(rt("IP publique · demande en cours…").font(reg(12.5)).color(SUB)); }
            other => {
                ui.horizontal(|ui| {
                    if let Some(Res::Done(Err(e), _)) = other { ui.label(rt(format!("IP publique : {e}")).font(reg(12.0)).color(pal().over)); }
                    if ui.add(egui::Label::new(rt("Afficher l'IP publique ›").font(bold(12.5)).color(pal().accent)).sense(egui::Sense::click()))
                        .hover_tr("Demande à api.ipify.org (un seul appel, sur clic)").clicked() {
                        self.x.tools.forget("pubip");
                        let _ = self.x.tools.job("pubip", Duration::from_secs(600), ctx, || ui::net::get("https://api.ipify.org").map(|s| s.trim().to_string()));
                    }
                });
            }
        }
    }

    /// Pipette : la couleur sous le curseur, en direct ; un clic n'importe où la copie, Échap annule.
    fn picker_card(&mut self, ui: &mut egui::Ui) {
        let (start, armed) = *self.x.tools.picker.get_or_insert((Instant::now(), false));
        let down = wintools::mouse_down();
        let armed = armed || !down;
        self.x.tools.picker = Some((start, armed));
        let px = wintools::pixel_under_cursor();
        let col = px.map(|p| p.2).unwrap_or([0, 0, 0]);
        let c32 = Color32::from_rgb(col[0], col[1], col[2]);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(64.0, 64.0), egui::Sense::hover());
            ui.painter().circle_filled(r.center(), 31.0, c32);
            ui.painter().circle_stroke(r.center(), 31.0, Stroke::new(2.0, Color32::from_white_alpha(70)));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(rt(hex(col)).font(egui::FontId::monospace(24.0)).color(INK));
                ui.label(rt(format!("rgb({}, {}, {})", col[0], col[1], col[2])).font(egui::FontId::monospace(12.5)).color(SUB));
                ui.label(rt("Clique n'importe où pour copier · Échap pour annuler").font(reg(12.0)).color(FAINT));
            });
        });
        if !self.x.tools.colors.is_empty() {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(rt("Récentes").font(reg(12.0)).color(SUB));
                for c in self.x.tools.colors.clone() {
                    let (r, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::click());
                    ui.painter().circle_filled(r.center(), 10.0, Color32::from_rgb(c[0], c[1], c[2]));
                    if resp.hovered() { ui.painter().circle_stroke(r.center(), 10.5, Stroke::new(1.5, INK)); }
                    if resp.hover_tr(&hex(c)).clicked() { self.copy_text(&hex(c)); }
                }
            });
        }
        if wintools::esc_down() || start.elapsed() > Duration::from_secs(60) {
            self.x.tools.picker = None; self.x.launch_q.clear(); self.view = View::Collapsed;
        } else if armed && down && start.elapsed() > Duration::from_millis(300) {
            let h = hex(col);
            let _ = self.clips.copy(Paste::Text(h.clone()), false);
            self.x.tools.colors.retain(|c| *c != col);
            self.x.tools.colors.insert(0, col);
            self.x.tools.colors.truncate(8);
            self.x.tools.picker = None; self.x.launch_q.clear(); self.view = View::Collapsed;
            self.island(Icon::Drop, format!("{h} {}", tr("copié")), c32);
        }
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }

    /// Pastille « joignable » d'un serveur CyberArk (port 22 en TCP, toutes les 2 min tant que le lanceur est ouvert).
    pub(crate) fn ssh_dot(&mut self, ctx: &egui::Context, target: &str) -> Option<(Color32, String)> {
        if !self.cfg.ssh_dots || target.trim().is_empty() { return None; }
        let t = target.rsplit('@').next().unwrap_or(target).to_string();
        let (h, p) = tools::host_port(&t).unwrap_or((t.clone(), 22));
        let r = self.x.tools.job(&format!("ssh:{h}:{p}"), Duration::from_secs(120), ctx, move || port_check(&h, p));
        Some(match r {
            Res::Running => (Color32::from_white_alpha(40), tr("vérification du port SSH…")),
            Res::Done(Ok(s), _) => (pal().accent, format!("{} {s}", tr("Port SSH"))),
            Res::Done(Err(e), _) => (pal().over, format!("{} {e}", tr("Port SSH"))),
        })
    }

    /// Son de concentration : joue pendant le travail d'un Pomodoro (pas en pause, pas pendant les pauses).
    pub(crate) fn focus_sound_tick(&mut self) {
        let work = self.m.pomo.as_ref().filter(|p| p.phase == pomodoro::Phase::Work && p.paused.is_none());
        let started = work.map(|p| p.until);
        if self.m.pomo.is_none() { self.x.tools.sound_off_until_stop = false; }
        let kind = self.cfg.focus_sound.trim().to_string();
        let want = work.is_some() && !kind.is_empty() && !self.x.tools.sound_off_until_stop;
        match (&self.x.tools.sound, want) {
            (None, true) => self.x.tools.sound = wintools::Sound::play(&kind, self.cfg.focus_volume),
            (Some(s), true) if s.kind != kind => self.x.tools.sound = wintools::Sound::play(&kind, self.cfg.focus_volume),
            (Some(_), false) => self.x.tools.sound = None,
            _ => {}
        }
        // lien (radio lo-fi…) : ouvert une fois au début de chaque phase de travail
        let url = self.cfg.focus_url.trim().to_string();
        if let Some(u) = started && !url.is_empty() && self.x.tools.url_opened_for != Some(u) && (url.starts_with("https://") || url.starts_with("http://")) {
            self.x.tools.url_opened_for = Some(u);
            ui::files::open(std::path::Path::new(&url));
        }
    }
    pub(crate) fn focus_sound_on(&self) -> bool { self.x.tools.sound.is_some() }
    pub(crate) fn focus_sound_toggle(&mut self) {
        if self.x.tools.sound.is_some() { self.x.tools.sound_off_until_stop = true; self.x.tools.sound = None; }
        else {
            self.x.tools.sound_off_until_stop = false;
            if self.cfg.focus_sound.is_empty() { self.cfg.focus_sound = "brown".into(); let _ = self.cfg.save(&data_dir().join("config.json")); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recherche() {
        assert!(matches!(parse_q("10.0.0.0/8", || None), Some(Q::Ip(_))));
        assert!(matches!(parse_q("ip", || None), Some(Q::Hint(..))));
        assert!(matches!(parse_q("ping example.com", || None), Some(Q::Ping(h)) if h == "example.com"));
        assert!(matches!(parse_q("port db:5432", || None), Some(Q::Port(_, 5432))));
        assert!(matches!(parse_q("uuid", || None), Some(Q::Uuid)));
        assert!(matches!(parse_q("decode", || Some("1700000000".into())), Some(Q::Decode(Some(_), true))));
        assert!(matches!(parse_q("Pipette", || None), Some(Q::Picker)));
        assert!(matches!(parse_q("gif", || None), Some(Q::Rec(Some(perch::worklog::rec::Format::Gif)))));
        assert!(matches!(parse_q("rec", || None), Some(Q::Rec(None))));
        assert!(matches!(parse_q("Vidéo", || None), Some(Q::Rec(Some(perch::worklog::rec::Format::Mp4)))));
        assert!(parse_q("git status", || None).is_none());
        assert!(parse_q("", || None).is_none());
    }
}
