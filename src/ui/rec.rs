//! Enregistrement de l'écran en vidéo (MP4, H.264 par Media Foundation, intégré à Windows) ou en GIF animé.
//! Capture GDI (BitBlt de l'écran, pointeur de la souris redessiné), un fil capture et un fil encode : si l'encodeur
//! prend du retard, des images sont sautées plutôt que de tout ralentir. Rien n'est envoyé nulle part : le fichier
//! est écrit dans Vidéos\Perch.
//! Choix de la zone : un voile sur tout l'écran ; survoler surligne une fenêtre (clic = cette fenêtre), glisser
//! dessine une zone, Entrée = l'écran entier sous la souris, Échap ou clic droit = annuler.
use perch::worklog::rec::{self, Format};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Zone à enregistrer, en pixels physiques de l'écran virtuel. `window` : la fenêtre suivie (elle peut bouger).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area { pub x: i32, pub y: i32, pub w: i32, pub h: i32, pub window: Option<isize> }

impl Area {
    pub fn label(&self) -> String { format!("{} × {}", self.w, self.h) }
}

#[derive(Clone, Debug)]
pub enum Phase { Recording, Saving, Done(Result<PathBuf, String>) }

#[derive(Clone, Debug)]
pub struct Status { pub phase: Phase, pub frames: u64, pub dropped: u64 }

/// Un enregistrement en cours (ou qui se termine).
pub struct Recorder {
    stop: Arc<AtomicBool>,
    pub status: Arc<Mutex<Status>>,
    pub started: Instant,
    pub fmt: Format,
    pub area: Area,
    outline: Option<Outline>,
}

impl Recorder {
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.outline.take();
    }
    pub fn stopping(&self) -> bool { self.stop.load(Ordering::SeqCst) }
    pub fn phase(&self) -> Phase { self.status.lock().unwrap().phase.clone() }
    pub fn secs(&self) -> u64 { self.started.elapsed().as_secs() }
}

impl Drop for Recorder {
    fn drop(&mut self) { self.stop.store(true, Ordering::SeqCst); }
}

struct Frame { t_ms: u64, px: Vec<u8> }

/// Lance l'enregistrement de `area` dans `path`. `gif_w` : largeur maximale d'un GIF.
pub fn start(area: Area, fmt: Format, path: PathBuf, cursor: bool, gif_w: u32, wake: impl Fn() + Send + Sync + 'static) -> Recorder {
    let stop = Arc::new(AtomicBool::new(false));
    let status = Arc::new(Mutex::new(Status { phase: Phase::Recording, frames: 0, dropped: 0 }));
    let wake = Arc::new(wake);
    let outline = if area.window.is_some() || !is_whole_monitor(&area) { Some(Outline::show(area)) } else { None };
    let outline_pos = outline.as_ref().map(|o| o.pos.clone());
    let (s2, st2, w2, p2) = (stop.clone(), status.clone(), wake.clone(), path);
    let _ = std::thread::Builder::new().name("perch-rec".into()).spawn(move || {
        let r = run(area, fmt, &p2, cursor, gif_w, &s2, &st2, outline_pos);
        if r.is_err() { let _ = std::fs::remove_file(&p2); }
        st2.lock().unwrap().phase = Phase::Done(r.map(|_| p2.clone()));
        w2();
    });
    Recorder { stop, status, started: Instant::now(), fmt, area, outline }
}

