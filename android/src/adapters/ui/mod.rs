//! Layar HP: beranda berisi kelompok agent, lalu halaman yang ditumpuk di atasnya.
mod chat;
mod connect;
mod forms;
#[cfg(test)]
mod tests;

use super::avatar;
use super::look::*;
use crate::Insets;
use crate::application::Device;
use synaptic_remote::client::{Link, Remote, View};
use eframe::egui::{self, Align, Color32, Frame, Key, Layout, Margin, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2};
use egui_commonmark::CommonMarkCache;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use synaptic_core::adapters::panel;
use synaptic_core::application::hub::Hub;
use synaptic_core::domain::agent::AgentCfg;
use synaptic_core::domain::chat::Entry;
use synaptic_core::domain::model::{self, SYNAPTIC};
use synaptic_core::domain::place::{Place, ServerForm};
use synaptic_remote::{AgentView, ToPc};

/// Tujuan setelah sebuah halaman digambar.
enum Go {
    Stay,
    Back,
    Home,
    To(Screen),
    /// Menggantikan halaman ini, jadi tombol kembali tidak membukanya lagi.
    Instead(Screen),
}

enum Screen {
    /// `here` berarti agentnya dijalankan HP ini; selain itu milik komputer yang terhubung.
    Chat { here: bool, id: String },
    Pair,
    Agent(Box<AgentCfg>, bool),
    Remove(String),
    Ai,
    Models { id: String, find: String },
    Folder(forms::Folder),
    More(String, Vec<Entry>),
}

enum Done {
    Say(String),
    Go(Go),
}

/// Pekerjaan latar milik halaman yang sedang terbuka. Hasilnya dilupakan bila halamannya ditinggalkan.
#[derive(Default)]
struct Work {
    wait: Option<Receiver<Result<Done, String>>>,
    say: Option<Result<String, String>>,
}

pub struct App {
    hub: Arc<Hub>,
    remote: Arc<Remote>,
    device: Box<dyn Device>,
    insets: Insets,
    md: CommonMarkCache,
    screens: Vec<Screen>,
    /// Agent komputer yang obrolannya sedang diikuti.
    watching: String,
    drafts: HashMap<(bool, String), String>,
    note: Option<String>,
    work: Work,
    ai: connect::Form,
    models: Arc<Mutex<HashMap<String, connect::Fetch>>>,
    keys: Arc<Mutex<connect::Keys>>,
    server: ServerForm,
    code: String,
    address: String,
    forget: bool,
}

fn style(ctx: &egui::Context) {
    visuals(ctx);
    ctx.all_styles_mut(|s| {
        use egui::{FontFamily::*, FontId, TextStyle};
        s.text_styles = [(TextStyle::Heading, FontId::new(24.0, Proportional)), (TextStyle::Body, FontId::new(16.0, Proportional)), (TextStyle::Button, FontId::new(15.0, Proportional)), (TextStyle::Small, FontId::new(13.0, Proportional)), (TextStyle::Monospace, FontId::new(14.0, Monospace))].into();
        s.spacing.item_spacing = vec2(10.0, 10.0);
        s.spacing.button_padding = vec2(18.0, 10.0);
        // Ukuran sentuh yang nyaman untuk jari.
        s.spacing.interact_size.y = 48.0;
        s.animation_time = 0.0;
        for w in [&mut s.visuals.widgets.inactive, &mut s.visuals.widgets.hovered, &mut s.visuals.widgets.active, &mut s.visuals.widgets.open] {
            w.corner_radius = 24.into();
        }
    });
}

fn fonts(ctx: &egui::Context) {
    let Some(b) = ["/system/fonts/Roboto-Regular.ttf", "/System/Library/Fonts/SFNS.ttf"].iter().find_map(|p| std::fs::read(p).ok()) else { return };
    let mut f = egui::FontDefinitions::default();
    f.font_data.insert("sistem".into(), Arc::new(egui::FontData::from_owned(b)));
    f.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "sistem".into());
    ctx.set_fonts(f);
}

