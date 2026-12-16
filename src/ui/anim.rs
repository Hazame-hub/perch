//! Petites animations dessinées à la main (aucune image) : bonhomme qui s'étire, café qui fume, confettis.
use eframe::egui::{self, pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};

fn ease(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

/// Trait épais à bouts ronds (style pictogramme Apple).
fn limb(p: &Painter, a: Pos2, b: Pos2, w: f32, col: Color32) {
    p.line_segment([a, b], Stroke::new(w, col));
    p.circle_filled(a, w / 2.0, col);
    p.circle_filled(b, w / 2.0, col);
}

/// Bonhomme qui s'étire, façon pictogramme Apple (« figure » des SF Symbols / anneau Debout) : tête ronde détachée,
/// buste plein, membres épais à bouts ronds. Cycle de 3,2 s : bras qui montent, penché à gauche puis à droite,
/// bras qui redescendent. `t` en secondes.
pub fn stretch(p: &Painter, r: Rect, t: f32, col: Color32) {
    let s = r.width().min(r.height());
    let u = (t % 3.2) / 3.2;
    let up = if u < 0.25 { ease(u / 0.25) } else if u < 0.8 { 1.0 } else { 1.0 - ease((u - 0.8) / 0.2) };
    let lean = if (0.25..0.8).contains(&u) { ((u - 0.25) / 0.55 * std::f32::consts::TAU).sin() * 0.26 } else { 0.0 };
    let c = r.center();
    let hip = c + vec2(0.0, 0.10 * s);
    let (wl, wb) = (0.105 * s, 0.17 * s);
    // jambes : deux capsules un peu écartées
    for side in [-1.0f32, 1.0] {
        limb(p, hip + vec2(side * 0.045 * s, 0.0), hip + vec2(side * 0.085 * s, 0.33 * s), wl, col);
    }
    // buste : une capsule large, inclinée autour de la hanche
    let dir = vec2(lean.sin(), -lean.cos());
    let chest = hip + dir * (0.22 * s);
    limb(p, hip, chest, wb, col);
    // tête détachée du buste
    p.circle_filled(chest + dir * (0.205 * s), 0.095 * s, col);
    // bras : de l'épaule, coude légèrement plié, du « le long du corps » au V au-dessus de la tête
    let sh = chest + dir * (0.02 * s);
    let base = lean.to_degrees();
    for side in [-1.0f32, 1.0] {
        let sh_side = sh + vec2(dir.y, -dir.x) * (-side * 0.07 * s);
        let down = 168.0 * side;
        let over = 28.0 * side;
        let a = (down + (over - down) * up + base).to_radians();
        let elbow = sh_side + vec2(a.sin(), -a.cos()) * (0.15 * s);
        let a2 = (down + (over * 0.7 - down) * up + base).to_radians();
        let hand = elbow + vec2(a2.sin(), -a2.cos()) * (0.14 * s);
        limb(p, sh_side, elbow, wl, col);
        limb(p, elbow, hand, wl, col);
    }
}

/// Violet des modes de concentration d'Apple, pour « Ne pas déranger ».
pub const FOCUS: Color32 = Color32::from_rgb(110, 100, 240);

/// Anneau de progression façon Apple : piste sombre + arc épais à bouts ronds, départ en haut.
pub fn ring(p: &Painter, c: Pos2, r: f32, frac: f32, col: Color32) {
    let w = (r * 0.36).max(2.5);
    p.circle_stroke(c, r, Stroke::new(w, col.gamma_multiply(0.22)));
    let f = frac.clamp(0.0, 1.0);
    if f <= 0.001 { return; }
    let n = (60.0 * f).ceil().max(2.0) as usize;
    let pts: Vec<Pos2> = (0..=n).map(|i| { let a = std::f32::consts::TAU * f * i as f32 / n as f32; c + vec2(a.sin(), -a.cos()) * r }).collect();
    p.add(Shape::line(pts.clone(), Stroke::new(w, col)));
    p.circle_filled(pts[0], w / 2.0, col);
    p.circle_filled(*pts.last().unwrap(), w / 2.0, col);
}

/// Cyan de l'anneau « Debout » d'Apple, pour le rappel d'étirement.
pub const STAND: Color32 = Color32::from_rgb(64, 214, 255);

/// Tasse de café et sa vapeur. `swirl` (0–1) : tourbillon après un clic, qui retombe tout seul.
pub fn coffee(p: &Painter, r: Rect, t: f32, swirl: f32, col: Color32) {
    let s = r.width().min(r.height());
    let c = r.center() + vec2(-0.04 * s, 0.12 * s);
    let cup = Rect::from_min_max(c + vec2(-0.26 * s, -0.10 * s), c + vec2(0.18 * s, 0.30 * s));
    p.rect_filled(cup, egui::CornerRadius { nw: 2, ne: 2, sw: (0.13 * s) as u8, se: (0.13 * s) as u8 }, col);
    p.circle_stroke(c + vec2(0.25 * s, 0.07 * s), 0.09 * s, Stroke::new(0.055 * s, col));
    p.line_segment([c + vec2(-0.34 * s, 0.34 * s), c + vec2(0.30 * s, 0.34 * s)], Stroke::new(0.045 * s, col.gamma_multiply(0.7)));
    // vapeur : trois volutes qui montent et s'effacent ; le clic les fait tourner plus vite et plus large
    let speed = 0.8 + 2.4 * swirl;
    for (i, dx) in [-0.15f32, -0.04, 0.07].iter().enumerate() {
        let ph = t * speed + i as f32 * 1.7;
        let pts: Vec<Pos2> = (0..14).map(|j| {
            let f = j as f32 / 13.0;
            let amp = (0.035 + 0.16 * swirl) * s * (0.4 + f);
            let x = c.x + dx * s + (ph * 2.0 - f * 7.0).sin() * amp + swirl * (f * 9.0 + ph).cos() * 0.06 * s * f;
            pos2(x, cup.top() - 0.05 * s - f * (0.40 + 0.22 * swirl) * s)
        }).collect();
        // fondu vers le haut : on dessine par petits morceaux de plus en plus transparents
        for w in 0..pts.len() - 1 {
            let f = w as f32 / (pts.len() - 1) as f32;
            let a = (1.0 - f) * (0.55 + 0.25 * ((ph * 1.3).sin() * 0.5 + 0.5));
            p.line_segment([pts[w], pts[w + 1]], Stroke::new(0.045 * s, col.gamma_multiply(a)));
        }
    }
}

/// Confettis qui jaillissent de `from` puis retombent (âge en secondes, ~1,6 s).
pub fn confetti(p: &Painter, from: Pos2, age: f32, cols: &[Color32]) {
    if !(0.0..1.6).contains(&age) || cols.is_empty() { return; }
    for i in 0..26 {
        // pseudo-hasard stable par confetti
        let h = ((i as f32 * 12.9898).sin() * 43758.545).fract().abs();
        let h2 = ((i as f32 * 78.233).sin() * 12345.678).fract().abs();
        // l'encoche est basse et large : les confettis partent surtout sur les côtés, petit saut puis retombée
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let vx = side * (90.0 + 220.0 * h);
        let vy = -(40.0 + 70.0 * h2);
        let x = from.x + vx * age * (1.0 - 0.3 * age / 1.6);
        let y = from.y + vy * age + 90.0 * age * age;
        let a = (1.0 - age / 1.6).clamp(0.0, 1.0);
        let c = cols[i % cols.len()].gamma_multiply(a);
        let rot = age * (6.0 + 10.0 * h) + h * 6.0;
        let (dx, dy) = (rot.cos() * 4.2, rot.sin() * 4.2);
        let q = pos2(x, y);
        p.add(Shape::convex_polygon(vec![q + vec2(-dx, -dy), q + vec2(-dy * 0.4, dx * 0.4), q + vec2(dx, dy), q + vec2(dy * 0.4, -dx * 0.4)], c, Stroke::NONE));
    }
}

/// Genre d'appareil d'une icône d'appareil.
pub fn kind_of(i: crate::ui::icons::Icon) -> Option<crate::ui::devices::Kind> {
    use crate::ui::devices::Kind;
    use crate::ui::icons::Icon;
    Some(match i { Icon::Mouse => Kind::Mouse, Icon::Keyboard => Kind::Keyboard, Icon::Buds => Kind::Buds, Icon::Speaker => Kind::Speaker,
        Icon::Phone => Kind::Phone, Icon::Gamepad => Kind::Gamepad, Icon::Watch => Kind::Watch, _ => return None })
}

/// Appareil qui se connecte, dessiné dans `r` (repère 24×24) et animé pendant ~3 s après `t` = 0 :
/// souris en petit huit avec traîne, touches qui s'allument, écouteurs qui tombent, ondes, vibration…
/// Au-delà de 3,2 s (ou `t` grand), le dessin est fixe.
pub fn device(p: &Painter, r: Rect, k: crate::ui::devices::Kind, t: f32, col: Color32, battery: Option<u8>) {
    use crate::ui::devices::Kind;
    let sc = r.width().min(r.height()) / 24.0;
    let o = r.center() - vec2(12.0, 12.0) * sc;
    let u = |x: f32, y: f32| o + vec2(x, y) * sc;
    let live = t < 3.2;
    let w = 1.7 * sc;
    let st = Stroke::new(w, col);
    let rrect = |x: f32, y: f32, ww: f32, hh: f32, rad: f32, fill: bool, c: Color32| {
        let rc = Rect::from_min_size(u(x, y), vec2(ww, hh) * sc);
        if fill { p.rect_filled(rc, rad * sc, c); } else { p.rect_stroke(rc, rad * sc, Stroke::new(w, c), egui::StrokeKind::Middle); }
    };
    match k {
        Kind::Mouse => {
            // petit huit pendant 2,4 s, molette qui défile, deux points de traîne
            let a = if live { t / 2.4 * std::f32::consts::TAU } else { 0.0 };
            let d = vec2(2.5 * a.sin(), -1.5 * (2.0 * a).sin()) * if live { 1.0 } else { 0.0 };
            let body = Rect::from_min_size(u(7.0, 3.0) + d * sc, vec2(10.0, 17.0) * sc);
            p.rect_stroke(body, 5.0 * sc, st, egui::StrokeKind::Middle);
            let wy = if live { 1.3 * ((t * 5.0).sin() * 0.5 + 0.5) } else { 0.0 };
            p.line_segment([u(12.0, 6.0 + wy) + d * sc, u(12.0, 9.5 + wy) + d * sc], st);
            if live {
                let f = (1.0 - (t - 1.2).abs() / 1.2).clamp(0.0, 1.0) * 0.6;
                p.circle_filled(u(4.0, 18.0), 0.9 * sc, col.gamma_multiply(f));
                p.circle_filled(u(2.5, 20.0), 0.7 * sc, col.gamma_multiply(f * 0.7));
            }
        }
        Kind::Keyboard => {
            rrect(2.0, 5.5, 20.0, 13.5, 2.5, false, col);
            for i in 0..11 {
                let (x, y, ww) = if i < 5 { (4.2 + i as f32 * 3.3, 8.0, 2.4) } else if i < 10 { (4.2 + (i - 5) as f32 * 3.3, 11.2, 2.4) } else { (7.5, 14.4, 9.0) };
                let lit = live && { let k = t - i as f32 * 0.12; (0.0..0.35).contains(&k) };
                rrect(x, y, ww, 2.2, 0.5, true, col.gamma_multiply(if lit || !live { 1.0 } else { 0.4 }));
            }
        }
        Kind::Buds => {
            for (i, (x, flip)) in [(8.0f32, -1.0f32), (16.0, 1.0)].into_iter().enumerate() {
                let k = if live { ((t - 0.18 * i as f32) / 0.5).clamp(0.0, 1.0) } else { 1.0 };
                let dy = -9.0 * (1.0 - back(k));
                let a = k.min(1.0);
                let c = col.gamma_multiply(a);
                p.add(Shape::ellipse_filled(u(x, 8.0 + dy), vec2(3.2, 3.6) * sc, c));
                let sx = if flip > 0.0 { x + 0.6 } else { x - 2.8 };
                rrect(sx, 9.0 + dy, 2.2, 10.0, 1.1, true, c);
            }
        }
        Kind::Headphones => {
            let pts: Vec<Pos2> = (0..=16).map(|i| { let a = std::f32::consts::PI * (1.0 + i as f32 / 16.0); u(12.0 + 8.0 * a.cos(), 12.0 + 8.0 * a.sin()) }).collect();
            p.add(Shape::line(pts, st));
            let s = if live { 1.0 + 0.14 * ((t * 7.0).sin().max(0.0)) } else { 1.0 };
            for x in [4.75f32, 19.25] { p.rect_filled(Rect::from_center_size(u(x, 16.5), vec2(4.5, 7.0) * sc * s), 1.8 * sc, col); }
        }
        Kind::Speaker => {
            rrect(5.0, 3.0, 10.0, 18.0, 3.0, false, col);
            p.circle_filled(u(10.0, 14.5), 3.0 * sc, col);
            p.circle_filled(u(10.0, 7.0), 1.2 * sc, col);
            for (i, rad) in [5.0f32, 8.0].into_iter().enumerate() {
                let ph = if live { ((t - 0.3 * i as f32) / 1.6).rem_euclid(1.0) } else { 0.5 };
                let a = if live { (1.0 - ph) * (ph * 2.5).min(1.0) } else { 1.0 };
                let pts: Vec<Pos2> = (0..=8).map(|j| { let an = -0.65 + 1.3 * j as f32 / 8.0; u(12.5 + rad * an.cos() + ph * 2.0 - 1.0, 12.5 + rad * an.sin()) }).collect();
                p.add(Shape::line(pts, Stroke::new(w * 0.9, col.gamma_multiply(a))));
            }
        }
        Kind::Phone => {
            let buzz = live && (t % 1.8) < 0.65;
            let dx = if buzz { (t * 60.0).sin() * 1.0 } else { 0.0 };
            let rc = Rect::from_min_size(u(7.0 + dx, 2.5), vec2(10.0, 19.0) * sc);
            p.rect_stroke(rc, 2.6 * sc, st, egui::StrokeKind::Middle);
            p.line_segment([u(10.5 + dx, 5.0), u(13.5 + dx, 5.0)], st);
            if buzz { for x in [4.0f32, 20.0] { p.line_segment([u(x, 9.0), u(x, 15.0)], st); } }
        }
        Kind::Gamepad => {
            let pts = [u(6.5, 7.0), u(17.5, 7.0), u(21.8, 12.6), u(20.6, 17.2), u(16.2, 18.3), u(14.5, 16.0), u(9.5, 16.0), u(7.8, 18.3), u(3.4, 17.2), u(2.2, 12.6)];
            p.add(Shape::closed_line(pts.to_vec(), st));
            p.line_segment([u(7.5, 10.0), u(7.5, 14.0)], st);
            p.line_segment([u(5.5, 12.0), u(9.5, 12.0)], st);
            let cols = [Color32::from_rgb(255, 55, 95), Color32::from_rgb(48, 209, 88), Color32::from_rgb(10, 132, 255)];
            for (i, (x, y)) in [(16.5f32, 10.8f32), (18.6, 12.9), (14.4, 12.9)].into_iter().enumerate() {
                let on = !live || ((t - 0.25 * i as f32) % 1.5) < 0.45;
                p.circle_filled(u(x, y), 1.1 * sc, cols[i].gamma_multiply(if on { 1.0 } else { 0.35 }));
            }
        }
        Kind::Watch => {
            rrect(8.5, 1.5, 7.0, 4.0, 1.0, true, col.gamma_multiply(0.55));
            rrect(8.5, 18.5, 7.0, 4.0, 1.0, true, col.gamma_multiply(0.55));
            p.circle_stroke(u(12.0, 12.0), 6.6 * sc, st);
            let a = if live { t / 3.0 * std::f32::consts::TAU } else { 0.0 } - std::f32::consts::FRAC_PI_2;
            p.line_segment([u(12.0, 12.0), u(12.0 + 4.4 * a.cos(), 12.0 + 4.4 * a.sin())], st);
            p.circle_filled(u(12.0, 12.0), 1.0 * sc, col);
        }
        Kind::Pen | Kind::Other => {
            let pts: Vec<Pos2> = (0..=12).map(|i| { let a = std::f32::consts::PI * (1.0 + i as f32 / 12.0); u(12.0 + 7.7 * a.cos(), 13.5 + 7.7 * a.sin()) }).collect();
            p.add(Shape::line(pts, st));
            for x in [4.3f32, 19.7] { p.rect_filled(Rect::from_center_size(u(x, 16.5), vec2(3.8, 7.0) * sc), 1.2 * sc, col); }
        }
    }
    let _ = battery;
}

/// Courbe « back-out » (léger dépassement puis retour).
fn back(t: f32) -> f32 { let c = 1.7; let x = t - 1.0; 1.0 + (c + 1.0) * x * x * x + c * x * x }

/// Anneau de batterie autour du badge (vert, rouge sous 15 %), qui se remplit pendant la première seconde.
pub fn battery_ring(p: &Painter, c: Pos2, rad: f32, pct: u8, t: f32) {
    let f = (pct as f32 / 100.0) * ease(t / 0.9);
    p.circle_stroke(c, rad, Stroke::new(2.2, Color32::from_white_alpha(30)));
    let col = if pct < 15 { Color32::from_rgb(255, 69, 58) } else { Color32::from_rgb(48, 209, 88) };
    ring(p, c, rad, f, col);
}