/// Capture dans ce fil, encodage dans un autre.
fn run(area: Area, fmt: Format, path: &std::path::Path, cursor: bool, gif_w: u32, stop: &AtomicBool, status: &Mutex<Status>,
       outline: Option<Arc<Mutex<Option<Area>>>>) -> Result<(), String> {
    if let Some(d) = path.parent() { std::fs::create_dir_all(d).map_err(|e| format!("{} : {e}", d.display()))?; }
    let mut grab = Grabber::new(area, cursor)?;
    let (w, h) = (grab.w as u32, grab.h as u32);
    let (ow, oh) = rec::out_size(fmt, w, h, gif_w);
    let fps = fmt.fps();
    let (tx, rx) = mpsc::sync_channel::<Frame>(3);
    let p = path.to_path_buf();
    let enc = std::thread::Builder::new().name("perch-rec-enc".into()).spawn(move || -> Result<(), String> {
        let mut last = 0u64;
        match fmt {
            Format::Gif => {
                let mut g = rec::GifWriter::create(&p, ow, oh)?;
                let mut rgba = Vec::new();
                for f in rx { rec::scale_bgra_to_rgba(&f.px, w, h, w as usize * 4, ow, oh, &mut rgba); g.push(&rgba, f.t_ms)?; last = f.t_ms; }
                g.finish(last + 1000 / fps as u64)
            }
            Format::Mp4 => {
                let mut v = Mp4::create(&p, ow, oh, fps)?;
                let mut small = Vec::new();
                for f in rx {
                    if (ow, oh) == (w, h) { v.push(&f.px, w as usize * 4, f.t_ms)?; }
                    else {
                        // rare : écran plus large que 3840 px, ou dimension impaire (on rogne d'un pixel)
                        crop_or_scale(&f.px, w, h, ow, oh, &mut small);
                        v.push(&small, ow as usize * 4, f.t_ms)?;
                    }
                    last = f.t_ms;
                }
                let _ = last;
                v.finish()
            }
        }
    }).map_err(|e| e.to_string())?;

    let t0 = Instant::now();
    let step = Duration::from_micros(1_000_000 / fps as u64);
    let mut next = t0;
    let max = Duration::from_secs(fmt.max_secs());
    let mut failed = None;
    while !stop.load(Ordering::SeqCst) && t0.elapsed() < max {
        let now = Instant::now();
        if now < next { std::thread::sleep(next - now); continue; }
        next += step;
        if next < Instant::now() { next = Instant::now() + step; } // très en retard : on repart du présent
        match grab.grab() {
            Ok(Some(px)) => {
                let f = Frame { t_ms: t0.elapsed().as_millis() as u64, px };
                match tx.try_send(f) {
                    Ok(()) => status.lock().unwrap().frames += 1,
                    Err(mpsc::TrySendError::Full(_)) => status.lock().unwrap().dropped += 1,
                    Err(mpsc::TrySendError::Disconnected(_)) => break, // l'encodeur s'est arrêté (erreur, voir plus bas)
                }
                if let (Some(o), Some(a)) = (&outline, grab.moved.take()) { *o.lock().unwrap() = Some(a); }
            }
            Ok(None) => { failed = Some("la fenêtre a été fermée".to_string()); break; }
            Err(e) => { failed = Some(e); break; }
        }
    }
    drop(tx);
    status.lock().unwrap().phase = Phase::Saving;
    let r = enc.join().map_err(|_| "l'encodeur s'est arrêté".to_string())?;
    match (r, failed) {
        (Err(e), _) => Err(e),
        // la fenêtre suivie s'est fermée : on garde ce qui a été enregistré
        (Ok(()), Some(e)) if status.lock().unwrap().frames == 0 => Err(e),
        (Ok(()), _) => Ok(()),
    }
}

fn crop_or_scale(src: &[u8], w: u32, h: u32, ow: u32, oh: u32, out: &mut Vec<u8>) {
    if ow <= w && oh <= h && w - ow <= 1 && h - oh <= 1 {
        out.clear();
        for y in 0..oh as usize { out.extend_from_slice(&src[y * w as usize * 4..(y * w as usize + ow as usize) * 4]); }
    } else {
        // réduction : on passe par RGBA puis on remet en BGRA
        rec::scale_bgra_to_rgba(src, w, h, w as usize * 4, ow, oh, out);
        for p in out.chunks_exact_mut(4) { p.swap(0, 2); }
    }
}

fn is_whole_monitor(a: &Area) -> bool { monitor_at(a.x + a.w / 2, a.y + a.h / 2).is_some_and(|m| m == (a.x, a.y, a.w, a.h)) }

/// Dossier Vidéos de l'utilisateur (redirigé vers OneDrive le cas échéant).
pub fn videos_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::Shell::{FOLDERID_Videos, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
        let p = SHGetKnownFolderPath(&FOLDERID_Videos, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
    #[cfg(not(windows))]
    { None }
}

/// Écran (x, y, l, h) sous ce point.
pub fn monitor_at(x: i32, y: i32) -> Option<(i32, i32, i32, i32)> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(m, &mut mi).as_bool() { return None; }
        let r = mi.rcMonitor;
        Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
    #[cfg(not(windows))]
    { let _ = (x, y); Some((0, 0, 1280, 720)) }
}

/// L'écran entier sous la souris.
pub fn screen_under_cursor() -> Option<Area> {
    let (x, y) = cursor_pos();
    monitor_at(x, y).map(|(x, y, w, h)| Area { x, y, w, h, window: None })
}

fn cursor_pos() -> (i32, i32) {
    #[cfg(windows)]
    unsafe {
        let mut p = windows::Win32::Foundation::POINT::default();
        let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p);
        (p.x, p.y)
    }
    #[cfg(not(windows))]
    { (0, 0) }
}

