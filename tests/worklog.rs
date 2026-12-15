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
    let srv = server::start(0, q.clone(), plans.clone(), server::Opts { extension_id: String::new(), name: "test".into() }).unwrap();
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
    let srv = server::start(0, q.clone(), Plans::open(d.join("plan.json")), server::Opts { extension_id: "abcdefghijklmnop".into(), name: "t".into() }).unwrap();
    let p = srv.addr.port();
    assert_eq!(http(p, "GET", "/wlp/v1/entries", &[("Origin", "chrome-extension://abcdefghijklmnop")], "").0, 403); // sans X-WLP
    assert_eq!(http(p, "GET", "/wlp/v1/entries", &[("X-WLP", "1"), ("Origin", "https://evil.example")], "").0, 403);
    assert_eq!(http(p, "GET", "/wlp/v1/entries", &[("X-WLP", "1"), ("Origin", "chrome-extension://autreextension")], "").0, 403);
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
