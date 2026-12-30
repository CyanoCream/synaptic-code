//! Tiga layar: pasangkan komputer, daftar agent, dan obrolan.
use super::avatar;
use crate::Insets;
use crate::application::{Remote, View};
use crate::domain::{Link, Pc};
use eframe::egui::{self, Align, Color32, CornerRadius, Frame, Key, Layout, Margin, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, vec2};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use synaptic_remote::{AgentView, Answer, ToPc};

#[derive(Clone, Copy)]
struct Pal {
    bg: Color32,
    field: Color32,
    line: Color32,
    text: Color32,
    dim: Color32,
    accent: Color32,
    on_accent: Color32,
    bad: Color32,
    good: Color32,
    warn: Color32,
}

/// Warnanya sama dengan aplikasi di komputer.
fn pal(dark: bool) -> Pal {
    let c = Color32::from_rgb;
    if dark {
        Pal { bg: c(24, 24, 27), field: c(43, 43, 49), line: c(55, 55, 62), text: c(236, 236, 240), dim: c(160, 160, 170), accent: c(255, 150, 82), on_accent: c(40, 20, 6), bad: c(248, 128, 120), good: c(108, 204, 142), warn: c(248, 198, 84) }
    } else {
        Pal { bg: c(255, 255, 255), field: c(243, 243, 246), line: c(228, 228, 233), text: c(29, 29, 33), dim: c(104, 104, 114), accent: c(200, 80, 18), on_accent: c(255, 255, 255), bad: c(190, 44, 40), good: c(24, 124, 68), warn: c(160, 100, 0) }
    }
}

fn style(ctx: &egui::Context) {
    for dark in [false, true] {
        let p = pal(dark);
        let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        (v.panel_fill, v.window_fill, v.extreme_bg_color, v.code_bg_color, v.hyperlink_color) = (p.bg, p.bg, p.field, p.field, p.accent);
        v.weak_text_color = Some(p.dim);
        let w = &mut v.widgets;
        for (x, fill) in [(&mut w.noninteractive, p.bg), (&mut w.inactive, p.field), (&mut w.hovered, p.field), (&mut w.active, p.line), (&mut w.open, p.field)] {
            (x.bg_fill, x.weak_bg_fill) = (fill, fill);
            x.bg_stroke = Stroke::NONE;
            x.fg_stroke = Stroke::new(1.0, p.text);
            x.corner_radius = CornerRadius::same(12);
            x.expansion = 0.0;
        }
        ctx.set_visuals_of(if dark { egui::Theme::Dark } else { egui::Theme::Light }, v);
    }
    ctx.all_styles_mut(|s| {
        use egui::{FontFamily::*, FontId, TextStyle};
        s.text_styles = [(TextStyle::Heading, FontId::new(24.0, Proportional)), (TextStyle::Body, FontId::new(16.0, Proportional)), (TextStyle::Button, FontId::new(16.0, Proportional)), (TextStyle::Small, FontId::new(13.0, Proportional)), (TextStyle::Monospace, FontId::new(14.0, Monospace))].into();
        s.spacing.item_spacing = vec2(10.0, 10.0);
        s.spacing.button_padding = vec2(16.0, 10.0);
        // Ukuran sentuh yang nyaman untuk jari.
        s.spacing.interact_size.y = 48.0;
        s.animation_time = 0.0;
    });
}

fn fonts(ctx: &egui::Context) {
    let Ok(b) = std::fs::read("/system/fonts/Roboto-Regular.ttf") else { return };
    let mut f = egui::FontDefinitions::default();
    f.font_data.insert("sistem".into(), Arc::new(egui::FontData::from_owned(b)));
    f.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "sistem".into());
    ctx.set_fonts(f);
}

pub struct App {
    remote: Arc<Remote>,
    insets: Insets,
    md: CommonMarkCache,
    code: String,
    address: String,
    error: Option<String>,
    /// Agent yang obrolannya dibuka.
    open: Option<String>,
    drafts: HashMap<String, String>,
    forget: bool,
}

impl App {
    pub fn new(ctx: &egui::Context, remote: Arc<Remote>, insets: Insets) -> Self {
        fonts(ctx);
        style(ctx);
        let c = ctx.clone();
        let _ = remote.repaint.set(Box::new(move || c.request_repaint_after(Duration::from_millis(50))));
        Self { remote, insets, md: Default::default(), code: String::new(), address: String::new(), error: None, open: None, drafts: Default::default(), forget: false }
    }

