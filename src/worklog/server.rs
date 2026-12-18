//! Serveur HTTP minimal sur 127.0.0.1 (std uniquement). Jamais d'en-tête CORS : une page web ne peut pas lire
//! les réponses, et l'en-tête X-WLP obligatoire force un pré-vol qu'on refuse, donc une page ne peut rien appeler.
use super::plan::{Day, Meeting, Plans, Ticket};
use super::queue::Queue;
use serde_json::json;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

pub struct Server { pub addr: SocketAddr }

/// Dernier appel accepté de l'extension (ms epoch, 0 = jamais) : montré dans l'encoche.
pub static LAST_OK: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

#[derive(Clone, Default)]
pub struct Opts { pub extension_id: String, pub name: String, pub progress: super::progress::Progress, pub pairing: Pairing }

/// Extensions reliées à Perch. Vide au départ : la première extension qui appelle est retenue, les suivantes
/// sont refusées jusqu'à ce qu'on les autorise dans l'encoche (une version dézippée dans un autre dossier
/// change d'id sous Chrome ; Firefox a un uuid par profil). `ids` vient de `extension_id` (ids séparés par des virgules).
#[derive(Clone, Default)]
pub struct Pairing(pub std::sync::Arc<std::sync::Mutex<PairState>>);

#[derive(Default, Debug)]
pub struct PairState {
    pub ids: Vec<String>,
    /// Dernière extension inconnue refusée : l'encoche propose de l'autoriser.
    pub pending: Option<String>,
    /// `ids` a changé (première extension retenue) : à enregistrer dans config.json.
    pub changed: bool,
}

impl Pairing {
    pub fn new(extension_id: &str) -> Pairing {
        let p = Pairing::default();
        p.0.lock().unwrap().ids = split_ids(extension_id);
        p
    }
    /// Ok si l'origine est admise ; retient la première extension si aucune n'est encore reliée.
    pub fn check(&self, origin: Option<&str>) -> bool {
        let Some(o) = origin else { return true }; // voir origin_ok
        let Some(id) = ext_id(o) else { return false };
        let mut g = self.0.lock().unwrap();
        if g.ids.is_empty() { g.ids.push(id); g.changed = true; return true; }
        if g.ids.contains(&id) { return true; }
        g.pending = Some(id);
        false
    }
    /// Autorise (ou refuse) l'extension en attente.
    pub fn answer(&self, allow: bool) {
        let mut g = self.0.lock().unwrap();
        if let Some(id) = g.pending.take() && allow && !g.ids.contains(&id) { g.ids.push(id); g.changed = true; }
    }
    /// Oublie toutes les extensions : la prochaine qui appelle est retenue.
    pub fn forget(&self) { let mut g = self.0.lock().unwrap(); g.ids.clear(); g.pending = None; g.changed = true; }
    /// Nouvelle valeur de `extension_id` si elle a changé depuis le dernier appel.
    pub fn take_changed(&self) -> Option<String> {
        let mut g = self.0.lock().unwrap();
        std::mem::take(&mut g.changed).then(|| g.ids.join(","))
    }
}

fn split_ids(s: &str) -> Vec<String> { s.split(',').map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect() }

fn ext_id(o: &str) -> Option<String> {
    o.strip_prefix("chrome-extension://").or_else(|| o.strip_prefix("moz-extension://")).or_else(|| o.strip_prefix("extension://"))
        .map(|id| id.trim_end_matches('/').to_string()).filter(|id| !id.is_empty())
}

/// Lie 127.0.0.1:port (0 = port libre, pour les tests) et sert dans un fil dédié.
pub fn start(port: u16, queue: Queue, plans: Plans, mut opts: Opts) -> std::io::Result<Server> {
    // ids déjà connus (config) : complétés dans l'objet d'appairage partagé avec l'encoche
    { let mut g = opts.pairing.0.lock().unwrap(); for id in split_ids(&opts.extension_id) { if !g.ids.contains(&id) { g.ids.push(id); } } }
    opts.extension_id.clear();
    let l = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    let addr = l.local_addr()?;
    std::thread::Builder::new().name("wlp-server".into()).spawn(move || {
        for s in l.incoming().flatten() {
            let (q, p, o) = (queue.clone(), plans.clone(), opts.clone());
            // un fil par connexion : un relevé en attente ne bloque pas les autres appels
            let _ = std::thread::spawn(move || { let _ = handle(s, &q, &p, &o); });
        }
    })?;
    Ok(Server { addr })
}

