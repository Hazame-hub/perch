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

/// Presse-papiers : surveille textes et images copiés (captures d'écran comprises) et permet d'en recopier un,
/// ou de le coller directement dans la fenêtre d'où l'on vient (raccourci Ctrl+Alt+V).
/// Les contenus que les gestionnaires de mots de passe marquent « à ne pas surveiller » sont ignorés.
#[derive(Clone)]
pub struct ClipWatch {
    pub store: Arc<Mutex<perch::worklog::notes::ClipStore>>,
    /// Le raccourci a été pressé : l'appli ouvre l'historique.
    pub summoned: Arc<std::sync::atomic::AtomicBool>,
    /// Fenêtre active au moment du raccourci, pour y coller ensuite.
    prev: Arc<std::sync::atomic::AtomicIsize>,
}

pub enum Paste { Text(String), Png(std::path::PathBuf) }

impl ClipWatch {
    pub fn start(enabled: bool, dir: std::path::PathBuf, wake: impl Fn() + Send + 'static) -> ClipWatch {
        use perch::worklog::notes::ClipStore;
        let store = Arc::new(Mutex::new(ClipStore::open(if enabled { Some(dir) } else { None })));
        if let Ok(demo) = std::env::var("PERCH_DEMO_CLIPS") {
            let mut c = store.lock().unwrap();
            let now = chrono::Local::now().timestamp_millis();
            for (i, t) in demo.split('|').rev().enumerate() {
                if let Some(path) = t.strip_prefix("img:") {
                    if let Ok(b) = std::fs::read(path) { if let Ok(im) = image::load_from_memory(&b) { c.push_image(now - 60_000 * (9 - i as i64), &b, im.width(), im.height(), perch::worklog::notes::hash(&b)); } }
                } else { c.push_text(now - 60_000 * (9 - i as i64), t); }
            }
        }
        let w = ClipWatch { store, summoned: Arc::default(), prev: Arc::default() };
        #[cfg(windows)]
        if enabled {
            let (c, summoned, prev) = (w.store.clone(), w.summoned.clone(), w.prev.clone());
            let _ = std::thread::Builder::new().name("perch-clip".into()).spawn(move || win::watch(c, summoned, prev, wake));
        }
        #[cfg(not(windows))]
        let _ = (enabled, wake);
        w
    }
    /// Recopie l'élément dans le presse-papiers ; s'il a été appelé par le raccourci, le colle dans la fenêtre d'avant.
    pub fn copy(&self, p: Paste, paste: bool) -> bool {
        let ok = match &p {
            Paste::Text(t) => clip_write_text(t),
            Paste::Png(path) => std::fs::read(path).ok().and_then(|b| image::load_from_memory(&b).ok()).is_some_and(|im| clip_write_image(&im.to_rgba8())),
        };
        let prev = self.prev.swap(0, std::sync::atomic::Ordering::SeqCst);
        #[cfg(windows)]
        if ok && paste && prev != 0 { win::paste_into(prev); }
        let _ = (paste, prev);
        ok
    }
    pub fn forget_target(&self) { self.prev.store(0, std::sync::atomic::Ordering::SeqCst); }
    pub fn has_target(&self) -> bool { self.prev.load(std::sync::atomic::Ordering::SeqCst) != 0 }
}

#[cfg(windows)]
mod win {
    use super::*;
    use perch::worklog::notes::ClipStore;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use windows::Win32::Foundation::{HGLOBAL, HWND};
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    pub const CF_UNICODETEXT: u32 = 13;
    pub const CF_DIB: u32 = 8;
    const HOTKEY: i32 = 0x5045;

