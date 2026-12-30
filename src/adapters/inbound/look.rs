//! Gaya yang sama untuk komputer dan HP: warna, ikon, tombol bulat, gelembung, dan kolom isian.
use eframe::egui::{self, Align, Color32, CornerRadius, Frame, Key, Layout, Margin, Painter, Pos2, Rect, Response, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2};

#[derive(Clone, Copy)]
pub struct Pal {
    pub bg: Color32,
    pub side: Color32,
    /// Latar jendela kecil dan menu.
    pub pop: Color32,
    pub card: Color32,
    pub field: Color32,
    pub line: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    /// Gelembung pesan pengguna; tulisannya putih.
    pub mine: Color32,
    pub bad: Color32,
    pub good: Color32,
    pub warn: Color32,
}

pub fn pal(dark: bool) -> Pal {
    let c = Color32::from_rgb;
    if dark {
        Pal { bg: c(18, 18, 20), side: c(25, 25, 28), pop: c(27, 27, 30), card: c(37, 37, 41), field: c(41, 41, 46), line: c(56, 56, 62), text: c(236, 236, 240), dim: c(158, 158, 168), accent: c(255, 150, 82), on_accent: c(40, 20, 6), mine: c(192, 76, 20), bad: c(248, 128, 120), good: c(108, 204, 142), warn: c(248, 198, 84) }
    } else {
        Pal { bg: c(255, 255, 255), side: c(246, 246, 248), pop: c(255, 255, 255), card: c(242, 242, 245), field: c(241, 241, 244), line: c(226, 226, 231), text: c(29, 29, 33), dim: c(100, 100, 110), accent: c(196, 78, 18), on_accent: c(255, 255, 255), mine: c(196, 78, 18), bad: c(190, 44, 40), good: c(24, 124, 68), warn: c(150, 94, 0) }
    }
}

