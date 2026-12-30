//! Pemilih akun dan tempat kerja di atas panel samping. Satu akun dan satu tempat tampil pada satu waktu.
use super::*;
use crate::adapters::outbound::device::system_name;
use crate::domain::place::Computer;
use synaptic_remote::client::Link;

/// Tempat yang agent dan obrolannya sedang ditampilkan.
#[derive(Clone, PartialEq, Default)]
pub(super) enum Spot {
    #[default]
    Here,
    /// Server SSH, dikenali dari alamat lengkapnya.
    Server(String),
    /// Komputer lain, dikenali dari kode pasangannya.
    Pc(String),
}

/// Langkah menambah akun tanpa melepas akun yang sudah ada.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Join {
    No,
    Login,
    Key,
}

enum Go {
    Account(String),
    AddAccount,
    To(Spot),
    Edit(Spot),
    Pair,
    AddServer,
}

fn os(t: &str) -> &str {
    match t {
        "macos" => "Mac",
        "windows" => "Windows",
        "linux" => "Linux",
        _ => "Komputer lain",
    }
}

fn pc_name(c: &Computer) -> String {
    if c.name.is_empty() { "Komputer lain".into() } else { c.name.clone() }
}

/// Baris pilihan: ikon, judul, keterangan, dan tanda centang. Hasil kedua true bila tombol titiknya ditekan.
fn row(ui: &mut Ui, p: Pal, i: Icon, t: &str, sub: &str, on: bool, more: bool) -> (bool, bool) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if sub.is_empty() { 38.0 } else { 50.0 }), Sense::click());
    if on || resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, 16, p.line.gamma_multiply(if on { 0.75 } else { 0.4 }));
    }
    icon(ui.painter(), egui::pos2(r.left() + 22.0, r.center().y), i, p.dim);
    let w = r.width() - 48.0 - if more { 40.0 } else { 14.0 } - if on { 22.0 } else { 0.0 };
    line(ui, egui::pos2(r.left() + 44.0, r.top() + if sub.is_empty() { 10.0 } else { 7.0 }), w, t, 14.0, p.text);
    line(ui, egui::pos2(r.left() + 44.0, r.top() + 27.0), w, sub, 12.0, p.dim);
    if on {
        icon(ui.painter(), egui::pos2(r.right() - if more { 48.0 } else { 18.0 }, r.center().y), Icon::Check, p.accent);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, if sub.is_empty() { t.to_string() } else { format!("{t}, {sub}") }));
    let mut dots = false;
    if more {
        let at = egui::Rect::from_center_size(egui::pos2(r.right() - 20.0, r.center().y), vec2(28.0, 28.0));
        dots = round_at(ui, at, Icon::Dots, &format!("Atur {t}"), Color32::TRANSPARENT, p.dim).clicked();
    }
    (resp.clicked() && !dots, dots)
}

impl App {
    pub(super) fn here_name(&self) -> String {
        let n = self.hub.settings.lock().unwrap().device_name.trim().to_string();
        if n.is_empty() { system_name().into() } else { n }
    }

    /// Agent di perangkat ini yang bekerja di tempat terpilih.
    pub(super) fn visible(&self) -> Vec<Arc<Agent>> {
        let mut l = self.hub.all();
        l.retain(|a| {
            let place = a.st.lock().unwrap().cfg.place.server().map(|s| s.label());
            match &self.spot {
                Spot::Here => place.is_none(),
                Spot::Server(s) => place.as_ref() == Some(s),
                Spot::Pc(_) => false,
            }
        });
        l
    }

    /// Membuka agent beserta tempatnya.
    pub(super) fn show_agent(&mut self, id: &str) {
        let Some(a) = self.hub.agent(id) else { return };
        let place = a.st.lock().unwrap().cfg.place.server().map(|s| s.label());
        self.go(place.map_or(Spot::Here, Spot::Server));
        self.sel = id.into();
    }

    pub(super) fn go(&mut self, to: Spot) {
        self.focus = true;
        self.toast = None;
        if self.spot == to {
            return;
        }
        self.find.clear();
        self.far = match &to {
            Spot::Pc(code) => self.hub.computers().iter().find(|c| c.code == *code).map(|c| far::Far::open(&self.hub, c)),
            _ => None,
        };
        self.spot = to;
        self.settle();
    }

    /// Agent terpilih harus selalu ada di tempat yang sedang tampil.
    pub(super) fn settle(&mut self) {
        let l = self.visible();
        if l.is_empty() && matches!(self.spot, Spot::Server(_)) {
            self.spot = Spot::Here;
            return self.settle();
        }
        if !matches!(self.spot, Spot::Pc(_)) && !l.iter().any(|a| a.id == self.sel) {
            self.sel = l.first().map(|a| a.id.clone()).unwrap_or_default();
        }
    }