/// Retire (ou remet) la fenêtre de Perch des captures d'écran : l'encoche et sa pastille rouge n'apparaissent pas
/// dans la vidéo. Windows 10 2004 et plus ; sans effet ailleurs.
pub fn exclude_from_capture(hwnd: Option<isize>, on: bool) {
    #[cfg(windows)]
    if let Some(h) = hwnd {
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WINDOW_DISPLAY_AFFINITY};
        unsafe { let _ = SetWindowDisplayAffinity(windows::Win32::Foundation::HWND(h as *mut _), WINDOW_DISPLAY_AFFINITY(if on { 0x11 } else { 0 })); }
    }
    #[cfg(not(windows))]
    let _ = (hwnd, on);
}

// ---------- choix de la zone ----------

/// Résultat du choix : None tant que le voile est ouvert, puis Some(None) si annulé.
pub type Pick = Arc<Mutex<Option<Option<Area>>>>;

/// Ouvre le voile de choix (fenêtre, zone ou écran) dans son propre fil.
pub fn pick_area(wake: impl Fn() + Send + 'static) -> Pick {
    let out: Pick = Arc::default();
    let o = out.clone();
    let _ = std::thread::Builder::new().name("perch-rec-pick".into()).spawn(move || {
        #[cfg(windows)] let r = win::pick();
        #[cfg(not(windows))] let r = screen_under_cursor();
        *o.lock().unwrap() = Some(r);
        wake();
    });
    out
}

// ---------- cadre autour de la zone enregistrée ----------

/// Fin cadre rouge autour de ce qui est enregistré (hors de la vidéo), qui suit la fenêtre si elle bouge.
struct Outline { pos: Arc<Mutex<Option<Area>>>, done: Arc<AtomicBool> }

impl Outline {
    fn show(a: Area) -> Outline {
        let pos = Arc::new(Mutex::new(Some(a)));
        let done = Arc::new(AtomicBool::new(false));
        #[cfg(windows)]
        { let (p, d) = (pos.clone(), done.clone()); let _ = std::thread::Builder::new().name("perch-rec-cadre".into()).spawn(move || win::outline(p, d)); }
        Outline { pos, done }
    }
}
impl Drop for Outline {
    fn drop(&mut self) { self.done.store(true, Ordering::SeqCst); }
}

// ---------- capture ----------

#[cfg(not(windows))]
struct Grabber { w: i32, h: i32, n: u32, moved: Option<Area> }
#[cfg(not(windows))]
impl Grabber {
    fn new(a: Area, _cursor: bool) -> Result<Grabber, String> { Ok(Grabber { w: a.w.max(2), h: a.h.max(2), n: 0, moved: None }) }
    /// Hors Windows (tests, démonstrations) : une image de synthèse, un carré qui traverse un dégradé.
    fn grab(&mut self) -> Result<Option<Vec<u8>>, String> {
        let (w, h) = (self.w as usize, self.h as usize);
        let mut v = vec![0u8; w * h * 4];
        let bx = (self.n as usize * 7) % w.max(1);
        for y in 0..h { for x in 0..w {
            let p = &mut v[(y * w + x) * 4..(y * w + x) * 4 + 4];
            let inside = x >= bx && x < bx + w / 8 && y >= h / 3 && y < h / 3 + h / 6;
            if inside { p.copy_from_slice(&[10, 159, 255, 255]); } else { p.copy_from_slice(&[(x * 255 / w) as u8, (y * 255 / h) as u8, 40, 255]); }
        } }
        self.n += 1;
        Ok(Some(v))
    }
}

#[cfg(windows)]
use win::{Grabber, Mp4};

#[cfg(not(windows))]
struct Mp4;
#[cfg(not(windows))]
impl Mp4 {
    fn create(_: &std::path::Path, _: u32, _: u32, _: u32) -> Result<Mp4, String> { Err("vidéo MP4 : Windows seulement".into()) }
    fn push(&mut self, _: &[u8], _: usize, _: u64) -> Result<(), String> { Ok(()) }
    fn finish(self) -> Result<(), String> { Ok(()) }
}

