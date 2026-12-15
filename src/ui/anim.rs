//! Petites animations dessinées à la main (aucune image) : bonhomme qui s'étire, café qui fume, confettis.
use eframe::egui::{self, pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};

fn ease(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

/// Bonhomme qui s'étire, cycle de 3,2 s : bras qui montent au-dessus de la tête, penché à gauche puis à droite,
/// puis bras qui redescendent. `t` en secondes.
pub fn stretch(p: &Painter, r: Rect, t: f32, col: Color32) {
    let s = r.width().min(r.height());
    let u = (t % 3.2) / 3.2;
    // bras : 0 = le long du corps, 1 = tendus au-dessus de la tête
    let up = if u < 0.25 { ease(u / 0.25) } else if u < 0.8 { 1.0 } else { 1.0 - ease((u - 0.8) / 0.2) };
    // inclinaison du buste : gauche puis droite pendant que les bras sont en haut
    let lean = if (0.25..0.8).contains(&u) { ((u - 0.25) / 0.55 * std::f32::consts::TAU).sin() * 0.32 } else { 0.0 };
    let k = Stroke::new((0.065f32 * s).max(1.5), col);
    let c = r.center();
    let hip = c + vec2(0.0, 0.16 * s);
    // jambes
    p.line_segment([hip, hip + vec2(-0.13 * s, 0.30 * s)], k);
    p.line_segment([hip, hip + vec2(0.13 * s, 0.30 * s)], k);
    // buste incliné autour de la hanche
    let dir = vec2(lean.sin(), -lean.cos());
    let neck = hip + dir * (0.32 * s);
    p.line_segment([hip, neck], k);
    let head = neck + dir * (0.12 * s);
    p.circle_filled(head, 0.095 * s, col);
    // bras : de l'épaule, angle interpolé entre « en bas » et « au-dessus de la tête » (+ un petit balancement)
    let sh = hip + dir * (0.27 * s);
    let base = lean.to_degrees();
    for side in [-1.0f32, 1.0] {
        let down = 160.0 * side; // presque le long du corps
        let over = 32.0 * side;  // bras en V au-dessus de la tête, sans cacher le visage
        let a = (down + (over - down) * up + base).to_radians();
        let elbow = sh + vec2(a.sin(), -a.cos()) * (0.15 * s);
        let a2 = (down + (over * 0.8 - down) * up + base).to_radians();
        let hand = elbow + vec2(a2.sin(), -a2.cos()) * (0.14 * s);
        p.line_segment([sh, elbow], k);
        p.line_segment([elbow, hand], k);
    }
}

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
