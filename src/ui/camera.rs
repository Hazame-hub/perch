//! Miroir : aperçu de la webcam dans l'encoche (avant une visio). Ouverte seulement quand la vue Miroir est affichée.
use std::sync::{Arc, Mutex};

pub struct Frame { pub w: usize, pub h: usize, pub rgba: Vec<u8> }

pub struct Camera { st: Arc<Mutex<(Option<Frame>, Option<String>, bool)>> }
impl Camera {
    /// Ouvre la caméra par défaut dans un fil (≈ 640×480). `wake` à chaque image.
    pub fn open(wake: impl Fn() + Send + 'static) -> Camera {
        let st = Arc::new(Mutex::new((None, None, true)));
        #[cfg(windows)] win::spawn(st.clone(), wake);
        #[cfg(not(windows))] { let _ = wake; st.lock().unwrap().1 = Some("Caméra indisponible hors Windows".into()); }
        Camera { st }
    }
    /// Dernière image (prise : la suivante remplacera).
    pub fn frame(&self) -> Option<Frame> { self.st.lock().unwrap().0.take() }
    pub fn error(&self) -> Option<String> { self.st.lock().unwrap().1.clone() }
}
impl Drop for Camera {
    /// Libère la caméra (le voyant s'éteint).
    fn drop(&mut self) { self.st.lock().unwrap().2 = false; }
}