#[cfg(windows)]
mod win {
    use super::{Area, rec};
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::core::BOOL;
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, ReleaseCapture, SetCapture};
    use windows::Win32::UI::WindowsAndMessaging::*;

    // ----- capture GDI -----

    pub struct Grabber { pub w: i32, pub h: i32, area: Area, screen: HDC, mem: HDC, bmp: HBITMAP, old: HGDIOBJ, bits: *mut u8, cursor: bool, pub moved: Option<Area> }
    unsafe impl Send for Grabber {}

    impl Grabber {
        pub fn new(a: Area, cursor: bool) -> Result<Grabber, String> {
            unsafe {
                let screen = GetDC(None);
                if screen.is_invalid() { return Err("écran inaccessible".into()); }
                let mem = CreateCompatibleDC(Some(screen));
                let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: a.w, biHeight: -a.h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
                let mut bits = std::ptr::null_mut();
                let bmp = match CreateDIBSection(Some(mem), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
                    Ok(b) if !bits.is_null() => b,
                    _ => { let _ = DeleteDC(mem); ReleaseDC(None, screen); return Err("mémoire insuffisante pour la capture".into()); }
                };
                let old = SelectObject(mem, bmp.into());
                Ok(Grabber { w: a.w, h: a.h, area: a, screen, mem, bmp, old, bits: bits as *mut u8, cursor, moved: None })
            }
        }

        /// Une image BGRA, ou None si la fenêtre suivie a disparu.
        pub fn grab(&mut self) -> Result<Option<Vec<u8>>, String> {
            unsafe {
                if let Some(h) = self.area.window {
                    let hwnd = HWND(h as *mut _);
                    if !IsWindow(Some(hwnd)).as_bool() { return Ok(None); }
                    // la fenêtre peut bouger : on la suit (taille d'origine gardée)
                    if let Some(r) = frame_rect(hwnd) && (r.left, r.top) != (self.area.x, self.area.y) && !IsIconic(hwnd).as_bool() {
                        self.area.x = r.left; self.area.y = r.top;
                        self.moved = Some(self.area);
                    }
                }
                BitBlt(self.mem, 0, 0, self.w, self.h, Some(self.screen), self.area.x, self.area.y, SRCCOPY).map_err(|e| format!("capture : {e}"))?;
                if self.cursor { self.draw_cursor(); }
                let _ = GdiFlush();
                let n = self.w as usize * self.h as usize * 4;
                Ok(Some(std::slice::from_raw_parts(self.bits, n).to_vec()))
            }
        }

        unsafe fn draw_cursor(&self) {
            unsafe {
                let mut ci = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
                if GetCursorInfo(&mut ci).is_err() || ci.flags.0 & CURSOR_SHOWING.0 == 0 || ci.hCursor.is_invalid() { return; }
                let mut ii = ICONINFO::default();
                if GetIconInfo(HICON(ci.hCursor.0), &mut ii).is_err() { return; }
                if !ii.hbmMask.is_invalid() { let _ = DeleteObject(ii.hbmMask.into()); }
                if !ii.hbmColor.is_invalid() { let _ = DeleteObject(ii.hbmColor.into()); }
                let x = ci.ptScreenPos.x - ii.xHotspot as i32 - self.area.x;
                let y = ci.ptScreenPos.y - ii.yHotspot as i32 - self.area.y;
                let _ = DrawIconEx(self.mem, x, y, HICON(ci.hCursor.0), 0, 0, 0, None, DI_NORMAL);
            }
        }
    }

    impl Drop for Grabber {
        fn drop(&mut self) {
            unsafe {
                SelectObject(self.mem, self.old);
                let _ = DeleteObject(self.bmp.into());
                let _ = DeleteDC(self.mem);
                ReleaseDC(None, self.screen);
            }
        }
    }

    /// Rectangle visible d'une fenêtre (sans l'ombre).
    fn frame_rect(h: HWND) -> Option<RECT> {
        let mut r = RECT::default();
        unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, std::mem::size_of::<RECT>() as u32).ok()?; }
        (r.right > r.left && r.bottom > r.top).then_some(r)
    }

    // ----- MP4 (H.264) par Media Foundation -----

    pub struct Mp4 { writer: IMFSinkWriter, stream: u32, w: u32, h: u32, fps: u32, nv12: Vec<u8> }

    impl Mp4 {
        pub fn create(path: &std::path::Path, w: u32, h: u32, fps: u32) -> Result<Mp4, String> {
            let e = |what: &str| { let what = what.to_string(); move |e: windows::core::Error| format!("vidéo ({what}) : {}", e.message()) };
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
                MFStartup(0x0002_0070, MFSTARTUP_FULL).map_err(e("Media Foundation absent — essaie le GIF"))?;
                let url = HSTRING::from(path.as_os_str());
                let writer = MFCreateSinkWriterFromURL(&url, None, None).map_err(e("fichier"))?;
                let size = ((w as u64) << 32) | h as u64;
                let rate = ((fps as u64) << 32) | 1;
                let out = MFCreateMediaType().map_err(e("type"))?;
                out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(e("type"))?;
                out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264).map_err(e("type"))?;
                out.SetUINT32(&MF_MT_AVG_BITRATE, rec::bitrate(w, h, fps)).map_err(e("débit"))?;
                out.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).map_err(e("type"))?;
                out.SetUINT64(&MF_MT_FRAME_SIZE, size).map_err(e("taille"))?;
                out.SetUINT64(&MF_MT_FRAME_RATE, rate).map_err(e("cadence"))?;
                out.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1).map_err(e("type"))?;
                out.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32).map_err(e("type"))?;
                out.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32).map_err(e("type"))?;
                let stream = writer.AddStream(&out).map_err(e("flux H.264"))?;
                let inp = MFCreateMediaType().map_err(e("type"))?;
                inp.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(e("type"))?;
                inp.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).map_err(e("type"))?;
                inp.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).map_err(e("type"))?;
                inp.SetUINT64(&MF_MT_FRAME_SIZE, size).map_err(e("taille"))?;
                inp.SetUINT64(&MF_MT_FRAME_RATE, rate).map_err(e("cadence"))?;
                inp.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1).map_err(e("type"))?;
                inp.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32).map_err(e("type"))?;
                inp.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32).map_err(e("type"))?;
                writer.SetInputMediaType(stream, &inp, None).map_err(e("encodeur H.264"))?;
                writer.BeginWriting().map_err(e("début"))?;
                Ok(Mp4 { writer, stream, w, h, fps, nv12: Vec::new() })
            }
        }

        /// Image BGRA `w`×`h` (pas `stride`) prise à `t_ms`.
        pub fn push(&mut self, bgra: &[u8], stride: usize, t_ms: u64) -> Result<(), String> {
            rec::bgra_to_nv12(bgra, self.w as usize, self.h as usize, stride, &mut self.nv12);
            let e = |e: windows::core::Error| format!("vidéo : {}", e.message());
            unsafe {
                let len = self.nv12.len() as u32;
                let buf = MFCreateMemoryBuffer(len).map_err(e)?;
                let mut p = std::ptr::null_mut();
                buf.Lock(&mut p, None, None).map_err(e)?;
                std::ptr::copy_nonoverlapping(self.nv12.as_ptr(), p, self.nv12.len());
                buf.Unlock().map_err(e)?;
                buf.SetCurrentLength(len).map_err(e)?;
                let s = MFCreateSample().map_err(e)?;
                s.AddBuffer(&buf).map_err(e)?;
                s.SetSampleTime(t_ms as i64 * 10_000).map_err(e)?;
                s.SetSampleDuration(10_000_000 / self.fps as i64).map_err(e)?;
                self.writer.WriteSample(self.stream, &s).map_err(e)?;
            }
            Ok(())
        }

        pub fn finish(self) -> Result<(), String> {
            let r = unsafe { self.writer.Finalize() }.map_err(|e| format!("vidéo : {}", e.message()));
            drop(self.writer);
            unsafe { let _ = MFShutdown(); }
            r
        }
    }

    // ----- voile de choix de la zone -----

    struct PickState {
        vx: i32, vy: i32, vw: i32, vh: i32,
        down: Option<POINT>,
        cur: POINT,
        hover: Option<(HWND, RECT)>,
        result: Option<Option<Area>>,
        me: HWND,
        dib: Option<(HDC, HBITMAP, *mut u32)>,
        font: HFONT,
    }
    thread_local! { static PICK: RefCell<Option<PickState>> = const { RefCell::new(None) }; }

    const DIM: u32 = 0x6E00_0000; // noir à 43 % (alpha prémultiplié)
    const CLEAR: u32 = 0x0100_0000; // presque transparent, mais attrape encore la souris
    const EDGE: u32 = 0xFFFF_FFFF;
    const ACCENT: u32 = 0xFF0A_84FF; // bleu « système »

    fn norm(a: POINT, b: POINT) -> RECT { RECT { left: a.x.min(b.x), top: a.y.min(b.y), right: a.x.max(b.x) + 1, bottom: a.y.max(b.y) + 1 } }

    /// La fenêtre visible la plus haute sous ce point (hors Perch et le voile).
    fn window_at(p: POINT, me: HWND) -> Option<(HWND, RECT)> {
        struct Q { p: POINT, me: HWND, pid: u32, found: Option<(HWND, RECT)> }
        unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
            unsafe {
                let q = &mut *(l.0 as *mut Q);
                if h == q.me || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() { return true.into(); }
                let mut pid = 0;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid == q.pid { return true.into(); }
                let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
                if ex & WS_EX_TOOLWINDOW.0 != 0 && ex & WS_EX_APPWINDOW.0 == 0 { return true.into(); }
                let mut cloaked = 0u32;
                let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
                if cloaked != 0 { return true.into(); }
                if let Some(r) = super::win::frame_rect(h) && q.p.x >= r.left && q.p.x < r.right && q.p.y >= r.top && q.p.y < r.bottom {
                    q.found = Some((h, r));
                    return false.into();
                }
                true.into()
            }
        }
        let mut q = Q { p, me, pid: std::process::id(), found: None };
        unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut q as *mut Q as isize)); }
        q.found
    }

    /// Rectangle limité à l'écran sous son centre (une fenêtre agrandie déborde de quelques pixels).
    fn clamp_to_monitor(r: RECT) -> RECT {
        match super::monitor_at((r.left + r.right) / 2, (r.top + r.bottom) / 2) {
            Some((x, y, w, h)) => RECT { left: r.left.max(x), top: r.top.max(y), right: r.right.min(x + w), bottom: r.bottom.min(y + h) },
            None => r,
        }
    }

    unsafe fn render(s: &mut PickState) {
        unsafe {
            let (w, h) = (s.vw, s.vh);
            let Some((dc, _, px)) = s.dib else { return };
            let px = std::slice::from_raw_parts_mut(px, (w * h) as usize);
            px.fill(DIM);
            let sel = match s.down {
                Some(d) if (d.x - s.cur.x).abs() > 4 || (d.y - s.cur.y).abs() > 4 => Some((norm(d, s.cur), ACCENT)),
                _ => s.hover.map(|(_, r)| (clamp_to_monitor(r), ACCENT)),
            };
            let mut label = None;
            if let Some((r, col)) = sel {
                let l = (r.left - s.vx).clamp(0, w); let t = (r.top - s.vy).clamp(0, h);
                let rr = (r.right - s.vx).clamp(0, w); let b = (r.bottom - s.vy).clamp(0, h);
                for y in t..b { px[(y * w + l) as usize..(y * w + rr) as usize].fill(CLEAR); }
                // cadre de 3 px
                for k in 0..3 {
                    for x in l..rr { for y in [t + k, b - 1 - k] { if y >= 0 && y < h { px[(y * w + x) as usize] = col; } } }
                    for y in t..b { for x in [l + k, rr - 1 - k] { if x >= 0 && x < w { px[(y * w + x) as usize] = col; } } }
                }
                label = Some((format!("{} × {}", r.right - r.left, r.bottom - r.top), l, b));
            }
            // aide en haut au centre de l'écran sous la souris
            let help = "Clic : cette fenêtre   ·   Glisser : une zone   ·   Entrée : tout l'écran   ·   Échap : annuler";
            let mon = super::monitor_at(s.cur.x, s.cur.y).unwrap_or((s.vx, s.vy, w, h));
            text_box(dc, px, w, h, help, mon.0 - s.vx + mon.2 / 2, mon.1 - s.vy + 28, true, s.font);
            if let Some((t, l, b)) = label { text_box(dc, px, w, h, &t, l + 6, (b + 8).min(h - 40), false, s.font); }
            // affichage
            let screen = GetDC(None);
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let pos = POINT { x: s.vx, y: s.vy };
            let size = SIZE { cx: w, cy: h };
            let src = POINT::default();
            let _ = UpdateLayeredWindow(s.me, Some(screen), Some(&pos), Some(&size), Some(dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
            ReleaseDC(None, screen);
        }
    }

    /// Texte blanc sur pastille sombre ; GDI n'écrit pas l'alpha, on le remet à 255 dans la pastille.
    unsafe fn text_box(dc: HDC, px: &mut [u32], w: i32, h: i32, text: &str, x: i32, y: i32, center: bool, font: HFONT) {
        unsafe {
            let t: Vec<u16> = text.encode_utf16().collect();
            let old = SelectObject(dc, font.into());
            let mut sz = SIZE::default();
            let _ = GetTextExtentPoint32W(dc, &t, &mut sz);
            let (bw, bh) = (sz.cx + 24, sz.cy + 12);
            let left = if center { x - bw / 2 } else { x }.clamp(0, (w - bw).max(0));
            let top = y.clamp(0, (h - bh).max(0));
            for yy in top..(top + bh).min(h) { for xx in left..(left + bw).min(w) { px[(yy * w + xx) as usize] = 0xFF1C_1C1E; } }
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0x00FF_FFFF));
            let _ = TextOutW(dc, left + 12, top + 6, &t);
            let _ = GdiFlush();
            for yy in top..(top + bh).min(h) { for xx in left..(left + bw).min(w) { px[(yy * w + xx) as usize] |= 0xFF00_0000; } }
            SelectObject(dc, old);
        }
    }

    unsafe extern "system" fn pick_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            let pt = || { let mut p = POINT::default(); let _ = GetCursorPos(&mut p); p };
            let mut redraw = false;
            let mut finish = false;
            let handled = PICK.with(|c| {
                // messages envoyés pendant qu'on dessine (UpdateLayeredWindow, ReleaseCapture) : réentrance → Windows s'en charge
                let Ok(mut c) = c.try_borrow_mut() else { return false };
                let Some(s) = c.as_mut() else { return false };
                match msg {
                    WM_MOUSEMOVE => {
                        s.cur = pt();
                        if s.down.is_none() { s.hover = window_at(s.cur, s.me); }
                        redraw = true;
                    }
                    WM_LBUTTONDOWN => { s.cur = pt(); s.down = Some(s.cur); SetCapture(h); }
                    WM_LBUTTONUP => {
                        let _ = ReleaseCapture();
                        s.cur = pt();
                        let d = s.down.take().unwrap_or(s.cur);
                        let dragged = (d.x - s.cur.x).abs() > 4 || (d.y - s.cur.y).abs() > 4;
                        s.result = Some(if dragged {
                            let r = norm(d, s.cur);
                            Some(Area { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top, window: None })
                        } else {
                            match window_at(s.cur, s.me) {
                                Some((wh, r)) => { let r = clamp_to_monitor(r); Some(Area { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top, window: Some(wh.0 as isize) }) }
                                None => super::screen_under_cursor(),
                            }
                        });
                        finish = true;
                    }
                    WM_RBUTTONUP => { s.result = Some(None); finish = true; }
                    WM_TIMER => {
                        let key = |vk: i32| (GetAsyncKeyState(vk) as u16 & 0x8000) != 0;
                        if key(0x1B) { s.result = Some(None); finish = true; }
                        else if key(0x0D) { s.cur = pt(); s.result = Some(super::screen_under_cursor()); finish = true; }
                        else {
                            let p = pt();
                            if (p.x, p.y) != (s.cur.x, s.cur.y) { s.cur = p; if s.down.is_none() { s.hover = window_at(p, s.me); } redraw = true; }
                        }
                    }
                    WM_SETCURSOR => { let _ = SetCursor(LoadCursorW(None, IDC_CROSS).ok()); return true; }
                    _ => return false,
                }
                if redraw { render(s); }
                true
            });
            if finish { let _ = DestroyWindow(h); return LRESULT(0); }
            if msg == WM_DESTROY { PostQuitMessage(0); return LRESULT(0); }
            if handled && msg != WM_SETCURSOR { return LRESULT(0); }
            if handled { return LRESULT(1); }
            DefWindowProcW(h, msg, wp, lp)
        }
    }

    /// Ouvre le voile et attend le choix.
    pub fn pick() -> Option<Area> {
        unsafe {
            let inst = GetModuleHandleW(None).ok()?;
            let class = w!("PerchRecPick");
            let wc = WNDCLASSW { lpfnWndProc: Some(pick_proc), hInstance: inst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(), ..Default::default() };
            RegisterClassW(&wc); // déjà enregistrée la deuxième fois : sans importance
            let (vx, vy) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
            let (vw, vh) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
            let me = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class, w!("Perch"), WS_POPUP, vx, vy, vw, vh, None, None, Some(inst.into()), None).ok()?;
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            ReleaseDC(None, screen);
            let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: vw, biHeight: -vh, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let old = SelectObject(dc, bmp.into());
            let font = CreateFontW(-18, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
            let mut cur = POINT::default();
            let _ = GetCursorPos(&mut cur);
            PICK.with(|c| *c.borrow_mut() = Some(PickState { vx, vy, vw, vh, down: None, cur, hover: window_at(cur, me), result: None, me, dib: Some((dc, bmp, bits as *mut u32)), font }));
            PICK.with(|c| if let Some(s) = c.borrow_mut().as_mut() { render(s); });
            let _ = ShowWindow(me, SW_SHOWNOACTIVATE);
            SetTimer(Some(me), 1, 30, None);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
            let st = PICK.with(|c| c.borrow_mut().take());
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
            let _ = DeleteObject(font.into());
            let r = st.and_then(|s| s.result).flatten()?;
            (r.w >= 16 && r.h >= 16).then_some(r)
        }
    }

    // ----- cadre pendant l'enregistrement -----

    const B: i32 = 3;

    unsafe extern "system" fn outline_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            if msg == WM_DESTROY { PostQuitMessage(0); return LRESULT(0); }
            DefWindowProcW(h, msg, wp, lp)
        }
    }

    /// Dessine le cadre (bord plein, intérieur transparent aux clics) autour de `a`.
    unsafe fn paint_outline(me: HWND, a: Area) {
        unsafe {
            let (w, h) = (a.w + 2 * B, a.h + 2 * B);
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            if let Ok(bmp) = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
                let old = SelectObject(dc, bmp.into());
                let px = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
                px.fill(0);
                const RED: u32 = 0xFFFF_453A;
                for y in 0..h { for x in 0..w { if x < B || y < B || x >= w - B || y >= h - B { px[(y * w + x) as usize] = RED; } } }
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 230, AlphaFormat: AC_SRC_ALPHA as u8 };
                let pos = POINT { x: a.x - B, y: a.y - B };
                let size = SIZE { cx: w, cy: h };
                let src = POINT::default();
                let _ = UpdateLayeredWindow(me, Some(screen), Some(&pos), Some(&size), Some(dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
                SelectObject(dc, old);
                let _ = DeleteObject(bmp.into());
            }
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
        }
    }

    pub fn outline(pos: Arc<Mutex<Option<Area>>>, done: Arc<AtomicBool>) {
        unsafe {
            let Ok(inst) = GetModuleHandleW(None) else { return };
            let class = w!("PerchRecFrame");
            let wc = WNDCLASSW { lpfnWndProc: Some(outline_proc), hInstance: inst.into(), lpszClassName: class, ..Default::default() };
            RegisterClassW(&wc);
            let Ok(me) = CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, PCWSTR::null(), WS_POPUP, 0, 0, 1, 1, None, None, Some(inst.into()), None) else { return };
            // le cadre lui-même n'apparaît jamais dans la capture
            let _ = SetWindowDisplayAffinity(me, WINDOW_DISPLAY_AFFINITY(0x11));
            let _ = ShowWindow(me, SW_SHOWNOACTIVATE);
            SetTimer(Some(me), 1, 50, None);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_TIMER {
                    if done.load(Ordering::SeqCst) { let _ = DestroyWindow(me); continue; }
                    if let Some(a) = pos.lock().unwrap().take() { paint_outline(me, a); }
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enregistre_un_gif_de_synthese() {
        let dir = std::env::temp_dir().join(format!("perch-rec-ui-{}", std::process::id()));
        let p = dir.join("demo.gif");
        let area = Area { x: 0, y: 0, w: 320, h: 180, window: None };
        let mut r = start(area, Format::Gif, p.clone(), true, 960, || {});
        std::thread::sleep(Duration::from_millis(700));
        r.stop();
        let t = Instant::now();
        while !matches!(r.phase(), Phase::Done(_)) && t.elapsed() < Duration::from_secs(20) { std::thread::sleep(Duration::from_millis(20)); }
        match r.phase() { Phase::Done(Ok(path)) => assert!(std::fs::metadata(&path).unwrap().len() > 500), other => panic!("{other:?}") }
        assert!(r.status.lock().unwrap().frames >= 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn enregistre_une_video_de_l_ecran() {
        // CI Windows : l'écran du serveur peut être noir, mais l'encodeur H.264 doit produire un vrai MP4
        let dir = std::env::temp_dir().join(format!("perch-rec-mp4-{}", std::process::id()));
        let p = dir.join("demo.mp4");
        let area = Area { x: 0, y: 0, w: 640, h: 360, window: None };
        let mut r = start(area, Format::Mp4, p.clone(), true, 960, || {});
        std::thread::sleep(Duration::from_millis(1500));
        r.stop();
        let t = Instant::now();
        while !matches!(r.phase(), Phase::Done(_)) && t.elapsed() < Duration::from_secs(30) { std::thread::sleep(Duration::from_millis(50)); }
        match r.phase() {
            Phase::Done(Ok(path)) => {
                let b = std::fs::read(&path).unwrap();
                assert!(b.len() > 1000, "{} octets", b.len());
                assert_eq!(&b[4..8], b"ftyp");
            }
            Phase::Done(Err(e)) if e.contains("Media Foundation absent") => eprintln!("Media Foundation absent sur ce serveur : {e}"),
            other => panic!("{other:?}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
