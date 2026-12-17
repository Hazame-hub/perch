//! Déplacer l'encoche : tenir Ctrl+Alt (réglable, `move_keys`), puis cliquer-glisser l'encoche.
//! Aimants au centre et en haut ; la position est retenue pour chaque écran ; double-clic (touches tenues),
//! « recentrer » dans la barre de commandes ou les réglages : retour au centre.
use super::*;
use perch::worklog::position::{self, Area};
use ui::display::{self, Screen};

#[derive(Default)]
pub(crate) struct Move {
    drag: Option<Drag>,
    was_down: bool,
    /// dernier clic sans déplacement (pour le double-clic)
    last_click: Option<Instant>,
    /// touches tenues sur l'encoche : le mode « déplacer » est montré
    pub armed: bool,
    /// pixels par point de la dernière image
    pub ppp: f32,
}
struct Drag { cursor: (f32, f32), win: (i32, i32), moved: bool }
impl Move { pub fn dragging(&self) -> bool { self.drag.is_some() } }

fn area(s: Screen) -> Area { Area { x: s.x, y: s.y, w: s.w, h: s.h } }
fn win_px(ctx: &egui::Context) -> (i32, i32) { let p = ctx.pixels_per_point(); ((WIN.x * p).round() as i32, (WIN.y * p).round() as i32) }

impl App {
    fn move_keys_held(&self) -> bool {
        if self.x.demo_move() { return true; }
        let keys = position::keys(&self.cfg.move_keys);
        !keys.is_empty() && keys.iter().all(|alt| alt.iter().any(|vk| ui::wintools::key(*vk)))
    }

    /// Coin haut gauche à donner à la fenêtre sur cet écran (position retenue, sinon centrée en haut).
    pub(crate) fn spot(&self, ctx: &egui::Context, s: Screen) -> (i32, i32) {
        let (ww, wh) = win_px(ctx);
        position::place(area(s), self.cfg.positions.get(&position::key(area(s))).copied(), ww, wh)
    }

