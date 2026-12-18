//! Icônes vectorielles dessinées (nettes à toute échelle, identiques sur tous les Windows).
use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, pos2, vec2};

#[derive(Clone, Copy, PartialEq)]
pub enum Icon { Alarm, Play, Pause, Next, Prev, Edit, List, Break, Check, Circle, Stop, Calendar, Target, Note, Clip, Back, Close,
    Volume, Mute, Sun, Mic, MicOff, Cam, File, Terminal, Mirror, Download, Bell, Headset,
    Bolt, Gear, Lock, Chart, Tomato, Plus, Reset, Stretch, Moon, Globe, Key, Drop, Wifi, Wave, Eye, Rings, Breath, Flag, Clock,
    Mouse, Keyboard, Buds, Speaker, Phone, Gamepad, Watch, Rec }

fn tri(p: &egui::Painter, a: Pos2, b: Pos2, c: Pos2, col: Color32) {
    p.add(Shape::convex_polygon(vec![a, b, c], col, Stroke::NONE));
}

pub fn paint(p: &egui::Painter, r: Rect, icon: Icon, col: Color32) {
    let c = r.center();
    let s = r.width().min(r.height());
    match icon {
        Icon::Alarm => alarm(p, r, col, 0.0, 0.0),
        Icon::Bolt => {
            p.add(Shape::convex_polygon(vec![c + vec2(0.08 * s, -0.44 * s), c + vec2(-0.26 * s, 0.06 * s), c + vec2(-0.02 * s, 0.06 * s)], col, Stroke::NONE));
            p.add(Shape::convex_polygon(vec![c + vec2(0.02 * s, -0.06 * s), c + vec2(0.26 * s, -0.06 * s), c + vec2(-0.08 * s, 0.44 * s)], col, Stroke::NONE));
            p.add(Shape::convex_polygon(vec![c + vec2(-0.26 * s, 0.06 * s), c + vec2(0.02 * s, -0.06 * s), c + vec2(0.26 * s, -0.06 * s), c + vec2(-0.02 * s, 0.06 * s)], col, Stroke::NONE));
        }
        Icon::Gear => {
            let st = Stroke::new(0.08 * s, col);
            for k in 0..8 {
                let a = std::f32::consts::TAU * k as f32 / 8.0;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 0.26 * s, c + d * 0.42 * s], Stroke::new(0.12 * s, col));
            }
            p.circle_stroke(c, 0.27 * s, st);
            p.circle_stroke(c, 0.10 * s, st);
        }
        Icon::Lock => {
            let b = Rect::from_center_size(c + vec2(0.0, 0.12 * s), vec2(0.60 * s, 0.44 * s));
            p.rect_filled(b, 0.08 * s, col);
            let mut arc = Vec::new();
            for i in 0..=10 { let a = std::f32::consts::PI * i as f32 / 10.0; arc.push(c + vec2(0.18 * s * a.cos(), -0.10 * s - 0.20 * s * a.sin())); }
            arc.insert(0, c + vec2(0.18 * s, -0.10 * s + 0.02 * s));
            arc.push(c + vec2(-0.18 * s, -0.08 * s));
            p.add(Shape::line(arc, Stroke::new(0.08 * s, col)));
        }
        Icon::Chart => {
            for (i, h) in [0.30f32, 0.55, 0.42, 0.72].iter().enumerate() {
                let x = c.x + (-0.33 + 0.22 * i as f32) * s;
                p.rect_filled(Rect::from_min_max(pos2(x - 0.07 * s, c.y + (0.38 - h) * s), pos2(x + 0.07 * s, c.y + 0.38 * s)), 0.03 * s, col);
            }
        }
        Icon::Tomato => {
            p.circle_filled(c + vec2(0.0, 0.07 * s), 0.33 * s, col);
            for a in [-0.9f32, -0.3, 0.3, 0.9] {
                p.line_segment([c + vec2(0.0, -0.24 * s), c + vec2(0.20 * s * a.sin(), (-0.24 - 0.12 * a.cos().abs()) * s)], Stroke::new(0.07 * s, Color32::from_rgb(48, 209, 88)));
            }
        }
        Icon::Volume | Icon::Mute => {
            // haut-parleur, puis ondes (ou une croix si coupé)
            let st = Stroke::new(0.08 * s, col);
            p.rect_filled(Rect::from_min_max(c + vec2(-0.40 * s, -0.12 * s), c + vec2(-0.22 * s, 0.12 * s)), 0.02 * s, col);
            p.add(Shape::convex_polygon(vec![c + vec2(-0.24 * s, -0.12 * s), c + vec2(0.02 * s, -0.34 * s), c + vec2(0.02 * s, 0.34 * s), c + vec2(-0.24 * s, 0.12 * s)], col, Stroke::NONE));
            if icon == Icon::Mute {
                p.line_segment([c + vec2(0.14 * s, -0.14 * s), c + vec2(0.40 * s, 0.14 * s)], st);
                p.line_segment([c + vec2(0.14 * s, 0.14 * s), c + vec2(0.40 * s, -0.14 * s)], st);
            } else {
                for (k, r) in [(0.0f32, 0.16f32), (1.0, 0.30)] {
                    let _ = k;
                    let pts: Vec<Pos2> = (0..=8).map(|i| { let a = -0.9 + 1.8 * i as f32 / 8.0; c + vec2(0.06 * s + r * s * a.cos(), r * s * a.sin()) }).collect();
                    p.add(Shape::line(pts, st));
                }
            }
        }
        Icon::Sun => {
            p.circle_filled(c, 0.18 * s, col);
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::FRAC_PI_4;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 0.28 * s, c + d * 0.42 * s], Stroke::new(0.07 * s, col));
            }
        }
        Icon::Mic | Icon::MicOff => {
            let st = Stroke::new(0.07 * s, col);
            p.rect_filled(Rect::from_center_size(c + vec2(0.0, -0.12 * s), vec2(0.24 * s, 0.44 * s)), 0.12 * s, col);
            let pts: Vec<Pos2> = (0..=10).map(|i| { let a = std::f32::consts::PI * i as f32 / 10.0; c + vec2(0.24 * s * a.cos(), 0.04 * s + 0.20 * s * a.sin()) }).collect();
            p.add(Shape::line(pts, st));
            p.line_segment([c + vec2(0.0, 0.24 * s), c + vec2(0.0, 0.40 * s)], st);
            if icon == Icon::MicOff { p.line_segment([c + vec2(-0.36 * s, -0.36 * s), c + vec2(0.36 * s, 0.36 * s)], Stroke::new(0.08 * s, col)); }
        }
        Icon::Cam => {
            p.rect_filled(Rect::from_min_max(c + vec2(-0.42 * s, -0.22 * s), c + vec2(0.14 * s, 0.22 * s)), 0.06 * s, col);
            tri(p, c + vec2(0.16 * s, 0.0), c + vec2(0.42 * s, -0.20 * s), c + vec2(0.42 * s, 0.20 * s), col);
        }
        Icon::File => {
            let st = Stroke::new(0.07 * s, col);
            let (l, t, rr, b) = (c.x - 0.28 * s, c.y - 0.40 * s, c.x + 0.28 * s, c.y + 0.40 * s);
            p.add(Shape::line(vec![pos2(rr - 0.18 * s, t), pos2(l, t), pos2(l, b), pos2(rr, b), pos2(rr, t + 0.18 * s), pos2(rr - 0.18 * s, t), pos2(rr - 0.18 * s, t + 0.18 * s), pos2(rr, t + 0.18 * s)], st));
        }
        Icon::Terminal => {
            let st = Stroke::new(0.08 * s, col);
            p.rect_stroke(Rect::from_center_size(c, vec2(0.84 * s, 0.68 * s)), 0.08 * s, Stroke::new(0.06 * s, col), egui::StrokeKind::Middle);
            p.add(Shape::line(vec![c + vec2(-0.26 * s, -0.14 * s), c + vec2(-0.08 * s, 0.0), c + vec2(-0.26 * s, 0.14 * s)], st));
            p.line_segment([c + vec2(0.0, 0.16 * s), c + vec2(0.22 * s, 0.16 * s)], st);
        }
        Icon::Mirror => {
            p.circle_stroke(c, 0.38 * s, Stroke::new(0.07 * s, col));
            p.circle_filled(c + vec2(0.0, -0.08 * s), 0.12 * s, col);
            let pts: Vec<Pos2> = (0..=10).map(|i| { let a = std::f32::consts::PI * (1.0 + i as f32 / 10.0); c + vec2(0.20 * s * a.cos(), 0.30 * s + 0.16 * s * a.sin()) }).collect();
            p.add(Shape::line(pts, Stroke::new(0.07 * s, col)));
        }
        Icon::Download => {
            let st = Stroke::new(0.08 * s, col);
            p.line_segment([c + vec2(0.0, -0.38 * s), c + vec2(0.0, 0.16 * s)], st);
            p.add(Shape::line(vec![c + vec2(-0.20 * s, -0.04 * s), c + vec2(0.0, 0.18 * s), c + vec2(0.20 * s, -0.04 * s)], st));
            p.line_segment([c + vec2(-0.34 * s, 0.38 * s), c + vec2(0.34 * s, 0.38 * s)], st);
        }
        Icon::Bell => {
            let pts: Vec<Pos2> = vec![c + vec2(-0.32 * s, 0.22 * s), c + vec2(-0.24 * s, 0.10 * s), c + vec2(-0.24 * s, -0.10 * s), c + vec2(-0.14 * s, -0.28 * s),
                c + vec2(0.0, -0.34 * s), c + vec2(0.14 * s, -0.28 * s), c + vec2(0.24 * s, -0.10 * s), c + vec2(0.24 * s, 0.10 * s), c + vec2(0.32 * s, 0.22 * s)];
            p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
            p.circle_filled(c + vec2(0.0, 0.32 * s), 0.08 * s, col);
        }
        // appareils : dessin fixe (l'animation est dans ui::anim::device)
        Icon::Mouse | Icon::Keyboard | Icon::Buds | Icon::Speaker | Icon::Phone | Icon::Gamepad | Icon::Watch => {
            if let Some(k) = crate::ui::anim::kind_of(icon) { crate::ui::anim::device(p, r, k, 10.0, col, None); }
        }
        Icon::Rec => {
            // enregistrement : anneau fin et point plein, comme le bouton d'enregistrement d'écran d'iOS
            p.circle_stroke(c, 0.42 * s, Stroke::new(0.09 * s, col));
            p.circle_filled(c, 0.24 * s, col);
        }
        Icon::Headset => {
            let pts: Vec<Pos2> = (0..=12).map(|i| { let a = std::f32::consts::PI * (1.0 + i as f32 / 12.0); c + vec2(0.32 * s * a.cos(), 0.06 * s + 0.32 * s * a.sin()) }).collect();
            p.add(Shape::line(pts, Stroke::new(0.08 * s, col)));
            for dx in [-0.32f32, 0.32] { p.rect_filled(Rect::from_center_size(c + vec2(dx * s, 0.18 * s), vec2(0.16 * s, 0.30 * s)), 0.05 * s, col); }
        }
        Icon::Play => tri(p, c + vec2(-0.30 * s, -0.36 * s), c + vec2(0.40 * s, 0.0), c + vec2(-0.30 * s, 0.36 * s), col),
        Icon::Pause => {
            for dx in [-0.2f32, 0.2] {
                p.rect_filled(Rect::from_center_size(c + vec2(dx * s, 0.0), vec2(0.17 * s, 0.70 * s)), 0.05 * s, col);
            }
        }
        Icon::Next | Icon::Prev => {
            let d = if icon == Icon::Next { 1.0 } else { -1.0 };
            for off in [-0.22f32, 0.20] {
                let x = c.x + off * s * d;
                tri(p, pos2(x - 0.22 * s * d, c.y - 0.26 * s), pos2(x + 0.22 * s * d, c.y), pos2(x - 0.22 * s * d, c.y + 0.26 * s), col);
            }
        }
        Icon::Edit => {
            // crayon incliné à 45°
            let dir = vec2(1.0, -1.0).normalized();
            let n = vec2(dir.y, -dir.x) * 0.11 * s;
            let a = c - dir * 0.26 * s;
            let b = c + dir * 0.34 * s;
            p.add(Shape::convex_polygon(vec![a + n, b + n, b - n, a - n], col, Stroke::NONE));
            tri(p, a + n, a - n, a - dir * 0.16 * s, col);
            p.line_segment([pos2(r.left() + 0.18 * s, r.bottom() - 0.12 * s), pos2(r.right() - 0.18 * s, r.bottom() - 0.12 * s)], Stroke::new(0.07 * s, col));
        }
        Icon::List => {
            for k in -1..=1 {
                let y = c.y + k as f32 * 0.26 * s;
                p.circle_filled(pos2(c.x - 0.32 * s, y), 0.06 * s, col);
                p.line_segment([pos2(c.x - 0.16 * s, y), pos2(c.x + 0.38 * s, y)], Stroke::new(0.09 * s, col));
            }
        }
        Icon::Break => {
            // tasse : pause d'une heure
            let cup = Rect::from_min_max(c + vec2(-0.34 * s, -0.12 * s), c + vec2(0.18 * s, 0.34 * s));
            p.rect_filled(cup, egui::CornerRadius { nw: 0, ne: 0, sw: (0.14 * s) as u8, se: (0.14 * s) as u8 }, col);
            p.circle_stroke(c + vec2(0.26 * s, 0.08 * s), 0.11 * s, Stroke::new(0.07 * s, col));
            for dx in [-0.18f32, 0.0] {
                p.line_segment([c + vec2(dx * s, -0.24 * s), c + vec2(dx * s + 0.04 * s, -0.40 * s)], Stroke::new(0.06 * s, col));
            }
        }
        Icon::Check => {
            p.add(Shape::line(vec![c + vec2(-0.30 * s, 0.0), c + vec2(-0.08 * s, 0.24 * s), c + vec2(0.34 * s, -0.26 * s)], Stroke::new(0.12 * s, col)));
        }
        Icon::Circle => { p.circle_stroke(c, 0.30 * s, Stroke::new(0.08 * s, col)); }
        Icon::Plus => {
            let k = Stroke::new(0.13 * s, col);
            p.line_segment([c - vec2(0.36 * s, 0.0), c + vec2(0.36 * s, 0.0)], k);
            p.line_segment([c - vec2(0.0, 0.36 * s), c + vec2(0.0, 0.36 * s)], k);
        }
        Icon::Stretch => super::anim::stretch(p, r, 1.4, col),
        Icon::Eye => {
            let st = Stroke::new(0.07 * s, col);
            let top: Vec<Pos2> = (0..=16).map(|i| { let t = i as f32 / 16.0; let x = -0.42 + 0.84 * t; c + vec2(x * s, -0.30 * s * (1.0 - (2.0 * t - 1.0).powi(2))) }).collect();
            let bot: Vec<Pos2> = (0..=16).map(|i| { let t = i as f32 / 16.0; let x = -0.42 + 0.84 * t; c + vec2(x * s, 0.30 * s * (1.0 - (2.0 * t - 1.0).powi(2))) }).collect();
            p.add(Shape::line(top, st));
            p.add(Shape::line(bot, st));
            p.circle_filled(c, 0.13 * s, col);
        }
        Icon::Rings => {
            for (k, r) in [0.42f32, 0.29, 0.16].iter().enumerate() {
                let pts: Vec<Pos2> = (0..=24).map(|i| { let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * (0.78 - 0.12 * k as f32) * i as f32 / 24.0; c + vec2(a.cos(), a.sin()) * *r * s }).collect();
                p.add(Shape::line(pts, Stroke::new(0.09 * s, col)));
            }
        }
        Icon::Breath => {
            // fleur de la respiration : six pétales ronds
            for k in 0..6 {
                let a = std::f32::consts::TAU * k as f32 / 6.0;
                p.circle_stroke(c + vec2(a.cos(), a.sin()) * 0.17 * s, 0.17 * s, Stroke::new(0.06 * s, col));
            }
        }
        Icon::Flag => {
            p.line_segment([c + vec2(-0.26 * s, -0.40 * s), c + vec2(-0.26 * s, 0.42 * s)], Stroke::new(0.08 * s, col));
            p.add(Shape::convex_polygon(vec![c + vec2(-0.26 * s, -0.38 * s), c + vec2(0.34 * s, -0.22 * s), c + vec2(-0.26 * s, -0.04 * s)], col, Stroke::NONE));
        }
        Icon::Clock => {
            let st = Stroke::new(0.08 * s, col);
            p.circle_stroke(c, 0.38 * s, st);
            p.line_segment([c, c + vec2(0.0, -0.24 * s)], st);
            p.line_segment([c, c + vec2(0.17 * s, 0.08 * s)], st);
        }
        Icon::Globe => {
            let st = Stroke::new(0.07 * s, col);
            p.circle_stroke(c, 0.38 * s, st);
            p.line_segment([c + vec2(-0.38 * s, 0.0), c + vec2(0.38 * s, 0.0)], st);
            let ell: Vec<Pos2> = (0..=24).map(|i| { let a = std::f32::consts::TAU * i as f32 / 24.0; c + vec2(0.16 * s * a.cos(), 0.38 * s * a.sin()) }).collect();
            p.add(Shape::line(ell, st));
        }
        Icon::Key => {
            let st = Stroke::new(0.08 * s, col);
            let h = c + vec2(-0.18 * s, -0.10 * s);
            p.circle_stroke(h, 0.17 * s, st);
            let a = h + vec2(0.12 * s, 0.12 * s);
            let b = c + vec2(0.34 * s, 0.36 * s);
            p.line_segment([a, b], st);
            p.line_segment([c + vec2(0.22 * s, 0.24 * s), c + vec2(0.32 * s, 0.14 * s)], st);
            p.line_segment([c + vec2(0.12 * s, 0.14 * s), c + vec2(0.20 * s, 0.06 * s)], st);
        }
        Icon::Drop => {
            // pipette : une goutte
            let mut pts: Vec<Pos2> = (0..=16).map(|i| { let a = std::f32::consts::PI * (i as f32 / 16.0); c + vec2(0.26 * s * a.cos(), 0.12 * s + 0.26 * s * a.sin()) }).collect();
            pts.push(c + vec2(0.0, -0.42 * s));
            p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        Icon::Wifi => {
            let st = Stroke::new(0.08 * s, col);
            let o = c + vec2(0.0, 0.30 * s);
            p.circle_filled(o, 0.06 * s, col);
            for r in [0.22f32, 0.42, 0.62] {
                let pts: Vec<Pos2> = (0..=10).map(|i| { let a = -std::f32::consts::FRAC_PI_2 - 0.75 + 1.5 * i as f32 / 10.0; o + vec2(r * s * a.cos(), r * s * a.sin()) }).collect();
                p.add(Shape::line(pts, st));
            }
        }
        Icon::Wave => {
            // son : barres d'égaliseur
            for (i, h) in [0.30f32, 0.62, 0.84, 0.50, 0.24].iter().enumerate() {
                let x = c.x + (-0.32 + 0.16 * i as f32) * s;
                p.rect_filled(Rect::from_center_size(pos2(x, c.y), vec2(0.09 * s, h * s)), 0.045 * s, col);
            }
        }
        Icon::Moon => {
            // croissant : un arc dont l'épaisseur gonfle au milieu (pas de polygone concave à remplir)
            let (rad, n) = (0.30 * s, 28);
            let pts: Vec<(Pos2, f32)> = (0..=n).map(|i| {
                let f = i as f32 / n as f32;
                let a = (75.0 + f * 300.0f32).to_radians();
                (c + vec2(a.sin(), -a.cos()) * rad, (f * std::f32::consts::PI).sin())
            }).collect();
            for w in pts.windows(2) { p.line_segment([w[0].0, w[1].0], Stroke::new(0.03 * s + 0.24 * s * w[0].1.max(w[1].1).powf(0.9), col)); }
        }
        Icon::Reset => {
            // flèche circulaire : arc de 300° qui finit par une pointe
            let (rad, k) = (0.32 * s, Stroke::new(0.10 * s, col));
            let pts: Vec<egui::Pos2> = (0..=24).map(|i| { let a = -1.2 + i as f32 / 24.0 * 5.2; c + vec2(a.cos(), a.sin()) * rad }).collect();
            p.add(egui::Shape::line(pts, k));
            let a = -1.2f32;
            let tip = c + vec2(a.cos(), a.sin()) * rad;
            p.add(egui::Shape::convex_polygon(vec![tip + vec2(-0.20 * s, -0.02 * s), tip + vec2(0.06 * s, -0.18 * s), tip + vec2(0.06 * s, 0.16 * s)], col, Stroke::NONE));
        }
        Icon::Stop => { p.rect_filled(Rect::from_center_size(c, vec2(0.56 * s, 0.56 * s)), 0.10 * s, col); }
        Icon::Calendar => {
            let b = Rect::from_center_size(c + vec2(0.0, 0.04 * s), vec2(0.72 * s, 0.64 * s));
            p.rect_stroke(b, 0.10 * s, Stroke::new(0.07 * s, col), egui::StrokeKind::Middle);
            p.rect_filled(Rect::from_min_max(b.min, pos2(b.max.x, b.min.y + 0.18 * s)), 0.08 * s, col);
            for dx in [-0.18f32, 0.18] { p.line_segment([c + vec2(dx * s, -0.40 * s), c + vec2(dx * s, -0.24 * s)], Stroke::new(0.07 * s, col)); }
        }
        Icon::Note => {
            // feuille avec lignes
            let b = Rect::from_center_size(c, vec2(0.62 * s, 0.76 * s));
            p.rect_stroke(b, 0.10 * s, Stroke::new(0.07 * s, col), egui::StrokeKind::Middle);
            for k in 0..3 {
                let y = b.top() + (0.22 + 0.18 * k as f32) * s;
                let w = if k == 2 { 0.22 } else { 0.36 };
                p.line_segment([pos2(b.left() + 0.13 * s, y), pos2(b.left() + (0.13 + w) * s, y)], Stroke::new(0.07 * s, col));
            }
        }
        Icon::Clip => {
            // presse-papiers : planchette + pince
            let b = Rect::from_center_size(c + vec2(0.0, 0.05 * s), vec2(0.62 * s, 0.72 * s));
            p.rect_stroke(b, 0.10 * s, Stroke::new(0.07 * s, col), egui::StrokeKind::Middle);
            p.rect_filled(Rect::from_center_size(pos2(c.x, b.top()), vec2(0.30 * s, 0.16 * s)), 0.05 * s, col);
            for k in 0..2 {
                let y = b.top() + (0.28 + 0.18 * k as f32) * s;
                p.line_segment([pos2(b.left() + 0.14 * s, y), pos2(b.right() - 0.14 * s, y)], Stroke::new(0.06 * s, col));
            }
        }
        Icon::Back => {
            p.add(Shape::line(vec![c + vec2(0.12 * s, -0.28 * s), c + vec2(-0.16 * s, 0.0), c + vec2(0.12 * s, 0.28 * s)], Stroke::new(0.10 * s, col)));
        }
        Icon::Close => {
            for d in [vec2(0.24, 0.24), vec2(0.24, -0.24)] {
                p.line_segment([c - d * s, c + d * s], Stroke::new(0.09 * s, col));
            }
        }
        Icon::Target => {
            p.circle_stroke(c, 0.36 * s, Stroke::new(0.07 * s, col));
            p.circle_filled(c, 0.12 * s, col);
        }
    }
}