    pub fn watch(store: Arc<Mutex<ClipStore>>, summoned: Arc<AtomicBool>, prev: Arc<AtomicIsize>, wake: impl Fn()) {
        // Ctrl+Alt+V : ouvre l'historique (la file de messages de ce fil reçoit WM_HOTKEY)
        let hot = unsafe { RegisterHotKey(None, HOTKEY, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 'V' as u32).is_ok() };
        let _ = hot;
        let mut seq = 0u32;
        let mut n = 0u32;
        loop {
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_HOTKEY && msg.wParam.0 as i32 == HOTKEY {
                        prev.store(GetForegroundWindow().0 as isize, Ordering::SeqCst);
                        summoned.store(true, Ordering::SeqCst);
                        wake();
                    }
                }
            }
            if n % 14 == 0 {
                let s = unsafe { GetClipboardSequenceNumber() };
                if s != seq {
                    seq = s;
                    let now = chrono::Local::now().timestamp_millis();
                    let added = match read() {
                        Some(Got::Text(t)) => store.lock().unwrap().push_text(now, &t),
                        Some(Got::Image(rgba)) => {
                            let h = perch::worklog::notes::hash(rgba.as_raw());
                            let mut png = Vec::new();
                            let ok = image::DynamicImage::ImageRgba8(rgba.clone()).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).is_ok();
                            ok && store.lock().unwrap().push_image(now, &png, rgba.width(), rgba.height(), h)
                        }
                        None => false,
                    };
                    if added { wake(); }
                }
            }
            n = n.wrapping_add(1);
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    enum Got { Text(String), Image(image::RgbaImage) }

    fn open() -> bool {
        for _ in 0..5 { if unsafe { OpenClipboard(None).is_ok() } { return true; } std::thread::sleep(std::time::Duration::from_millis(30)); }
        false
    }

    fn read() -> Option<Got> {
        unsafe {
            let excl = [RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")), RegisterClipboardFormatW(w!("Clipboard Viewer Ignore"))];
            if excl.iter().any(|&f| f != 0 && IsClipboardFormatAvailable(f).is_ok()) { return None; }
            let text = IsClipboardFormatAvailable(CF_UNICODETEXT).is_ok();
            let dib = IsClipboardFormatAvailable(CF_DIB).is_ok();
            if !text && !dib { return None; }
            if !open() { return None; }
            let mut out = None;
            let fmt = if text { CF_UNICODETEXT } else { CF_DIB };
            if let Ok(h) = GetClipboardData(fmt) {
                let g = HGLOBAL(h.0);
                let p = GlobalLock(g) as *const u8;
                if !p.is_null() {
                    let size = GlobalSize(g);
                    let bytes = std::slice::from_raw_parts(p, size);
                    out = if text {
                        let w: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
                        Some(Got::Text(String::from_utf16_lossy(&w)))
                    } else { dib_to_rgba(bytes).map(Got::Image) };
                    let _ = GlobalUnlock(g);
                }
            }
            let _ = CloseClipboard();
            out
        }
    }

    /// DIB (BITMAPINFOHEADER + pixels) → RGBA. 24 et 32 bits, sans compression ou avec masques.
    pub fn dib_to_rgba(b: &[u8]) -> Option<image::RgbaImage> {
        if b.len() < 40 { return None; }
        let u32le = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        let hsize = u32le(0) as usize;
        let w = u32le(4) as i32;
        let h = u32le(8) as i32;
        let bpp = u16::from_le_bytes([b[14], b[15]]);
        let comp = u32le(16);
        if w <= 0 || h == 0 || w > 16_384 || h.abs() > 16_384 || !(bpp == 24 || bpp == 32) || !(comp == 0 || comp == 3) { return None; }
        let (w, top_down, h) = (w as u32, h < 0, h.unsigned_abs());
        let masks = if comp == 3 && hsize == 40 { 12 } else { 0 };
        let off = hsize + masks;
        let stride = ((w * bpp as u32 + 31) / 32 * 4) as usize;
        if b.len() < off + stride * h as usize { return None; }
        let mut img = image::RgbaImage::new(w, h);
        let mut any_alpha = false;
        for y in 0..h {
            let row = if top_down { y } else { h - 1 - y } as usize;
            let r = &b[off + row * stride..];
            for x in 0..w as usize {
                let px = if bpp == 32 { [r[x * 4 + 2], r[x * 4 + 1], r[x * 4], r[x * 4 + 3]] } else { [r[x * 3 + 2], r[x * 3 + 1], r[x * 3], 255] };
                any_alpha |= bpp == 32 && px[3] != 0;
                img.put_pixel(x as u32, y, image::Rgba(px));
            }
        }
        // beaucoup d'applis laissent l'alpha à 0 en 32 bits : l'image est alors opaque
        if bpp == 32 && !any_alpha { for p in img.pixels_mut() { p.0[3] = 255; } }
        Some(img)
    }

    /// Comme `write`, mais marqué « à ne pas surveiller » : ni l'historique de Perch ni celui de Windows ne le gardent.
    pub fn write_secret(fmt: u32, data: &[u8]) -> bool {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc};
        unsafe {
            if !open() { return false; }
            let put = |f: u32, d: &[u8]| -> Option<()> {
                let g = GlobalAlloc(GMEM_MOVEABLE, d.len().max(1)).ok()?;
                let p = GlobalLock(g) as *mut u8;
                if p.is_null() { return None; }
                std::ptr::copy_nonoverlapping(d.as_ptr(), p, d.len());
                let _ = GlobalUnlock(g);
                SetClipboardData(f, Some(HANDLE(g.0))).ok().map(|_| ())
            };
            let ok = (|| {
                EmptyClipboard().ok()?;
                put(fmt, data)?;
                for name in [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("CanIncludeInClipboardHistory"), w!("CanUploadToCloudClipboard")] {
                    let f = RegisterClipboardFormatW(name);
                    if f != 0 { let _ = put(f, &[0, 0, 0, 0]); }
                }
                Some(())
            })().is_some();
            let _ = CloseClipboard();
            ok
        }
    }

    pub fn write(fmt: u32, data: &[u8]) -> bool {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc};
        unsafe {
            if !open() { return false; }
            let ok = (|| {
                EmptyClipboard().ok()?;
                let g = GlobalAlloc(GMEM_MOVEABLE, data.len()).ok()?;
                let p = GlobalLock(g) as *mut u8;
                if p.is_null() { return None; }
                std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
                let _ = GlobalUnlock(g);
                SetClipboardData(fmt, Some(HANDLE(g.0))).ok()
            })().is_some();
            let _ = CloseClipboard();
            ok
        }
    }

    /// Revient dans la fenêtre d'avant et y envoie Ctrl+V.
    pub fn paste_into(prev: isize) {
        std::thread::spawn(move || unsafe {
            let _ = SetForegroundWindow(HWND(prev as *mut _));
            std::thread::sleep(std::time::Duration::from_millis(120));
            let key = |vk: VIRTUAL_KEY, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } } };
            let seq = [key(VK_CONTROL, false), key(VK_V, false), key(VK_V, true), key(VK_CONTROL, true)];
            SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
        });
    }
}

