//! Bagian atas jendela tanpa baris judul bawaan sistem.
//! macOS tetap memakai lampu merah, kuning, hijau; Windows dan Linux memakai tombol buatan sendiri di kanan atas.
use super::*;
use egui::{CursorIcon, Id, Order, PointerButton, Pos2, Rect, ResizeDirection as Dir, ViewportCommand as Cmd, pos2};

/// Tinggi bagian atas yang bisa dipakai menggeser jendela.
const TOP: f32 = 48.0;
const EDGE: f32 = 5.0;
const BUTTON: f32 = 30.0;

pub(super) struct Bar {
    /// Tombol jendela digambar sendiri, bukan oleh sistem.
    pub own: bool,
}

impl Default for Bar {
    fn default() -> Self {
        Self { own: !cfg!(target_os = "macos") }
    }
}

impl Bar {
    pub fn window(&self, v: egui::ViewportBuilder) -> egui::ViewportBuilder {
        if self.own {
            v.with_decorations(false).with_min_inner_size([820.0, 480.0])
        } else {
            v.with_fullsize_content_view(true).with_titlebar_shown(false).with_title_shown(false).with_min_inner_size([720.0, 480.0])
        }
    }

    /// Ruang di atas panel samping untuk lampu macOS.
    pub fn above_side(&self, ctx: &egui::Context) -> f32 {
        if self.own || full(ctx) { 0.0 } else { 24.0 }
    }

    /// Ruang di kanan kepala obrolan untuk tombol jendela.
    pub fn beside_head(&self) -> i8 {
        if self.own { 118 } else { 18 }
    }

    /// Dipanggil sebelum isi digambar, supaya tombol di atasnya tetap bisa ditekan.
    pub fn drag(&self, ui: &mut Ui, modal: bool) {
        let ctx = ui.ctx().clone();
        let all = ctx.viewport_rect();
        let r = ui.interact(Rect::from_min_size(all.min, vec2(all.width(), TOP)), Id::new("geser-jendela"), Sense::click_and_drag());
        if r.double_clicked() {
            ctx.send_viewport_cmd(Cmd::Maximized(!maximized(&ctx)));
        }
        // Jendela kecil menutupi bagian atas, tetapi jendelanya sendiri tetap boleh digeser.
        let over = modal && ctx.input(|i| i.pointer.primary_down() && i.pointer.is_decidedly_dragging() && i.pointer.delta() != vec2(0.0, 0.0) && i.pointer.press_origin().is_some_and(|o| o.y < 28.0));
        let from = ctx.input(|i| i.pointer.press_origin());
        let edge = self.own && !maximized(&ctx) && from.is_some_and(|o| side(all, o).is_some());
        if (r.drag_started_by(PointerButton::Primary) || over) && !edge {
            ctx.send_viewport_cmd(Cmd::StartDrag);
        }
    }

    /// Dipanggil paling akhir: tombol jendela dan pinggir untuk mengubah ukuran.
    pub fn finish(&self, ctx: &egui::Context, p: Pal) {
        if !self.own {
            return;
        }
        let (all, max) = (ctx.viewport_rect(), maximized(ctx));
        let at = pos2(all.right() - 12.0 - 3.0 * BUTTON - 2.0 * 2.0, 14.0);
        egui::Area::new(Id::new("tombol-jendela")).order(Order::Tooltip).fixed_pos(at).constrain(false).show(ctx, |ui| {
            let list = [(Icon::Minus, "Kecilkan jendela", Cmd::Minimized(true)), (if max { Icon::Restore } else { Icon::Square }, if max { "Kembalikan ukuran" } else { "Besarkan jendela" }, Cmd::Maximized(!max)), (Icon::Cross, "Tutup jendela", Cmd::Close)];
            for (n, (i, label, cmd)) in list.into_iter().enumerate() {
                let r = Rect::from_min_size(at + vec2(n as f32 * (BUTTON + 2.0), 0.0), vec2(BUTTON, BUTTON));
                let resp = ui.interact(r, ui.id().with(label), Sense::click());
                let (hot, red) = (resp.hovered() || resp.has_focus(), i == Icon::Cross);
                if hot {
                    ui.painter().circle_filled(r.center(), BUTTON / 2.0, if red { Color32::from_rgb(214, 58, 52) } else { p.line });
                }
                icon(ui.painter(), r.center(), i, if hot && red { Color32::WHITE } else if hot { p.text } else { p.dim });
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
                if resp.clicked() {
                    ctx.send_viewport_cmd(cmd);
                }
            }
        });
        if max || full(ctx) {
            return;
        }
        // Garis tipis supaya batas jendela tetap jelas di atas latar yang sewarna.
        ctx.layer_painter(egui::LayerId::new(Order::Tooltip, Id::new("garis-jendela"))).rect_stroke(all, 0, Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
        let Some((d, c)) = ctx.input(|i| i.pointer.latest_pos()).and_then(|o| side(all, o)) else { return };
        ctx.set_cursor_icon(c);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(Cmd::BeginResize(d));
        }
    }
}

fn maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

fn full(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
}

fn side(all: Rect, o: Pos2) -> Option<(Dir, CursorIcon)> {
    if !all.contains(o) {
        return None;
    }
    let (l, r, t, b) = (o.x < all.left() + EDGE, o.x > all.right() - EDGE, o.y < all.top() + EDGE, o.y > all.bottom() - EDGE);
    Some(match (l, r, t, b) {
        (true, _, true, _) => (Dir::NorthWest, CursorIcon::ResizeNorthWest),
        (_, true, true, _) => (Dir::NorthEast, CursorIcon::ResizeNorthEast),
        (true, _, _, true) => (Dir::SouthWest, CursorIcon::ResizeSouthWest),
        (_, true, _, true) => (Dir::SouthEast, CursorIcon::ResizeSouthEast),
        (true, ..) => (Dir::West, CursorIcon::ResizeWest),
        (_, true, ..) => (Dir::East, CursorIcon::ResizeEast),
        (_, _, true, _) => (Dir::North, CursorIcon::ResizeNorth),
        (.., true) => (Dir::South, CursorIcon::ResizeSouth),
        _ => return None,
    })
}