struct Req { method: String, path: String, headers: Vec<(String, String)>, body: Vec<u8> }
impl Req {
    fn header(&self, k: &str) -> Option<&str> { self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str()) }
}

fn read_req(s: &TcpStream) -> std::io::Result<Req> {
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut r = BufReader::new(s.try_clone()?);
    let mut line = String::new();
    r.read_line(&mut line)?;
    let mut it = line.split_whitespace();
    let (method, path) = (it.next().unwrap_or("").to_string(), it.next().unwrap_or("").to_string());
    let mut headers = Vec::new();
    loop {
        let mut h = String::new();
        if r.read_line(&mut h)? == 0 || h.trim().is_empty() { break; }
        if headers.len() > 64 { break; }
        if let Some((k, v)) = h.split_once(':') { headers.push((k.trim().to_string(), v.trim().to_string())); }
    }
    let len: usize = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
    // 256 Kio : la liste des tickets (jusqu'à 500) passe dans le même envoi que le plan
    let mut body = vec![0; len.min(256 * 1024)];
    r.read_exact(&mut body)?;
    Ok(Req { method, path, headers, body })
}

fn send(mut s: &TcpStream, code: u16, body: serde_json::Value) -> std::io::Result<()> {
    let b = body.to_string();
    let reason = match code { 200 => "OK", 400 => "Bad Request", 403 => "Forbidden", _ => "Not Found" };
    write!(s, "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{b}", b.len())?;
    s.flush()
}

/// Origine admise pour une liste d'ids fixe (ids séparés par des virgules ; vide = toute extension). Le serveur, lui,
/// passe par `Pairing::check`, qui retient la première extension.
/// Firefox envoie « moz-extension://<uuid> », un uuid tiré au hasard à l'installation (propre à chaque profil) :
/// « extension_id » peut aussi recevoir cet uuid (about:debugging → Ce Firefox → UUID interne).
/// Sans en-tête Origin (certaines versions de Chrome l'omettent pour une extension qui a la permission
/// d'hôte), on accepte : une page web envoie toujours Origin, et l'en-tête X-WLP lui impose un pré-vol refusé.
pub fn origin_ok(origin: Option<&str>, extension_id: &str) -> bool {
    match origin {
        None => true,
        Some(o) => match ext_id(o) {
            Some(id) => { let ids = split_ids(extension_id); ids.is_empty() || ids.contains(&id) }
            None => false,
        },
    }
}

/// Hôte local seulement (défense contre le « DNS rebinding »), avec ou sans port.
fn host_ok(h: Option<&str>) -> bool {
    let Some(h) = h else { return false };
    let name = h.rsplit_once(':').map(|(n, p)| if p.chars().all(|c| c.is_ascii_digit()) { n } else { h }).unwrap_or(h);
    matches!(name.to_ascii_lowercase().as_str(), "127.0.0.1" | "localhost" | "[::1]")
}

