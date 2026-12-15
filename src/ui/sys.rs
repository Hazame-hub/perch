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
pub struct Media { pub title: String, pub artist: String, pub playing: bool, pub app: String }

#[derive(Clone, Copy, Debug)]
pub enum MediaCmd { Toggle, Next, Prev }

/// Lecture en cours (Spotify, navigateur, Teams…) via les contrôles multimédias de Windows, relue toutes les 2 s
/// dans un fil à part ; les commandes passent par `send`.
#[derive(Clone, Default)]
pub struct MediaWatch { pub now: Arc<Mutex<Option<Media>>>, tx: Option<std::sync::mpsc::Sender<MediaCmd>> }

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
                        let playing = s.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? == St::Playing;
                        let app = s.SourceAppUserModelId().map(|h| h.to_string_lossy()).unwrap_or_default();
                        let app = app.rsplit(['!', '\\']).next().unwrap_or("").trim_end_matches(".exe").to_string();
                        Some(Media { title: props.Title().ok()?.to_string_lossy(), artist: props.Artist().map(|a| a.to_string_lossy()).unwrap_or_default(), playing, app })
                    }).filter(|m| !m.title.is_empty());
                    let changed = { let mut g = shared.lock().unwrap(); let c = *g != m; *g = m; c };
                    if changed { repaint(); }
                    std::thread::sleep(std::time::Duration::from_millis(700));
                }
            });
        }
        #[cfg(not(windows))]
        let _ = repaint;
        MediaWatch { now, tx: Some(tx) }
    }
    pub fn get(&self) -> Option<Media> { self.now.lock().unwrap().clone() }
    pub fn send(&self, c: MediaCmd) { if let Some(t) = &self.tx { let _ = t.send(c); } }
}
