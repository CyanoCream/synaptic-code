//! Warna, huruf, dan potongan tampilan yang dipakai di mana-mana.
use super::super::avatar;
use crate::domain::settings::Theme;
use eframe::egui::{self, Color32, CornerRadius, Frame, Margin, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui, vec2};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Pal {
    pub bg: Color32,
    pub side: Color32,
    pub card: Color32,
    pub field: Color32,
    pub line: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub bad: Color32,
    pub good: Color32,
    pub warn: Color32,
}

pub(super) fn pal(dark: bool) -> Pal {
    let c = Color32::from_rgb;
    if dark {
        Pal { bg: c(24, 24, 27), side: c(30, 30, 34), card: c(37, 37, 42), field: c(43, 43, 49), line: c(55, 55, 62), text: c(236, 236, 240), dim: c(160, 160, 170), accent: c(255, 150, 82), on_accent: c(40, 20, 6), bad: c(248, 128, 120), good: c(108, 204, 142), warn: c(248, 198, 84) }
    } else {
        Pal { bg: c(255, 255, 255), side: c(247, 247, 249), card: c(255, 255, 255), field: c(243, 243, 246), line: c(228, 228, 233), text: c(29, 29, 33), dim: c(104, 104, 114), accent: c(200, 80, 18), on_accent: c(255, 255, 255), bad: c(190, 44, 40), good: c(24, 124, 68), warn: c(160, 100, 0) }
    }
}

pub(super) fn style(ctx: &egui::Context) {
    for dark in [false, true] {
        let p = pal(dark);
        let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = p.bg;
        v.window_fill = p.bg;
        v.extreme_bg_color = p.field;
        v.faint_bg_color = p.side;
        v.code_bg_color = p.side;
        v.weak_text_color = Some(p.dim);
        v.hyperlink_color = p.accent;
        v.selection.bg_fill = p.accent.gamma_multiply(if dark { 0.22 } else { 0.13 });
        v.selection.stroke = Stroke::new(1.0, p.text);
        v.window_corner_radius = CornerRadius::same(18);
        v.window_stroke = Stroke::new(1.0, p.line);
        let w = &mut v.widgets;
        for (x, fill) in [(&mut w.noninteractive, p.bg), (&mut w.inactive, p.card), (&mut w.hovered, p.side), (&mut w.active, p.line), (&mut w.open, p.side)] {
            x.bg_fill = fill;
            x.weak_bg_fill = fill;
            x.bg_stroke = Stroke::new(1.0, p.line);
            x.fg_stroke = Stroke::new(1.0, p.text);
            x.corner_radius = CornerRadius::same(10);
            x.expansion = 0.0;
        }
        // Teks tebal di jawaban AI dibedakan lewat warna yang lebih kuat.
        w.active.fg_stroke.color = if dark { Color32::WHITE } else { Color32::BLACK };
        w.hovered.bg_stroke = Stroke::new(1.0, p.dim);
        // Kotak centang butuh isi yang kontras dengan latar.
        w.inactive.bg_fill = p.line;
        ctx.set_visuals_of(if dark { egui::Theme::Dark } else { egui::Theme::Light }, v);
    }
    ctx.all_styles_mut(|s| {
        use egui::{FontFamily::*, FontId, TextStyle};
        s.text_styles = [(TextStyle::Heading, FontId::new(22.0, Proportional)), (TextStyle::Body, FontId::new(14.5, Proportional)), (TextStyle::Button, FontId::new(14.0, Proportional)), (TextStyle::Small, FontId::new(12.0, Proportional)), (TextStyle::Monospace, FontId::new(13.0, Monospace))].into();
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(14.0, 7.0);
        s.spacing.interact_size.y = 34.0;
        s.animation_time = 0.0;
    });
}

/// Pakai huruf bawaan sistem supaya terasa menyatu; huruf bawaan aplikasi jadi cadangan.
pub(super) fn fonts(ctx: &egui::Context) {
    let win = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let list = ["/System/Library/Fonts/SFNS.ttf".to_string(), format!("{win}\\Fonts\\segoeui.ttf"), "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf".into(), "/usr/share/fonts/google-noto/NotoSans-Regular.ttf".into(), "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".into()];
    let Some(b) = list.iter().find_map(|p| std::fs::read(p).ok()) else { return };
    let mut f = egui::FontDefinitions::default();
    let mut d = egui::FontData::from_owned(b);
    // Huruf macOS menyesuaikan jarak lewat ukuran optik; pakai bentuk untuk teks kecil.
    d.tweak.coords = egui::epaint::text::VariationCoords::new([(b"opsz", 17.0)]);
    f.font_data.insert("sistem".into(), Arc::new(d));
    f.families.get_mut(&egui::FontFamily::Proportional).unwrap().insert(0, "sistem".into());
    ctx.set_fonts(f);
}