fn log_refus(why: &str, r: &Req) {
    let line = format!("{} refus {} {} {} host={:?} origin={:?} x-wlp={:?}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), why, r.method, r.path,
        r.header("host"), r.header("origin"), r.header("x-wlp"));
    eprint!("{line}");
    let path = super::config::data_dir().join("perch.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) { let _ = f.write_all(line.as_bytes()); }
}

fn handle(s: TcpStream, q: &Queue, p: &Plans, o: &Opts) -> std::io::Result<()> {
    let r = read_req(&s)?;
    // Défense contre le « DNS rebinding » : seul l'hôte local est accepté.
    let why = if !host_ok(r.header("host")) { Some("hôte") }
        else if r.header("x-wlp").map(str::trim) != Some("1") { Some("en-tête X-WLP") }
        else if !o.pairing.check(r.header("origin")) { Some("origine") }
        else { None };
    if let Some(why) = why {
        log_refus(why, &r);
        return send(&s, 403, json!({ "error": format!("refusé ({why})") }));
    }
    LAST_OK.store(chrono::Local::now().timestamp_millis(), std::sync::atomic::Ordering::Relaxed);
    match (r.method.as_str(), r.path.as_str()) {
        ("GET", "/wlp/v1/ping") => send(&s, 200, json!({ "app": "notch", "version": super::PROTOCOL_VERSION, "name": o.name,
            // facultatifs (v0.4.2+) : de quoi diagnostiquer depuis le bouton « Tester » de l'extension
            "app_version": env!("CARGO_PKG_VERSION"), "tickets": p.ticket_count(), "features": ["tickets", "wait", "progress"] })),
        ("GET", "/wlp/v1/entries") => send(&s, 200, json!({ "entries": q.pending() })),
        // relevé « en attente » (v0.4.5+) : répond dès qu'une réponse est en file, au plus tard après `wait` s (≤ 30).
        // Le planner voit ainsi une réponse moins d'une seconde après Entrée, sans interroger en boucle.
        ("GET", p) if p.starts_with("/wlp/v1/entries?") => {
            let wait = p.split_once('?').map(|(_, qs)| qs).unwrap_or("").split('&')
                .find_map(|kv| kv.strip_prefix("wait=")).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0).min(30);
            let until = std::time::Instant::now() + Duration::from_secs(wait);
            let mut list = q.pending();
            while list.is_empty() && std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(200));
                list = q.pending();
            }
            send(&s, 200, json!({ "entries": list }))
        }
        ("POST", "/wlp/v1/ack") => {
            let ids: Vec<String> = match serde_json::from_slice::<serde_json::Value>(&r.body).ok().and_then(|v| serde_json::from_value(v["ids"].clone()).ok()) {
                Some(v) => v,
                None => return send(&s, 400, json!({ "error": "ids attendus" })),
            };
            match q.ack(&ids) {
                Ok(n) => send(&s, 200, json!({ "removed": n })),
                Err(e) => send(&s, 400, json!({ "error": e.to_string() })),
            }
        }
        ("POST", "/wlp/v1/plan") => {
            let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
            let Some(days) = serde_json::from_value::<Vec<Day>>(v["days"].clone()).ok() else { return send(&s, 400, json!({ "error": "days attendus" })) };
            // « meetings » est facultatif : absent = on garde les réunions connues
            let meetings = if v.get("meetings").is_some() {
                match serde_json::from_value::<Vec<Meeting>>(v["meetings"].clone()) { Ok(m) => Some(m), Err(_) => return send(&s, 400, json!({ "error": "meetings illisibles" })) }
            } else { None };
            // « tickets » aussi (tickets Jira de l'utilisateur, pour l'autocomplétion) : absent = on garde la liste connue
            let tickets = if v.get("tickets").is_some() {
                match serde_json::from_value::<Vec<Ticket>>(v["tickets"].clone()) { Ok(t) => Some(t), Err(_) => return send(&s, 400, json!({ "error": "tickets illisibles" })) }
            } else { None };
            let r1 = p.put(days);
            let r2 = meetings.map(|m| p.put_meetings(m)).transpose();
            let r3 = tickets.map(|t| p.put_tickets(t)).transpose();
            match (r1, r2, r3) {
                (Ok(n), Ok(m), Ok(t)) => {
                    let mut out = json!({ "days": n, "meetings": m });
                    if let Some(t) = t { out["tickets"] = json!(t); }   // réponse inchangée pour une ancienne extension
                    send(&s, 200, out)
                }
                (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => send(&s, 400, json!({ "error": e.to_string() })),
            }
        }
        // téléchargements Chrome en cours (v0.4.5+, si l'utilisateur l'a activé dans l'extension)
        ("POST", "/wlp/v1/progress") => {
            let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
            match serde_json::from_value::<Vec<super::progress::Item>>(v["items"].clone()) {
                Ok(items) => send(&s, 200, json!({ "items": o.progress.put(items) })),
                Err(_) => send(&s, 400, json!({ "error": "items attendus" })),
            }
        }
        _ => send(&s, 404, json!({ "error": "inconnu" })),
    }
}
