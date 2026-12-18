//! Enregistrement de l'écran : la partie sans Windows (testable partout). Conversion des images capturées
//! (BGRA, ligne par ligne, du haut vers le bas) en GIF animé ou en NV12 pour l'encodeur vidéo, réduction de taille,
//! nom et dossier des fichiers. La capture (GDI) et l'encodeur MP4 (Media Foundation) sont dans `ui::rec`.
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

/// Format du fichier enregistré.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Format { #[default] Mp4, Gif }

impl Format {
    pub fn ext(self) -> &'static str { match self { Format::Mp4 => "mp4", Format::Gif => "gif" } }
    /// Images par seconde visées : 24 pour la vidéo, 12 pour un GIF (fichier plus léger, assez fluide pour une démo).
    pub fn fps(self) -> u32 { match self { Format::Mp4 => 24, Format::Gif => 12 } }
    /// Durée maximale : un GIF devient vite énorme.
    pub fn max_secs(self) -> u64 { match self { Format::Mp4 => 3600, Format::Gif => 300 } }
}

/// Taille de sortie : la vidéo garde la taille d'origine (paire, ≤ 3840 de large), le GIF est ramené à `gif_max_w`.
pub fn out_size(fmt: Format, w: u32, h: u32, gif_max_w: u32) -> (u32, u32) {
    let max_w = match fmt { Format::Mp4 => 3840, Format::Gif => gif_max_w.max(160) };
    let (mut ow, mut oh) = if w > max_w { (max_w, ((h as u64 * max_w as u64 + w as u64 / 2) / w as u64) as u32) } else { (w, h) };
    // H.264 en 4:2:0 : dimensions paires ; un GIF les accepte toutes mais autant rester simple
    ow = (ow & !1).max(2);
    oh = (oh & !1).max(2);
    (ow, oh)
}

/// Dossier des enregistrements : Vidéos\Perch (ou ~/Videos/Perch hors Windows).
pub fn default_dir(videos: Option<PathBuf>) -> PathBuf {
    let base = videos.unwrap_or_else(|| {
        let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
        home.join("Videos")
    });
    base.join("Perch")
}

/// « Perch 2026-12-18 09-30-12.gif » ; un suffixe si le nom est déjà pris.
pub fn file_name(dir: &Path, at: chrono::DateTime<chrono::Local>, fmt: Format) -> PathBuf {
    let stem = format!("Perch {}", at.format("%Y-%m-%d %H-%M-%S"));
    let mut p = dir.join(format!("{stem}.{}", fmt.ext()));
    let mut n = 2;
    while p.exists() { p = dir.join(format!("{stem} ({n}).{}", fmt.ext())); n += 1; }
    p
}

