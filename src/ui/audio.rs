//! Son : volume général et micro (Core Audio). Un fil relit l'état ~10 fois par seconde ; un changement venu
//! d'ailleurs (touches volume, mixeur) est signalé pour afficher la jauge dans l'encoche.
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Level { pub volume: f32, pub muted: bool }

#[derive(Default)]
struct State { out: Option<Level>, mic_muted: Option<bool>, changed: Option<Instant>, cmds: Vec<Cmd> }
#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
enum Cmd { SetVolume(f32), ToggleMute, ToggleMic }

pub struct Audio { st: Arc<Mutex<State>> }

impl Audio {
    /// Démarre le fil de surveillance. `wake` est appelé quand le volume ou la sourdine changent.
    pub fn start(wake: impl Fn() + Send + 'static) -> Audio {
        let st = Arc::new(Mutex::new(State::default()));
        #[cfg(windows)] win::spawn(st.clone(), wake);
        #[cfg(not(windows))] { let _ = wake; }
        Audio { st }
    }
    /// Volume de la sortie par défaut (0–1) et sourdine. None = pas de périphérique / hors Windows.
    pub fn level(&self) -> Option<Level> { self.st.lock().unwrap().out }
    /// Dernier changement de volume ou de sourdine (jauge à montrer pendant ~1,5 s).
    pub fn changed(&self) -> Option<Instant> { self.st.lock().unwrap().changed }
    pub fn set_volume(&self, v: f32) { self.st.lock().unwrap().cmds.push(Cmd::SetVolume(v.clamp(0.0, 1.0))); }
    pub fn toggle_mute(&self) { self.st.lock().unwrap().cmds.push(Cmd::ToggleMute); }
    /// Micro d'enregistrement par défaut coupé ? None = pas de micro.
    pub fn mic_muted(&self) -> Option<bool> { self.st.lock().unwrap().mic_muted }
    /// Coupe / rétablit le micro par défaut (pour toutes les applis : Teams l'entend comme un micro muet).
    pub fn toggle_mic(&self) { self.st.lock().unwrap().cmds.push(Cmd::ToggleMic); }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::time::Duration;
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eCapture, eCommunications, eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

    const TICK: Duration = Duration::from_millis(100);
    const REFRESH: Duration = Duration::from_secs(3);

    /// Volumes des périphériques par défaut (sortie, micro éventuel).
    struct Devs { out: Option<IAudioEndpointVolume>, mic: Option<IAudioEndpointVolume> }

    fn lock(st: &Mutex<State>) -> std::sync::MutexGuard<'_, State> { st.lock().unwrap_or_else(|e| e.into_inner()) }

    fn devs(en: &IMMDeviceEnumerator) -> Devs {
        // SAFETY : appels COM sur un énumérateur valide, dans un fil initialisé MTA.
        unsafe {
            let out = en.GetDefaultAudioEndpoint(eRender, eConsole).and_then(|d| d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)).ok();
            let mic = en.GetDefaultAudioEndpoint(eCapture, eCommunications).and_then(|d| d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)).ok();
            Devs { out, mic }
        }
    }

    fn apply(d: &Devs, c: Cmd) -> windows::core::Result<()> {
        // SAFETY : interfaces COM valides ; contexte d'événement nul autorisé.
        unsafe {
            match c {
                Cmd::SetVolume(v) => if let Some(o) = &d.out { o.SetMasterVolumeLevelScalar(v, std::ptr::null())?; },
                Cmd::ToggleMute => if let Some(o) = &d.out { o.SetMute(!o.GetMute()?.as_bool(), std::ptr::null())?; },
                Cmd::ToggleMic => if let Some(m) = &d.mic { m.SetMute(!m.GetMute()?.as_bool(), std::ptr::null())?; },
            }
        }
        Ok(())
    }

    fn read_out(d: &Devs) -> windows::core::Result<Option<Level>> {
        let Some(o) = &d.out else { return Ok(None) };
        // SAFETY : interface COM valide.
        unsafe { Ok(Some(Level { volume: o.GetMasterVolumeLevelScalar()?, muted: o.GetMute()?.as_bool() })) }
    }

    fn read_mic(d: &Devs) -> windows::core::Result<Option<bool>> {
        let Some(m) = &d.mic else { return Ok(None) };
        // SAFETY : interface COM valide.
        unsafe { Ok(Some(m.GetMute()?.as_bool())) }
    }

    pub fn spawn(st: Arc<Mutex<State>>, wake: impl Fn() + Send + 'static) {
        let _ = std::thread::Builder::new().name("perch-audio".into()).spawn(move || {
            // SAFETY : initialisation COM du fil ; S_FALSE (déjà fait) convient aussi.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let mut first = true;
            loop {
                // SAFETY : CoCreateInstance d'une classe système, COM initialisé.
                let en: IMMDeviceEnumerator = match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
                    Ok(e) => e,
                    Err(_) => { let mut s = lock(&st); s.out = None; s.mic_muted = None; drop(s); std::thread::sleep(REFRESH); continue; }
                };
                let mut d = devs(&en);
                let mut since = Instant::now();
                loop {
                    let cmds = std::mem::take(&mut lock(&st).cmds);
                    let mut err = cmds.into_iter().any(|c| apply(&d, c).is_err());
                    let out = read_out(&d).unwrap_or_else(|_| { err = true; None });
                    let mic = read_mic(&d).unwrap_or_else(|_| { err = true; None });
                    let mut s = lock(&st);
                    let diff = s.out != out;
                    if diff {
                        s.out = out;
                        // pas de jauge pour la première lecture ni pour une perte de périphérique
                        if !first && out.is_some() { s.changed = Some(Instant::now()); }
                    }
                    s.mic_muted = mic;
                    drop(s);
                    if diff { wake(); }
                    if out.is_some() { first = false; }
                    std::thread::sleep(TICK);
                    // périphérique par défaut changé (casque branché…) ou erreur COM : on relit
                    if err || since.elapsed() >= REFRESH {
                        if err { std::thread::sleep(Duration::from_millis(500)); }
                        d = devs(&en);
                        since = Instant::now();
                    }
                }
            }
        });
    }
}