    /// À chaque image. true = le mode « déplacer » prend la souris (pas de survol, pas de clic sur les boutons).
    pub(crate) fn move_tick(&mut self, ctx: &egui::Context, inside: bool) -> bool {
        let down = ui::wintools::mouse_down();
        self.x.mv.ppp = ctx.pixels_per_point();
        let press = down && !self.x.mv.was_down;
        self.x.mv.was_down = down;
        if inside { ctx.request_repaint_after(Duration::from_millis(80)); }
        if let Some(d) = self.x.mv.drag.as_mut() {
            if down {
                ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                ctx.request_repaint();
                let Some((cx, cy)) = sys::cursor() else { return true };
                let (dx, dy) = (cx - d.cursor.0, cy - d.cursor.1);
                if dx.abs() + dy.abs() > 3.0 { d.moved = true; }
                if !d.moved { return true; }
                let (ww, wh) = win_px(ctx);
                let (mut x, mut y) = (d.win.0 + dx.round() as i32, d.win.1 + dy.round() as i32);
                if let Some(s) = display::screen_at(cx as i32, cy as i32) {
                    let tol = (18.0 * ctx.pixels_per_point()) as i32;
                    (x, y) = position::snap(area(s), x, y, ww, tol);
                    (x, y) = position::clamp(area(s), x, y, ww, wh);
                }
                if self.x.screen_pos() != Some((x, y)) {
                    self.x.set_screen_pos(Some((x, y)));
                    let ppp = ctx.pixels_per_point();
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos2(x as f32 / ppp, y as f32 / ppp)));
                }
                return true;
            }
            // relâché
            let moved = d.moved;
            self.x.mv.drag = None;
            if moved { self.move_save(); }
            else if self.x.mv.last_click.is_some_and(|t| t.elapsed() < Duration::from_millis(450)) { self.x.mv.last_click = None; self.recenter(); }
            else { self.x.mv.last_click = Some(Instant::now()); }
            return true;
        }
        self.x.mv.armed = inside && !self.x.hidden && self.move_keys_held();
        if !self.x.mv.armed { return false; }
        ctx.set_cursor_icon(egui::CursorIcon::Grab);
        if press && let (Some(c), Some(w)) = (sys::cursor(), self.x.screen_pos()) {
            self.x.mv.drag = Some(Drag { cursor: c, win: w, moved: false });
        }
        true
    }

    /// Fin du glisser : on retient le décalage pour l'écran où l'encoche est posée, et cet écran devient le sien.
    fn move_save(&mut self) {
        let Some((x, y)) = self.x.screen_pos() else { return };
        let ppp = self.x.mv.ppp.max(0.5);
        let ww = (WIN.x * ppp).round() as i32;
        let screens = display::screens();
        let Some((i, s)) = screens.iter().copied().enumerate().find(|(_, s)| { let c = x + ww / 2; c >= s.x && c < s.x + s.w && y >= s.y && y < s.y + s.h })
            .or_else(|| screens.iter().copied().enumerate().find(|(_, s)| s.primary)) else { return };
        let p = position::offset(area(s), x, y, ww);
        let k = position::key(area(s));
        if p == Default::default() { self.cfg.positions.remove(&k); } else { self.cfg.positions.insert(k, p); }
        let follows_mouse = matches!(self.cfg.screen.trim().to_ascii_lowercase().as_str(), "mouse" | "souris");
        if !follows_mouse { self.cfg.screen = if s.primary { "primary".into() } else { (i + 1).to_string() }; }
        let _ = self.cfg.save(&data_dir().join("config.json"));
        self.x.replace_soon();
        let hint = format!("{} + {}", self.cfg.move_keys, tr("double-clic : au centre"));
        self.badge(Icon::Check, format!("{} · {hint}", tr("Position retenue")), pal().accent, 2.6);
    }

    /// Retour à la place d'origine (centrée en haut) sur l'écran actuel.
    pub(crate) fn recenter(&mut self) {
        let screens = display::screens();
        let at = self.x.screen_pos().and_then(|(x, y)| {
            let ww = (WIN.x * self.x.mv.ppp.max(0.5)).round() as i32;
            display::screen_at(x + ww / 2, y)
        });
        match at {
            Some(s) => { self.cfg.positions.remove(&position::key(area(s))); }
            None if screens.is_empty() => self.cfg.positions.clear(),
            None => {}
        }
        let _ = self.cfg.save(&data_dir().join("config.json"));
        self.x.replace_now();
        self.badge(Icon::Reset, "Perch revient au centre", pal().accent, 1.8);
    }

    /// Voile « déplacer » sur l'encoche quand les touches sont tenues.
    pub(crate) fn move_overlay(&self, ctx: &egui::Context, p: &egui::Painter, shape: Rect) {
        let on = self.x.mv.armed || self.x.mv.dragging();
        let t = ctx.animate_bool_with_time(egui::Id::unique("deplacer-voile"), on, 0.16);
        if t <= 0.0 { return; }
        let rad = notch_radius(shape) as u8;
        let corners = egui::CornerRadius { nw: 0, ne: 0, sw: rad, se: rad };
        let p = p.with_clip_rect(shape);
        p.rect_filled(shape, corners, BG.gamma_multiply(t));
        p.rect_stroke(shape.shrink(1.0), corners, Stroke::new(1.6, pal().accent.gamma_multiply(t)), egui::StrokeKind::Inside);
        let label = if self.x.mv.dragging() { tr("Lâcher pour poser") } else if shape.width() > 300.0 { tr("Glisser pour déplacer · double-clic : au centre") } else { tr("Glisser pour déplacer") };
        let g = p.layout_no_wrap(label, reg(12.5), INK.gamma_multiply(t));
        let iw = 16.0;
        let total = iw + 8.0 + g.size().x;
        let cy = if shape.height() <= 64.0 { shape.center().y } else { shape.top() + 20.0 };
        let x0 = shape.center().x - total / 2.0;
        move_glyph(&p, pos2(x0 + iw / 2.0, cy), iw, pal().accent.gamma_multiply(t));
        p.galley(pos2(x0 + iw + 8.0, cy - g.size().y / 2.0), g, INK);
    }
}

/// Quatre flèches (déplacer).
fn move_glyph(p: &egui::Painter, c: egui::Pos2, s: f32, col: Color32) {
    let st = Stroke::new(1.6, col);
    let h = s / 2.0;
    p.line_segment([c - vec2(h, 0.0), c + vec2(h, 0.0)], st);
    p.line_segment([c - vec2(0.0, h), c + vec2(0.0, h)], st);
    let a = s * 0.22;
    for d in [vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0)] {
        let tip = c + d * h;
        let side = vec2(-d.y, d.x);
        p.add(egui::Shape::convex_polygon(vec![tip + d * 1.0, tip - d * a + side * a, tip - d * a - side * a], col, Stroke::NONE));
    }
}
