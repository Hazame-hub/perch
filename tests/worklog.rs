use std::io::{Read, Write};
use std::net::TcpStream;
use perch::worklog::{config::Config, plan::Plans, queue::Queue, schedule::*, server};

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("wn-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn http(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> (u16, serde_json::Value) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: {}\r\n", body.len());
    for (k, v) in headers { req += &format!("{k}: {v}\r\n"); }
    req += "\r\n";
    req += body;
    s.write_all(req.as_bytes()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let code = out[9..12].parse().unwrap();
    let json = out.split("\r\n\r\n").nth(1).map(|b| serde_json::from_str(b).unwrap()).unwrap_or_default();
    (code, json)
}

const EXT: &[(&str, &str)] = &[("X-WLP", "1"), ("Origin", "chrome-extension://abcdefghijklmnop")];

#[test]
fn file_persiste_et_acquittement() {
    let d = tmp("queue");
    let q = Queue::open(d.join("queue.jsonl"));
    let a = q.push(1_000, 1_200_000, " ABC-12 revue ").unwrap();
    let b = q.push(1_200_000, 2_400_000, "Réunion d'équipe").unwrap();
    assert_eq!(a.text, "ABC-12 revue");
    assert_ne!(a.id, b.id);
    // relu après redémarrage
    let q2 = Queue::open(d.join("queue.jsonl"));
    assert_eq!(q2.pending(), vec![a.clone(), b.clone()]);
    assert_eq!(q2.ack(&[a.id.clone(), "inconnu".into()]).unwrap(), 1);
    assert_eq!(Queue::open(d.join("queue.jsonl")).pending(), vec![b]);
    assert_eq!(q2.recent_texts(&["geo-12 revue".into(), "Autre".into()], 5), vec!["Réunion d'équipe", "geo-12 revue", "Autre"]);
}

