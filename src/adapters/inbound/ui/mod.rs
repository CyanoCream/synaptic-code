//! Jendela aplikasi. Semua kerja berat ada di thread agent; layar hanya digambar ulang bila ada perubahan.
mod bar;
mod chat;
mod connect;
mod far;
mod modals;
mod settings;
mod switch;
#[cfg(test)]
mod tests;
mod theme;

use super::avatar;
use crate::application::hub::Hub;
use crate::application::runner::{Agent, Handled};
use crate::domain::account::AccountKey;
use crate::domain::agent::{AgentCfg, Approval, Decision, Origin, Pending};
use crate::domain::chat::{Entry, Image, Msg, Part, Role};
use crate::domain::model::{self, ModelInfo, OWN_KEY, SYNAPTIC};
use crate::domain::place::{Computer, Place, ServerForm};
use crate::domain::settings::Theme;
use crate::domain::skill::Skill;
use crate::domain::tool::describe;
use eframe::egui::{self, Align, Color32, Frame, Key, KeyboardShortcut, Layout, Margin, Modifiers, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, vec2};
use chat::ask_card;
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use switch::{Join, Spot};
use theme::*;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Ai,
    Look,
    Telegram,
    Phone,
    Browser,
    Awake,
    Skills,
}

enum Modal {
    Settings(Tab),
    Models(String),
    Agent(Box<AgentCfg>, bool),
    Remove(String),
    DeleteChat(Entry),
    /// Folder di server dipilih dengan mengetik alamatnya.
    Folder(String, String),
    Pair,
    /// Nama tempat yang sedang diubah.
    Spot(Spot, String),
    Quit,
}

enum Fetch {
    Loading,
    Ready(Vec<ModelInfo>),
    Failed(String),
}

type Shared<T> = Arc<Mutex<T>>;

/// Keadaan login akun SynapticAI yang diisi dari pekerjaan latar.
#[derive(Default)]
struct AccountView {
    /// Kapan daftar key terakhir diminta.
    at: Option<std::time::Instant>,
    need_code: bool,
    loading: bool,
    keys: Option<Result<Vec<AccountKey>, String>>,
    /// Pemilik akun dan nama tokonya yang masih minta kode 6 angka.
    wait: (String, Vec<String>),
}

impl AccountView {
    fn reset(&mut self) {
        *self = Self { wait: std::mem::take(&mut self.wait), ..Default::default() };
    }
}

#[derive(Default)]
struct Form {
    email: String,
    password: String,
    code: String,
    /// Sedang membuka toko lain untuk akun yang sudah masuk.
    more: bool,
    provider: String,
    key: String,
    token: String,
    skill: (String, String, String),
    pc: Computer,
}

struct App {
    hub: Arc<Hub>,
    spot: Spot,
    /// Terisi hanya selama komputer lain yang dipilih.
    far: Option<far::Far>,
    /// Akun yang sedang ditampilkan.
    owner: String,
    /// Banyaknya agent yang bekerja pada gambar sebelumnya.
    working_agents: usize,
    join: Join,
    sel: String,
    drafts: HashMap<String, String>,
    images: HashMap<String, Vec<Image>>,
    shown: HashMap<String, usize>,
    md: CommonMarkCache,
    modal: Option<Modal>,
    form: Form,
    server: ServerForm,
    find: String,
    models: Shared<HashMap<String, Fetch>>,
    account: Shared<AccountView>,
    /// Hasil pekerjaan latar pada formulir: None berarti diam, Some(None) sedang berjalan.
    work: Shared<Option<Option<Result<String, String>>>>,
    history: Vec<Entry>,
    history_for: (String, String, bool),
    skills: Vec<Skill>,
    skills_for: PathBuf,
    toast: Option<String>,
    quitting: bool,
    focus: bool,
    landing: bool,
    lid: Option<bool>,
    bar: bar::Bar,
}