impl App {
    pub fn new(ctx: &egui::Context, hub: Arc<Hub>, remote: Arc<Remote>, device: Box<dyn Device>, insets: Insets) -> Self {
        fonts(ctx);
        style(ctx);
        let wake = || {
            let c = ctx.clone();
            Box::new(move || c.request_repaint_after(Duration::from_millis(50)))
        };
        let _ = remote.repaint.set(wake());
        let _ = hub.repaint.set(wake());
        Self {
            hub,
            remote,
            device,
            insets,
            md: Default::default(),
            screens: vec![],
            watching: String::new(),
            drafts: Default::default(),
            note: None,
            work: Default::default(),
            ai: Default::default(),
            models: Default::default(),
            keys: Default::default(),
            server: Default::default(),
            code: String::new(),
            address: String::new(),
            forget: false,
        }
    }

    fn go(&mut self, g: Go) {
        match g {
            Go::Stay => return,
            Go::Back => {
                self.screens.pop();
            }
            Go::Home => self.screens.clear(),
            Go::To(s) => self.screens.push(s),
            Go::Instead(s) => {
                self.screens.pop();
                self.screens.push(s);
            }
        }
        self.work = Default::default();
        (self.note, self.forget) = (None, false);
        let watch = match self.screens.last() {
            Some(Screen::Chat { here: false, id }) => id.clone(),
            _ => String::new(),
        };
        if watch != self.watching {
            self.remote.open(&watch);
            self.watching = watch;
        }
    }

