//! Teams vu de l'extérieur, par l'accessibilité de Windows (UI Automation), sans jeton ni API Teams :
//! - l'état du bouton micro de la réunion (coupé dans Teams, ce que le micro de Windows ne montre pas) ;
//! - le titre des fenêtres Teams (pour savoir qu'on a rejoint la réunion de l'agenda).
//! Perch ne lit que des noms de fenêtres et de boutons. Le relevé ne tourne que pendant un appel ou une réunion.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Default, Clone)]
pub struct Seen {
    /// micro coupé dans Teams (None = pas de bouton micro trouvé)
    pub mic_muted: Option<bool>,
    /// titres des fenêtres Teams ouvertes
    pub windows: Vec<String>,
    pub at: Option<Instant>,
}

pub struct Teams { seen: Arc<Mutex<Seen>>, active: Arc<AtomicBool>, toggle: Arc<AtomicBool> }

impl Teams {
    pub fn start(wake: impl Fn() + Send + 'static) -> Teams {
        let t = Teams { seen: Default::default(), active: Default::default(), toggle: Default::default() };
        #[cfg(windows)] win::spawn(t.seen.clone(), t.active.clone(), t.toggle.clone(), wake);
        #[cfg(not(windows))] { let _ = wake; }
        t
    }
    /// Relever Teams (appel en cours, réunion proche) ou non.
    pub fn watch(&self, on: bool) { self.active.store(on, Ordering::Relaxed); }
    pub fn seen(&self) -> Seen {
        let s = self.seen.lock().unwrap().clone();
        // un relevé de plus de 15 s ne dit plus rien
        if s.at.is_some_and(|t| t.elapsed().as_secs() < 15) { s } else { Seen::default() }
    }
    /// Appuie sur le bouton micro de Teams (au lieu de couper le micro de Windows).
    pub fn toggle_mic(&self) { self.toggle.store(true, Ordering::Relaxed); }
}

#[cfg_attr(not(windows), allow(dead_code))]
/// Le nom du bouton dit ce qu'il fera : « Unmute » / « Activer le micro » = le micro est coupé.
pub fn name_says_muted(name: &str) -> Option<bool> {
    let n = name.to_lowercase();
    if n.contains("unmute") || n.contains("réactiver") || n.contains("rétablir") || (n.contains("activer") && !n.contains("désactiver")) { return Some(true); }
    if n.contains("mute") || n.contains("désactiver") || n.contains("couper") { return Some(false); }
    None
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::time::Duration;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Accessibility::*;

    pub fn spawn(seen: Arc<Mutex<Seen>>, active: Arc<AtomicBool>, toggle: Arc<AtomicBool>, wake: impl Fn() + Send + 'static) {
        let _ = std::thread::Builder::new().name("perch-teams".into()).spawn(move || {
            // SAFETY : COM initialisé pour ce fil ; objets UIA utilisés dans ce fil seulement.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let Ok(a) = (unsafe { CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }) else { return };
            let mut last: Option<(Option<bool>, Vec<String>)> = None;
            loop {
                if !active.load(Ordering::Relaxed) && !toggle.load(Ordering::Relaxed) { std::thread::sleep(Duration::from_secs(2)); continue; }
                let press = toggle.swap(false, Ordering::Relaxed);
                let (mic, wins) = probe(&a, press).unwrap_or_default();
                let now = (mic, wins.clone());
                { let mut s = seen.lock().unwrap(); s.mic_muted = mic; s.windows = wins; s.at = Some(Instant::now()); }
                if last.as_ref() != Some(&now) { wake(); }
                last = Some(now);
                for _ in 0..10 { std::thread::sleep(Duration::from_millis(200)); if toggle.load(Ordering::Relaxed) { break; } }
            }
        });
    }

    fn is_teams(name: &str, class: &str) -> bool {
        name.contains("Microsoft Teams") || class.starts_with("TeamsWebView")
    }

    /// Fenêtres Teams et bouton micro ; `press` appuie dessus.
    fn probe(a: &IUIAutomation, press: bool) -> windows::core::Result<(Option<bool>, Vec<String>)> {
        // SAFETY : appels UIA sur des objets valides de ce fil.
        unsafe {
            let root = a.GetRootElement()?;
            let all = a.CreateTrueCondition()?;
            let kids = root.FindAll(TreeScope_Children, &all)?;
            let by_id = a.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from("microphone-button"))?;
            let buttons = a.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0))?;
            let mut wins = Vec::new();
            let mut mic = None;
            for i in 0..kids.Length()? {
                let Ok(w) = kids.GetElement(i) else { continue };
                let name = w.CurrentName().map(|b| String::from_utf16_lossy(&b)).unwrap_or_default();
                let class = w.CurrentClassName().map(|b| String::from_utf16_lossy(&b)).unwrap_or_default();
                if !is_teams(&name, &class) { continue; }
                wins.push(name);
                if mic.is_some() { continue; }
                let mut b = w.FindFirst(TreeScope_Descendants, &by_id).ok();
                if b.is_none() {
                    // repli : un bouton dont le nom cite le raccourci du micro
                    if let Ok(list) = w.FindAll(TreeScope_Descendants, &buttons) {
                        for j in 0..list.Length().unwrap_or(0) {
                            let Ok(e) = list.GetElement(j) else { continue };
                            let n = e.CurrentName().map(|b| String::from_utf16_lossy(&b)).unwrap_or_default();
                            if n.contains("Ctrl+Shift+M") || n.contains("Ctrl+Maj+M") { b = Some(e); break; }
                        }
                    }
                }
                let Some(b) = b else { continue };
                let n = b.CurrentName().map(|x| String::from_utf16_lossy(&x)).unwrap_or_default();
                let mut state = name_says_muted(&n);
                if press && let Ok(p) = b.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) && p.Invoke().is_ok() {
                    std::thread::sleep(Duration::from_millis(300));
                    state = name_says_muted(&b.CurrentName().map(|x| String::from_utf16_lossy(&x)).unwrap_or_default()).or(state.map(|m| !m));
                }
                mic = state;
            }
            Ok((mic, wins))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boutons() {
        assert_eq!(name_says_muted("Unmute (Ctrl+Shift+M)"), Some(true));
        assert_eq!(name_says_muted("Mute (Ctrl+Shift+M)"), Some(false));
        assert_eq!(name_says_muted("Activer le micro (Ctrl+Maj+M)"), Some(true));
        assert_eq!(name_says_muted("Désactiver le micro (Ctrl+Maj+M)"), Some(false));
        assert_eq!(name_says_muted("Caméra"), None);
    }
}