/// Réduit (ou recopie) une image BGRA `sw`×`sh` (pas de ligne `stride` octets) vers `dw`×`dh` en RGBA,
/// par moyenne des pixels couverts : le texte reste lisible, sans crénelage.
pub fn scale_bgra_to_rgba(src: &[u8], sw: u32, sh: u32, stride: usize, dw: u32, dh: u32, out: &mut Vec<u8>) {
    let (sw, sh, dw, dh) = (sw as usize, sh as usize, dw as usize, dh as usize);
    out.clear();
    out.resize(dw * dh * 4, 255);
    if dw == sw && dh == sh {
        for y in 0..dh {
            let s = &src[y * stride..y * stride + sw * 4];
            let d = &mut out[y * dw * 4..(y + 1) * dw * 4];
            for (d, s) in d.chunks_exact_mut(4).zip(s.chunks_exact(4)) { d[0] = s[2]; d[1] = s[1]; d[2] = s[0]; d[3] = 255; }
        }
        return;
    }
    let xs: Vec<(usize, usize)> = (0..dw).map(|x| (x * sw / dw, ((x + 1) * sw / dw).max(x * sw / dw + 1).min(sw))).collect();
    for y in 0..dh {
        let (y0, y1) = (y * sh / dh, ((y + 1) * sh / dh).max(y * sh / dh + 1).min(sh));
        for (x, &(x0, x1)) in xs.iter().enumerate() {
            let (mut b, mut g, mut r) = (0u32, 0u32, 0u32);
            for yy in y0..y1 {
                let row = &src[yy * stride + x0 * 4..yy * stride + x1 * 4];
                for p in row.chunks_exact(4) { b += p[0] as u32; g += p[1] as u32; r += p[2] as u32; }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            let d = &mut out[(y * dw + x) * 4..(y * dw + x) * 4 + 4];
            d[0] = ((r + n / 2) / n) as u8; d[1] = ((g + n / 2) / n) as u8; d[2] = ((b + n / 2) / n) as u8; d[3] = 255;
        }
    }
}

/// BGRA (`w`×`h`, pas `stride`) → NV12 (plan Y puis U/V entrelacés à demi-résolution), BT.709, plage 16–235.
/// `w` et `h` doivent être pairs.
pub fn bgra_to_nv12(src: &[u8], w: usize, h: usize, stride: usize, out: &mut Vec<u8>) {
    out.clear();
    out.resize(w * h * 3 / 2, 128);
    let (ys, uvs) = out.split_at_mut(w * h);
    for y in (0..h).step_by(2) {
        let r0 = &src[y * stride..y * stride + w * 4];
        let r1 = &src[(y + 1) * stride..(y + 1) * stride + w * 4];
        for x in (0..w).step_by(2) {
            let (mut sr, mut sg, mut sb) = (0i32, 0i32, 0i32);
            for (row, yy) in [(r0, y), (r1, y + 1)] {
                for xx in [x, x + 1] {
                    let p = &row[xx * 4..xx * 4 + 4];
                    let (b, g, r) = (p[0] as i32, p[1] as i32, p[2] as i32);
                    ys[yy * w + xx] = (((47 * r + 157 * g + 16 * b + 128) >> 8) + 16) as u8;
                    sr += r; sg += g; sb += b;
                }
            }
            let (r, g, b) = ((sr + 2) >> 2, (sg + 2) >> 2, (sb + 2) >> 2);
            let u = ((-26 * r - 86 * g + 112 * b + 128) >> 8) + 128;
            let v = ((112 * r - 102 * g - 10 * b + 128) >> 8) + 128;
            let o = (y / 2) * w + x;
            uvs[o] = u.clamp(0, 255) as u8;
            uvs[o + 1] = v.clamp(0, 255) as u8;
        }
    }
}

/// Débit visé pour la vidéo : ~0,12 bit par pixel et par image (écran : texte net, peu de mouvement), 2–24 Mb/s.
pub fn bitrate(w: u32, h: u32, fps: u32) -> u32 {
    ((w as f64 * h as f64 * fps as f64 * 0.12) as u32).clamp(2_000_000, 24_000_000)
}

/// GIF animé écrit au fil de l'eau. Seule la partie qui a changé depuis l'image précédente est écrite (les pixels
/// inchangés y sont transparents) ; une image identique allonge juste la durée de la précédente.
pub struct GifWriter {
    enc: gif::Encoder<BufWriter<File>>,
    w: u32,
    h: u32,
    prev: Vec<u8>,
    /// Image en attente (on ne connaît sa durée qu'à l'arrivée de la suivante) : rectangle, pixels RGBA, instant (ms).
    pending: Option<(u32, u32, u32, u32, Vec<u8>, u64)>,
    /// Temps déjà écrit, en centièmes de seconde (les arrondis ne s'accumulent pas).
    written_cs: u64,
    pub frames: u32,
    speed: i32,
}

impl GifWriter {
    pub fn create(path: &Path, w: u32, h: u32) -> Result<GifWriter, String> {
        if w > u16::MAX as u32 || h > u16::MAX as u32 { return Err("image trop grande pour un GIF".into()); }
        let f = File::create(path).map_err(|e| format!("{} : {e}", path.display()))?;
        let mut enc = gif::Encoder::new(BufWriter::new(f), w as u16, h as u16, &[]).map_err(|e| e.to_string())?;
        enc.set_repeat(gif::Repeat::Infinite).map_err(|e| e.to_string())?;
        Ok(GifWriter { enc, w, h, prev: Vec::new(), pending: None, written_cs: 0, frames: 0, speed: 10 })
    }

    /// Ajoute une image RGBA `w`×`h` capturée à `t_ms` (depuis le début).
    pub fn push(&mut self, rgba: &[u8], t_ms: u64) -> Result<(), String> {
        let (w, h) = (self.w as usize, self.h as usize);
        debug_assert_eq!(rgba.len(), w * h * 4);
        let first = self.prev.is_empty();
        // rectangle de ce qui a changé
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
        if first { (x0, y0, x1, y1) = (0, 0, w, h); } else {
            for y in 0..h {
                let a = &rgba[y * w * 4..(y + 1) * w * 4];
                let b = &self.prev[y * w * 4..(y + 1) * w * 4];
                if a == b { continue; }
                let l = a.chunks_exact(4).zip(b.chunks_exact(4)).position(|(p, q)| p != q).unwrap_or(0);
                let r = w - a.chunks_exact(4).rev().zip(b.chunks_exact(4).rev()).position(|(p, q)| p != q).unwrap_or(0);
                x0 = x0.min(l); x1 = x1.max(r); y0 = y0.min(y); y1 = y + 1;
            }
            if x1 <= x0 { return Ok(()); } // rien n'a bougé : l'image précédente dure plus longtemps
        }
        let (cw, ch) = (x1 - x0, y1 - y0);
        let mut crop = Vec::with_capacity(cw * ch * 4);
        for y in y0..y1 {
            let a = &rgba[(y * w + x0) * 4..(y * w + x1) * 4];
            if first { crop.extend_from_slice(a); continue; }
            let b = &self.prev[(y * w + x0) * 4..(y * w + x1) * 4];
            for (p, q) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
                if p == q { crop.extend_from_slice(&[0, 0, 0, 0]); } else { crop.extend_from_slice(p); }
            }
        }
        self.flush(t_ms)?;
        self.pending = Some((x0 as u32, y0 as u32, cw as u32, ch as u32, crop, t_ms));
        self.prev.clear();
        self.prev.extend_from_slice(rgba);
        Ok(())
    }

    /// Écrit l'image en attente, qui aura duré jusqu'à `until_ms`.
    fn flush(&mut self, until_ms: u64) -> Result<(), String> {
        let Some((x, y, w, h, mut px, _)) = self.pending.take() else { return Ok(()) };
        let end_cs = (until_ms + 5) / 10;
        // 2 cs au minimum : en dessous, les navigateurs affichent l'image 10 cs
        let delay = end_cs.saturating_sub(self.written_cs).max(2);
        self.written_cs += delay;
        let mut f = gif::Frame::from_rgba_speed(w as u16, h as u16, &mut px, self.speed);
        f.left = x as u16;
        f.top = y as u16;
        f.delay = delay.min(u16::MAX as u64) as u16;
        f.dispose = gif::DisposalMethod::Keep;
        self.enc.write_frame(&f).map_err(|e| e.to_string())?;
        self.frames += 1;
        Ok(())
    }

    /// Termine le fichier ; la dernière image dure jusqu'à `end_ms`.
    pub fn finish(mut self, end_ms: u64) -> Result<(), String> {
        let end = self.pending.as_ref().map(|p| end_ms.max(p.5 + 100)).unwrap_or(end_ms);
        self.flush(end)?;
        let mut w = self.enc.into_inner().map_err(|e| e.to_string())?;
        use std::io::Write;
        w.flush().map_err(|e| e.to_string())
    }
}

