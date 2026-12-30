//! Warna, huruf, dan potongan tampilan yang dipakai di mana-mana.
use super::super::avatar;
pub(super) use super::super::look::*;
use crate::domain::settings::Theme;
use eframe::egui::{self, CornerRadius, Frame, RichText, Sense, Stroke, Ui, vec2};
use std::sync::Arc;

pub(super) fn style(ctx: &egui::Context) {
    visuals(ctx);
    ctx.all_styles_mut(|s| {
        use egui::{FontFamily::*, FontId, TextStyle};
        s.text_styles = [(TextStyle::Heading, FontId::new(22.0, Proportional)), (TextStyle::Body, FontId::new(14.5, Proportional)), (TextStyle::Button, FontId::new(14.0, Proportional)), (TextStyle::Small, FontId::new(12.0, Proportional)), (TextStyle::Monospace, FontId::new(13.0, Monospace))].into();
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(16.0, 7.0);
        s.spacing.interact_size.y = 36.0;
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

pub(super) fn dim(p: Pal, t: impl Into<String>) -> RichText {
    RichText::new(t).color(p.dim).size(12.5)
}

pub(super) fn pic(ui: &mut Ui, size: f32, face: usize, color: usize, s: Sense) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(size, size), s);
    avatar::draw(ui.painter(), r, face, color);
    resp
}

pub(super) fn apply(ctx: &egui::Context, t: Theme) {
    ctx.set_theme(match t {
        Theme::System => egui::ThemePreference::System,
        Theme::Light => egui::ThemePreference::Light,
        Theme::Dark => egui::ThemePreference::Dark,
    });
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
    egui::Modal::new(id).frame(Frame::new().fill(p.pop).stroke(Stroke::new(1.0, p.line)).corner_radius(26).inner_margin(24))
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

/// Baris kecil yang bisa dibuka untuk melihat rinciannya.
pub(super) fn fold(ui: &mut Ui, p: Pal, t: &str, bad: bool, add: impl FnOnce(&mut Ui)) {
    let id = ui.make_persistent_id("buka");
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let c = if bad { p.bad } else { p.dim };
    let mut j = egui::text::LayoutJob::simple_singleline(t.into(), egui::FontId::proportional(12.5), c);
    j.wrap = egui::text::TextWrapping::truncate_at_width(ui.available_width() - 44.0);
    let g = ui.painter().layout_job(j);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 42.0, 30.0), Sense::click());
    ui.painter().rect_filled(r, 15, if resp.hovered() || resp.has_focus() { p.line } else { p.side });
    ui.painter().galley(egui::pos2(r.left() + 13.0, r.center().y - g.size().y / 2.0), g, c);
    icon(ui.painter(), egui::pos2(r.right() - 15.0, r.center().y), if open { Icon::Down } else { Icon::Right }, c);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::CollapsingHeader, true, open, t));
    if resp.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    if open {
        add(ui);
    }
}