    /// Dipanggil tiap gambar: akun bisa berganti dari pekerjaan latar.
    pub(super) fn follow_account(&mut self) {
        let now = self.hub.owner();
        if now != self.owner {
            self.owner = now;
            self.models.lock().unwrap().remove(SYNAPTIC);
            *self.account.lock().unwrap() = AccountView::default();
            self.history_for.0.clear();
            self.go(Spot::Here);
        }
        self.settle();
        let done = matches!(&*self.work.lock().unwrap(), Some(Some(Ok(_))));
        match self.join {
            Join::Login if done => {
                self.join = Join::Key;
                *self.work.lock().unwrap() = None;
            }
            Join::Key if self.hub.has_provider(SYNAPTIC) && !self.working() => {
                self.join = Join::No;
                *self.work.lock().unwrap() = None;
            }
            _ => {}
        }
    }

    pub(super) fn add_account(&mut self) {
        self.modal = None;
        self.form = Form { provider: SYNAPTIC.into(), ..Default::default() };
        *self.work.lock().unwrap() = None;
        self.account.lock().unwrap().need_code = false;
        (self.join, self.landing) = (Join::Login, false);
    }

    /// Server SSH milik akun ini: alamat dan namanya.
    fn servers(&self) -> Vec<(String, String)> {
        let mut l: Vec<String> = self.hub.all().iter().filter_map(|a| a.st.lock().unwrap().cfg.place.server().map(|s| s.label())).collect();
        l.sort();
        l.dedup();
        let names = self.hub.settings.lock().unwrap().server_names.clone();
        l.into_iter().map(|s| (s.clone(), names.get(&s).cloned().unwrap_or(s))).collect()
    }