/// Bouton-icône rond : halo au survol, icône blanche (ou atténuée).
/// Bouton rond à icône. `tip` sert seulement d'étiquette d'accessibilité : pas de bulle au survol,
/// elle sortirait de la forme de l'encoche et Windows la couperait (la fenêtre est découpée à cette forme).
pub fn button(ui: &mut egui::Ui, icon: Icon, size: f32, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size + 14.0, size + 14.0), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    let t = ui.ctx().animate_bool(resp.id, resp.hovered());
    if t > 0.0 { ui.painter().circle_filled(rect.center(), rect.width() / 2.0, Color32::from_white_alpha((22.0 * t) as u8)); }
    let col = Color32::from_white_alpha((200.0 + 55.0 * t) as u8);
    let scale = if resp.is_pointer_button_down_on() { 0.88 } else { 1.0 };
    paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(size, size) * scale), icon, col);
    resp
}

/// Réveil qui sonne : `tilt` = inclinaison en radians (il se balance), `ring` = 0–1, force des ondes de chaque côté.
pub fn alarm(p: &egui::Painter, r: Rect, col: Color32, tilt: f32, ring: f32) {
    let c = r.center();
    let s = r.width().min(r.height());
    let (sn, cs) = tilt.sin_cos();
    let at = |x: f32, y: f32| c + vec2(x * cs - y * sn, x * sn + y * cs) * s;
    let st = Stroke::new(0.075 * s, col);
    // cadran
    p.circle_stroke(at(0.0, 0.05), 0.30 * s, st);
    // deux cloches et le marteau
    for d in [-1.0f32, 1.0] {
        let mut pts = Vec::new();
        for i in 0..=8 {
            let a = std::f32::consts::PI * i as f32 / 8.0;
            pts.push(at(d * 0.27 + 0.13 * a.cos(), -0.30 - 0.11 * a.sin()));
        }
        p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
        // pieds
        p.line_segment([at(d * 0.18, 0.30), at(d * 0.28, 0.42)], st);
    }
    p.line_segment([at(0.0, -0.25), at(0.0, -0.36)], st);
    // aiguilles
    p.line_segment([at(0.0, 0.05), at(0.0, -0.12)], st);
    p.line_segment([at(0.0, 0.05), at(0.12, 0.10)], st);
    // ondes sonores, hors rotation
    if ring > 0.0 {
        for d in [-1.0f32, 1.0] {
            for k in 0..2 {
                let rad = (0.48 + 0.14 * k as f32) * s;
                let a = col.gamma_multiply(ring * (0.9 - 0.35 * k as f32));
                let mut arc = Vec::new();
                for i in 0..=6 {
                    let t = -0.55 + 1.1 * i as f32 / 6.0;
                    arc.push(c + vec2(d * rad * t.cos(), rad * t.sin() - 0.1 * s));
                }
                p.add(Shape::line(arc, Stroke::new(0.06 * s, a)));
            }
        }
    }
}

