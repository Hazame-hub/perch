//! Découpe de la fenêtre à la forme de l'encoche (Windows).
//!
//! Plutôt que de compter sur la transparence par pixel (qui, selon le pilote graphique, peut
//! laisser un grand rectangle blanc), la fenêtre est opaque et Windows n'en garde que la forme
//! noire : tout ce qui est autour n'existe pas, les clics y passent aux fenêtres dessous.

use eframe::egui::Rect;
use std::f32::consts::FRAC_PI_2;

/// Contour de l'encoche en pixels physiques : oreille gauche, côté gauche, arrondis du bas,
/// côté droit, oreille droite. Mêmes courbes que le dessin.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn outline(r: Rect, ear: f32, rad: f32, ppp: f32) -> Vec<(i32, i32)> {
    let e = ear.min(r.height() * 0.5);
    let rad = rad.min(r.height() - e).min(r.width() / 2.0).max(0.0);
    let n = 10;
    let mut pts: Vec<(f32, f32)> = Vec::new();
    // oreille gauche : de (left - e, top) à (left, top + e), concave
    for i in 0..=n {
        let a = FRAC_PI_2 * (1.0 - i as f32 / n as f32);
        pts.push((r.left() - e + e * a.cos(), r.top() + e - e * a.sin()));
    }
    // arrondi bas gauche
    for i in 0..=n {
        let a = FRAC_PI_2 * i as f32 / n as f32;
        pts.push((r.left() + rad - rad * a.cos(), r.bottom() - rad + rad * a.sin()));
    }
    // arrondi bas droit
    for i in 0..=n {
        let a = FRAC_PI_2 * (1.0 - i as f32 / n as f32);
        pts.push((r.right() - rad + rad * a.cos(), r.bottom() - rad + rad * a.sin()));
    }
    // oreille droite : de (right, top + e) à (right + e, top)
    for i in 0..=n {
        let a = FRAC_PI_2 * i as f32 / n as f32;
        pts.push((r.right() + e - e * a.cos(), r.top() + e - e * a.sin()));
    }
    let mut out: Vec<(i32, i32)> = Vec::with_capacity(pts.len());
    for (x, y) in pts {
        let p = ((x * ppp).round() as i32, (y * ppp).round() as i32);
        if out.last() != Some(&p) { out.push(p); }
    }
    out
}

#[cfg(windows)]
pub fn hwnd(frame: &eframe::Frame) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match frame.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}
#[cfg(not(windows))]
pub fn hwnd(_: &eframe::Frame) -> Option<isize> { None }

/// Applique la région si le contour a changé ; renvoie le contour appliqué.
#[cfg(windows)]
pub fn apply(hwnd: isize, r: Rect, ear: f32, rad: f32, ppp: f32, last: Vec<(i32, i32)>) -> Vec<(i32, i32)> {
    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::Graphics::Gdi::{CreatePolygonRgn, SetWindowRgn, WINDING};
    let pts = outline(r, ear, rad, ppp);
    if pts == last { return last; }
    let poly: Vec<POINT> = pts.iter().map(|&(x, y)| POINT { x, y }).collect();
    unsafe {
        let rgn = CreatePolygonRgn(&poly, WINDING);
        if rgn.is_invalid() { return last; }
        // le système devient propriétaire de la région : on ne la libère pas
        if SetWindowRgn(HWND(hwnd as *mut _), Some(rgn), true) == 0 { return last; }
    }
    pts
}
/// Cache l'encoche sans déplacer la fenêtre : région vide (rien d'affiché, aucun clic intercepté).
#[cfg(windows)]
pub fn hide(hwnd: isize, last: Vec<(i32, i32)>) -> Vec<(i32, i32)> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
    let empty = vec![(i32::MIN, i32::MIN)];
    if last == empty { return last; }
    unsafe {
        let rgn = CreateRectRgn(0, 0, 0, 0);
        if rgn.is_invalid() || SetWindowRgn(HWND(hwnd as *mut _), Some(rgn), true) == 0 { return last; }
    }
    empty
}
#[cfg(not(windows))]
pub fn hide(_: isize, last: Vec<(i32, i32)>) -> Vec<(i32, i32)> { last }

#[cfg(not(windows))]
pub fn apply(_: isize, _: Rect, _: f32, _: f32, _: f32, last: Vec<(i32, i32)>) -> Vec<(i32, i32)> { last }

/// Une seule Perch à la fois : une deuxième instance s'arrête tout de suite.
#[cfg(windows)]
pub fn first_instance() -> bool {
    use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::w;
    // après une mise à jour, l'ancienne version est en train de se fermer : on l'attend (10 s au plus)
    let tries = if std::env::args().any(|a| a == "--updated") { 40 } else { 1 };
    for i in 0..tries {
        if i > 0 { std::thread::sleep(std::time::Duration::from_millis(250)); }
        unsafe {
            match CreateMutexW(None, true, w!("Local\\PerchNotchSingleInstance")) {
                // le handle reste ouvert jusqu'à la fin du processus
                Ok(h) => {
                    if GetLastError() != ERROR_ALREADY_EXISTS { return true; }
                    let _ = CloseHandle(h);
                }
                Err(_) => return true,
            }
        }
    }
    false
}
#[cfg(not(windows))]
pub fn first_instance() -> bool { true }

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    #[test]
    fn contour_ferme_et_symetrique() {
        let r = Rect::from_min_size(pos2(100.0, 0.0), vec2(220.0, 34.0));
        let pts = outline(r, 12.0, 14.0, 1.25);
        assert_eq!(pts.first(), Some(&(110, 0)));
        assert_eq!(pts.last(), Some(&(415, 0)));
        let max_y = pts.iter().map(|p| p.1).max().unwrap();
        assert_eq!(max_y, 43); // 34 × 1.25 arrondi
        assert!(pts.iter().all(|&(x, y)| x >= 110 && x <= 415 && y >= 0));
    }
}