/// BGRX (RGB32 MF) → RGBA opaque, retourné horizontalement (miroir), réduit d'un facteur entier pour largeur ≤ `max_w`.
/// `stride` en octets : négatif = image de bas en haut (1re ligne en mémoire = bas de l'image).
/// None si dimensions nulles ou tampon trop court.
#[cfg_attr(not(windows), allow(dead_code))]
fn bgrx_to_rgba_mirror(src: &[u8], w: usize, h: usize, stride: isize, max_w: usize) -> Option<Frame> {
    let pitch = stride.unsigned_abs();
    if w == 0 || h == 0 || pitch < w * 4 || src.len() < (h - 1) * pitch + w * 4 { return None; }
    let f = w.div_ceil(max_w.max(1)).max(1);
    let (ow, oh) = (w / f, h / f);
    if ow == 0 || oh == 0 { return None; }
    let mut rgba = Vec::with_capacity(ow * oh * 4);
    for oy in 0..oh {
        let y = oy * f;
        let row = if stride < 0 { (h - 1 - y) * pitch } else { y * pitch };
        for ox in 0..ow {
            let p = row + (w - 1 - ox * f) * 4; // miroir
            rgba.extend_from_slice(&[src[p + 2], src[p + 1], src[p], 255]);
        }
    }
    Some(Frame { w: ow, h: oh, rgba })
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::time::{Duration, Instant};
    use windows::Win32::Media::MediaFoundation::*;
    use windows::core::Interface;
    use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_MULTITHREADED};

    type St = Arc<Mutex<(Option<Frame>, Option<String>, bool)>>;

    fn err(what: &str, e: windows::core::Error) -> String { format!("Caméra : {what} ({:#010X})", e.code().0 as u32) }

    pub fn spawn(st: St, wake: impl Fn() + Send + 'static) {
        let st2 = st.clone();
        let r = std::thread::Builder::new().name("perch-camera".into()).spawn(move || unsafe {
            let co = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let res = match MFStartup(MF_VERSION, MFSTARTUP_FULL) {
                Ok(()) => { let r = run(&st2, &wake); let _ = MFShutdown(); r }
                Err(e) => Err(err("démarrage Media Foundation", e)),
            };
            if co { CoUninitialize(); }
            if let Err(m) = res { st2.lock().unwrap().1 = Some(m); wake(); }
        });
        if r.is_err() { st.lock().unwrap().1 = Some("Caméra : fil impossible à lancer".into()); }
    }

    /// Première caméra vidéo, ou None.
    unsafe fn first_source() -> Result<Option<IMFMediaSource>, String> { unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1).map_err(|e| err("attributs", e))?;
        let attrs = attrs.ok_or("Caméra : attributs nuls")?;
        attrs.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID).map_err(|e| err("attributs", e))?;
        let mut arr: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut n = 0u32;
        MFEnumDeviceSources(&attrs, &mut arr, &mut n).map_err(|e| err("énumération", e))?;
        if arr.is_null() { return Ok(None); }
        // Prend la 1re, libère toutes les autres + le tableau (CoTaskMem).
        let mut first = None;
        for i in 0..n as usize {
            let a = std::ptr::read(arr.add(i));
            if first.is_none() { first = a; }
        }
        CoTaskMemFree(Some(arr as *const _));
        match first {
            None => Ok(None),
            Some(a) => a.ActivateObject::<IMFMediaSource>().map(Some).map_err(|e| err("ouverture", e)),
        }
    }}

    unsafe fn run(st: &St, wake: &dyn Fn()) -> Result<(), String> { unsafe {
        let Some(source) = first_source()? else { return Err("Aucune caméra trouvée".into()) };
        let r = read_loop(&source, st, wake); // le lecteur est libéré au retour
        let _ = source.Shutdown(); // éteint le voyant
        r
    }}

    unsafe fn read_loop(source: &IMFMediaSource, st: &St, wake: &dyn Fn()) -> Result<(), String> { unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1).map_err(|e| err("attributs", e))?;
        let attrs = attrs.ok_or("Caméra : attributs nuls")?;
        attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(|e| err("attributs", e))?;
        let reader = MFCreateSourceReaderFromMediaSource(source, &attrs).map_err(|e| err("lecteur", e))?;
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        // Sortie RGB32 (BGRX), convertie par le lecteur.
        let mt = MFCreateMediaType().map_err(|e| err("format", e))?;
        mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| err("format", e))?;
        mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(|e| err("format", e))?;
        reader.SetCurrentMediaType(stream, None, &mt).map_err(|e| err("format RGB32", e))?;
        let cur = reader.GetCurrentMediaType(stream).map_err(|e| err("format", e))?;
        let size = cur.GetUINT64(&MF_MT_FRAME_SIZE).map_err(|e| err("taille d'image", e))?;
        let (w, h) = ((size >> 32) as usize, (size & 0xFFFF_FFFF) as usize);
        // Pas : attribut (i32 stocké en u32) si présent, sinon déduit de la longueur du tampon.
        let stride_attr = cur.GetUINT32(&MF_MT_DEFAULT_STRIDE).ok().map(|s| s as i32 as isize);

        let mut last: Option<Instant> = None;
        while st.lock().unwrap().2 {
            let mut flags = 0u32;
            let mut sample: Option<IMFSample> = None;
            reader.ReadSample(stream, 0, None, Some(&mut flags), None, Some(&mut sample)).map_err(|e| err("lecture", e))?;
            if flags & (MF_SOURCE_READERF_ERROR.0 as u32) != 0 { return Err("Caméra : erreur de flux".into()); }
            if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 { return Err("Caméra : flux terminé".into()); }
            let Some(sample) = sample else { continue }; // tic de flux, pas d'image
            if last.is_some_and(|t| t.elapsed() < Duration::from_millis(33)) { continue; } // ≈ 30 i/s max
            let buf = sample.ConvertToContiguousBuffer().map_err(|e| err("tampon", e))?;
            let mut p: *mut u8 = std::ptr::null_mut();
            let frame = if let Ok(b2) = buf.cast::<IMF2DBuffer>() {
                // Lock2D : p = ligne du haut, pas réel (négatif = bas en haut).
                let mut pitch = 0i32;
                b2.Lock2D(&mut p, &mut pitch).map_err(|e| err("verrou 2D", e))?;
                let a = pitch.unsigned_abs() as usize;
                let f = if p.is_null() || h == 0 || a < w * 4 { None } else {
                    let base = if pitch < 0 { p.sub((h - 1) * a) } else { p }; // adresse la plus basse
                    let data = std::slice::from_raw_parts(base, (h - 1) * a + w * 4);
                    bgrx_to_rgba_mirror(data, w, h, pitch as isize, 480)
                };
                let _ = b2.Unlock2D(); // toujours apparié au Lock2D réussi
                f
            } else {
                let mut len = 0u32;
                buf.Lock(&mut p, None, Some(&mut len)).map_err(|e| err("verrou", e))?;
                let f = if p.is_null() || h == 0 { None } else {
                    let data = std::slice::from_raw_parts(p, len as usize);
                    let stride = stride_attr.unwrap_or_else(|| (len as usize / h).max(w * 4) as isize);
                    bgrx_to_rgba_mirror(data, w, h, stride, 480)
                };
                let _ = buf.Unlock(); // toujours apparié au Lock réussi
                f
            };
            if let Some(f) = frame {
                last = Some(Instant::now());
                st.lock().unwrap().0 = Some(f);
                wake();
            }
        }
        Ok(())
    }}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgrx_miroir_et_sens() {
        // 2×2, pas 12 (4 octets de remplissage par ligne). Pixels BGRX : rouge, vert / bleu, blanc.
        let src = [0, 0, 255, 0, 0, 255, 0, 0, 9, 9, 9, 9,
                   255, 0, 0, 0, 255, 255, 255, 0, 9, 9, 9, 9];
        let f = bgrx_to_rgba_mirror(&src, 2, 2, 12, 480).unwrap();
        assert_eq!((f.w, f.h), (2, 2));
        // Miroir : vert puis rouge ; blanc puis bleu.
        assert_eq!(f.rgba, [0, 255, 0, 255, 255, 0, 0, 255, 255, 255, 255, 255, 0, 0, 255, 255]);
        // Bas en haut : la 1re ligne en mémoire devient le bas.
        let f = bgrx_to_rgba_mirror(&src, 2, 2, -12, 480).unwrap();
        assert_eq!(f.rgba, [255, 255, 255, 255, 0, 0, 255, 255, 0, 255, 0, 255, 255, 0, 0, 255]);
    }

    #[test]
    fn bgrx_reduction() {
        let (w, h) = (1280, 720);
        let mut src = vec![0u8; w * h * 4];
        src[(w - 1) * 4 + 2] = 200; // pixel en haut à droite, rouge
        let f = bgrx_to_rgba_mirror(&src, w, h, (w * 4) as isize, 480).unwrap();
        assert_eq!((f.w, f.h), (426, 240)); // facteur 3
        assert_eq!(&f.rgba[..4], &[200, 0, 0, 255]); // miroir : passe en haut à gauche
        assert_eq!(f.rgba.len(), 426 * 240 * 4);
        assert!(bgrx_to_rgba_mirror(&src[..100], w, h, (w * 4) as isize, 480).is_none());
    }
}
