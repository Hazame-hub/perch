//! Couleur dominante d'une pochette : l'égaliseur et la lueur de l'encoche la reprennent.

/// Pixels RGBA → couleur vive représentative, assez claire pour se voir sur le noir de l'encoche.
/// Les pixels gris (peu saturés) comptent peu ; None si l'image est vide.
pub fn dominant(rgba: &[u8]) -> Option<[u8; 3]> {
    let (mut acc, mut wsum) = ([0f64; 3], 0f64);
    for p in rgba.chunks_exact(4).step_by(3) {
        let (r, g, b) = (p[0] as f64, p[1] as f64, p[2] as f64);
        let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
        let sat = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
        let w = 0.05 + sat * sat * (mx / 255.0);
        acc[0] += r * w; acc[1] += g * w; acc[2] += b * w; wsum += w;
    }
    if wsum == 0.0 { return None; }
    let mut c = acc.map(|v| v / wsum);
    // éclaircir sans dénaturer : le canal le plus fort à au moins 200
    let mx = c[0].max(c[1]).max(c[2]).max(1.0);
    if mx < 200.0 { c = c.map(|v| v * 200.0 / mx); }
    Some(c.map(|v| v.round().clamp(0.0, 255.0) as u8))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn img(px: &[[u8; 3]], n: usize) -> Vec<u8> { px.iter().flat_map(|c| std::iter::repeat_n([c[0], c[1], c[2], 255], n)).flatten().collect() }
    #[test]
    fn couleur_vive_gagne_sur_le_gris() {
        let c = dominant(&img(&[[128, 128, 128], [200, 30, 30]], 300)).unwrap();
        assert!(c[0] > 150 && c[1] < 90 && c[2] < 90, "{c:?}");
        let dark = dominant(&img(&[[20, 40, 90]], 30)).unwrap();
        assert!(dark[2] >= 199, "éclairci : {dark:?}");
        assert_eq!(dominant(&[]), None);
    }
}