    pub(super) fn switcher(&mut self, ui: &mut Ui, p: Pal) {
        let (accounts, servers, pcs) = (self.hub.other_accounts(), self.servers(), self.hub.computers());
        let acc = self.hub.account();
        let (i, title) = match &self.spot {
            Spot::Here => (Icon::Laptop, self.here_name()),
            Spot::Server(s) => (Icon::Server, servers.iter().find(|x| x.0 == *s).map(|x| x.1.clone()).unwrap_or(s.clone())),
            Spot::Pc(c) => (Icon::Laptop, pcs.iter().find(|x| x.code == *c).map(pc_name).unwrap_or_default()),
        };
        let who = acc.as_ref().map(|a| a.email.clone()).unwrap_or_else(|| "Tanpa akun".into());
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
        if resp.hovered() || resp.has_focus() || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp)) {
            ui.painter().rect_filled(r, 18, p.line.gamma_multiply(0.5));
        }
        ui.painter().circle_filled(r.left_center() + vec2(24.0, 0.0), 17.0, p.field);
        icon(ui.painter(), r.left_center() + vec2(24.0, 0.0), i, p.text);
        line(ui, r.min + vec2(50.0, 7.0), r.width() - 78.0, &title, 14.5, p.text);
        line(ui, r.min + vec2(50.0, 28.0), r.width() - 78.0, &who, 12.0, p.dim);
        icon(ui.painter(), r.right_center() + vec2(-15.0, 0.0), Icon::Down, p.dim);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Ganti akun atau perangkat, {title}")));

        let mut go = None;
        let frame = Frame::new().fill(p.pop).stroke(Stroke::new(1.0, p.line)).corner_radius(22).inner_margin(10);
        let tall = ui.ctx().content_rect().height() - r.bottom() - 40.0;
        egui::Popup::from_toggle_button_response(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).frame(frame).width(300.0).gap(6.0).show(|ui| {
            ui.set_width(300.0);
            ScrollArea::vertical().max_height(tall).min_scrolled_height(tall).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(dim(p, "Perangkat"));
                if row(ui, p, Icon::Laptop, &self.here_name(), "Komputer ini", self.spot == Spot::Here, false).0 {
                    go = Some(Go::To(Spot::Here));
                }
                for c in &pcs {
                    let s = Spot::Pc(c.code.clone());
                    let sub = match self.far.as_ref().filter(|f| f.code == c.code).map(|f| f.link()) {
                        Some(Link::Online) => format!("{}, terhubung", os(&c.os)),
                        Some(Link::Offline(_)) => format!("{}, tidak terhubung", os(&c.os)),
                        _ => os(&c.os).to_string(),
                    };
                    match row(ui, p, Icon::Laptop, &pc_name(c), &sub, self.spot == s, true) {
                        (true, _) => go = Some(Go::To(s)),
                        (_, true) => go = Some(Go::Edit(s)),
                        _ => {}
                    }
                }
                for (addr, name) in &servers {
                    let s = Spot::Server(addr.clone());
                    match row(ui, p, Icon::Server, name, if name == addr { "Server SSH" } else { addr }, self.spot == s, true) {
                        (true, _) => go = Some(Go::To(s)),
                        (_, true) => go = Some(Go::Edit(s)),
                        _ => {}
                    }
                }
                if row(ui, p, Icon::Plus, "Hubungkan komputer lain", "", false, false).0 {
                    go = Some(Go::Pair);
                }
                if row(ui, p, Icon::Plus, "Tambah server SSH", "", false, false).0 {
                    go = Some(Go::AddServer);
                }
                ui.add_space(8.0);
                ui.label(dim(p, "Akun"));
                if let Some(a) = &acc {
                    row(ui, p, Icon::User, &a.email, a.shop_name(), true, false);
                } else {
                    row(ui, p, Icon::User, "Tanpa akun", "Pakai API key sendiri", true, false);
                }
                for a in &accounts {
                    if row(ui, p, Icon::User, &a.email, a.shop_name(), false, false).0 {
                        go = Some(Go::Account(a.owner()));
                    }
                }
                if acc.is_some() && self.hub.has_guest() && row(ui, p, Icon::User, "Tanpa akun", "Pakai API key sendiri", false, false).0 {
                    go = Some(Go::Account(String::new()));
                }
                if row(ui, p, Icon::Plus, "Tambah akun", "", false, false).0 {
                    go = Some(Go::AddAccount);
                }
            });
            if go.is_some() {
                ui.close();
            }
        });
        match go {
            None => {}
            Some(Go::To(s)) => self.go(s),
            Some(Go::Account(o)) => {
                let r = self.hub.switch_account(&o);
                self.act(r);
            }
            Some(Go::AddAccount) => self.add_account(),
            Some(Go::Pair) => self.open_pair(),
            Some(Go::AddServer) => {
                self.new_agent(Spot::Here);
                self.server.on = true;
            }
            Some(Go::Edit(s)) => {
                let name = match &s {
                    Spot::Pc(c) => pcs.iter().find(|x| x.code == *c).map(|x| x.name.clone()),
                    Spot::Server(a) => servers.iter().find(|x| x.0 == *a).map(|x| x.1.clone()),
                    Spot::Here => None,
                };
                self.modal = Some(Modal::Spot(s, name.unwrap_or_default()));
            }
        }
    }

    pub(super) fn open_pair(&mut self) {
        self.form.pc = Default::default();
        *self.work.lock().unwrap() = None;
        self.modal = Some(Modal::Pair);
    }

    /// Memasangkan komputer lain dengan kode yang tampil di sana.
    pub(super) fn pair_form(&mut self, ui: &mut Ui, p: Pal) {
        ui.heading("Hubungkan komputer lain");
        ui.label("Di komputer yang mau dikendalikan, buka Synaptic Code, lalu Pengaturan, Perangkat, dan nyalakan izinnya. Ketik kode yang tampil di sana.");
        let mut enter = field(ui, p, "Kode", &mut self.form.pc.code, "ABCD-EFGH-JKMN-PQRS", false);
        enter |= field(ui, p, "Nama (boleh kosong)", &mut self.form.pc.name, "Laptop kantor", false);
        enter |= field(ui, p, "Alamat (boleh kosong)", &mut self.form.pc.address, "Dicari sendiri di WiFi", false);
        self.work_line(ui, p, "");
        ui.label(dim(p, "Kedua komputer harus di WiFi yang sama. Obrolan tetap tersimpan di komputer yang dikendalikan."));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let can = !self.form.pc.code.trim().is_empty();
            if primary(ui, p, can, "Hubungkan") || (enter && can) {
                let mut c = self.form.pc.clone();
                match far::check(&mut c).and_then(|_| self.hub.add_computer(c.clone())) {
                    Ok(()) => {
                        self.modal = None;
                        self.spot = Spot::Here;
                        self.go(Spot::Pc(c.code));
                    }
                    Err(e) => *self.work.lock().unwrap() = Some(Some(Err(e))),
                }
            }
            if ui.button("Batal").clicked() {
                self.modal = None;
            }
        });
    }

    /// Mengganti nama tempat, atau melepas komputer lain. True bila selesai.
    pub(super) fn spot_form(&mut self, ui: &mut Ui, p: Pal, s: &Spot, name: &mut String) -> bool {
        ui.heading("Atur perangkat");
        let enter = field(ui, p, "Nama", name, "Laptop kantor", false);
        ui.add_space(6.0);
        let mut close = false;
        ui.horizontal(|ui| {
            if primary(ui, p, true, "Simpan") || enter {
                let n = name.trim().to_string();
                let r = match s {
                    Spot::Pc(c) => self.hub.change_computer(c, |c| c.name = n),
                    Spot::Server(a) => {
                        self.hub.change(|s| {
                            if n.is_empty() || n == *a { s.server_names.remove(a) } else { s.server_names.insert(a.clone(), n) };
                        });
                        Ok(())
                    }
                    Spot::Here => Ok(()),
                };
                self.act(r);
                close = true;
            }
            close |= ui.button("Batal").clicked();
            if let Spot::Pc(c) = s {
                if ui.button(RichText::new("Lepas komputer ini").color(p.bad)).on_hover_text("Agent dan obrolan di komputer itu tidak dihapus.").clicked() {
                    let r = self.hub.remove_computer(c);
                    self.act(r);
                    if self.spot == *s {
                        self.go(Spot::Here);
                    }
                    close = true;
                }
            }
        });
        if matches!(s, Spot::Server(_)) {
            ui.label(dim(p, "Server hilang dari daftar setelah semua agent di sana dihapus."));
        }
        close
    }
}
