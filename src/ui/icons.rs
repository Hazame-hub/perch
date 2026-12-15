//! Icônes vectorielles dessinées (nettes à toute échelle, identiques sur tous les Windows).
use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, pos2, vec2};

#[derive(Clone, Copy, PartialEq)]
pub enum Icon { Play, Pause, Next, Prev, Edit, List, Break, Check, Circle, Stop, Calendar, Target, Note, Clip, Back, Close }

fn tri(p: &egui::Painter, a: Pos2, b: Pos2, c: Pos2, col: Color32) {
    p.add(Shape::convex_polygon(vec![a, b, c], col, Stroke::NONE));
}

pub fn paint(p: &egui::Painter, r: Rect, icon: Icon, col: Color32) {
    let c = r.center();
    let s = r.width().min(r.height());
    match icon {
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
pub fn button(ui: &mut egui::Ui, icon: Icon, size: f32, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size + 14.0, size + 14.0), egui::Sense::click());
    let resp = resp.on_hover_text(tip);
    let t = ui.ctx().animate_bool(resp.id, resp.hovered());
    if t > 0.0 { ui.painter().circle_filled(rect.center(), rect.width() / 2.0, Color32::from_white_alpha((22.0 * t) as u8)); }
    let col = Color32::from_white_alpha((200.0 + 55.0 * t) as u8);
    let scale = if resp.is_pointer_button_down_on() { 0.88 } else { 1.0 };
    paint(ui.painter(), Rect::from_center_size(rect.center(), vec2(size, size) * scale), icon, col);
    resp
}