/// Page de calendrier avec le jour : `flip` 0→1 = la page précédente bascule vers le haut et découvre la nouvelle.
pub fn calendar_day(p: &egui::Painter, r: Rect, col: Color32, day: u32, month: &str, flip: f32) {
    let s = r.width().min(r.height());
    let b = Rect::from_center_size(r.center(), vec2(0.86 * s, 0.86 * s));
    let rad = 0.14 * s;
    let head = 0.26 * s;
    let page = |p: &egui::Painter, rect: Rect, txt: String| {
        p.rect_filled(rect, rad, Color32::from_rgb(245, 245, 247));
        p.rect_filled(Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + head)), egui::CornerRadius { nw: rad as u8, ne: rad as u8, sw: 0, se: 0 }, col);
        if rect.height() > head + 4.0 {
            p.text(pos2(rect.center().x, rect.min.y + head / 2.0), egui::Align2::CENTER_CENTER, super::lang::tr(month), egui::FontId::proportional(0.17 * s), Color32::WHITE);
            p.text(pos2(rect.center().x, rect.min.y + head + (rect.height() - head) / 2.0), egui::Align2::CENTER_CENTER, txt,
                   egui::FontId::proportional(0.42 * s * (rect.height() / b.height()).clamp(0.2, 1.0)), Color32::from_rgb(28, 28, 30));
        }
    };
    page(p, b, day.to_string());
    // ancienne page qui s'envole : elle se replie vers le haut (hauteur qui fond) en pâlissant
    if flip < 1.0 {
        let k = 1.0 - flip;
        let old = Rect::from_min_max(b.min, pos2(b.max.x, b.min.y + b.height() * k));
        let mut painter = p.clone();
        painter.set_opacity(0.4 + 0.6 * k);
        page(&painter, old, day.saturating_sub(1).max(1).to_string());
    }
    // anneaux de reliure
    for d in [-0.2f32, 0.2] {
        let c = pos2(b.center().x + d * s, b.min.y);
        p.line_segment([c + vec2(0.0, -0.07 * s), c + vec2(0.0, 0.06 * s)], Stroke::new(0.06 * s, Color32::from_rgb(200, 200, 205)));
    }
}