    fn background(&mut self, f: impl FnOnce(&Arc<Hub>) -> Result<Done, String> + Send + 'static) {
        let (tx, rx) = channel();
        self.work = Work { wait: Some(rx), say: None };
        let h = self.hub.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f(&h));
            h.wake_ui();
        });
    }

    fn poll(&mut self) {
        let Some(r) = self.work.wait.as_ref().map(|w| w.try_recv()) else { return };
        let r = match r {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("Terjadi kesalahan di aplikasi. Coba lagi.".into()),
        };
        self.work.wait = None;
        match r {
            Ok(Done::Go(g)) => self.go(g),
            Ok(Done::Say(t)) => self.work.say = Some(Ok(t)),
            Err(e) => self.work.say = Some(Err(e)),
        }
    }

    fn working(&self) -> bool {
        self.work.wait.is_some()
    }

    fn work_line(&self, ui: &mut Ui, p: Pal, wait: &str) {
        let (t, c) = match &self.work.say {
            _ if self.working() => (wait, p.dim),
            Some(Ok(t)) => (t.as_str(), p.good),
            Some(Err(t)) => (t.as_str(), p.bad),
            None => return,
        };
        ui.label(RichText::new(t).color(c).size(14.0));
    }

    /// Isian dengan tombol tempel, karena kunci dan kata sandi panjang sulit diketik di HP.
    fn paste(&self, ui: &mut Ui, p: Pal, title: &str, t: &mut String, hint: &str) {
        ui.add_space(2.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        line(ui, r.min + vec2(0.0, 6.0), r.width() - 80.0, title, 13.0, p.text);
        let b = egui::Rect::from_min_max(pos2(r.right() - 78.0, r.top()), r.max);
        let b = ui.interact(b, ui.id().with(("tempel", title)), Sense::click());
        ui.painter().rect_filled(b.rect, 13, p.card);
        ui.painter().text(b.rect.center(), egui::Align2::CENTER_CENTER, "Tempel", egui::FontId::proportional(13.0), p.text);
        if b.clicked() {
            if let Some(s) = self.device.clipboard() {
                *t = s.trim().into();
            }
        }
        input(ui, p, TextEdit::singleline(t).password(true).hint_text(hint));
    }

    fn has_ai(&self) -> bool {
        model::PRESETS.iter().any(|x| self.hub.has_provider(x.id))
    }

    fn open_ai(&mut self, own: bool) -> Go {
        self.ai.own = own;
        Go::To(Screen::Ai)
    }

    fn new_agent(&mut self) -> Go {
        let all = self.hub.all();
        let n = all.len();
        // Model mengikuti agent yang sudah ada supaya bisa langsung dipakai.
        let from = all.iter().map(|a| a.st.lock().unwrap().cfg.clone()).find(|c| !c.model.is_empty()).unwrap_or_default();
        self.server = ServerForm::of(&Place::Local);
        let c = AgentCfg { face: (n + 2) % avatar::FACES, color: (n + 4) % avatar::COLORS.len(), cwd: self.hub.default_project(), provider: from.provider, model: from.model, context: from.context, ..Default::default() };
        Go::To(Screen::Agent(Box::new(c), true))
    }

    fn welcome(&mut self, ui: &mut Ui, p: Pal) -> Go {
        let mut go = Go::Stay;
        ui.add_space((ui.available_height() * 0.16).max(20.0));
        ui.horizontal(|ui| {
            ui.add_space((ui.available_width() - 4.0 * 60.0 - 3.0 * 10.0) / 2.0);
            for (f, c) in [(0, 0), (1, 1), (5, 3), (2, 2)] {
                face(ui, 60.0, f, c);
            }
        });
        ui.add_space(20.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("Selamat datang").size(32.0).strong());
            ui.label(RichText::new("Synaptic Code membantu anda menyelesaikan pekerjaan").color(p.dim));
        });
        ui.add_space(24.0);
        if wide(ui, p, true, true, "Masuk dengan akun SynapticAI") {
            go = self.open_ai(false);
        }
        if wide(ui, p, true, false, "Pakai API key") {
            go = self.open_ai(true);
        }
        if wide(ui, p, true, false, "Kendalikan komputerku") {
            go = Go::To(Screen::Pair);
        }
        ui.add_space(8.0);
        ui.vertical_centered(|ui| ui.label(RichText::new("Login dan key hanya disimpan di HP ini.").size(13.0).color(p.dim)));
        go
    }

    fn home(&mut self, ui: &mut Ui, p: Pal, v: &View) -> Go {
        let mut go = Go::Stay;
        let ai = self.has_ai();
        if !ai && v.link == Link::Unpaired {
            return ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.welcome(ui, p)).inner;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Agent").size(30.0).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if round(ui, 44.0, Icon::Plus, "Tambah agent", p.accent, p.on_accent) {
                    go = self.new_agent();
                }
            });
        });
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let mine = panel::state(&self.hub, "").agents;
            let (here, servers): (Vec<_>, Vec<_>) = mine.iter().partition(|a| a.place.is_empty());
            if !ai && card(ui, p, "Sambungkan AI", "Agent di HP butuh AI. Masuk dengan akun SynapticAI atau pakai API key.", "Sambungkan") {
                go = self.open_ai(false);
            }
            if ai && mine.is_empty() && card(ui, p, "Buat agent pertamamu", "1. Beri nama, dan tugasnya bila perlu.\n2. Pilih model AI.\n3. Tulis pekerjaannya di obrolan.", "Buat agent") {
                go = self.new_agent();
            }
            if !here.is_empty() {
                group(ui, p, "Di HP ini");
                if !self.device.files_allowed() {
                    self.files_card(ui, p);
                }
            }
            for a in here {
                if row(ui, p, a) {
                    go = Go::To(Screen::Chat { here: true, id: a.id.clone() });
                }
            }
            if !servers.is_empty() {
                group(ui, p, "Di server");
            }
            for a in servers {
                if row(ui, p, a) {
                    go = Go::To(Screen::Chat { here: true, id: a.id.clone() });
                }
            }
            group(ui, p, "Di komputer");
            if v.link == Link::Unpaired {
                if card(ui, p, "Kendalikan komputermu", "Beri tugas ke agent di komputer lewat WiFi yang sama.", "Hubungkan") {
                    go = Go::To(Screen::Pair);
                }
            } else {
                link(ui, p, &v.link);
                if v.link == Link::Online && v.state.agents.is_empty() {
                    ui.label(RichText::new("Belum ada agent di komputer itu. Buat dulu di sana.").size(14.0).color(p.dim));
                }
                for a in &v.state.agents {
                    if row(ui, p, a) {
                        go = Go::To(Screen::Chat { here: false, id: a.id.clone() });
                    }
                }
                self.unpair(ui, p);
            }
            ui.add_space(10.0);
            if ai && wide(ui, p, true, false, "Koneksi AI") {
                go = self.open_ai(self.hub.account().is_none());
            }
            ui.add_space(20.0);
        });
        go
    }

    fn files_card(&mut self, ui: &mut Ui, p: Pal) {
        if card(ui, p, "Izinkan akses berkas", "Supaya agent bisa membuka dan mengubah berkas di HP. Kamu tetap ditanya sebelum ada yang diubah.", "Buka pengaturan izin") {
            self.note = self.device.ask_files().err();
        }
        if let Some(n) = &self.note {
            ui.label(RichText::new(n).color(p.bad).size(14.0));
        }
    }

    fn unpair(&mut self, ui: &mut Ui, p: Pal) {
        if !self.forget {
            self.forget = ui.add(egui::Button::new(RichText::new("Putuskan komputer ini").size(14.0).color(p.dim)).frame(false)).clicked();
            return;
        }
        soft(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label("Putuskan? Kodenya harus diketik lagi untuk menyambung.");
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new("Putuskan").color(p.bad)).fill(p.line)).clicked() {
                    self.note = self.remote.forget().err();
                    self.forget = false;
                }
                if ui.add(egui::Button::new("Batal").fill(p.line)).clicked() {
                    self.forget = false;
                }
            });
        });
    }

    fn draw(&mut self, ui: &mut Ui, p: Pal, v: &View, s: &mut Screen) -> Go {
        match s {
            Screen::Chat { here, id } => self.chat(ui, p, v, *here, id),
            Screen::Pair => page(ui, p, "Hubungkan komputer", |ui| self.pair(ui, p)),
            Screen::Agent(c, new) => page(ui, p, if *new { "Agent baru" } else { "Atur agent" }, |ui| self.agent_form(ui, p, c, *new)),
            Screen::Remove(id) => page(ui, p, "Hapus agent ini?", |ui| self.remove(ui, p, id)),
            Screen::Ai => page(ui, p, "Koneksi AI", |ui| self.ai_form(ui, p)),
            Screen::Models { id, find } => page(ui, p, "Pilih model", |ui| self.model_list(ui, p, id, find)),
            Screen::Folder(f) => page(ui, p, "Folder kerja", |ui| self.folder(ui, p, f)),
            Screen::More(id, chats) => {
                let Some(a) = self.hub.agent(id) else { return Go::Home };
                let name = a.st.lock().unwrap().cfg.name.clone();
                page(ui, p, &name, |ui| self.more(ui, p, &a, chats))
            }
        }
    }
}