    fn pair(&mut self, ui: &mut Ui, p: Pal) {
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(32.0);
            ui.horizontal(|ui| {
                for (f, c) in [(0, 0), (1, 1), (5, 3), (2, 2)] {
                    face(ui, 52.0, f, c);
                }
            });
            ui.add_space(8.0);
            ui.label(RichText::new("Selamat datang").size(30.0).strong());
            ui.label(RichText::new("Kendalikan Synaptic Code di komputermu dari HP ini.").color(p.dim));
            ui.add_space(8.0);
            ui.label("1. Sambungkan HP dan komputer ke WiFi yang sama.\n2. Di komputer, buka Pengaturan, lalu HP, dan nyalakan.\n3. Ketik kode yang tampil di sana.");
            let mut go = field(ui, p, "Kode dari komputer", &mut self.code, "ABCD-EFGH-JKMN-PQRS");
            egui::CollapsingHeader::new("Komputer tidak ketemu?").show(ui, |ui| {
                go |= field(ui, p, "Alamat komputer", &mut self.address, "192.168.1.10");
            });
            if let Some(e) = &self.error {
                ui.label(RichText::new(e).color(p.bad));
            }
            if wide(ui, p, !self.code.trim().is_empty(), "Hubungkan") || go {
                self.error = Pc::new(&self.code, &self.address).and_then(|pc| self.remote.pair(pc)).err();
                if self.error.is_none() {
                    self.code.clear();
                }
            }
        });
    }

    fn link(&self, ui: &mut Ui, p: Pal, l: &Link) {
        let (t, c) = match l {
            Link::Online => ("Terhubung ke komputer".to_string(), p.good),
            Link::Offline(e) => (e.clone(), p.bad),
            _ => ("Mencari komputer...".into(), p.warn),
        };
        ui.label(RichText::new(t).color(c).size(13.0));
    }

    fn agents(&mut self, ui: &mut Ui, p: Pal, v: &View) {
        ui.heading("Agent");
        self.link(ui, p, &v.link);
        let mut go = None;
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.label(RichText::new("Di komputer").color(p.dim).size(14.0));
            for a in &v.state.agents {
                let (line, c) = status(a, p);
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::click());
                ui.painter().rect_filled(r, 16, p.field);
                avatar::draw(ui.painter(), egui::Rect::from_min_size(r.min + vec2(12.0, 12.0), vec2(48.0, 48.0)), a.face, a.color);
                for (t, size, y, c) in [(a.name.clone(), 17.0, 14.0, p.text), (line, 13.5, 40.0, c)] {
                    let mut j = egui::text::LayoutJob::simple_singleline(t, egui::FontId::proportional(size), c);
                    j.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 88.0);
                    let g = ui.painter().layout_job(j);
                    ui.painter().galley(r.min + vec2(74.0, y), g, c);
                }
                if resp.clicked() {
                    go = Some(a.id.clone());
                }
            }
            ui.add_space(12.0);
            if !self.forget {
                self.forget = ui.add(egui::Button::new(RichText::new("Putuskan komputer ini").color(p.dim)).frame(false)).clicked();
            } else {
                ui.label("Putuskan? Kodenya harus diketik lagi untuk menyambung.");
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("Putuskan").color(p.bad)).clicked() {
                        self.error = self.remote.forget().err();
                        self.forget = false;
                    }
                    if ui.button("Batal").clicked() {
                        self.forget = false;
                    }
                });
            }
        });
        if let Some(id) = go {
            self.remote.open(&id);
            self.open = Some(id);
        }
    }

    fn chat(&mut self, ui: &mut Ui, p: Pal, v: &View, a: &AgentView) {
        let online = v.link == Link::Online;
        egui::Panel::top("kepala").frame(Frame::new().inner_margin(Margin::symmetric(0, 6))).show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new("‹").size(26.0)).frame(false)).clicked() {
                    self.close();
                }
                face(ui, 40.0, a.face, a.color);
                ui.label(RichText::new(&a.name).size(18.0).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if a.busy {
                        if ui.add_enabled(online, egui::Button::new(RichText::new("Hentikan").color(p.bad))).clicked() {
                            self.remote.send(ToPc::Stop { agent: a.id.clone() });
                        }
                    } else if ui.add_enabled(online, egui::Button::new("Baru")).clicked() {
                        self.remote.send(ToPc::NewChat { agent: a.id.clone() });
                    }
                });
            });
            if !online {
                self.link(ui, p, &v.link);
            }
        });
        egui::Panel::bottom("tulis").frame(Frame::new().inner_margin(Margin::symmetric(0, 8))).show(ui, |ui| {
            if let Some(q) = &a.ask {
                Frame::new().fill(p.field).corner_radius(16).inner_margin(14).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(format!("Butuh izin: {}", q.title)).strong());
                    ScrollArea::vertical().id_salt("izin").max_height(140.0).show(ui, |ui| ui.monospace(&q.detail));
                    ui.horizontal_wrapped(|ui| {
                        for (t, answer) in [("Izinkan", Answer::Allow), ("Tolak", Answer::Deny), ("Izinkan semua untuk tugas ini", Answer::AllowAll)] {
                            if ui.add_enabled(online, egui::Button::new(t).fill(p.line)).clicked() {
                                self.remote.send(ToPc::Decide { agent: a.id.clone(), id: q.id.clone(), answer });
                            }
                        }
                    });
                });
            }
            if let Some(n) = &v.note {
                if ui.add(egui::Label::new(RichText::new(n).color(p.warn).size(13.5)).sense(Sense::click())).clicked() {
                    self.remote.view.lock().unwrap().note = None;
                }
            }
            let draft = self.drafts.entry(a.id.clone()).or_default();
            ui.horizontal(|ui| {
                let w = ui.available_width() - 92.0;
                ui.allocate_ui(vec2(w, 48.0), |ui| input(ui, p, TextEdit::multiline(draft).desired_rows(1).hint_text("Tulis tugas")));
                let can = online && !draft.trim().is_empty();
                if ui.add_enabled(can, egui::Button::new(RichText::new("Kirim").color(p.on_accent)).fill(p.accent).min_size(vec2(82.0, 48.0))).clicked() {
                    self.remote.view.lock().unwrap().note = None;
                    self.remote.send(ToPc::Send { agent: a.id.clone(), text: std::mem::take(draft).trim().into() });
                }
            });
        });
        egui::CentralPanel::default().frame(Frame::new()).show(ui, |ui| {
            ScrollArea::vertical().id_salt(&a.id).auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                // Kabar lama dari agent lain tidak ditampilkan sambil menunggu.
                let Some(c) = v.state.chat.as_ref().filter(|c| c.agent == a.id) else {
                    ui.label(RichText::new("Memuat obrolan...").color(p.dim));
                    return;
                };
                if c.items.is_empty() {
                    ui.label(RichText::new("Belum ada obrolan. Tulis tugas pertamamu.").color(p.dim));
                }
                for (i, m) in c.items.iter().enumerate() {
                    ui.push_id(i, |ui| {
                        if m.mine {
                            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                Frame::new().fill(p.field).corner_radius(16).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
                                    ui.set_max_width(ui.available_width() * 0.85);
                                    ui.label(&m.text);
                                });
                            });
                        } else {
                            CommonMarkViewer::new().show(ui, &mut self.md, &m.text);
                        }
                    });
                }
                if a.busy || a.error.is_some() {
                    let (t, c) = status(a, p);
                    ui.label(RichText::new(t).color(c));
                }
            });
        });
    }

    fn close(&mut self) {
        self.open = None;
        self.remote.open("");
    }
}

