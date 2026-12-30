//! Karakter agent: gambar diam yang dilukis langsung, tanpa berkas gambar dan tanpa animasi.
use eframe::egui::{Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

pub const FACES: usize = 8;
pub const COLORS: [Color32; 8] = [
    Color32::from_rgb(255, 159, 92),
    Color32::from_rgb(96, 165, 250),
    Color32::from_rgb(244, 134, 170),
    Color32::from_rgb(110, 200, 140),
    Color32::from_rgb(168, 140, 240),
    Color32::from_rgb(250, 200, 80),
    Color32::from_rgb(80, 195, 200),
    Color32::from_rgb(160, 165, 175),
];
const INK: Color32 = Color32::from_rgb(52, 42, 48);

/// Warna latar lembut yang serasi dengan karakternya.
pub fn tint(color: usize, dark: bool) -> Color32 {
    let c = COLORS[color % COLORS.len()];
    let mix = |v: u8| if dark { (v as f32 * 0.32 + 14.0) as u8 } else { (v as f32 * 0.24 + 255.0 * 0.76) as u8 };
    Color32::from_rgb(mix(c.r()), mix(c.g()), mix(c.b()))
}

pub fn draw(p: &Painter, r: Rect, face: usize, color: usize) {
    let u = r.width() / 100.0;
    let at = |x: f32, y: f32| pos2(r.min.x + x * u, r.min.y + y * u);
    let c = COLORS[color % COLORS.len()];
    let deep = Color32::from_rgb((c.r() as f32 * 0.8) as u8, (c.g() as f32 * 0.8) as u8, (c.b() as f32 * 0.8) as u8);
    let light = Color32::from_rgb(255 - (255 - c.r()) / 3, 255 - (255 - c.g()) / 3, 255 - (255 - c.b()) / 3);
    p.rect_filled(r, CornerRadius::same((r.width() * 0.3) as u8), tint(color, p.ctx().global_style().visuals.dark_mode));
    let tri = |a: Pos2, b: Pos2, d: Pos2, col| p.add(Shape::convex_polygon(vec![a, b, d], col, Stroke::NONE));
    let oval = |x: f32, y: f32, w: f32, h: f32, col| p.add(Shape::ellipse_filled(at(x, y), vec2(w * u, h * u), col));
    let line = |a: Pos2, b: Pos2, w: f32, col| p.line_segment([a, b], Stroke::new(w * u, col));
    let body = |x0: f32, y0: f32, x1: f32, y1: f32, rad: f32| p.rect_filled(Rect::from_min_max(at(x0, y0), at(x1, y1)), CornerRadius::same((rad * u) as u8), c);
    let mut eye_y = 56.0;
    let mut mouth = true;
    match face % FACES {
        // Kucing
        0 => {
            tri(at(20.0, 48.0), at(24.0, 14.0), at(50.0, 34.0), c);
            tri(at(80.0, 48.0), at(76.0, 14.0), at(50.0, 34.0), c);
            tri(at(27.0, 36.0), at(29.0, 23.0), at(40.0, 33.0), light);
            tri(at(73.0, 36.0), at(71.0, 23.0), at(60.0, 33.0), light);
            body(17.0, 28.0, 83.0, 86.0, 27.0);
            for s in [-1.0, 1.0] {
                line(at(50.0 + s * 26.0, 66.0), at(50.0 + s * 40.0, 63.0), 1.8, deep);
                line(at(50.0 + s * 26.0, 71.0), at(50.0 + s * 40.0, 73.0), 1.8, deep);
            }
        }
        // Robot
        1 => {
            line(at(50.0, 30.0), at(50.0, 16.0), 4.0, deep);
            oval(50.0, 14.0, 6.0, 6.0, c);
            body(11.0, 48.0, 25.0, 68.0, 5.0);
            body(75.0, 48.0, 89.0, 68.0, 5.0);
            body(19.0, 28.0, 81.0, 84.0, 14.0);
            p.rect_filled(Rect::from_min_max(at(27.0, 40.0), at(73.0, 74.0)), CornerRadius::same((9.0 * u) as u8), light);
        }
        // Kelinci
        2 => {
            for x in [36.0, 64.0] {
                oval(x, 28.0, 9.0, 22.0, c);
                oval(x, 28.0, 4.5, 15.0, light);
            }
            body(19.0, 38.0, 81.0, 90.0, 26.0);
            eye_y = 61.0;
        }
        // Hantu
        3 => {
            body(20.0, 16.0, 80.0, 74.0, 30.0);
            body(20.0, 50.0, 80.0, 76.0, 0.0);
            for x in [30.0, 50.0, 70.0] {
                oval(x, 77.0, 10.0, 9.0, c);
            }
            eye_y = 47.0;
        }
        // Beruang
        4 => {
            for x in [25.0, 75.0] {
                oval(x, 30.0, 13.0, 13.0, c);
                oval(x, 30.0, 7.0, 7.0, light);
            }
            body(16.0, 25.0, 84.0, 86.0, 30.0);
            oval(50.0, 68.0, 16.0, 12.0, light);
        }
        // Katak
        5 => {
            for x in [31.0, 69.0] {
                oval(x, 31.0, 14.0, 14.0, c);
                oval(x, 31.0, 9.0, 9.0, Color32::WHITE);
                oval(x, 32.0, 5.0, 5.5, INK);
            }
            body(13.0, 36.0, 87.0, 84.0, 24.0);
            p.add(Shape::line((0..=12).map(|i| { let t = i as f32 / 12.0; at(33.0 + 34.0 * t, 60.0 + 9.0 * (std::f32::consts::PI * t).sin()) }).collect(), Stroke::new(3.0 * u, INK)));
            oval(24.0, 60.0, 5.0, 3.5, Color32::from_rgba_unmultiplied(240, 90, 110, 110));
            oval(76.0, 60.0, 5.0, 3.5, Color32::from_rgba_unmultiplied(240, 90, 110, 110));
            return;
        }
        // Anak ayam
        6 => {
            line(at(50.0, 24.0), at(44.0, 11.0), 4.0, deep);
            line(at(50.0, 24.0), at(56.0, 12.0), 4.0, deep);
            body(18.0, 22.0, 82.0, 86.0, 32.0);
            tri(at(41.0, 61.0), at(59.0, 61.0), at(50.0, 73.0), Color32::from_rgb(240, 120, 50));
            mouth = false;
            eye_y = 52.0;
        }
        // Tunas
        _ => {
            line(at(50.0, 34.0), at(50.0, 18.0), 4.0, Color32::from_rgb(80, 150, 90));
            oval(39.0, 17.0, 11.0, 6.5, Color32::from_rgb(110, 190, 110));
            oval(61.0, 14.0, 11.0, 6.5, Color32::from_rgb(110, 190, 110));
            body(18.0, 32.0, 82.0, 86.0, 26.0);
        }
    }
    for x in [36.0, 64.0] {
        oval(x, eye_y, 5.0, 6.5, INK);
        oval(x + 1.7, eye_y - 2.4, 1.8, 1.8, Color32::WHITE);
    }
    for x in [27.0, 73.0] {
        oval(x, eye_y + 11.0, 5.0, 3.2, Color32::from_rgba_unmultiplied(240, 90, 110, 100));
    }
    if mouth {
        let pts = (0..=10).map(|i| { let t = i as f32 / 10.0; at(43.0 + 14.0 * t, eye_y + 9.0 + 5.0 * (std::f32::consts::PI * t).sin()) }).collect();
        p.add(Shape::line(pts, Stroke::new(2.6 * u, INK)));
    }
}