pub fn run(hub: Arc<Hub>) -> Result<(), String> {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../../assets/icon.png")).ok();
    let mut vp = egui::ViewportBuilder::default().with_title("Synaptic Code").with_app_id("synaptic-code").with_inner_size([1080.0, 740.0]).with_drag_and_drop(true);
    vp = bar::Bar::default().window(vp);
    if let Some(i) = icon {
        vp = vp.with_icon(i);
    }
    let o = eframe::NativeOptions { viewport: vp, ..Default::default() };
    eframe::run_native(
        "Synaptic Code",
        o,
        Box::new(move |cc| Ok(Box::new(start(&cc.egui_ctx, hub)))),
    )
    .map_err(|e| e.to_string())
}

fn start(ctx: &egui::Context, hub: Arc<Hub>) -> App {
    fonts(ctx);
    style(ctx);
    apply(ctx, hub.settings.lock().unwrap().theme);
    let c = ctx.clone();
    // Batasi gambar ulang saat teks mengalir, supaya tetap ringan.
    let _ = hub.repaint.set(Box::new(move || c.request_repaint_after(Duration::from_millis(60))));
    App::new(hub)
}

fn short(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

/// Baris agent di panel samping; true bila diklik.
#[allow(clippy::too_many_arguments)]
fn agent_line(ui: &mut Ui, p: Pal, on: bool, look: (usize, usize), name: &str, sub: &str, tone: Color32, unread: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::click());
    if on || resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, 18, if on { p.line.gamma_multiply(0.75) } else { p.line.gamma_multiply(0.4) });
    }
    avatar::draw(ui.painter(), egui::Rect::from_min_size(r.min + vec2(9.0, 9.0), vec2(44.0, 44.0)), look.0, look.1);
    let w = r.width() - 82.0;
    line(ui, r.min + vec2(64.0, 12.0), w, name, 14.5, p.text);
    line(ui, r.min + vec2(64.0, 33.0), w, sub, 12.5, tone);
    if unread && !on {
        ui.painter().circle_filled(r.right_center() + vec2(-14.0, 0.0), 4.5, p.accent);
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{name}, {sub}")));
    resp.clicked()
}

impl App {
    fn new(hub: Arc<Hub>) -> Self {
        let owner = hub.owner();
        Self {
            hub,
            spot: Spot::Here,
            far: None,
            owner,
            working_agents: 0,
            join: Join::No,
            sel: String::new(),
            drafts: Default::default(),
            images: Default::default(),
            shown: Default::default(),
            md: Default::default(),
            modal: None,
            form: Form { provider: SYNAPTIC.into(), ..Default::default() },
            server: Default::default(),
            find: String::new(),
            models: Default::default(),
            account: Default::default(),
            work: Default::default(),
            history: vec![],
            history_for: ("-".into(), String::new(), false),
            skills: vec![],
            skills_for: PathBuf::new(),
            toast: None,
            quitting: false,
            focus: true,
            landing: true,
            lid: None,
            bar: Default::default(),
        }
    }

    fn background(&self, f: impl FnOnce(&Arc<Hub>) -> Result<String, String> + Send + 'static) {
        *self.work.lock().unwrap() = Some(None);
        let (w, h) = (self.work.clone(), self.hub.clone());
        std::thread::spawn(move || {
            let r = f(&h);
            *w.lock().unwrap() = Some(Some(r));
            h.wake_ui();
        });
    }

    fn working(&self) -> bool {
        matches!(*self.work.lock().unwrap(), Some(None))
    }

    fn work_line(&self, ui: &mut Ui, p: Pal, busy: &str) {
        match &*self.work.lock().unwrap() {
            Some(None) => ui.label(dim(p, busy)),
            Some(Some(Ok(t))) => ui.label(RichText::new(t).color(p.good)),
            Some(Some(Err(t))) => ui.label(RichText::new(t).color(p.bad)),
            None => return,
        };
    }