/// « 1:05 » / « 12:30 » / « 1:02:03 ».
pub fn clock(secs: u64) -> String {
    if secs >= 3600 { format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60) } else { format!("{}:{:02}", secs / 60, secs % 60) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: usize, h: usize, f: impl Fn(usize, usize) -> [u8; 4]) -> Vec<u8> {
        let mut v = Vec::with_capacity(w * h * 4);
        for y in 0..h { for x in 0..w { v.extend_from_slice(&f(x, y)); } }
        v
    }

    #[test]
    fn tailles() {
        assert_eq!(out_size(Format::Mp4, 1920, 1080, 960), (1920, 1080));
        assert_eq!(out_size(Format::Mp4, 1001, 601, 960), (1000, 600));
        assert_eq!(out_size(Format::Gif, 1920, 1080, 960), (960, 540));
        assert_eq!(out_size(Format::Gif, 640, 361, 960), (640, 360));
        assert_eq!(out_size(Format::Mp4, 5120, 1440, 960), (3840, 1080));
        assert_eq!(clock(65), "1:05");
        assert_eq!(clock(3723), "1:02:03");
    }

    #[test]
    fn reduction_par_moyenne() {
        // 4×2 BGRA : deux blocs 2×2, noir et blanc → 2×1 RGBA
        let src = frame(4, 2, |x, _| if x < 2 { [0, 0, 0, 255] } else { [255, 255, 255, 255] });
        let mut out = Vec::new();
        scale_bgra_to_rgba(&src, 4, 2, 16, 2, 1, &mut out);
        assert_eq!(out, vec![0, 0, 0, 255, 255, 255, 255, 255]);
        // même taille : BGRA → RGBA
        let src = frame(1, 1, |_, _| [10, 20, 30, 0]);
        scale_bgra_to_rgba(&src, 1, 1, 4, 1, 1, &mut out);
        assert_eq!(out, vec![30, 20, 10, 255]);
    }

    #[test]
    fn nv12() {
        let white = frame(4, 2, |_, _| [255, 255, 255, 255]);
        let mut out = Vec::new();
        bgra_to_nv12(&white, 4, 2, 16, &mut out);
        assert_eq!(out.len(), 12);
        assert!(out[..8].iter().all(|&y| y == 235), "{out:?}");
        assert!(out[8..].iter().all(|&c| c == 128), "{out:?}");
        let black = frame(2, 2, |_, _| [0, 0, 0, 255]);
        bgra_to_nv12(&black, 2, 2, 8, &mut out);
        assert_eq!(out, vec![16, 16, 16, 16, 128, 128]);
        // rouge pur : V haut, U bas
        let red = frame(2, 2, |_, _| [0, 0, 255, 255]);
        bgra_to_nv12(&red, 2, 2, 8, &mut out);
        assert!(out[5] > 200 && out[4] < 110, "{out:?}");
    }

    #[test]
    fn gif_ecrit_seulement_ce_qui_change() {
        let dir = std::env::temp_dir().join(format!("perch-rec-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.gif");
        let (w, h) = (64usize, 40usize);
        let mut g = GifWriter::create(&p, w as u32, h as u32).unwrap();
        let bg = frame(w, h, |x, y| [(x * 4) as u8, (y * 6) as u8, 90, 255]);
        g.push(&bg, 0).unwrap();
        g.push(&bg, 83).unwrap(); // identique : rien d'écrit
        let mut moved = bg.clone();
        for y in 10..14 { for x in 20..30 { moved[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[255, 0, 0, 255]); } }
        g.push(&moved, 166).unwrap();
        g.finish(1000).unwrap();
        // relecture : 2 images, la seconde réduite au rectangle modifié, durées 1,66 s puis le reste
        let mut opts = gif::DecodeOptions::new();
        opts.set_color_output(gif::ColorOutput::RGBA);
        let mut d = opts.read_info(File::open(&p).unwrap()).unwrap();
        let mut frames = Vec::new();
        while let Some(f) = d.read_next_frame().unwrap() { frames.push((f.left, f.top, f.width, f.height, f.delay)); }
        assert_eq!(frames.len(), 2, "{frames:?}");
        assert_eq!(frames[0], (0, 0, 64, 40, 17));
        assert_eq!(frames[1], (20, 10, 10, 4, 83));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn noms() {
        use chrono::TimeZone;
        let dir = std::env::temp_dir().join(format!("perch-rec-noms-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = chrono::Local.with_ymd_and_hms(2026, 12, 18, 9, 30, 12).unwrap();
        let a = file_name(&dir, at, Format::Gif);
        assert_eq!(a.file_name().unwrap(), "Perch 2026-12-18 09-30-12.gif");
        std::fs::write(&a, b"x").unwrap();
        assert_eq!(file_name(&dir, at, Format::Gif).file_name().unwrap(), "Perch 2026-12-18 09-30-12 (2).gif");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