#[cfg(windows)]
fn clip_write_text(text: &str) -> bool {
    let wide: Vec<u8> = text.encode_utf16().chain(std::iter::once(0)).flat_map(|c| c.to_le_bytes()).collect();
    win::write(win::CF_UNICODETEXT, &wide)
}
#[cfg(windows)]
fn clip_write_image(img: &image::RgbaImage) -> bool {
    // DIB 32 bits, de bas en haut
    let (w, h) = img.dimensions();
    let mut d = Vec::with_capacity(40 + (w * h * 4) as usize);
    for v in [40u32, w, h] { d.extend_from_slice(&v.to_le_bytes()); }
    d.extend_from_slice(&1u16.to_le_bytes());
    d.extend_from_slice(&32u16.to_le_bytes());
    for v in [0u32, w * h * 4, 2835, 2835, 0, 0] { d.extend_from_slice(&v.to_le_bytes()); }
    for y in (0..h).rev() { for x in 0..w { let p = img.get_pixel(x, y).0; d.extend_from_slice(&[p[2], p[1], p[0], p[3]]); } }
    win::write(win::CF_DIB, &d)
}
#[cfg(not(windows))]
fn clip_write_text(_: &str) -> bool { false }
/// Copie un secret (mot de passe généré) sans qu'aucun historique de presse-papiers ne le garde.
pub fn clip_write_secret(text: &str) -> bool {
    #[cfg(windows)] {
        let wide: Vec<u8> = text.encode_utf16().chain(std::iter::once(0)).flat_map(|c| c.to_le_bytes()).collect();
        win::write_secret(win::CF_UNICODETEXT, &wide)
    }
    #[cfg(not(windows))] { let _ = text; false }
}
#[cfg(not(windows))]
fn clip_write_image(_: &image::RgbaImage) -> bool { false }

/// Raccourci clavier global (RegisterHotKey, dans un fil qui a sa propre file de messages).
pub struct Hotkey { pub fired: Arc<std::sync::atomic::AtomicBool>, pub error: Arc<Mutex<Option<String>>> }

impl Hotkey {
    pub fn start(spec: &str, wake: impl Fn() + Send + 'static) -> Hotkey {
        let h = Hotkey { fired: Default::default(), error: Default::default() };
        if spec.trim().is_empty() { return h; }
        let Some((mods, vk)) = perch::worklog::config::parse_hotkey(spec) else {
            *h.error.lock().unwrap() = Some(format!("Raccourci « {spec} » illisible (ex. Ctrl+Alt+Space)"));
            return h;
        };
        #[cfg(windows)]
        {
            let (fired, error, spec) = (h.fired.clone(), h.error.clone(), spec.to_string());
            let _ = std::thread::Builder::new().name("perch-hotkey".into()).spawn(move || unsafe {
                use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT};
                use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
                if RegisterHotKey(None, 1, HOT_KEY_MODIFIERS(mods) | MOD_NOREPEAT, vk).is_err() {
                    *error.lock().unwrap() = Some(format!("Raccourci {spec} déjà pris par une autre appli"));
                    wake();
                    return;
                }
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    if msg.message == WM_HOTKEY { fired.store(true, std::sync::atomic::Ordering::SeqCst); wake(); }
                }
            });
        }
        #[cfg(not(windows))]
        { let _ = (mods, vk, wake); }
        h
    }
    pub fn take(&self) -> bool { self.fired.swap(false, std::sync::atomic::Ordering::SeqCst) }
}