    fn act(&mut self, r: Result<(), String>) {
        if let Err(e) = r {
            self.toast = Some(e);
        }
    }

    fn open_agent(&mut self, c: AgentCfg, new: bool) {
        *self.work.lock().unwrap() = None;
        self.server = ServerForm::of(&c.place);
        self.server.known = new && self.server.on;
        self.modal = Some(Modal::Agent(Box::new(c), new));
    }

    fn pick_folder(&mut self, a: &Arc<Agent>) {
        let (cur, remote) = {
            let s = a.st.lock().unwrap();
            (s.cfg.cwd.clone(), s.cfg.place != Place::Local)
        };
        if remote {
            *self.work.lock().unwrap() = None;
            self.modal = Some(Modal::Folder(a.id.clone(), cur.display().to_string()));
            return;
        }
        if let Some(f) = rfd::FileDialog::new().set_title("Pilih folder proyek").set_directory(cur).pick_folder() {
            let r = a.set_cwd(f.clone());
            let ok = r.is_ok();
            self.act(r);
            let clash = self.hub.all().iter().find(|x| x.id != a.id && {
                let s = x.st.lock().unwrap();
                s.cfg.place == Place::Local && s.cfg.cwd == f
            }).map(|x| x.st.lock().unwrap().cfg.name.clone());
            if let (true, Some(n)) = (ok, clash) {
                self.toast = Some(format!("{n} juga memakai folder ini. Kalau keduanya bekerja bersamaan, perubahan bisa saling menimpa."));
            }
        }
    }

    /// Agent baru di tempat itu, meniru model dan folder agent yang sedang dibuka.
    fn new_agent(&mut self, spot: Spot) {
        let all = self.hub.all();
        let n = all.len();
        let mut base = self.hub.agent(&self.sel).map(|a| a.st.lock().unwrap().cfg.clone()).unwrap_or_default();
        if base.model.is_empty() {
            let from = all.iter().map(|a| a.st.lock().unwrap().cfg.clone()).find(|c| !c.model.is_empty()).unwrap_or_default();
            (base.provider, base.model, base.context) = (from.provider, from.model, from.context);
        }
        let stay = (base.place == Place::Local) == (spot == Spot::Here);
        // Folder server tidak berlaku di komputer ini, dan sebaliknya.
        let (cwd, place) = if stay && !base.cwd.as_os_str().is_empty() { (base.cwd.clone(), base.place.clone()) } else { (self.hub.default_project(), Place::Local) };
        self.open_agent(AgentCfg { name: format!("Agent {}", n + 1), face: n % avatar::FACES, color: n % avatar::COLORS.len(), role: String::new(), place, cwd, ..base }, true);
    }