/// Batterie qui se remplit jusqu'à `fill` (0–1), avec un éclair qui apparaît (`bolt` 0–1).
pub fn charging(p: &egui::Painter, r: Rect, col: Color32, fill: f32, bolt: f32) {
    let s = r.height();
    let body = Rect::from_center_size(r.center() - vec2(0.06 * s, 0.0), vec2(r.width() - 0.2 * s, 0.62 * s));
    p.rect_stroke(body, 0.16 * s, Stroke::new(0.07 * s, col.gamma_multiply(0.8)), egui::StrokeKind::Middle);
    p.rect_filled(Rect::from_center_size(pos2(body.right() + 0.08 * s, body.center().y), vec2(0.08 * s, 0.24 * s)), 0.03 * s, col.gamma_multiply(0.8));
    let inner = body.shrink(0.10 * s);
    p.rect_filled(Rect::from_min_size(inner.min, vec2(inner.width() * fill.clamp(0.0, 1.0), inner.height())), 0.08 * s, col);
    if bolt > 0.0 {
        let b = Rect::from_center_size(body.center(), vec2(0.7 * s, 0.7 * s) * (0.6 + 0.4 * bolt));
        paint(p, b, Icon::Bolt, Color32::WHITE.gamma_multiply(bolt));
    }
}
