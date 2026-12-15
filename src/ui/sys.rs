//! Ce que Perch lit de Windows : inactivité, curseur, batterie, lecture multimédia en cours.
//! Hors Windows, tout répond « rien » (pour développer et tester sous Linux).
use std::sync::{Arc, Mutex};

/// Temps depuis le dernier geste clavier/souris.
pub fn idle_ms() -> i64 {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::SystemInformation::GetTickCount;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
        let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if GetLastInputInfo(&mut li) != 0 { return GetTickCount().wrapping_sub(li.dwTime) as i64; }
    }
    0
}

/// Position du curseur à l'écran, en pixels physiques.
pub fn cursor() -> Option<(f32, f32)> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut p = POINT::default();
        if GetCursorPos(&mut p).is_ok() { return Some((p.x as f32, p.y as f32)); }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Battery { pub percent: u8, pub charging: bool }

pub fn battery() -> Option<Battery> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        let mut s = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut s).is_ok() && s.BatteryLifePercent <= 100 && s.BatteryFlag != 128 {
            return Some(Battery { percent: s.BatteryLifePercent, charging: s.ACLineStatus == 1 });
        }
    }
    None
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub app: String,
    /// Pochette (PNG/JPEG brut), relue seulement quand le morceau change.
    pub art: Option<Arc<Vec<u8>>>,
    /// Position et durée en secondes, et l'instant (ms epoch) où la position était juste.
    pub pos: f64,
    pub dur: f64,
    pub pos_at: i64,
}

impl Media {
    /// Position extrapolée maintenant (les lecteurs ne la publient que de temps en temps).
    pub fn position(&self, now_ms: i64) -> f64 {
        let p = if self.playing { self.pos + (now_ms - self.pos_at).max(0) as f64 / 1000.0 } else { self.pos };
        if self.dur > 0.0 { p.clamp(0.0, self.dur) } else { p.max(0.0) }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum MediaCmd { Toggle, Next, Prev }

/// Lecture en cours (Spotify, navigateur, Teams…) via les contrôles multimédias de Windows, relue en continu
/// dans un fil à part ; les commandes passent par `send`.
#[derive(Clone, Default)]
pub struct MediaWatch { pub now: Arc<Mutex<Option<Media>>>, tx: Option<std::sync::mpsc::Sender<MediaCmd>> }

#[cfg(windows)]
fn read_art(props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties) -> Option<Arc<Vec<u8>>> {
    use windows::Storage::Streams::DataReader;
    let stream = props.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 8 * 1024 * 1024 { return None; }
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    reader.LoadAsync(size).ok()?.join().ok()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some(Arc::new(buf))
}

impl MediaWatch {
    pub fn start(repaint: impl Fn() + Send + 'static) -> MediaWatch {
        let now = Arc::new(Mutex::new(None));
        #[allow(unused_variables)]
        let (tx, rx) = std::sync::mpsc::channel::<MediaCmd>();
        #[cfg(windows)]
        {
            let shared = now.clone();
            std::thread::spawn(move || {
                use windows::Media::Control::{GlobalSystemMediaTransportControlsSessionManager as Mgr, GlobalSystemMediaTransportControlsSessionPlaybackStatus as St};
                let Ok(mgr) = Mgr::RequestAsync().and_then(|op| op.join()) else { return };
                let mut art_for = String::new();
                let mut art: Option<Arc<Vec<u8>>> = None;
                loop {
                    let session = mgr.GetCurrentSession().ok();
                    while let Ok(cmd) = rx.try_recv() {
                        if let Some(s) = &session {
                            let _ = match cmd {
                                MediaCmd::Toggle => s.TryTogglePlayPauseAsync().map(|_| ()),
                                MediaCmd::Next => s.TrySkipNextAsync().map(|_| ()),
                                MediaCmd::Prev => s.TrySkipPreviousAsync().map(|_| ()),
                            };
                        }
                    }
                    let m = session.and_then(|s| {
                        let props = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
                        let title = props.Title().ok()?.to_string_lossy();
                        let artist = props.Artist().map(|a| a.to_string_lossy()).unwrap_or_default();
                        let playing = s.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? == St::Playing;
                        let app = s.SourceAppUserModelId().map(|h| h.to_string_lossy()).unwrap_or_default();
                        let app = app.rsplit(['!', '\\']).next().unwrap_or("").trim_end_matches(".exe").to_string();
                        let id = format!("{title}\u{1}{artist}");
                        if id != art_for { art_for = id; art = read_art(&props); }
                        // TimeSpan/DateTime en 100 ns ; DateTime compte depuis 1601
                        let (mut pos, mut dur, mut pos_at) = (0.0, 0.0, crate::now_ms());
                        if let Ok(t) = s.GetTimelineProperties() {
                            let p = t.Position().map(|x| x.duration).unwrap_or(0);
                            let e = t.EndTime().map(|x| x.duration).unwrap_or(0);
                            let st = t.StartTime().map(|x| x.duration).unwrap_or(0);
                            pos = (p - st) as f64 / 1e7;
                            dur = (e - st) as f64 / 1e7;
                            if let Ok(u) = t.LastUpdatedTime() { if u.universal_time > 0 { pos_at = (u.universal_time / 10_000) - 11_644_473_600_000; } }
                        }
                        Some(Media { title, artist, playing, app, art: art.clone(), pos, dur, pos_at })
                    }).filter(|m| !m.title.is_empty());
                    let changed = { let mut g = shared.lock().unwrap(); let c = *g != m; *g = m; c };
                    if changed { repaint(); }
                    std::thread::sleep(std::time::Duration::from_millis(700));
                }
            });
        }
        #[cfg(not(windows))]
        {
            let _ = repaint;
            // démo hors Windows : PERCH_DEMO_MEDIA="Titre|Artiste|pochette.png"
            if let Ok(v) = std::env::var("PERCH_DEMO_MEDIA") {
                let mut it = v.split('|');
                let (t, a, f) = (it.next().unwrap_or("").to_string(), it.next().unwrap_or("").to_string(), it.next());
                let art = f.and_then(|f| std::fs::read(f).ok()).map(Arc::new);
                *now.lock().unwrap() = Some(Media { title: t, artist: a, playing: true, app: "Spotify".into(), art, pos: 49.0, dur: 177.0, pos_at: crate::now_ms() });
            }
        }
        MediaWatch { now, tx: Some(tx) }
    }
    pub fn get(&self) -> Option<Media> { self.now.lock().unwrap().clone() }
    pub fn send(&self, c: MediaCmd) { if let Some(t) = &self.tx { let _ = t.send(c); } }
}

/// Ouvre une adresse https dans l'application par défaut (navigateur, Teams…). Rien d'autre n'est accepté.
pub fn open_url(url: &str) {
    if !url.starts_with("https://") { return; }
    #[cfg(windows)]
    unsafe {
        use windows::core::HSTRING;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let _ = ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from(url), None, None, SW_SHOWNORMAL);
    }
    #[cfg(not(windows))]
    { let _ = std::process::Command::new("xdg-open").arg(url).spawn(); }
}

/// Presse-papiers : surveille les textes copiés (en mémoire seulement) et permet d'en recopier un.
/// Les contenus que les gestionnaires de mots de passe marquent comme « à ne pas surveiller » sont ignorés.
#[derive(Clone)]
pub struct ClipWatch { pub clips: Arc<Mutex<perch::worklog::notes::Clips>> }

impl ClipWatch {
    pub fn start(enabled: bool, wake: impl Fn() + Send + 'static) -> ClipWatch {
        let clips: Arc<Mutex<perch::worklog::notes::Clips>> = Arc::default();
        if let Ok(demo) = std::env::var("PERCH_DEMO_CLIPS") {
            let mut c = clips.lock().unwrap();
            for t in demo.split('|').rev() { c.push(t); }
        }
        #[cfg(windows)]
        if enabled {
            let c = clips.clone();
            let _ = std::thread::Builder::new().name("perch-clip".into()).spawn(move || {
                let mut seq = 0u32;
                loop {
                    let s = unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() };
                    if s != seq {
                        seq = s;
                        if let Some(t) = clip_read() { if c.lock().unwrap().push(&t) { wake(); } }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(700));
                }
            });
        }
        #[cfg(not(windows))]
        let _ = (enabled, wake);
        ClipWatch { clips }
    }
    pub fn items(&self) -> Vec<String> { self.clips.lock().unwrap().items.clone() }
    pub fn clear(&self) { self.clips.lock().unwrap().items.clear(); }
    pub fn copy(&self, text: &str) -> bool { clip_write(text) }
}