    fn sidebar(&mut self, ui: &mut Ui, p: Pal) {
        ui.add_space(self.bar.above_side(ui.ctx()));
        self.switcher(ui, p);
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let w = ui.available_width() - 44.0;
            ui.allocate_ui(vec2(w, 36.0), |ui| {
                Frame::new().fill(p.field).corner_radius(18).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| ui.add(TextEdit::singleline(&mut self.find).hint_text("Cari").frame(Frame::NONE).desired_width(f32::INFINITY)));
            });
            if round(ui, 36.0, Icon::Plus, "Tambah agent", p.field, p.text) {
                self.new_agent(self.spot.clone());
            }
        });
        ui.add_space(2.0);
        let tg = self.hub.settings.lock().unwrap().clone();
        let q = self.find.trim().to_lowercase();
        let mut list = self.visible();
        list.retain(|a| a.id == self.sel || a.st.lock().unwrap().cfg.name.to_lowercase().contains(&q));
        // Daftar agent yang panjang digulir, supaya obrolan tetap kelihatan.
        ScrollArea::vertical().id_salt("agent").max_height((ui.available_height() * 0.55).max(140.0)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            for a in list {
                self.agent_row(ui, p, &a, tg.telegram_enabled && tg.telegram_agent == a.id);
            }
        });
        ui.add_space(4.0);

        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            if ui.add(egui::Button::new("Pengaturan").min_size(vec2(ui.available_width(), 32.0))).clicked() {
                self.open_settings(Tab::Ai);
            }
            self.quota(ui, p);
            if tg.telegram_enabled {
                let t = self.hub.bot.lock().unwrap().clone();
                let (l, c) = if !t.error.is_empty() { ("Telegram bermasalah", p.bad) } else if tg.telegram_owner.is_none() { ("Telegram belum dipasangkan", p.warn) } else if t.online { ("Telegram terhubung", p.good) } else { ("Telegram menghubungkan", p.dim) };
                if ui.add(egui::Label::new(RichText::new(l).color(c).size(12.5)).sense(Sense::click())).clicked() {
                    self.open_settings(Tab::Telegram);
                }
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| self.chats(ui, p));
        });
    }

    fn agent_row(&mut self, ui: &mut Ui, p: Pal, a: &Arc<Agent>, bot: bool) {
        let (name, face, color, line_, tone, unread) = {
            let s = a.st.lock().unwrap();
            let (l, c) = if s.pending.is_some() {
                ("Butuh izinmu".to_string(), p.warn)
            } else if s.busy {
                (if s.step.is_empty() { "Bekerja".into() } else { s.step.clone() }, p.good)
            } else if s.error.is_some() {
                ("Ada masalah".into(), p.bad)
            } else if bot {
                ("Lewat Telegram".into(), p.dim)
            } else if let Some(v) = s.cfg.place.server() {
                (v.label(), p.dim)
            } else {
                (short(&s.cfg.cwd), p.dim)
            };
            (s.cfg.name.clone(), s.cfg.face, s.cfg.color, l, c, s.unread)
        };
        if agent_line(ui, p, self.sel == a.id, (face, color), &name, &line_, tone, unread) {
            self.sel = a.id.clone();
            self.focus = true;
            self.toast = None;
        }
    }

    fn chats(&mut self, ui: &mut Ui, p: Pal) {
        let Some(a) = self.hub.agent(&self.sel) else { return };
        let key = {
            let s = a.st.lock().unwrap();
            (s.session.id.clone(), a.id.clone(), s.busy)
        };
        if self.history_for != key {
            self.history = self.hub.chats(&a.id);
            self.history_for = key.clone();
        }
        ui.horizontal(|ui| {
            ui.label(dim(p, "Obrolan"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(egui::Button::new(RichText::new("Baru").size(12.5)).fill(p.field).min_size(vec2(0.0, 28.0))).clicked() {
                    let r = a.new_session();
                    self.act(r);
                    self.focus = true;
                }
            });
        });
        let mut open = None;
        ScrollArea::vertical().id_salt("riwayat").auto_shrink([false, false]).show(ui, |ui| {
            let q = self.find.trim().to_lowercase();
            ui.spacing_mut().item_spacing.y = 2.0;
            for e in self.history.iter().filter(|e| e.title.to_lowercase().contains(&q)) {
                let r = ui.add(egui::Button::selectable(e.id == key.0, RichText::new(&e.title).size(13.0)).truncate().corner_radius(14).min_size(vec2(ui.available_width(), 32.0))).on_hover_text(e.cwd.display().to_string());
                if r.clicked() {
                    open = Some(e.id.clone());
                }
                r.context_menu(|ui| {
                    if ui.button("Hapus obrolan").clicked() {
                        self.modal = Some(Modal::DeleteChat(e.clone()));
                        ui.close();
                    }
                });
            }
        });
        if let Some(id) = open.filter(|i| *i != key.0) {
            let r = a.open_session(&id);
            self.act(r);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let p = pal(ctx.global_style().visuals.dark_mode);
        let remote = {
            let s = self.hub.settings.lock().unwrap();
            s.telegram_enabled || s.remote_enabled
        };
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting && (self.hub.any_busy() || remote) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.modal = Some(Modal::Quit);
        }
        self.bar.drag(ui, self.modal.is_some());
        self.body(ui, &ctx, p);
        self.bar.finish(&ctx, p);
    }
}