pub(super) fn primary(ui: &mut Ui, p: Pal, on: bool, t: &str) -> bool {
    ui.add_enabled(on, egui::Button::new(RichText::new(t).color(p.on_accent)).fill(p.accent).stroke(Stroke::NONE)).clicked()
}

pub(super) fn dim(p: Pal, t: impl Into<String>) -> RichText {
    RichText::new(t).color(p.dim).size(12.5)
}

pub(super) fn pic(ui: &mut Ui, size: f32, face: usize, color: usize, s: Sense) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(size, size), s);
    avatar::draw(ui.painter(), r, face, color);
    resp
}

pub(super) fn card(p: Pal) -> Frame {
    Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.line)).corner_radius(14).inner_margin(Margin::symmetric(16, 13))
}

pub(super) fn apply(ctx: &egui::Context, t: Theme) {
    ctx.set_theme(match t {
        Theme::System => egui::ThemePreference::System,
        Theme::Light => egui::ThemePreference::Light,
        Theme::Dark => egui::ThemePreference::Dark,
    });
}

/// Tombol lebar untuk langkah utama di sebuah halaman.
pub(super) fn wide(ui: &mut Ui, p: Pal, on: bool, main: bool, t: &str) -> bool {
    let b = egui::Button::new(RichText::new(t).size(15.0).color(if main { p.on_accent } else { p.text })).corner_radius(12).min_size(vec2(ui.available_width(), 46.0));
    let b = if main { b.fill(p.accent).stroke(Stroke::NONE) } else { b.fill(p.card) };
    ui.vertical_centered_justified(|ui| ui.add_enabled(on, b).clicked()).inner
}

/// Kolom isian: latar lembut tanpa garis, menyala tipis saat dipakai.
pub(super) fn input(ui: &mut Ui, p: Pal, t: TextEdit) -> egui::Response {
    let f = Frame::new().fill(p.field).corner_radius(12).inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| ui.add(t.frame(Frame::NONE).desired_width(f32::INFINITY)));
    let (r, all) = (f.inner, f.response.rect);
    if ui.rect_contains_pointer(all) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        // Pinggir kolom juga boleh diklik.
        if ui.input(|i| i.pointer.primary_pressed()) && !r.contains_pointer() {
            r.request_focus();
        }
    }
    if r.has_focus() {
        ui.painter().rect_stroke(all, 12, Stroke::new(1.5, p.accent), StrokeKind::Inside);
    }
    r
}

/// Isian dengan judul di atasnya; true bila pengguna menekan Enter.
pub(super) fn field(ui: &mut Ui, p: Pal, title: &str, t: &mut String, hint: &str, secret: bool) -> bool {
    ui.add_space(4.0);
    ui.label(RichText::new(title).size(13.0));
    let r = input(ui, p, TextEdit::singleline(t).password(secret).hint_text(hint));
    r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

/// Baris pilihan dengan judul dan keterangan.
pub(super) fn choice(ui: &mut Ui, p: Pal, on: bool, can: bool, title: &str, info: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), if can { Sense::click() } else { Sense::hover() });
    let hot = can && (resp.hovered() || resp.has_focus());
    ui.painter().rect(r, 12, if hot { p.line } else { p.field }, if on { Stroke::new(1.5, p.accent) } else { Stroke::NONE }, StrokeKind::Inside);
    let c = |c: Color32| if can { c } else { c.gamma_multiply(0.55) };
    for (t, size, y, col) in [(title, 14.5, 10.0, c(p.text)), (info, 12.5, 31.0, c(p.dim))] {
        let mut j = egui::text::LayoutJob::simple_singleline(t.into(), egui::FontId::proportional(size), col);
        j.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 28.0);
        let g = ui.painter().layout_job(j);
        ui.painter().galley(r.min + vec2(14.0, y), g, col);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, can, on, format!("{title}, {info}")));
    resp.clicked()
}

/// Kolom isi di tengah halaman.
pub(super) fn center<R>(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let w = ui.available_width().min(width);
    let side = ((ui.available_width() - w) / 2.0).floor();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(side);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.set_width(w);
            add(ui)
        })
        .inner
    })
    .inner
}

/// Jendela kecil dengan ruang yang lega di dalamnya.
pub(super) fn dialog(p: Pal, id: egui::Id) -> egui::Modal {
    egui::Modal::new(id).frame(Frame::new().fill(p.bg).stroke(Stroke::new(1.0, p.line)).corner_radius(18).inner_margin(22))
}

/// Kotak centang bersudut kecil, supaya tidak tertukar dengan pilihan bulat.
pub(super) fn check(ui: &mut Ui, on: &mut bool, t: impl Into<String>) -> egui::Response {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for v in [&mut w.inactive, &mut w.hovered, &mut w.active] {
            v.corner_radius = CornerRadius::same(4);
        }
        ui.checkbox(on, t.into())
    })
    .inner
}