#[test]
fn serveur_protocole_v1() {
    let d = tmp("server");
    let q = Queue::open(d.join("queue.jsonl"));
    let e = q.push(0, 1_200_000, "ABC-1 api").unwrap();
    let plans = Plans::open(d.join("plan.json"));
    let srv = server::start(0, q.clone(), plans.clone(), server::Opts { extension_id: String::new(), name: "test".into(), ..Default::default() }).unwrap();
    let p = srv.addr.port();

    let (c, j) = http(p, "GET", "/wlp/v1/ping", EXT, "");
    assert_eq!((c, j["app"].as_str(), j["version"].as_u64()), (200, Some("notch"), Some(1)));
    let (c, j) = http(p, "GET", "/wlp/v1/entries", EXT, "");
    assert_eq!(c, 200);
    assert_eq!(j["entries"][0]["id"], e.id);
    assert_eq!(j["entries"][0]["text"], "ABC-1 api");
    let (c, j) = http(p, "POST", "/wlp/v1/ack", EXT, &format!("{{\"ids\":[\"{}\"]}}", e.id));
    assert_eq!((c, j["removed"].as_u64()), (200, Some(1)));
    assert!(q.pending().is_empty());
    assert_eq!(http(p, "POST", "/wlp/v1/ack", EXT, "pas du json").0, 400);
    assert_eq!(http(p, "GET", "/autre", EXT, "").0, 404);
    let body = r#"{"days":[{"date":"2026-12-16","tasks":[{"key":"ABC-1","summary":"API","sec":7200},{"key":"@CLASSER-1","summary":"Mails","done":true}]}]}"#;
    assert_eq!(http(p, "POST", "/wlp/v1/plan", EXT, body), (200, serde_json::json!({ "days": 1, "meetings": null })));
    let t = Plans::open(d.join("plan.json")).tasks("2026-12-16");
    assert_eq!((t.len(), t[0].sec, t[1].done), (2, Some(7200), true));
    assert!(plans.tasks("2026-12-17").is_empty());
    // réunions : liste complète remplacée, URL non https retirée
    let body = r#"{"days":[],"meetings":[{"start":2000,"end":3000,"title":"Point","join":"https://teams.microsoft.com/l/meetup-join/x"},{"start":500,"end":900,"title":"Daily","join":"javascript:alert(1)"},{"start":5,"end":1,"title":"faux"}]}"#;
    assert_eq!(http(p, "POST", "/wlp/v1/plan", EXT, body).1["meetings"], 2);
    let next = plans.next_meeting(600).unwrap();
    assert_eq!((next.title.as_str(), next.join.clone()), ("Daily", None));
    assert_eq!(plans.next_meeting(1000).unwrap().title, "Point");
    assert!(plans.next_meeting(3000).is_none());
    assert_eq!(plans.meetings_between(800, 2500).len(), 2);
    assert_eq!(Plans::open(d.join("plan.json")).tasks("2026-12-16").len(), 2);   // relu après redémarrage
    assert_eq!(http(p, "POST", "/wlp/v1/plan", EXT, r#"{"days":[]}"#).1["meetings"], serde_json::Value::Null);
    assert_eq!(plans.next_meeting(1000).unwrap().title, "Point");                  // gardées
}

#[test]
fn serveur_refuse_les_pages_web() {
    let d = tmp("deny");
    let q = Queue::open(d.join("queue.jsonl"));
    q.push(0, 1_200_000, "secret").unwrap();
    let srv = server::start(0, q.clone(), Plans::open(d.join("plan.json")), server::Opts { extension_id: "abcdefghijklmnop".into(), name: "t".into(), ..Default::default() }).unwrap();
    let p = srv.addr.port();
    assert_eq!(http(p, "GET", "/wlp/v1/entries", &[("Origin", "chrome-extension://abcdefghijklmnop")], "").0, 403); // sans X-WLP
    assert_eq!(http(p, "GET", "/wlp/v1/entries", &[("X-WLP", "1"), ("Origin", "https://evil.example")], "").0, 403);
    assert_eq!(http(p, "GET", "/wlp/v1/entries", &[("X-WLP", "1"), ("Origin", "chrome-extension://autreextension")], "").0, 403);
    assert_eq!(http(p, "GET", "/wlp/v1/entries", &[("X-WLP", "1"), ("Origin", "moz-extension://autre-uuid")], "").0, 403);
    // sans Origin (extension avec permission d'hôte) : admis, une page web envoie toujours Origin
    assert_eq!(http(p, "GET", "/wlp/v1/entries", &[("X-WLP", "1")], "").0, 200);
    assert_eq!(http(p, "OPTIONS", "/wlp/v1/ack", &[("Origin", "https://evil.example")], "").0, 403);
    assert_eq!(http(p, "GET", "/wlp/v1/entries", EXT, "").0, 200);
    assert_eq!(q.pending().len(), 1);
}

#[test]
fn planification() {
    let m = 60_000;
    let ctx = |now: i64, idle: i64, in_hours: bool| Ctx { now, idle_ms: idle, interval_ms: 20 * m, idle_reset_ms: 15 * m, in_hours };
    let mut s = Schedule::new(0);
    assert_eq!(s.tick(&ctx(10 * m, 0, true)), Action::Wait);
    assert_eq!(s.tick(&ctx(20 * m, 0, true)), Action::Ask { since: 0 });
    assert_eq!(s.tick(&ctx(5 * m, 0, false)), Action::Reset { from: 5 * m });          // hors plage horaire
    // parti 30 min après 18 min de travail : on demande pour les 18 min, fin au dernier geste
    let c = ctx(48 * m, 30 * m, true);
    assert_eq!(s.tick(&c), Action::Ask { since: 0 });
    assert_eq!(s.period_end(&c), 18 * m);
    // parti après 5 min seulement : on repart sans demander
    assert_eq!(s.tick(&ctx(40 * m, 35 * m, true)), Action::Reset { from: 40 * m });
    s.paused_until = 100 * m;
    assert_eq!(s.tick(&ctx(50 * m, 0, true)), Action::Reset { from: 50 * m });
    s.paused_until = 0; s.asking = true;
    assert_eq!(s.tick(&ctx(50 * m, 0, true)), Action::Wait);
}

#[test]
fn config_bornee() {
    let d = tmp("cfg");
    let p = d.join("config.json");
    assert_eq!(Config::load_or_create(&p), Config::default());
    std::fs::write(&p, r#"{"interval_min":1,"port":80,"day_start_h":30,"day_end_h":18}"#).unwrap();
    let c = Config::load_or_create(&p);
    assert_eq!((c.interval_min, c.port, c.day_start_h, c.day_end_h), (5, 47821, 17, 18));
}

#[test]
fn notes_et_presse_papiers() {
    use perch::worklog::notes::{ClipFilter, ClipStore, Notes, MAX_CLIPS};
    let d = tmp("notes");
    let n = Notes::open(d.join("notes.json"));
    n.add(1, "  appeler le support  ").unwrap();
    n.add(2, "").unwrap();
    n.add(3, "relire ABC-123").unwrap();
    let again = Notes::open(d.join("notes.json"));
    let l = again.list();
    assert_eq!(l.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), ["relire ABC-123", "appeler le support"]);
    again.remove(l[1].id).unwrap();
    assert_eq!(Notes::open(d.join("notes.json")).list().len(), 1);

    let cd = d.join("clips");
    let mut c = ClipStore::open(Some(cd.clone()));
    assert!(c.push_text(1, "a\r\n"));
    assert!(!c.push_text(2, "a"));
    assert!(!c.push_text(2, "   "));
    assert!(c.push_text(3, "b"));
    assert!(c.push_text(4, "a"));
    assert_eq!(c.view("", ClipFilter::All).iter().filter_map(|x| x.text().map(String::from)).collect::<Vec<_>>(), ["a", "b"]);
    assert!(c.push_image(5, b"png", 4, 3, 42));
    assert!(!c.push_image(6, b"png", 4, 3, 42));
    let img = c.view("", ClipFilter::Images)[0].clone();
    assert!(cd.join("img-3.png").exists());
    let b = c.view("B", ClipFilter::Text)[0].id;
    c.set_pinned(b, true);
    for i in 0..80 { c.push_text(10 + i, &format!("t{i}")); }
    assert_eq!(c.items.len(), MAX_CLIPS + 1); // 50 + l'épinglé
    assert!(!cd.join("img-3.png").exists(), "image évincée et supprimée");
    let again = ClipStore::open(Some(cd.clone()));
    assert_eq!(again.view("", ClipFilter::All)[0].text(), Some("b")); // épinglé en tête
    assert_eq!(again.view("", ClipFilter::Pinned).len(), 1);
    let mut again = again;
    again.clear();
    assert_eq!(again.items.len(), 1);
    let _ = img;
}

fn tk(key: &str, summary: &str) -> perch::worklog::plan::Ticket {
    perch::worklog::plan::Ticket { key: key.into(), summary: summary.into(), status: None, rem: None, over: None }
}

#[test]
fn autocompletion_tickets() {
    use perch::worklog::plan::suggest;
    let list = vec![tk("ABC-42", "Export CSV des réunions"), tk("ABC-7", "Écran de connexion"), tk("OPS-410", "Mise à jour du serveur de build")];
    let keys = |q: &str| suggest(&list, q, 5).into_iter().map(|t| t.key).collect::<Vec<_>>();
    assert_eq!(keys("abc-4"), ["ABC-42"]);                       // début de clé, casse ignorée
    assert_eq!(keys("reunion"), ["ABC-42"]);                     // accents ignorés
    assert_eq!(keys("ecran"), ["ABC-7"]);
    assert_eq!(keys("serveur build"), ["OPS-410"]);              // tous les mots, dans n'importe quel ordre
    assert_eq!(keys("csv build"), Vec::<String>::new());
    assert_eq!(keys("  "), ["ABC-42", "ABC-7", "OPS-410"]);        // champ vide : toute la liste, à parcourir
    assert_eq!(keys("ABC-42 export"), Vec::<String>::new());     // ticket déjà choisi : on écrit le commentaire
    assert_eq!(keys("abc"), ["ABC-42", "ABC-7"]);                // à égalité, l'ordre de l'extension
    // un mot du résumé qui commence par le texte passe avant une simple inclusion
    let l2 = vec![tk("X-1", "Reproduire le bug"), tk("X-2", "Production : déploiement")];
    assert_eq!(suggest(&l2, "prod", 5).into_iter().map(|t| t.key).collect::<Vec<_>>(), ["X-2", "X-1"]);
    assert_eq!(suggest(&list, "a", 1).len(), 1);
}

#[test]
fn plan_recoit_les_tickets() {
    let d = tmp("tickets");
    let plans = Plans::open(d.join("plan.json"));
    let srv = server::start(0, Queue::open(d.join("q.jsonl")), plans.clone(), server::Opts { extension_id: String::new(), name: "t".into(), ..Default::default() }).unwrap();
    let port = srv.addr.port();
    let body = r#"{"days":[],"tickets":[{"key":"ABC-1","summary":"Un"},{"key":"pas une clé","summary":"x"},{"key":"ABC-1","summary":"doublon"},{"key":"ABC-2","summary":"Deux","status":"En cours"}]}"#;
    let (code, v) = http(port, "POST", "/wlp/v1/plan", EXT, body);
    assert_eq!(code, 200);
    assert_eq!(v["tickets"], 2);
    assert_eq!(plans.tickets().iter().map(|t| t.summary.as_str()).collect::<Vec<_>>(), ["Un", "Deux"]);
    // sans « tickets » : la liste connue est gardée (ancienne extension)
    let (code, v) = http(port, "POST", "/wlp/v1/plan", EXT, r#"{"days":[]}"#);
    assert_eq!((code, v.get("tickets").is_none()), (200, true));
    assert_eq!(Plans::open(d.join("plan.json")).tickets().len(), 2);   // persisté
    let (_, v) = http(port, "GET", "/wlp/v1/ping", EXT, "");
    assert_eq!((v["app"].as_str(), v["tickets"].as_u64(), v["app_version"].is_string()), (Some("notch"), Some(2), true));
    let (code, _) = http(port, "POST", "/wlp/v1/plan", EXT, r#"{"days":[],"tickets":"non"}"#);
    assert_eq!(code, 400);
}

#[test]
fn releve_en_attente() {
    let d = tmp("wait");
    let queue = Queue::open(d.join("q.jsonl"));
    let plans = Plans::open(d.join("plan.json"));
    let srv = server::start(0, queue.clone(), plans.clone(), server::Opts { extension_id: String::new(), name: "t".into(), ..Default::default() }).unwrap();
    let port = srv.addr.port();
    // rien en file : la requête attend, puis répond dès qu'une réponse arrive
    let q2 = queue.clone();
    std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_millis(600)); q2.push(1_000, 2_000_000, "ABC-1 api").unwrap(); });
    let t0 = std::time::Instant::now();
    let (code, v) = http(port, "GET", "/wlp/v1/entries?wait=10", EXT, "");
    let took = t0.elapsed().as_millis();
    assert_eq!(code, 200);
    assert_eq!(v["entries"].as_array().unwrap().len(), 1);
    assert!((500..3000).contains(&took), "attente {took} ms");
    // déjà quelque chose : réponse immédiate ; wait borné à 30 s
    let t0 = std::time::Instant::now();
    let (_, v) = http(port, "GET", "/wlp/v1/entries?wait=999", EXT, "");
    assert!(t0.elapsed().as_millis() < 500 && v["entries"].as_array().unwrap().len() == 1);
    let (_, v) = http(port, "GET", "/wlp/v1/ping", EXT, "");
    assert!(v["features"].as_array().unwrap().iter().any(|f| f == "wait"));
    assert_eq!(plans.chosen("abc-1 x"), None);
    plans.put_tickets(vec![tk("ABC-1", "Un")]).unwrap();
    assert_eq!(plans.chosen("abc-1 revue").map(|t| t.summary), Some("Un".into()));
}

#[test]
fn raccourci_lisible() {
    use perch::worklog::config::parse_hotkey;
    assert_eq!(parse_hotkey("Ctrl+Alt+Space"), Some((0x3, 0x20)));
    assert_eq!(parse_hotkey("win + shift + j"), Some((0xC, b'J' as u32)));
    assert_eq!(parse_hotkey("Ctrl+F9"), Some((0x2, 0x78)));
    assert_eq!(parse_hotkey("Space"), None);          // sans modificateur : refusé (prendrait la touche partout)
    assert_eq!(parse_hotkey("Ctrl+Truc"), None);
    assert_eq!(parse_hotkey(""), None);
}

#[test]
fn progression_des_telechargements() {
    let d = tmp("progress");
    let opts = server::Opts { extension_id: String::new(), name: "t".into(), ..Default::default() };
    let srv = server::start(0, Queue::open(d.join("q.jsonl")), Plans::open(d.join("plan.json")), opts.clone()).unwrap();
    let port = srv.addr.port();
    let (c, v) = http(port, "POST", "/wlp/v1/progress", EXT, r#"{"items":[{"id":"1","name":"a.zip","received":5,"total":10,"state":"in_progress"}]}"#);
    assert_eq!((c, v["items"].as_u64()), (200, Some(1)));
    assert_eq!(opts.progress.active().len(), 1);
    http(port, "POST", "/wlp/v1/progress", EXT, r#"{"items":[{"id":"1","name":"a.zip","received":10,"total":10,"state":"complete"}]}"#);
    assert_eq!(opts.progress.take_done().len(), 1);
    let (c, _) = http(port, "POST", "/wlp/v1/progress", EXT, r#"{"x":1}"#);
    assert_eq!(c, 400);
}

#[test]
fn origine_firefox() {
    // Firefox : moz-extension://<uuid>, admise si aucun id n'est configuré ou si l'uuid est celui configuré
    assert!(server::origin_ok(Some("moz-extension://0f5c1d6e-1111-4b2a-9c3d-2e4f5a6b7c8d"), ""));
    assert!(server::origin_ok(Some("moz-extension://0f5c1d6e-1111-4b2a-9c3d-2e4f5a6b7c8d"), "0f5c1d6e-1111-4b2a-9c3d-2e4f5a6b7c8d"));
    assert!(!server::origin_ok(Some("moz-extension://autre"), "abcdefghijklmnop"));
    assert!(!server::origin_ok(Some("https://moz-extension.example"), ""));
}

#[test]
fn appairage_premiere_extension_puis_autorisation() {
    let d = tmp("pair");
    let pairing = server::Pairing::default();
    let srv = server::start(0, Queue::open(d.join("q.jsonl")), Plans::open(d.join("plan.json")),
        server::Opts { name: "t".into(), pairing: pairing.clone(), ..Default::default() }).unwrap();
    let p = srv.addr.port();
    let a = [("X-WLP", "1"), ("Origin", "chrome-extension://premiere")];
    let b = [("X-WLP", "1"), ("Origin", "moz-extension://0f5c1d6e-2222")];
    // la première extension est retenue, et à enregistrer
    assert_eq!(http(p, "GET", "/wlp/v1/ping", &a, "").0, 200);
    assert_eq!(pairing.take_changed().as_deref(), Some("premiere"));
    assert_eq!(pairing.take_changed(), None);
    // une autre est refusée et attend une réponse
    assert_eq!(http(p, "GET", "/wlp/v1/ping", &b, "").0, 403);
    assert_eq!(pairing.0.lock().unwrap().pending.as_deref(), Some("0f5c1d6e-2222"));
    pairing.answer(false);
    assert_eq!(http(p, "GET", "/wlp/v1/ping", &b, "").0, 403);
    pairing.answer(true);
    assert_eq!(http(p, "GET", "/wlp/v1/ping", &b, "").0, 200);
    assert_eq!(http(p, "GET", "/wlp/v1/ping", &a, "").0, 200);
    assert_eq!(pairing.take_changed().as_deref(), Some("premiere,0f5c1d6e-2222"));
    // oublier : la suivante est retenue à la place
    pairing.forget();
    assert_eq!(pairing.take_changed().as_deref(), Some(""));
    assert_eq!(http(p, "GET", "/wlp/v1/ping", &b, "").0, 200);
    assert_eq!(http(p, "GET", "/wlp/v1/ping", &a, "").0, 403);
}

#[test]
fn appairage_depuis_la_config() {
    let d = tmp("pair2");
    let srv = server::start(0, Queue::open(d.join("q.jsonl")), Plans::open(d.join("plan.json")),
        server::Opts { extension_id: "un, deux".into(), name: "t".into(), ..Default::default() }).unwrap();
    let p = srv.addr.port();
    assert_eq!(http(p, "GET", "/wlp/v1/ping", &[("X-WLP", "1"), ("Origin", "chrome-extension://deux")], "").0, 200);
    assert_eq!(http(p, "GET", "/wlp/v1/ping", &[("X-WLP", "1"), ("Origin", "chrome-extension://trois")], "").0, 403);
}
