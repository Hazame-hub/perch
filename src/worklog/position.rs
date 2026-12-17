//! Position de l'encoche choisie à la souris (Ctrl+Alt + glisser), retenue pour chaque écran.
//! Tout est en pixels physiques, coordonnées du bureau virtuel.
use serde::{Deserialize, Serialize};

/// Décalage par rapport à la place d'origine (centrée en haut de l'écran) : `dx` du centre, `dy` du haut.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Pos { pub dx: i32, pub dy: i32 }

/// Rectangle d'un écran.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }

/// Clé d'un écran dans la config : sa taille et son coin, assez stable d'un démarrage à l'autre.
pub fn key(s: Area) -> String { format!("{}x{}@{},{}", s.w, s.h, s.x, s.y) }

/// Garde toute la fenêtre (`ww` × `wh`) dans l'écran : les vues ouvertes ne sont jamais coupées.
pub fn clamp(s: Area, x: i32, y: i32, ww: i32, wh: i32) -> (i32, i32) {
    (x.clamp(s.x, (s.x + s.w - ww).max(s.x)), y.clamp(s.y, (s.y + s.h - wh).max(s.y)))
}

/// Aimants : au centre de l'écran et contre le haut, à moins de `tol` pixels.
pub fn snap(s: Area, x: i32, y: i32, ww: i32, tol: i32) -> (i32, i32) {
    let centre = s.x + (s.w - ww) / 2;
    (if (x - centre).abs() <= tol { centre } else { x }, if y - s.y <= tol { s.y } else { y })
}

/// Coin haut gauche de la fenêtre sur cet écran (None = place d'origine).
pub fn place(s: Area, p: Option<Pos>, ww: i32, wh: i32) -> (i32, i32) {
    let p = p.unwrap_or_default();
    clamp(s, s.x + (s.w - ww) / 2 + p.dx, s.y + p.dy, ww, wh)
}

/// Décalage à retenir pour une fenêtre posée en (x, y).
pub fn offset(s: Area, x: i32, y: i32, ww: i32) -> Pos { Pos { dx: x - (s.x + (s.w - ww) / 2), dy: y - s.y } }

/// Touches à tenir (« Ctrl+Alt », « Alt », « Shift+Alt », « Win+Alt ») → codes de touches virtuelles Windows.
/// Chaque entrée est une liste d'alternatives (Win gauche ou droite). Vide ou inconnu = rien.
pub fn keys(s: &str) -> Vec<Vec<i32>> {
    let mut out = Vec::new();
    for k in s.split('+').map(|k| k.trim().to_ascii_lowercase()).filter(|k| !k.is_empty()) {
        out.push(match k.as_str() {
            "ctrl" | "control" | "ctl" => vec![0x11],
            "alt" => vec![0x12],
            "shift" | "maj" => vec![0x10],
            "win" | "super" | "meta" => vec![0x5B, 0x5C],
            _ => return Vec::new(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: Area = Area { x: 0, y: 0, w: 1920, h: 1080 };
    const S2: Area = Area { x: 1920, y: -200, w: 2560, h: 1440 };

    #[test]
    fn origine() {
        assert_eq!(place(S, None, 680, 470), (620, 0));
        assert_eq!(place(S2, None, 680, 470), (1920 + 940, -200));
        assert_eq!(offset(S, 620, 0, 680), Pos::default());
    }
    #[test]
    fn aller_retour() {
        let p = offset(S2, 2100, -150, 680);
        assert_eq!(place(S2, Some(p), 680, 470), (2100, -150));
    }
    #[test]
    fn reste_dans_l_ecran() {
        assert_eq!(clamp(S, -50, -10, 680, 470), (0, 0));
        assert_eq!(clamp(S, 1800, 900, 680, 470), (1240, 610));
        // écran plus petit que la fenêtre : collée en haut à gauche
        assert_eq!(clamp(Area { x: 0, y: 0, w: 600, h: 400 }, 30, 30, 680, 470), (0, 0));
        // position retenue sur un grand écran, devenu plus petit
        assert_eq!(place(Area { x: 0, y: 0, w: 1366, h: 768 }, Some(Pos { dx: 900, dy: 0 }), 680, 470), (686, 0));
    }
    #[test]
    fn aimants() {
        assert_eq!(snap(S, 630, 12, 680, 18), (620, 0));
        assert_eq!(snap(S, 700, 40, 680, 18), (700, 40));
    }
    #[test]
    fn touches() {
        assert_eq!(keys("Ctrl+Alt"), vec![vec![0x11], vec![0x12]]);
        assert_eq!(keys("win + shift"), vec![vec![0x5B, 0x5C], vec![0x10]]);
        assert!(keys("").is_empty());
        assert!(keys("Ctrl+Q").is_empty());
    }
}