#[cfg(windows)]
fn clip_read() -> Option<String> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::core::w;
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        let excl = [RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")), RegisterClipboardFormatW(w!("Clipboard Viewer Ignore"))];
        if excl.iter().any(|&f| f != 0 && IsClipboardFormatAvailable(f).is_ok()) { return None; }
        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() { return None; }
        // le presse-papiers peut être tenu un instant par une autre appli
        let mut opened = false;
        for _ in 0..5 { if OpenClipboard(None).is_ok() { opened = true; break; } std::thread::sleep(std::time::Duration::from_millis(30)); }
        if !opened { return None; }
        let mut out = None;
        if let Ok(h) = GetClipboardData(CF_UNICODETEXT) {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if !p.is_null() {
                let max = GlobalSize(g) / 2;
                let mut n = 0;
                while n < max && *p.add(n) != 0 { n += 1; }
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
                let _ = GlobalUnlock(g);
            }
        }
        let _ = CloseClipboard();
        out
    }
}

#[cfg(windows)]
fn clip_write(text: &str) -> bool {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        if OpenClipboard(None).is_err() { return false; }
        let ok = (|| {
            EmptyClipboard().ok()?;
            let g = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2).ok()?;
            let p = GlobalLock(g) as *mut u16;
            if p.is_null() { return None; }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
            let _ = GlobalUnlock(g);
            SetClipboardData(13, Some(HANDLE(g.0))).ok()
        })().is_some();
        let _ = CloseClipboard();
        ok
    }
}
#[cfg(not(windows))]
fn clip_write(_: &str) -> bool { false }
