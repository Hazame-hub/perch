//! Écran : plein écran / présentation (l'encoche se cache), écrans disponibles, luminosité (portables).
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Rectangle d'un écran en pixels physiques (coordonnées du bureau virtuel).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen { pub x: i32, pub y: i32, pub w: i32, pub h: i32, pub primary: bool }

/// Une appli occupe tout l'écran de l'encoche (vidéo, jeu, diaporama) ou Windows est en mode présentation / « ne pas
/// déranger » d'une appli plein écran. Le bureau et l'explorateur ne comptent pas.
pub fn fullscreen() -> bool {
    #[cfg(windows)] { win::fullscreen() }
    #[cfg(not(windows))] { false }
}

/// Écrans, le principal d'abord. Hors Windows : vide.
pub fn screens() -> Vec<Screen> {
    #[cfg(windows)] { win::screens() }
    #[cfg(not(windows))] { Vec::new() }
}

/// Écran sous un point (pixels physiques).
pub fn screen_at(x: i32, y: i32) -> Option<Screen> {
    screens().into_iter().find(|s| x >= s.x && x < s.x + s.w && y >= s.y && y < s.y + s.h)
}

/// Luminosité de l'écran intégré (portables, via WMI). Un fil la relit ~3 fois par seconde.
pub struct Brightness { st: Arc<Mutex<(Option<u8>, Option<Instant>)>> }
impl Brightness {
    pub fn start(wake: impl Fn() + Send + 'static) -> Brightness {
        let st = Arc::new(Mutex::new((None, None)));
        #[cfg(windows)] win::spawn_brightness(st.clone(), wake);
        #[cfg(not(windows))] { let _ = wake; }
        Brightness { st }
    }
    /// 0–100. None = pas d'écran intégré réglable.
    pub fn get(&self) -> Option<u8> { self.st.lock().unwrap().0 }
    /// Dernier changement (jauge à montrer).
    pub fn changed(&self) -> Option<Instant> { self.st.lock().unwrap().1 }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::time::Duration;
    use windows::core::{BSTR, PCWSTR, w};
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, MonitorFromWindow, HDC, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoInitializeSecurity, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE,
        RPC_C_AUTHN_LEVEL_CALL, RPC_C_AUTHN_LEVEL_DEFAULT, RPC_C_IMP_LEVEL_IMPERSONATE,
    };
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::System::Variant::{VariantClear, VariantToUInt32, VARIANT};
    use windows::Win32::System::Wmi::{IEnumWbemClassObject, IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE};
    use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
    use windows::Win32::UI::WindowsAndMessaging::{IsZoomed, GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, MONITORINFOF_PRIMARY};

    // Constantes RPC (fonctionnalité Win32_System_Rpc absente).
    const RPC_C_AUTHN_WINNT: u32 = 10;
    const RPC_C_AUTHZ_NONE: u32 = 0;

    fn monitor_rect(m: HMONITOR) -> Option<(RECT, bool)> {
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        // SAFETY : mi est un MONITORINFO valide avec cbSize renseigné.
        unsafe { GetMonitorInfoW(m, &mut mi) }.as_bool().then_some((mi.rcMonitor, mi.dwFlags & MONITORINFOF_PRIMARY != 0))
    }

    /// Bureau, barre des tâches : jamais « plein écran ».
    fn is_shell(h: HWND) -> bool {
        let mut buf = [0u16; 64];
        // SAFETY : tampon local, longueur passée par la tranche.
        let n = unsafe { GetClassNameW(h, &mut buf) };
        if n <= 0 { return false; }
        let c = String::from_utf16_lossy(&buf[..n as usize]);
        matches!(c.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    }

    pub fn fullscreen() -> bool {
        // SAFETY : appel sans pointeur.
        if let Ok(s) = unsafe { SHQueryUserNotificationState() } {
            if s == QUNS_BUSY || s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_PRESENTATION_MODE { return true; }
        }
        // SAFETY : appels Win32 sur une fenêtre éventuellement disparue : ils échouent proprement.
        unsafe {
            let h = GetForegroundWindow();
            if h.is_invalid() { return false; }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == GetCurrentProcessId() || is_shell(h) { return false; }
            // une fenêtre simplement agrandie (barre des tâches masquée auto) n'est pas du plein écran
            if IsZoomed(h).as_bool() { return false; }
            let mut r = RECT::default();
            if GetWindowRect(h, &mut r).is_err() { return false; }
            let Some((m, _)) = monitor_rect(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)) else { return false };
            r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
        }
    }

    unsafe extern "system" fn enum_cb(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> windows::core::BOOL {
        // SAFETY : data pointe le Vec de screens(), vivant pendant EnumDisplayMonitors.
        let v = unsafe { &mut *(data.0 as *mut Vec<Screen>) };
        if let Some((r, primary)) = monitor_rect(m) {
            v.push(Screen { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top, primary });
        }
        true.into()
    }

    pub fn screens() -> Vec<Screen> {
        let mut v: Vec<Screen> = Vec::new();
        // SAFETY : rappel synchrone, &mut v reste valide pendant l'appel.
        let _ = unsafe { EnumDisplayMonitors(None, None, Some(enum_cb), LPARAM(&mut v as *mut _ as isize)) };
        v.sort_by_key(|s| !s.primary); // principal d'abord (tri stable)
        v
    }

    /// Connexion à ROOT\WMI, blanket réglé.
    fn connect() -> windows::core::Result<IWbemServices> {
        // SAFETY : COM initialisé (MTA) sur ce fil ; objets système.
        unsafe {
            // RPC_E_TOO_LATE : sécurité déjà fixée par le processus ; autre échec : on tente quand même.
            let _ = CoInitializeSecurity(None, -1, None, None, RPC_C_AUTHN_LEVEL_DEFAULT, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE, None);
            let loc: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
            let e = BSTR::new();
            let svc = loc.ConnectServer(&BSTR::from("ROOT\\WMI"), &e, &e, &e, 0, &e, None)?;
            CoSetProxyBlanket(&svc, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, PCWSTR::null(), RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE)?;
            Ok(svc)
        }
    }

    /// Luminosité courante du premier écran intégré.
    fn read(svc: &IWbemServices) -> Option<u8> {
        // SAFETY : svc valide ; VARIANT local libéré par VariantClear.
        unsafe {
            let en: IEnumWbemClassObject = svc
                .ExecQuery(&BSTR::from("WQL"), &BSTR::from("SELECT CurrentBrightness FROM WmiMonitorBrightness"), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)
                .ok()?;
            let mut objs: [Option<IWbemClassObject>; 1] = [None];
            let mut n = 0u32;
            if en.Next(WBEM_INFINITE, &mut objs, &mut n).is_err() || n == 0 { return None; }
            let obj = objs[0].take()?;
            let mut v = VARIANT::default();
            obj.Get(w!("CurrentBrightness"), 0, &mut v, None, None).ok()?;
            let b = VariantToUInt32(&v).ok();
            let _ = VariantClear(&mut v);
            b.map(|b| b.min(100) as u8)
        }
    }

    pub fn spawn_brightness(st: Arc<Mutex<(Option<u8>, Option<Instant>)>>, wake: impl Fn() + Send + 'static) {
        let _ = std::thread::Builder::new().name("perch-brightness".into()).spawn(move || {
            // SAFETY : initialisation COM du fil.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let Ok(svc) = connect() else { return };
            let Some(mut last) = read(&svc) else { return }; // pas d'écran intégré : fil terminé
            if let Ok(mut g) = st.lock() { g.0 = Some(last); }
            // Seuls les changements faits par l'utilisateur montrent la jauge : touches de luminosité ou curseur
            // (un geste clavier/souris vient d'avoir lieu), ou un saut net et isolé (touches gérées par le firmware).
            // La luminosité adaptative et celle qui suit le contenu bougent par petites rampes répétées : ignorées.
            let mut burst: Option<(u8, Instant, u32, bool, bool)> = None; // (départ, début, nb de pas, geste récent, calme avant)
            let mut quiet_since = Instant::now();
            loop {
                std::thread::sleep(Duration::from_millis(200));
                let Some(b) = read(&svc) else { continue };
                if b != last {
                    let input = crate::ui::sys::idle_ms() < 1500;
                    let calm = quiet_since.elapsed() >= Duration::from_secs(3);
                    let e = burst.get_or_insert((last, Instant::now(), 0, input && calm, calm));
                    e.2 += 1;
                    last = b;
                    if let Ok(mut g) = st.lock() {
                        g.0 = Some(b);
                        // geste de l'utilisateur : la jauge suit tout de suite
                        if e.3 { g.1 = Some(Instant::now()); }
                    }
                    wake();
                } else if let Some((from, t0, steps, by_user, calm)) = burst {
                    // rafale terminée (stable depuis 600 ms) : un seul saut net = touche du clavier
                    if t0.elapsed() >= Duration::from_millis(600) {
                        let jump = (b as i32 - from as i32).abs();
                        if !by_user && calm && steps <= 2 && jump >= 5 && t0.elapsed() < Duration::from_millis(1500) {
                            if let Ok(mut g) = st.lock() { g.1 = Some(Instant::now()); }
                            wake();
                        }
                        burst = None;
                        quiet_since = Instant::now();
                    }
                }
                if burst.is_some() { quiet_since = Instant::now(); }
            }
        });
    }
}