/// Tanpa garis pinggir: bidang dibedakan oleh warna dan sudut yang membulat.
pub fn visuals(ctx: &egui::Context) {
    for dark in [false, true] {
        let p = pal(dark);
        let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        (v.panel_fill, v.window_fill, v.extreme_bg_color, v.faint_bg_color, v.code_bg_color) = (p.bg, p.pop, p.field, p.side, p.line);
        v.weak_text_color = Some(p.dim);
        v.hyperlink_color = p.accent;
        v.selection.bg_fill = if dark { Color32::from_rgb(62, 62, 69) } else { Color32::from_rgb(222, 222, 228) };
        v.selection.stroke = Stroke::new(1.0, p.text);
        v.text_cursor.stroke.color = p.accent;
        v.window_corner_radius = CornerRadius::same(24);
        v.menu_corner_radius = CornerRadius::same(16);
        v.window_stroke = Stroke::new(1.0, p.line);
        let w = &mut v.widgets;
        let hot = if dark { p.line } else { Color32::from_rgb(232, 232, 237) };
        for (x, fill) in [(&mut w.noninteractive, p.bg), (&mut w.inactive, p.card), (&mut w.hovered, hot), (&mut w.active, p.line), (&mut w.open, hot)] {
            (x.bg_fill, x.weak_bg_fill, x.bg_stroke) = (fill, fill, Stroke::NONE);
            x.fg_stroke = Stroke::new(1.0, p.text);
            x.corner_radius = CornerRadius::same(18);
            x.expansion = 0.0;
        }
        w.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
        w.noninteractive.corner_radius = CornerRadius::same(10);
        // Teks tebal di jawaban AI dibedakan lewat warna yang lebih kuat.
        w.active.fg_stroke.color = if dark { Color32::WHITE } else { Color32::BLACK };
        // Kotak centang butuh isi yang kontras dengan latar.
        w.inactive.bg_fill = p.line;
        ctx.set_visuals_of(if dark { egui::Theme::Dark } else { egui::Theme::Light }, v);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Plus,
    Up,
    Stop,
    Dots,
    Left,
    Right,
    Down,
    Minus,
    Square,
    Restore,
    Cross,
    Laptop,
    Server,
    User,
    Check,
}

pub fn icon(p: &Painter, c: Pos2, i: Icon, col: Color32) {
    let s = Stroke::new(1.8, col);
    let path = |pts: &[(f32, f32)]| {
        p.add(egui::Shape::line(pts.iter().map(|(x, y)| pos2(c.x + x, c.y + y)).collect(), s));
    };
    match i {
        Icon::Plus => {
            path(&[(-6.0, 0.0), (6.0, 0.0)]);
            path(&[(0.0, -6.0), (0.0, 6.0)]);
        }
        Icon::Up => {
            path(&[(0.0, 6.5), (0.0, -5.5)]);
            path(&[(-5.0, -1.0), (0.0, -6.0), (5.0, -1.0)]);
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_center_size(c, vec2(11.0, 11.0)), 3, col);
        }
        Icon::Dots => {
            for x in [-5.5, 0.0, 5.5] {
                p.circle_filled(pos2(c.x + x, c.y), 1.7, col);
            }
        }
        Icon::Left => path(&[(2.5, -5.5), (-3.0, 0.0), (2.5, 5.5)]),
        Icon::Right => path(&[(-1.5, -4.0), (2.5, 0.0), (-1.5, 4.0)]),
        Icon::Down => path(&[(-4.0, -1.5), (0.0, 2.5), (4.0, -1.5)]),
        Icon::Minus => path(&[(-5.0, 0.0), (5.0, 0.0)]),
        Icon::Square => {
            p.rect_stroke(Rect::from_center_size(c, vec2(10.0, 10.0)), 3, Stroke::new(1.5, col), StrokeKind::Middle);
        }
        Icon::Restore => {
            p.rect_stroke(Rect::from_center_size(c + vec2(-1.5, 1.5), vec2(8.0, 8.0)), 2, Stroke::new(1.5, col), StrokeKind::Middle);
            path(&[(-1.5, -5.0), (3.5, -5.0), (5.0, -3.5), (5.0, 1.5)]);
        }
        Icon::Laptop => {
            p.rect_stroke(Rect::from_center_size(c + vec2(0.0, -1.5), vec2(13.0, 9.0)), 2, Stroke::new(1.5, col), StrokeKind::Middle);
            path(&[(-9.0, 6.0), (9.0, 6.0)]);
        }
        Icon::Server => {
            for y in [-4.0, 4.0] {
                p.rect_stroke(Rect::from_center_size(c + vec2(0.0, y), vec2(14.0, 6.5)), 2, Stroke::new(1.5, col), StrokeKind::Middle);
                p.circle_filled(c + vec2(-3.5, y), 1.2, col);
            }
        }
        Icon::User => {
            p.circle_stroke(c + vec2(0.0, -3.5), 3.4, Stroke::new(1.5, col));
            path(&[(-6.5, 7.0), (-5.5, 4.0), (-3.0, 2.4), (0.0, 2.0), (3.0, 2.4), (5.5, 4.0), (6.5, 7.0)]);
        }
        Icon::Check => path(&[(-5.0, 0.5), (-1.5, 4.0), (5.0, -4.0)]),
        Icon::Cross => {
            path(&[(-4.5, -4.5), (4.5, 4.5)]);
            path(&[(-4.5, 4.5), (4.5, -4.5)]);
        }
    }
}

/// Tombol bulat berisi ikon. `label` dibacakan pembaca layar dan muncul saat ditunjuk.
pub fn round_at(ui: &mut Ui, r: Rect, i: Icon, label: &str, fill: Color32, col: Color32) -> Response {
    let resp = ui.interact(r, ui.id().with(label), Sense::click());
    let on = ui.is_enabled();
    let k = if !on { 0.45 } else if resp.hovered() || resp.has_focus() { 0.82 } else { 1.0 };
    let bg = if fill == Color32::TRANSPARENT && on && (resp.hovered() || resp.has_focus()) { ui.visuals().widgets.hovered.bg_fill } else { fill.gamma_multiply(k) };
    ui.painter().circle_filled(r.center(), r.width() / 2.0, bg);
    icon(ui.painter(), r.center(), i, if on { col } else { col.gamma_multiply(0.5) });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, on, label));
    resp.on_hover_text(label)
}

pub fn round(ui: &mut Ui, size: f32, i: Icon, label: &str, fill: Color32, col: Color32) -> bool {
    let (_, r) = ui.allocate_space(vec2(size, size));
    round_at(ui, r, i, label, fill, col).clicked()
}

