//! Halaman isian: pasangkan komputer, atur agent, folder kerja, dan pilihan agent.
use super::*;
use synaptic_remote::client::Pc;
use synaptic_core::application::runner::Agent;
use synaptic_core::domain::agent::Approval;

pub(super) struct Folder {
    id: String,
    remote: bool,
    at: PathBuf,
    text: String,
    list: Option<Result<Vec<String>, String>>,
}

impl App {
    pub(super) fn pair(&mut self, ui: &mut Ui, p: Pal) -> Go {
        ui.add_space(6.0);
        soft(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label("1. Sambungkan HP dan komputer ke WiFi yang sama.\n2. Di komputer, buka Pengaturan, lalu Perangkat, dan nyalakan.\n3. Ketik kode yang tampil di sana.");
        });
        let mut enter = field(ui, p, "Kode dari komputer", &mut self.code, "ABCD-EFGH-JKMN-PQRS", false);
        enter |= field(ui, p, "Alamat komputer (hanya bila tidak ketemu)", &mut self.address, "192.168.1.10", false);
        self.work_line(ui, p, "");
        ui.add_space(6.0);
        let can = !self.code.trim().is_empty();
        if wide(ui, p, can, true, "Hubungkan") || (enter && can) {
            match Pc::new(&self.code, &self.address).and_then(|pc| self.remote.pair(pc)) {
                Ok(()) => {
                    self.code.clear();
                    return Go::Home;
                }
                Err(e) => self.work.say = Some(Err(e)),
            }
        }
        Go::Stay
    }

    pub(super) fn agent_form(&mut self, ui: &mut Ui, p: Pal, c: &mut AgentCfg, new: bool) -> Go {
        let mut go = Go::Stay;
        if self.working() {
            ui.disable();
        }
        ui.add_space(6.0);
        let gap = (ui.available_width() - 4.0 * 62.0) / 3.0;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = vec2(gap.min(26.0), 12.0);
            for four in [0..4, 4..avatar::FACES] {
                ui.horizontal(|ui| {
                    for f in four {
                        let r = face(ui, 62.0, f, c.color);
                        if c.face == f {
                            ui.painter().rect_stroke(r.rect.expand(3.0), 21, Stroke::new(2.0, p.accent), StrokeKind::Outside);
                        }
                        if r.clicked() {
                            c.face = f;
                        }
                    }
                });
            }
        });
        ui.horizontal(|ui| {
            let w = ui.available_width() / avatar::COLORS.len() as f32;
            ui.spacing_mut().item_spacing.x = 0.0;
            for (i, col) in avatar::COLORS.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(w.min(46.0), 44.0), Sense::click());
                ui.painter().circle_filled(r.center(), 13.0, *col);
                if c.color == i {
                    ui.painter().circle_stroke(r.center(), 16.5, Stroke::new(2.0, p.accent));
                }
                if resp.clicked() {
                    c.color = i;
                }
            }
        });
        field(ui, p, "Nama", &mut c.name, "Misalnya: Rani", false);
        self.server_form(ui, p, new);
        ui.label(RichText::new("Tugasnya (boleh kosong)").size(13.0));
        input(ui, p, TextEdit::multiline(&mut c.role).desired_rows(2).hint_text("Misalnya: merapikan catatan dan tugas"));
        ui.add_space(4.0);
        ui.label(RichText::new("Sebelum mengubah berkas atau menjalankan perintah").size(13.0));
        for (v, t, info) in [(Approval::Ask, "Tanya dulu", "Disarankan"), (Approval::Auto, "Langsung kerjakan", "Tanpa bertanya, termasuk menghapus berkas")] {
            if choice(ui, p, c.approval == v, true, t, info) {
                c.approval = v;
            }
        }
        self.work_line(ui, p, "Menyambung ke server...");
        ui.add_space(6.0);
        let can = !self.working() && !c.name.trim().is_empty() && self.server.complete(new);
        if wide(ui, p, can, true, if new { "Buat agent" } else { "Simpan" }) {
            c.name = c.name.trim().into();
            if !new {
                self.hub.edit_agent(c);
            }
            if self.server.on && (new || self.server.changed(&c.place)) {
                let (c, f) = (c.clone(), self.server.clone());
                self.background(move |h| {
                    let id = h.connect_server(c, &f, new)?;
                    Ok(Done::Go(if new { Go::Instead(Screen::Chat { here: true, id }) } else { Go::Back }))
                });
            } else if new {
                go = Go::Instead(Screen::Chat { here: true, id: self.hub.add_agent(c.clone()).id.clone() });
            } else {
                go = Go::Back;
            }
        }
        if !new && self.hub.all().len() > 1 {
            ui.vertical_centered(|ui| {
                if ui.add(egui::Button::new(RichText::new("Hapus agent").color(p.bad)).frame(false)).clicked() {
                    go = Go::To(Screen::Remove(c.id.clone()));
                }
            });
        }
        go
    }

    /// Tempat kerja dipilih saat membuat agent. Setelah itu hanya alamat dan kata sandinya yang bisa diganti.
    fn server_form(&mut self, ui: &mut Ui, p: Pal, new: bool) {
        // Dipinjam sebentar karena tombol tempel juga membaca isi App.
        let mut f = std::mem::take(&mut self.server);
        if new {
            ui.add_space(4.0);
            ui.label(RichText::new("Bekerja di").size(13.0));
            ui.columns(2, |c| {
                for (i, (v, t, info)) in [(false, "HP ini", "Berkas ada di HP"), (true, "Server (SSH)", "Berkas di VPS")].into_iter().enumerate() {
                    if choice(&mut c[i], p, f.on == v, true, t, info) {
                        f.on = v;
                    }
                }
            });
        }
        if f.on {
            field(ui, p, "IP atau alamat server", &mut f.address, "203.0.113.10", false);
            ui.columns(2, |c| {
                field(&mut c[0], p, "Nama pengguna", &mut f.user, "root", false);
                field(&mut c[1], p, "Port", &mut f.port, "22", false);
            });
            self.paste(ui, p, "Kata sandi atau kunci SSH", &mut f.secret, if new { "Isi kata sandi" } else { "Sudah tersimpan" });
            if new {
                field(ui, p, "Folder kerja (boleh kosong)", &mut f.folder, "/root/proyek", false);
            } else if choice(ui, p, f.trust, true, "Percayai identitas baru", "Pilih bila server baru dipasang ulang") {
                f.trust = !f.trust;
            }
            ui.label(RichText::new("Kata sandi hanya disimpan di HP ini.").size(13.0).color(p.dim));
        }
        self.server = f;
    }

    pub(super) fn remove(&mut self, ui: &mut Ui, p: Pal, id: &str) -> Go {
        ui.add_space(6.0);
        ui.label("Agent berhenti dan hilang dari daftar, beserta akses ke obrolannya. Berkasmu tidak dihapus.");
        ui.add_space(6.0);
        if wide(ui, p, true, true, "Hapus") {
            self.hub.remove_agent(id);
            return Go::Home;
        }
        if wide(ui, p, true, false, "Batal") { Go::Back } else { Go::Stay }
    }

    pub(super) fn more(&mut self, ui: &mut Ui, p: Pal, a: &Arc<Agent>, chats: &[Entry]) -> Go {
        let (c, now) = {
            let s = a.st.lock().unwrap();
            (s.cfg.clone(), s.session.id.clone())
        };
        ui.add_space(6.0);
        if choice(ui, p, false, true, "Model", if c.model.is_empty() { "Belum dipilih" } else { &c.model }) {
            return if self.has_ai() { Go::To(Screen::Models { id: c.id, find: String::new() }) } else { self.open_ai(false) };
        }
        if choice(ui, p, false, true, "Folder kerja", &c.cwd.display().to_string()) {
            let remote = c.place != Place::Local;
            // Folder yang belum ada dimulai dari folder terdekat di atasnya.
            let at = if remote { c.cwd.clone() } else { c.cwd.ancestors().find(|d| d.is_dir()).unwrap_or(&c.cwd).to_path_buf() };
            return Go::To(Screen::Folder(Folder { id: c.id, remote, text: if remote { at.display().to_string() } else { String::new() }, at, list: None }));
        }
        if choice(ui, p, false, true, "Atur agent", "Nama, tugas, dan izin") {
            self.server = ServerForm::of(&c.place);
            return Go::To(Screen::Agent(Box::new(c), false));
        }
        if choice(ui, p, false, true, "Obrolan baru", "Mulai dari awal") {
            match a.new_session() {
                Ok(()) => return Go::Back,
                Err(e) => self.work.say = Some(Err(e)),
            }
        }
        self.work_line(ui, p, "");
        if !chats.is_empty() {
            group(ui, p, "Obrolan sebelumnya");
        }
        for e in chats {
            let dir = e.cwd.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if choice(ui, p, e.id == now, true, if e.title.is_empty() { "Tanpa judul" } else { &e.title }, &dir) {
                match a.open_session(&e.id) {
                    Ok(()) => return Go::Back,
                    Err(e) => self.work.say = Some(Err(e)),
                }
            }
        }
        Go::Stay
    }

    fn use_folder(&mut self, id: &str, to: PathBuf) {
        let id = id.to_string();
        self.background(move |h| {
            h.agent(&id).ok_or("Agent itu sudah tidak ada.")?.set_cwd(to)?;
            Ok(Done::Go(Go::Back))
        });
    }

    pub(super) fn folder(&mut self, ui: &mut Ui, p: Pal, f: &mut Folder) -> Go {
        ui.add_space(6.0);
        let busy = self.working();
        if f.remote {
            let enter = field(ui, p, "Alamat folder di server", &mut f.text, "/root/proyek", false);
            self.work_line(ui, p, "Memeriksa folder...");
            let can = !busy && !f.text.trim().is_empty();
            if wide(ui, p, can, true, "Pakai folder ini") || (enter && can) {
                self.use_folder(&f.id, f.text.trim().into());
            }
            return Go::Stay;
        }
        if !self.device.files_allowed() {
            self.files_card(ui, p);
            f.list = None;
            return Go::Stay;
        }
        if f.list.is_none() {
            f.list = Some(folders(&f.at));
        }
        ui.label(RichText::new(f.at.display().to_string().replace("/storage/emulated/0", "Penyimpanan HP")).color(p.dim).size(14.0));
        self.work_line(ui, p, "Memeriksa folder...");
        if wide(ui, p, !busy, true, "Pakai folder ini") {
            self.use_folder(&f.id, f.at.clone());
        }
        let mut to = None;
        // Di atas penyimpanan bersama tidak ada yang bisa dibuka aplikasi.
        if let Some(up) = f.at.parent().filter(|_| !f.at.ends_with("storage/emulated/0")) {
            if choice(ui, p, false, true, "Naik satu folder", &up.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()) {
                to = Some(up.to_path_buf());
            }
        }
        match f.list.as_ref().unwrap() {
            Err(e) => {
                ui.label(RichText::new(e).color(p.bad));
            }
            Ok(l) => {
                for n in l {
                    let b = egui::Button::new(n).fill(p.field).corner_radius(20).truncate().min_size(vec2(ui.available_width(), 50.0));
                    if ui.with_layout(Layout::top_down_justified(Align::Min), |ui| ui.add(b)).inner.clicked() {
                        to = Some(f.at.join(n));
                    }
                }
            }
        }
        field(ui, p, "Folder baru di sini", &mut f.text, "Nama folder", false);
        if wide(ui, p, !busy && !f.text.trim().is_empty(), false, "Buat folder") {
            let new = f.at.join(f.text.trim());
            if f.text.contains('/') || f.text.trim().starts_with('.') {
                self.work.say = Some(Err("Nama folder tidak boleh memakai garis miring atau diawali titik.".into()));
            } else if let Err(e) = std::fs::create_dir(&new) {
                self.work.say = Some(Err(format!("Folder tidak bisa dibuat: {e}")));
            } else {
                f.text.clear();
                to = Some(new);
            }
        }
        if let Some(d) = to {
            (f.at, f.list) = (d, None);
            self.work.say = None;
        }
        Go::Stay
    }
}

fn folders(at: &std::path::Path) -> Result<Vec<String>, String> {
    let d = std::fs::read_dir(at).map_err(|_| "Folder ini tidak bisa dibuka.".to_string())?;
    let mut v: Vec<String> = d.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.')).collect();
    v.sort_by_key(|n| n.to_lowercase());
    Ok(v)
}