/// Halaman dengan tombol kembali, judul, dan isi yang bisa digulir.
fn page(ui: &mut Ui, p: Pal, title: &str, add: impl FnOnce(&mut Ui) -> Go) -> Go {
    let mut back = false;
    ui.horizontal(|ui| {
        back = round(ui, 44.0, Icon::Left, "Kembali", p.card, p.text);
        ui.add(egui::Label::new(RichText::new(title).size(22.0).strong()).truncate());
    });
    let go = ScrollArea::vertical().id_salt(title).auto_shrink([false, false]).show(ui, |ui| {
        let g = add(ui);
        ui.add_space(24.0);
        g
    });
    if back { Go::Back } else { go.inner }
}

fn group(ui: &mut Ui, p: Pal, t: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(t).color(p.dim).size(14.0));
}

fn link(ui: &mut Ui, p: Pal, l: &Link) {
    let (t, c) = match l {
        Link::Online => ("Terhubung ke komputer".to_string(), p.good),
        Link::Offline(e) => (e.clone(), p.bad),
        _ => ("Mencari komputer...".into(), p.warn),
    };
    ui.label(RichText::new(t).color(c).size(13.5));
}

/// Kartu ajakan: judul, penjelasan, dan satu tombol.
fn card(ui: &mut Ui, p: Pal, title: &str, info: &str, button: &str) -> bool {
    Frame::new()
        .fill(p.card)
        .corner_radius(26)
        .inner_margin(Margin::symmetric(18, 16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).size(17.0).strong());
            ui.label(RichText::new(info).size(14.0).color(p.dim));
            ui.add_space(2.0);
            ui.add(egui::Button::new(RichText::new(button).color(p.on_accent)).fill(p.accent).corner_radius(24).min_size(vec2(0.0, 44.0))).clicked()
        })
        .inner
}

