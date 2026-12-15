//! Petits accès système : titre de la fenêtre active, cartes VPN, carillon, dossiers de captures, test d'un serveur.
use std::path::PathBuf;
use std::time::Duration;

/// Titre de la fenêtre au premier plan (pour y repérer une clé Jira).
#[cfg(windows)]
pub fn foreground_title() -> Option<String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};
    unsafe {
        let h = GetForegroundWindow();
        if h.is_null() { return None; }
        let mut buf = [0u16; 512];
        let n = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
        (n > 0).then(|| String::from_utf16_lossy(&buf[..n as usize]))
    }
}
#[cfg(not(windows))]
pub fn foreground_title() -> Option<String> { std::env::var("PERCH_FAKE_TITLE").ok() }

/// Mots qui désignent une carte réseau de VPN (AnyConnect, GlobalProtect, Fortinet, WireGuard, OpenVPN…).
#[cfg_attr(not(windows), allow(dead_code))]
const VPN_WORDS: [&str; 16] = ["vpn", "anyconnect", "globalprotect", "pangp", "fortinet", "forticlient", "wireguard", "openvpn", "tap-windows",
    "juniper", "pulse secure", "ivanti", "zscaler", "check point", "f5 ", "netextender"];

#[cfg_attr(not(windows), allow(dead_code))]
pub fn is_vpn_name(s: &str) -> bool { let s = s.to_lowercase(); VPN_WORDS.iter().any(|w| s.contains(w)) }

/// Noms des cartes VPN connectées (vide = aucun VPN).
#[cfg(windows)]
pub fn vpn_adapters() -> Vec<String> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, IF_TYPE_PPP, IP_ADAPTER_ADDRESSES_LH};
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    let wide = |p: *mut u16| -> String {
        if p.is_null() { return String::new(); }
        unsafe { let mut n = 0; while *p.add(n) != 0 { n += 1; } String::from_utf16_lossy(std::slice::from_raw_parts(p, n)) }
    };
    let mut out = Vec::new();
    unsafe {
        let mut size: u32 = 32 * 1024;
        for _ in 0..3 {
            let mut buf = vec![0u64; size as usize / 8 + 1];
            let first = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
            let r = GetAdaptersAddresses(0, GAA_FLAG_SKIP_ANYCAST, std::ptr::null(), first, &mut size);
            if r == 111 { continue; } // ERROR_BUFFER_OVERFLOW : `size` a la bonne taille, on recommence
            if r != 0 { return out; }
            let mut a = first;
            while !a.is_null() {
                let x = &*a;
                let (desc, name) = (wide(x.Description), wide(x.FriendlyName));
                if x.OperStatus == IfOperStatusUp && (x.IfType == IF_TYPE_PPP || is_vpn_name(&desc) || is_vpn_name(&name)) { out.push(name); }
                a = x.Next;
            }
            return out;
        }
    }
    out
}
#[cfg(not(windows))]
pub fn vpn_adapters() -> Vec<String> { std::env::var("PERCH_FAKE_VPN").ok().into_iter().collect() }

/// Le serveur répond-il (connexion TCP en moins de 3 s) ? « hôte:port », port 22 par défaut.
pub fn reachable(spec: &str) -> Result<(), String> {
    use std::net::{TcpStream, ToSocketAddrs};
    let spec = spec.trim();
    let target = if spec.rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().is_ok()) { spec.to_string() } else { format!("{spec}:22") };
    let addrs: Vec<_> = target.to_socket_addrs().map_err(|_| "nom introuvable (DNS)".to_string())?.collect();
    if addrs.is_empty() { return Err("nom introuvable (DNS)".into()); }
    for a in &addrs { if TcpStream::connect_timeout(a, Duration::from_secs(3)).is_ok() { return Ok(()); } }
    Err("pas de réponse (VPN, pare-feu ou serveur éteint)".into())
}