impl App {
    fn body(&mut self, ui: &mut Ui, ctx: &egui::Context, p: Pal) {
        self.follow_account();
        let far = matches!(self.spot, Spot::Pc(_));
        // Tanpa agent tapi sudah tersambung: layar utama yang memandu membuat agent.
        let all = self.hub.all();
        let ai = model::PRESETS.iter().any(|x| self.hub.has_provider(x.id));
        let fresh = !far && all.iter().all(|a| a.st.lock().unwrap().cfg.model.is_empty()) && !(ai && all.is_empty());
        if (fresh || self.join != Join::No) && self.modal.is_none() {
            egui::CentralPanel::default().show(ui, |ui| self.welcome(ui, p));
            return;
        }
        if far {
            self.far_body(ui, p);
        } else {
            self.here_body(ui, p);
        }
        self.modals(ctx, p);
    }

    /// Petunjuk singkat selama belum ada agent di komputer ini.
    fn first_agent(&mut self, ui: &mut Ui, p: Pal) {
        ui.add_space(((ui.available_height() - 330.0) * 0.45).max(16.0));
        center(ui, 380.0, |ui| {
            ui.label(RichText::new("Buat agent pertamamu").size(26.0).strong());
            ui.label(RichText::new("Agent adalah asisten yang mengerjakan tugasmu di komputer ini.").color(p.dim));
            ui.add_space(14.0);
            for (n, t, info) in [("1", "Beri nama", "Tugas khususnya boleh dikosongkan"), ("2", "Pilih model AI", "Bisa diganti kapan saja"), ("3", "Tulis pekerjaannya", "Kamu ditanya dulu sebelum ada yang diubah")] {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::hover());
                let at = r.left_center() + vec2(17.0, 0.0);
                ui.painter().circle_filled(at, 16.0, p.field);
                ui.painter().text(at, egui::Align2::CENTER_CENTER, n, egui::FontId::proportional(14.0), p.text);
                line(ui, r.min + vec2(48.0, 7.0), r.width() - 48.0, t, 15.0, p.text);
                line(ui, r.min + vec2(48.0, 27.0), r.width() - 48.0, info, 12.5, p.dim);
            }
            ui.add_space(14.0);
            if wide(ui, p, true, true, "Buat agent") {
                self.new_agent(Spot::Here);
            }
        });
    }

    fn here_body(&mut self, ui: &mut Ui, p: Pal) {
        egui::Panel::left("samping").exact_size(256.0).resizable(false).frame(Frame::new().fill(p.side).inner_margin(12)).show_separator_line(false).show(ui, |ui| self.sidebar(ui, p));
        // Pilihan agent bisa baru saja berubah di panel samping.
        let Some(a) = self.hub.agent(&self.sel) else {
            egui::CentralPanel::default().frame(Frame::new().fill(p.bg)).show(ui, |ui| self.first_agent(ui, p));
            return;
        };
        egui::Panel::top("kepala").frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 18, right: self.bar.beside_head(), top: 10, bottom: 10 })).show_separator_line(false).show(ui, |ui| self.header(ui, p, &a));
        egui::Panel::bottom("tulis").frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 16, right: 16, top: 6, bottom: 14 })).show_separator_line(false).show(ui, |ui| center(ui, 780.0, |ui| self.composer(ui, p, &a)));
        egui::CentralPanel::default().frame(Frame::new().fill(p.bg).inner_margin(Margin::symmetric(16, 0))).show(ui, |ui| self.messages(ui, p, &a));
    }
}
