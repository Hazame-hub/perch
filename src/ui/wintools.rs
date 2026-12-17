//! Outils système : couleur sous le curseur (pipette), boutons de souris globaux, commandes sans fenêtre,
//! son de concentration (bruit brun / rose généré ici, joué en boucle par waveOut, rien n'est téléchargé).
use std::time::{Duration, Instant};

/// Lance une commande sans fenêtre et renvoie sa sortie (texte, page de code ignorée : seuls chiffres et ASCII comptent).
pub fn run_hidden(exe: &str, args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut p = std::process::Command::new(exe);
    p.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    #[cfg(windows)] { use std::os::windows::process::CommandExt; p.creation_flags(0x0800_0000); } // CREATE_NO_WINDOW
    let mut child = p.spawn().map_err(|e| format!("{exe} : {e}"))?;
    let t0 = Instant::now();
    while child.try_wait().map_err(|e| e.to_string())?.is_none() {
        if t0.elapsed() > timeout { let _ = child.kill(); return Err(format!("{exe} : pas de réponse")); }
        std::thread::sleep(Duration::from_millis(50));
    }
    let o = child.wait_with_output().map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
}

/// Couleur du pixel sous le curseur : (x, y, [r, g, b]).
pub fn pixel_under_cursor() -> Option<(i32, i32, [u8; 3])> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::{HWND, POINT};
        use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
        use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut p = POINT::default();
        GetCursorPos(&mut p).ok()?;
        let dc = GetDC(Some(HWND::default()));
        let c = GetPixel(dc, p.x, p.y).0;
        ReleaseDC(Some(HWND::default()), dc);
        if c == 0xFFFF_FFFF { return None; }
        Some((p.x, p.y, [(c & 0xff) as u8, (c >> 8 & 0xff) as u8, (c >> 16 & 0xff) as u8]))
    }
    #[cfg(not(windows))]
    {
        // hors Windows (captures d'écran de démonstration) : une couleur fixe
        Some((0, 0, [255, 159, 10]))
    }
}

/// Bouton gauche de la souris enfoncé (partout sur l'écran) ; Échap enfoncé.
pub fn mouse_down() -> bool { key(0x01) }
pub fn esc_down() -> bool { key(0x1B) }

/// Touche (code virtuel Windows) enfoncée en ce moment, quelle que soit la fenêtre active.
pub fn key(_vk: i32) -> bool {
    #[cfg(windows)]
    unsafe { (windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(_vk) as u16 & 0x8000) != 0 }
    #[cfg(not(windows))]
    { false }
}

// ---------- son de concentration ----------

/// Bruit à jouer : « brown » (grave, comme une cascade lointaine) ou « pink » (pluie).
pub fn noise(kind: &str, rate: u32, secs: u32) -> Vec<i16> {
    let n = (rate * secs) as usize;
    let fade = rate as usize; // 1 s de fondu pour une boucle sans couture
    let mut seed: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut white = move || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed >> 11) as f32 / (1u64 << 53) as f32 * 2.0 - 1.0 };
    let mut raw = Vec::with_capacity(n + fade);
    let (mut b0, mut b1, mut b2, mut last) = (0f32, 0f32, 0f32, 0f32);
    for _ in 0..n + fade {
        let w = white();
        let v = if kind == "pink" {
            // filtre de Paul Kellet, version économique
            b0 = 0.99765 * b0 + w * 0.0990460;
            b1 = 0.96300 * b1 + w * 0.2965164;
            b2 = 0.57000 * b2 + w * 1.0526913;
            (b0 + b1 + b2 + w * 0.1848) * 0.11
        } else {
            last = (last + 0.02 * w) / 1.02;
            last * 3.5
        };
        raw.push(v);
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let v = if i < fade { let a = i as f32 / fade as f32; raw[i] * a + raw[n + i] * (1.0 - a) } else { raw[i] };
        out.push((v.clamp(-1.0, 1.0) * 0.5 * i16::MAX as f32) as i16);
    }
    out
}

/// Lecture en boucle d'un bruit ; s'arrête quand on la lâche.
pub struct Sound {
    pub kind: String,
    #[cfg(windows)]
    h: windows_sys::Win32::Media::Audio::HWAVEOUT,
    #[cfg(windows)]
    hdr: Box<windows_sys::Win32::Media::Audio::WAVEHDR>,
    #[allow(dead_code)]
    buf: Vec<i16>,
}

impl Sound {
    /// `vol` 0–100.
    pub fn play(kind: &str, vol: u32) -> Option<Sound> {
        const RATE: u32 = 22_050;
        let k = vol.min(100) as f32 / 100.0;
        let buf: Vec<i16> = noise(kind, RATE, 12).into_iter().map(|s| (s as f32 * k) as i16).collect();
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::Media::Audio::*;
            let fmt = WAVEFORMATEX { wFormatTag: 1, nChannels: 1, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 2, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
            let mut h: HWAVEOUT = std::mem::zeroed();
            if waveOutOpen(&mut h, WAVE_MAPPER, &fmt, 0, 0, 0) != 0 { return None; }
            let mut hdr: Box<WAVEHDR> = Box::new(std::mem::zeroed());
            hdr.lpData = buf.as_ptr() as *mut u8;
            hdr.dwBufferLength = (buf.len() * 2) as u32;
            hdr.dwFlags = WHDR_BEGINLOOP | WHDR_ENDLOOP;
            hdr.dwLoops = u32::MAX;
            let sz = std::mem::size_of::<WAVEHDR>() as u32;
            if waveOutPrepareHeader(h, &mut *hdr, sz) != 0 { waveOutClose(h); return None; }
            // préparer remet les drapeaux de boucle à zéro sur certains pilotes : on les remet
            hdr.dwFlags |= WHDR_BEGINLOOP | WHDR_ENDLOOP;
            if waveOutWrite(h, &mut *hdr, sz) != 0 { waveOutUnprepareHeader(h, &mut *hdr, sz); waveOutClose(h); return None; }
            Some(Sound { kind: kind.to_string(), h, hdr, buf })
        }
        #[cfg(not(windows))]
        { Some(Sound { kind: kind.to_string(), buf }) }
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::Media::Audio::*;
            waveOutReset(self.h);
            waveOutUnprepareHeader(self.h, &mut *self.hdr, std::mem::size_of::<WAVEHDR>() as u32);
            waveOutClose(self.h);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn bruit_borne_et_sans_couture() {
        for k in ["brown", "pink"] {
            let v = super::noise(k, 8000, 3);
            assert_eq!(v.len(), 24_000);
            let rms = (v.iter().map(|&s| (s as f64).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
            assert!(rms > 300.0, "{k} trop faible : {rms}");
            // la fin rejoint le début sans saut
            assert!((v[v.len() - 1] as i32 - v[0] as i32).abs() < 3000, "{k} : couture");
        }
    }
}