/// Carillon doux de deux notes (≈ 0,9 s), joué sans bloquer.
pub fn chime() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
        let w = wav();
        PlaySoundW(w.as_ptr() as *const u16, std::ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

/// WAV 16 bits mono : mi puis si, attaque douce et extinction exponentielle (gardé en mémoire : lecture asynchrone).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn wav() -> &'static [u8] {
    static W: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    W.get_or_init(|| {
        let rate = 22_050u32;
        let n = (rate as f32 * 0.95) as usize;
        let mut pcm = Vec::with_capacity(n * 2);
        for i in 0..n {
            let t = i as f32 / rate as f32;
            let note = |f: f32, at: f32| -> f32 {
                let u = t - at;
                if u < 0.0 { return 0.0; }
                let env = (u / 0.012).min(1.0) * (-u * 5.5).exp();
                env * ((std::f32::consts::TAU * f * u).sin() + 0.25 * (std::f32::consts::TAU * 2.0 * f * u).sin())
            };
            let v = 0.22 * (note(1318.5, 0.0) + note(987.8, 0.16));
            pcm.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32_000.0) as i16).to_le_bytes());
        }
        let mut w = Vec::with_capacity(44 + pcm.len());
        w.extend_from_slice(b"RIFF");
        w.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
        w.extend_from_slice(b"WAVEfmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&rate.to_le_bytes());
        w.extend_from_slice(&(rate * 2).to_le_bytes());
        w.extend_from_slice(&2u16.to_le_bytes());
        w.extend_from_slice(&16u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        w.extend_from_slice(&pcm);
        w
    })
}

/// Dossiers où Windows enregistre les captures (Outil Capture d'écran, Impr. écran), OneDrive compris.
pub fn screenshot_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from) {
        v.push(home.join("Pictures").join("Screenshots"));
        v.push(home.join("Images").join("Captures d’écran"));
        v.push(home.join("Pictures").join("Captures d’écran"));
    }
    if let Some(od) = std::env::var_os("OneDrive").map(PathBuf::from) {
        v.push(od.join("Pictures").join("Screenshots"));
        v.push(od.join("Images").join("Captures d’écran"));
    }
    v.retain(|d| d.is_dir());
    v
}

/// Ouvre les réglages « Ne pas déranger » de Windows.
pub fn open_quiet_settings() { super::sys::open_url("ms-settings:quiethours"); }

/// « Ne pas déranger » de Windows, allumé ou éteint. Il n'y a pas d'API publique : on publie l'état
/// WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED (0 = éteint, 1 = priorité seulement) comme le fait Windows lui-même.
/// Sans effet (et sans erreur visible) si une version de Windows l'ignore.
pub fn set_windows_dnd(on: bool) -> bool {
    #[cfg(windows)] {
        use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
        use windows::core::{s, w};
        type Update = unsafe extern "system" fn(*const u64, *const core::ffi::c_void, u32, *const core::ffi::c_void, *const core::ffi::c_void, u32, u32) -> i32;
        const STATE: u64 = 0x0D83_063E_A3BF_1C75;
        unsafe {
            let Ok(ntdll) = GetModuleHandleW(w!("ntdll.dll")) else { return false };
            let Some(f) = GetProcAddress(ntdll, s!("NtUpdateWnfStateData")) else { return false };
            let f: Update = std::mem::transmute(f);
            let v: u32 = if on { 1 } else { 0 };
            f(&STATE, &v as *const u32 as *const _, 4, std::ptr::null(), std::ptr::null(), 0, 0) >= 0
        }
    }
    #[cfg(not(windows))] { let _ = on; false }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vpn_et_carillon() {
        assert!(is_vpn_name("Cisco AnyConnect Secure Mobility Client Virtual Miniport Adapter"));
        assert!(is_vpn_name("PANGP Virtual Ethernet Adapter"));
        assert!(!is_vpn_name("Intel(R) Wi-Fi 6 AX201"));
        let w = wav();
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(w.len(), 44 + (22_050.0f32 * 0.95) as usize * 2);
        assert!(reachable("nom.invalide.example:22").is_err());
    }
}
