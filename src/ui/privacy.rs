//! Micro et caméra utilisés en ce moment, et par quelles applis (registre CapabilityAccessManager de Windows,
//! le même qui alimente l'icône micro de la barre des tâches). Lecture seule, rapide : appelée ~1 fois par seconde.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    /// Applis qui utilisent le micro (nom lisible : « Teams », « chrome »…).
    pub mic: Vec<String>,
    pub cam: Vec<String>,
}

/// État actuel. Hors Windows : rien.
pub fn usage() -> Usage {
    #[cfg(windows)] { win::usage() }
    #[cfg(not(windows))] { Usage::default() }
}

/// Nom lisible d'une clé de registre : « MSTeams_8wekyb3d8bbwe » → « Teams »,
/// « C:#Program Files#Google#Chrome#Application#chrome.exe » → « chrome ».
#[cfg_attr(not(windows), allow(dead_code))]
pub fn app_name(key: &str) -> String {
    let last = key.rsplit('#').next().unwrap_or(key);
    let base = last.strip_suffix(".exe").or_else(|| last.strip_suffix(".EXE")).unwrap_or(last);
    let base = base.split('_').next().unwrap_or(base);
    let base = base.strip_prefix("MS").filter(|r| r.starts_with(char::is_uppercase)).unwrap_or(base);
    let base = base.rsplit('.').next().unwrap_or(base);
    base.to_string()
}

#[cfg(windows)]
mod win {
    use super::*;
    use windows::core::{w, PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_QWORD, REG_VALUE_TYPE,
    };

    /// Clé ouverte, refermée à la sortie.
    struct Key(HKEY);
    impl Drop for Key {
        fn drop(&mut self) { unsafe { let _ = RegCloseKey(self.0); } }
    }

    fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }

    fn open(parent: HKEY, sub: PCWSTR) -> Option<Key> {
        let mut k = HKEY::default();
        // SAFETY : sous-clé terminée par 0, k reçoit la clé.
        (unsafe { RegOpenKeyExW(parent, sub, None, KEY_READ, &mut k) } == ERROR_SUCCESS).then_some(Key(k))
    }

    /// Noms des sous-clés directes.
    fn subkeys(k: &Key) -> Vec<String> {
        let mut out = Vec::new();
        let mut buf = [0u16; 512];
        for i in 0.. {
            let mut len = buf.len() as u32;
            // SAFETY : tampon de `len` caractères ; en retour, len = longueur sans le 0.
            let r = unsafe { RegEnumKeyExW(k.0, i, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None) };
            if r != ERROR_SUCCESS { break; } // ERROR_NO_MORE_ITEMS (ou nom trop long : on s'arrête)
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        out
    }

    fn qword(k: &Key, name: PCWSTR) -> u64 {
        let mut v = 0u64;
        let mut ty = REG_VALUE_TYPE::default();
        let mut len = size_of::<u64>() as u32;
        // SAFETY : tampon de 8 octets annoncé par len.
        let r = unsafe { RegQueryValueExW(k.0, name, None, Some(&mut ty), Some(&mut v as *mut u64 as *mut u8), Some(&mut len)) };
        if r == ERROR_SUCCESS && ty == REG_QWORD && len == 8 { v } else { 0 }
    }

    fn in_use(parent: &Key, name: &str) -> bool {
        let n = wide(name);
        let Some(k) = open(parent.0, PCWSTR(n.as_ptr())) else { return false };
        qword(&k, w!("LastUsedTimeStop")) == 0 && qword(&k, w!("LastUsedTimeStart")) > 0
    }

    /// Applis qui utilisent le périphérique `dev` (microphone, webcam).
    fn using(dev: PCWSTR) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let Some(root) = open(HKEY_CURRENT_USER, w!(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore")) else { return out };
        let Some(store) = open(root.0, dev) else { return out };
        let mut push = |key: &str| {
            let n = app_name(key);
            if !n.is_empty() && !out.contains(&n) { out.push(n); }
        };
        for sub in subkeys(&store) {
            if sub.eq_ignore_ascii_case("NonPackaged") {
                let Some(np) = open(store.0, w!("NonPackaged")) else { continue };
                for app in subkeys(&np) { if in_use(&np, &app) { push(&app); } }
            } else if in_use(&store, &sub) {
                push(&sub);
            }
        }
        out
    }

    pub fn usage() -> Usage { Usage { mic: using(w!("microphone")), cam: using(w!("webcam")) } }
}

#[cfg(test)]
mod tests {
    #[test]
    fn noms_lisibles() {
        use super::app_name;
        assert_eq!(app_name("MSTeams_8wekyb3d8bbwe"), "Teams");
        assert_eq!(app_name("C:#Program Files#Google#Chrome#Application#chrome.exe"), "chrome");
        assert_eq!(app_name("Microsoft.WindowsCamera_8wekyb3d8bbwe"), "WindowsCamera");
    }
}
