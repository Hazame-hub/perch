//! Appareils qui se branchent : genre deviné d'après le nom (souris, clavier, écouteurs…) et, sous Windows,
//! souris et claviers USB vus par Raw Input (compte des périphériques, relu toutes les 2 s).
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Mouse, Keyboard, Buds, Headphones, Speaker, Phone, Gamepad, Watch, Pen, Other }

/// Genre d'un appareil d'après son nom (« MX Master 3 », « AirPods Pro », « K380 Keyboard »…).
pub fn kind(name: &str) -> Kind {
    let n = name.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| n.contains(x));
    if has(&["airpods max"]) { return Kind::Headphones; }
    if has(&["watch", "montre", "fitbit", "garmin"]) { return Kind::Watch; }
    if has(&["airpods", "buds", "earbud", "écouteur", "ecouteur", "wf-", "beats fit", "beats studio buds", "pixel buds", "jabra elite"]) { return Kind::Buds; }
    if has(&["mouse", "souris", "mx master", "mx anywhere", "trackpad", "trackball", "magic mouse", "m720", "m590", "pebble"]) { return Kind::Mouse; }
    if has(&["keyboard", "clavier", "keys", "k380", "k780", "mx mechanical", "magic keyboard", "keychron"]) { return Kind::Keyboard; }
    if has(&["headphone", "headset", "casque", "wh-", "bose qc", "quietcomfort", "airpods max", "evolve", "h800"]) { return Kind::Headphones; }
    if has(&["speaker", "enceinte", "jbl", "soundlink", "boom", "sonos", "soundcore"]) { return Kind::Speaker; }
    if has(&["iphone", "galaxy", "pixel", "phone", "téléphone", "telephone", "xiaomi", "oneplus"]) { return Kind::Phone; }
    if has(&["controller", "manette", "xbox", "dualsense", "dualshock", "gamepad", "joy-con"]) { return Kind::Gamepad; }
    if has(&["stylet", "stylus", "surface pen"]) || n.split_whitespace().any(|w| w == "pen") { return Kind::Pen; }
    Kind::Other
}

/// Libellé français du genre (« Souris connectée »).
pub fn label(k: Kind) -> &'static str {
    match k {
        Kind::Mouse => "Souris", Kind::Keyboard => "Clavier", Kind::Buds => "Écouteurs", Kind::Headphones => "Casque",
        Kind::Speaker => "Enceinte", Kind::Phone => "Téléphone", Kind::Gamepad => "Manette", Kind::Watch => "Montre", Kind::Pen => "Stylet", Kind::Other => "Appareil",
    }
}

/// Souris / claviers USB (ou dongle) branchés : événements (genre, branché ?).
pub struct Hid { ev: Arc<Mutex<Vec<(Kind, bool)>>>, stop: Arc<AtomicBool> }
impl Hid {
    pub fn start(wake: impl Fn() + Send + 'static) -> Hid {
        let h = Hid { ev: Default::default(), stop: Default::default() };
        #[cfg(windows)] win::spawn(h.ev.clone(), h.stop.clone(), wake);
        #[cfg(not(windows))] { let _ = wake; }
        h
    }
    pub fn take(&self) -> Vec<(Kind, bool)> { std::mem::take(&mut self.ev.lock().unwrap()) }
}
impl Drop for Hid { fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); } }

#[cfg(windows)]
mod win {
    use super::*;
    use std::time::Duration;
    use windows_sys::Win32::UI::Input::{GetRawInputDeviceList, RAWINPUTDEVICELIST, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE};

    fn counts() -> Option<(usize, usize)> {
        let mut n: u32 = 0;
        let sz = std::mem::size_of::<RAWINPUTDEVICELIST>() as u32;
        // SAFETY : premier appel pour la taille, second avec un tampon de cette taille.
        unsafe {
            if GetRawInputDeviceList(std::ptr::null_mut(), &mut n, sz) == u32::MAX { return None; }
            let mut v: Vec<RAWINPUTDEVICELIST> = vec![std::mem::zeroed(); n as usize + 4];
            let mut cap = v.len() as u32;
            let got = GetRawInputDeviceList(v.as_mut_ptr(), &mut cap, sz);
            if got == u32::MAX { return None; }
            v.truncate(got as usize);
            Some((v.iter().filter(|d| d.dwType == RIM_TYPEMOUSE).count(), v.iter().filter(|d| d.dwType == RIM_TYPEKEYBOARD).count()))
        }
    }

    pub fn spawn(ev: Arc<Mutex<Vec<(Kind, bool)>>>, stop: Arc<AtomicBool>, wake: impl Fn() + Send + 'static) {
        let _ = std::thread::Builder::new().name("perch-hid".into()).spawn(move || {
            let mut last = counts();
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_secs(2));
                let now = counts();
                if let (Some((m0, k0)), Some((m1, k1))) = (last, now) {
                    let mut e = Vec::new();
                    if m1 != m0 { e.push((Kind::Mouse, m1 > m0)); }
                    if k1 != k0 { e.push((Kind::Keyboard, k1 > k0)); }
                    if !e.is_empty() { ev.lock().unwrap().extend(e); wake(); }
                }
                last = now.or(last);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn genres() {
        assert_eq!(kind("AirPods Pro de Hamza"), Kind::Buds);
        assert_eq!(kind("AirPods Max"), Kind::Headphones);
        assert_eq!(kind("OpenRun Pro"), Kind::Other);
        assert_eq!(kind("MX Master 3S"), Kind::Mouse);
        assert_eq!(kind("Keychron K2"), Kind::Keyboard);
        assert_eq!(kind("WH-1000XM5"), Kind::Headphones);
        assert_eq!(kind("JBL Flip 6"), Kind::Speaker);
        assert_eq!(kind("Xbox Wireless Controller"), Kind::Gamepad);
        assert_eq!(kind("Galaxy Watch6"), Kind::Watch);
        assert_eq!(kind("Truc inconnu"), Kind::Other);
    }
}