fn status(a: &AgentView, p: Pal) -> (String, Color32) {
    if a.ask.is_some() {
        ("Butuh izinmu".into(), p.warn)
    } else if a.busy {
        (a.line.clone(), p.good)
    } else if let Some(e) = &a.error {
        (e.clone(), p.bad)
    } else {
        (a.line.clone(), p.dim)
    }
}

fn face(ui: &mut Ui, size: f32, f: usize, c: usize) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    avatar::draw(ui.painter(), r, f, c);
}

fn input(ui: &mut Ui, p: Pal, t: TextEdit) -> egui::Response {
    Frame::new().fill(p.field).corner_radius(14).inner_margin(Margin::symmetric(14, 13)).show(ui, |ui| ui.add(t.frame(Frame::NONE).desired_width(f32::INFINITY))).inner
}

fn field(ui: &mut Ui, p: Pal, title: &str, t: &mut String, hint: &str) -> bool {
    ui.label(RichText::new(title).size(14.0));
    let r = input(ui, p, TextEdit::singleline(t).hint_text(hint));
    r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

fn wide(ui: &mut Ui, p: Pal, on: bool, t: &str) -> bool {
    let b = egui::Button::new(RichText::new(t).color(p.on_accent)).fill(p.accent).corner_radius(14).min_size(vec2(ui.available_width(), 52.0));
    ui.vertical_centered_justified(|ui| ui.add_enabled(on, b).clicked()).inner
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let p = pal(ctx.global_style().visuals.dark_mode);
        let v = self.remote.view.lock().unwrap().clone();
        if v.link == Link::Unpaired {
            self.open = None;
        }
        // Tombol kembali Android.
        if self.open.is_some() && ctx.input(|i| i.key_pressed(Key::BrowserBack)) {
            self.close();
        }
        let scale = ctx.pixels_per_point();
        let (top, bottom) = (self.insets)().map(|(t, b)| (t as f32 / scale, (ctx.viewport_rect().height() - b as f32 / scale).max(0.0))).unwrap_or_default();
        let m = Margin { left: 16, right: 16, top: (top + 8.0).min(120.0) as i8, bottom: 0 };
        egui::Panel::bottom("sistem").exact_size(bottom.max(1.0)).frame(Frame::new().fill(p.bg)).show_separator_line(false).show(ui, |_| {});
        egui::CentralPanel::default().frame(Frame::new().fill(p.bg).inner_margin(m)).show(ui, |ui| {
            if v.link == Link::Unpaired {
                return self.pair(ui, p);
            }
            let id = self.open.clone();
            match id.and_then(|id| v.state.agents.iter().find(|a| a.id == id)) {
                Some(a) => self.chat(ui, p, &v, a),
                None => self.agents(ui, p, &v),
            }
        });
    }
}