pub fn primary(ui: &mut Ui, p: Pal, on: bool, t: &str) -> bool {
    ui.add_enabled(on, egui::Button::new(RichText::new(t).color(p.on_accent)).fill(p.accent)).clicked()
}

/// Tombol lebar untuk langkah utama di sebuah halaman.
pub fn wide(ui: &mut Ui, p: Pal, on: bool, main: bool, t: &str) -> bool {
    let h = ui.spacing().interact_size.y.max(46.0);
    let b = egui::Button::new(RichText::new(t).size(15.0).color(if main { p.on_accent } else { p.text })).corner_radius(26).min_size(vec2(ui.available_width(), h));
    let b = if main { b.fill(p.accent) } else { b.fill(p.card) };
    ui.vertical_centered_justified(|ui| ui.add_enabled(on, b).clicked()).inner
}

/// Kolom isian: latar lembut tanpa garis, menyala tipis saat dipakai.
pub fn input(ui: &mut Ui, p: Pal, t: TextEdit) -> Response {
    let f = Frame::new().fill(p.field).corner_radius(20).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| ui.add(t.frame(Frame::NONE).desired_width(f32::INFINITY)));
    let (r, all) = (f.inner, f.response.rect);
    if ui.rect_contains_pointer(all) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        // Pinggir kolom juga boleh diklik.
        if ui.input(|i| i.pointer.primary_pressed()) && !r.contains_pointer() {
            r.request_focus();
        }
    }
    if r.has_focus() {
        ui.painter().rect_stroke(all, 20, Stroke::new(1.5, p.accent), StrokeKind::Inside);
    }
    r
}

/// Isian dengan judul di atasnya; true bila pengguna menekan Enter.
pub fn field(ui: &mut Ui, p: Pal, title: &str, t: &mut String, hint: &str, secret: bool) -> bool {
    ui.add_space(4.0);
    ui.label(RichText::new(title).size(13.0));
    let r = input(ui, p, TextEdit::singleline(t).password(secret).hint_text(hint));
    r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

/// Baris pilihan dengan judul dan keterangan.
pub fn choice(ui: &mut Ui, p: Pal, on: bool, can: bool, title: &str, info: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), if can { Sense::click() } else { Sense::hover() });
    let hot = can && (resp.hovered() || resp.has_focus());
    ui.painter().rect(r, 20, if hot { p.line } else { p.field }, if on { Stroke::new(1.5, p.accent) } else { Stroke::NONE }, StrokeKind::Inside);
    let c = |c: Color32| if can { c } else { c.gamma_multiply(0.55) };
    line(ui, r.min + vec2(18.0, 11.0), r.width() - 36.0, title, 14.5, c(p.text));
    line(ui, r.min + vec2(18.0, 32.0), r.width() - 36.0, info, 12.5, c(p.dim));
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, can, on, format!("{title}, {info}")));
    resp.clicked()
}

/// Satu baris tulisan yang dipotong rapi bila terlalu panjang.
pub fn line(ui: &Ui, at: Pos2, width: f32, t: &str, size: f32, c: Color32) -> egui::Vec2 {
    let mut j = egui::text::LayoutJob::simple_singleline(t.into(), egui::FontId::proportional(size), c);
    j.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let g = ui.painter().layout_job(j);
    let s = g.size();
    ui.painter().galley(at, g, c);
    s
}

/// Gelembung abu-abu lembut untuk jawaban agent dan keterangan.
pub fn soft(p: Pal) -> Frame {
    Frame::new().fill(p.card).corner_radius(20).inner_margin(Margin::symmetric(16, 12))
}

/// Gelembung pesan pengguna: rata kanan, lebarnya mengikuti isi.
pub fn mine(ui: &mut Ui, p: Pal, t: &str, extra: Option<String>) {
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        Frame::new().fill(p.mine).corner_radius(20).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
            let f = egui::TextStyle::Body.resolve(ui.style());
            let g = ui.painter().layout(t.to_string(), f, Color32::WHITE, ui.available_width() * 0.78);
            ui.set_max_width(g.size().x.ceil().max(if extra.is_some() { 80.0 } else { 0.0 }) + 1.0);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                if !t.is_empty() {
                    ui.label(RichText::new(t).color(Color32::WHITE));
                }
                if let Some(e) = extra {
                    ui.label(RichText::new(e).size(12.5).color(Color32::WHITE));
                }
            });
        });
    });
}