fn row(ui: &mut Ui, p: Pal, a: &AgentView) -> bool {
    let (t, c) = status(a, p);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 76.0), Sense::click());
    ui.painter().rect_filled(r, 26, if resp.is_pointer_button_down_on() || resp.has_focus() { p.line } else { p.card });
    avatar::draw(ui.painter(), egui::Rect::from_min_size(r.min + vec2(13.0, 13.0), vec2(50.0, 50.0)), a.face, a.color);
    line(ui, r.min + vec2(77.0, 16.0), r.width() - 116.0, &a.name, 17.0, p.text);
    line(ui, r.min + vec2(77.0, 41.0), r.width() - 116.0, &t, 14.0, c);
    icon(ui.painter(), pos2(r.right() - 24.0, r.center().y), Icon::Right, p.dim);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{}, {t}", a.name)));
    resp.clicked()
}

fn status(a: &AgentView, p: Pal) -> (String, Color32) {
    if a.ask.is_some() {
        ("Butuh izinmu".into(), p.warn)
    } else if a.busy {
        (a.line.clone(), p.good)
    } else if let Some(e) = &a.error {
        (e.clone(), p.bad)
    } else if a.place.is_empty() {
        (a.line.clone(), p.dim)
    } else {
        (format!("{}, {}", a.place, a.line), p.dim)
    }
}

fn face(ui: &mut Ui, size: f32, f: usize, c: usize) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    avatar::draw(ui.painter(), r, f, c);
    resp
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let p = pal(ctx.global_style().visuals.dark_mode);
        self.poll();
        // Tombol kembali Android.
        if !self.screens.is_empty() && ctx.input(|i| i.key_pressed(Key::BrowserBack)) {
            self.go(Go::Back);
        }
        let v = self.remote.view.lock().unwrap().clone();
        let scale = ctx.pixels_per_point();
        let (top, bottom) = (self.insets)().map(|(t, b)| (t as f32 / scale, (ctx.viewport_rect().height() - b as f32 / scale).max(0.0))).unwrap_or_default();
        let m = Margin { left: 16, right: 16, top: (top + 10.0).min(120.0) as i8, bottom: 0 };
        egui::Panel::bottom("sistem").exact_size(bottom.max(1.0)).frame(Frame::new().fill(p.bg)).show_separator_line(false).show(ui, |_| {});
        egui::CentralPanel::default().frame(Frame::new().fill(p.bg).inner_margin(m)).show(ui, |ui| {
            let g = match self.screens.pop() {
                None => self.home(ui, p, &v),
                Some(mut s) => {
                    let g = self.draw(ui, p, &v, &mut s);
                    self.screens.push(s);
                    g
                }
            };
            self.go(g);
        });
    }
}
