//! Menyambungkan penyedia AI, akun SynapticAI, dan memilih model.
use super::*;
use crate::domain::account::AccountError;

impl App {
    pub(super) fn fetch(&self, provider: &str) {
        let mut m = self.models.lock().unwrap();
        if matches!(m.get(provider), Some(Fetch::Loading)) {
            return;
        }
        m.insert(provider.into(), Fetch::Loading);
        drop(m);
        let (m, h, id) = (self.models.clone(), self.hub.clone(), provider.to_string());
        std::thread::spawn(move || {
            let r = h.models(&id);
            let f = match r {
                Ok(l) => Fetch::Ready(l),
                Err(e) => Fetch::Failed(e),
            };
            m.lock().unwrap().insert(id, f);
            h.wake_ui();
        });
    }

    /// Dua cara menyambung di Pengaturan: akun SynapticAI atau kunci sendiri.
    pub(super) fn connect_form(&mut self, ui: &mut Ui, p: Pal) {
        let own = self.form.provider != SYNAPTIC;
        ui.horizontal(|ui| {
            for (v, t) in [(false, "Akun SynapticAI"), (true, "API key")] {
                if ui.add(egui::Button::selectable(own == v, t)).clicked() && own != v {
                    self.choose(if v { "openrouter" } else { SYNAPTIC });
                }
            }
        });
        ui.add_space(4.0);
        if own { self.key_form(ui, p) } else { self.account_form(ui, p) }
    }

    fn choose(&mut self, id: &str) {
        self.form.provider = id.into();
        self.form.key.clear();
        *self.work.lock().unwrap() = None;
    }

    /// Pilih penyedia dan tempel kuncinya.
    fn key_form(&mut self, ui: &mut Ui, p: Pal) {
        let Some(x) = model::find(&self.form.provider) else { return };
        ui.label(RichText::new("Penyedia").size(13.0));
        let mut to = None;
        ui.scope(|ui| {
            ui.spacing_mut().interact_size.y = 44.0;
            ui.spacing_mut().button_padding.x = 14.0;
            let w = &mut ui.visuals_mut().widgets;
            for v in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
                (v.weak_bg_fill, v.corner_radius) = (p.field, 22.into());
            }
            egui::ComboBox::from_id_salt("penyedia").width(ui.available_width()).height(320.0).selected_text(RichText::new(x.name).size(14.5)).show_ui(ui, |ui| {
                ui.spacing_mut().interact_size.y = 32.0;
                for y in model::PRESETS.iter().filter(|y| y.id != SYNAPTIC) {
                    let t = if y.id != "ollama" && self.hub.has_provider(y.id) { format!("{} (tersambung)", y.name) } else { y.name.into() };
                    if ui.selectable_label(y.id == x.id, t).on_hover_text(y.note).clicked() {
                        to = Some(y.id);
                    }
                }
            });
        });
        if let Some(id) = to {
            return self.choose(id);
        }
        let mut enter = false;
        if x.id == "custom" {
            enter |= field(ui, p, "Alamat server", &mut self.form.url, "https://contoh.com/v1", false);
            check(ui, &mut self.form.anthropic, "Server ini memakai format Anthropic");
        }
        let has = self.hub.has_provider(x.id);
        if x.id == "ollama" {
            ui.label(dim(p, "Pastikan Ollama sudah terpasang dan berjalan. Tidak perlu kunci."));
        } else {
            enter |= field(ui, p, "API key", &mut self.form.key, if has { "Sudah tersimpan. Isi untuk mengganti." } else { "Tempel API key di sini" }, true);
            if !x.key_url.is_empty() {
                ui.hyperlink_to(RichText::new("Belum punya? Buat di sini").size(12.5), x.key_url);
            }
        }
        let busy = self.working();
        let can = !busy && (x.id == "ollama" || x.id == "custom" || !self.form.key.trim().is_empty() || has);
        let mut key = None;
        ui.add_space(6.0);
        if wide(ui, p, can, true, "Hubungkan") || (enter && can) {
            key = Some(self.form.key.trim().to_string());
        }
        if let Some(k) = self.hub.borrowed_keys().get(x.id) {
            if wide(ui, p, !busy, false, "Pakai key yang tersimpan di pi") {
                key = Some(k.clone());
            }
        }
        if let Some(k) = key {
            self.connect(x.id, k);
        }
        self.work_line(ui, p, "Memeriksa key...");
        if has && !matches!(x.id, "ollama" | "custom") && ui.add(egui::Button::new(RichText::new("Hapus key ini").color(p.bad)).frame(false)).clicked() {
            let r = self.hub.remove_key(x.id);
            *self.work.lock().unwrap() = Some(Some(r.map(|_| "Key dihapus dari aplikasi ini.".into())));
            self.models.lock().unwrap().remove(x.id);
        }
    }

    pub(super) fn connect(&mut self, id: &'static str, key: String) {
        self.form.key.clear();
        let (url, anth, models) = (self.form.url.trim().to_string(), self.form.anthropic, self.models.clone());
        self.background(move |h| {
            let l = h.connect_provider(id, key, &url, anth)?;
            let n = l.len();
            models.lock().unwrap().insert(id.into(), Fetch::Ready(l));
            Ok(format!("Berhasil. {n} model siap dipakai."))
        });
    }

    /// `quiet`: hanya memperbarui sisa kuota, jadi gangguan sesaat tidak menghapus daftar yang sudah ada.
    fn load_keys(&self, quiet: bool) {
        {
            let mut v = self.account.lock().unwrap();
            (v.loading, v.at) = (true, Some(std::time::Instant::now()));
        }
        let (v, h, owner) = (self.account.clone(), self.hub.clone(), self.hub.owner());
        std::thread::spawn(move || {
            let r = h.account_keys().map_err(String::from);
            // Akunnya bisa berganti selagi menunggu jawaban toko.
            if h.owner() == owner {
                let mut v = v.lock().unwrap();
                v.loading = false;
                if r.is_ok() || !quiet {
                    v.keys = Some(r);
                }
            }
            h.wake_ui();
        });
    }

    /// Sisa kredit atau token dari key yang sedang dipakai, di bawah panel samping.
    pub(super) fn quota(&mut self, ui: &mut Ui, p: Pal) {
        let now = self.hub.all().iter().filter(|a| a.st.lock().unwrap().busy).count();
        let done = now < self.working_agents;
        self.working_agents = now;
        let Some(a) = self.hub.account().filter(|a| !a.session.is_empty() && !a.key_id.is_empty()) else { return };
        let (due, key) = {
            let mut v = self.account.lock().unwrap();
            if done {
                v.at = None;
            }
            let due = !v.loading && v.at.is_none_or(|t| t.elapsed() > Duration::from_secs(300));
            (due, v.keys.as_ref().and_then(|k| k.as_ref().ok()?.iter().find(|k| k.id == a.key_id).cloned()))
        };
        if due {
            self.load_keys(true);
        }
        let Some(k) = key.filter(|k| !k.quota().is_empty()) else { return };
        let left = k.left();
        let low = left.map_or(k.credit_usd.is_some_and(|c| c <= 0.0), |l| l < 0.1);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if left.is_some() { 46.0 } else { 32.0 }), Sense::click());
        if resp.hovered() || resp.has_focus() {
            ui.painter().rect_filled(r, 14, p.line.gamma_multiply(0.4));
        }
        let g = ui.painter().layout_no_wrap(k.quota(), egui::FontId::proportional(12.5), if low { p.bad } else { p.text });
        let w = r.width() - 32.0 - g.size().x;
        let at = egui::pos2(r.right() - 12.0 - g.size().x, r.top() + 8.0);
        ui.painter().galley(at, g, p.text);
        line(ui, r.min + vec2(12.0, 8.0), w, &k.name, 12.5, p.dim);
        if let Some(l) = left {
            let bar = egui::Rect::from_min_size(r.min + vec2(12.0, 31.0), vec2(r.width() - 24.0, 5.0));
            ui.painter().rect_filled(bar, 3, p.line);
            ui.painter().rect_filled(egui::Rect::from_min_size(bar.min, vec2(bar.width() * l, 5.0)), 3, if low { p.bad } else { p.accent });
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Kuota {}: {}", k.name, k.quota())));
        if resp.clicked() {
            self.open_settings(Tab::Ai);
        }
    }

    /// Masuk dengan akun pelanggan, lalu pilih key miliknya. Tidak perlu menyalin alamat atau kunci.
    fn account_form(&mut self, ui: &mut Ui, p: Pal) {
        let acc = self.hub.account();
        let busy = self.working();
        let Some(a) = acc.clone().filter(|a| !a.session.is_empty() && self.join != Join::Login) else {
            if let Some(a) = acc.filter(|_| self.join != Join::Login) {
                if self.form.shop.is_empty() && self.form.email.is_empty() {
                    (self.form.shop, self.form.email) = (a.shop, a.email);
                }
                if !busy {
                    ui.label(RichText::new("Sesi akunmu sudah berakhir. Masuk lagi untuk melihat atau mengganti key.").color(p.warn));
                }
            }
            let need = self.account.lock().unwrap().need_code;
            let f = &mut self.form;
            let mut enter = false;
            enter |= field(ui, p, "Alamat toko", &mut f.shop, "nama-toko.synapticai.id", false);
            enter |= field(ui, p, "Email", &mut f.email, "kamu@email.com", false);
            enter |= field(ui, p, "Kata sandi", &mut f.password, "Kata sandi akun tokomu", true);
            if need {
                enter |= field(ui, p, "Kode 6 angka dari aplikasi autentikator", &mut f.code, "123456", false);
            }
            let ready = !busy && ![&f.shop, &f.email, &f.password].iter().any(|t| t.trim().is_empty()) && (!need || !f.code.trim().is_empty());
            ui.add_space(6.0);
            if wide(ui, p, ready, true, "Masuk") || (enter && ready) {
                self.sign_in();
            }
            self.work_line(ui, p, "Memeriksa akun...");
            return;
        };
        self.form.password.clear();
        self.form.code.clear();
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("Masuk sebagai {}", a.email));
            ui.label(dim(p, a.shop_name()));
        });
        let (loading, keys) = {
            let v = self.account.lock().unwrap();
            (v.loading, v.keys.clone())
        };
        if keys.is_none() && !loading {
            self.load_keys(false);
        }
        match keys {
            None => {
                ui.label(dim(p, "Memuat daftar key..."));
            }
            Some(Err(e)) => {
                ui.label(RichText::new(e).color(p.bad));
            }
            Some(Ok(l)) if l.is_empty() => {
                ui.label("Akun ini belum punya key. Beli dulu di toko, lalu tekan Muat ulang key.");
            }
            Some(Ok(l)) => {
                for k in &l {
                    let why = k.blocked();
                    let info = [k.prefix.clone(), k.quota(), why.unwrap_or("").into()].into_iter().filter(|t| !t.is_empty() && *t != k.name).collect::<Vec<_>>().join(", ");
                    let on = k.id == a.key_id && self.hub.has_provider(SYNAPTIC);
                    let name = if on { format!("{} ✔", k.name) } else { k.name.clone() };
                    if choice(ui, p, on, !busy && why.is_none(), &name, &info) {
                        self.use_key(k.clone());
                    }
                }
            }
        }
        self.work_line(ui, p, "Menyiapkan key...");
        ui.horizontal(|ui| {
            if ui.add_enabled(!busy && !loading, egui::Button::new("Muat ulang key")).clicked() {
                self.load_keys(false);
            }
            if ui.add_enabled(!busy, egui::Button::new("Keluar dari akun")).clicked() {
                self.form = Form { provider: SYNAPTIC.into(), ..Default::default() };
                self.models.lock().unwrap().remove(SYNAPTIC);
                *self.account.lock().unwrap() = AccountView::default();
                self.background(|h| h.sign_out().map(|_| "Kamu sudah keluar. Key dihapus dari aplikasi ini.".into()));
            }
            if self.join == Join::No && ui.add_enabled(!busy, egui::Button::new("Tambah akun")).clicked() {
                self.add_account();
            }
        });
    }

    fn sign_in(&mut self) {
        let f = &self.form;
        let (shop, email, pass, code) = (f.shop.clone(), f.email.clone(), f.password.clone(), f.code.clone());
        let v = self.account.clone();
        self.background(move |h| {
            let r = h.sign_in(&shop, &email, &pass, &code);
            let mut v = v.lock().unwrap();
            match r {
                Ok(keys) => {
                    *v = AccountView { keys: Some(Ok(keys)), at: Some(std::time::Instant::now()), ..Default::default() };
                    Ok("Berhasil masuk.".into())
                }
                Err(e) => {
                    v.need_code |= e == AccountError::NeedCode;
                    Err(e.into())
                }
            }
        });
    }

    fn use_key(&mut self, k: AccountKey) {
        let models = self.models.clone();
        self.background(move |h| {
            let l = h.use_account_key(&k)?;
            let n = l.len();
            models.lock().unwrap().insert(SYNAPTIC.into(), Fetch::Ready(l));
            Ok(format!("Key {} dipakai. {n} model siap.", k.name))
        });
    }

    /// Halaman pertama: pilih cara masuk, isi, lalu pilih model.
    pub(super) fn welcome(&mut self, ui: &mut Ui, p: Pal) {
        // Akun yang sudah punya key langsung ke pilihan model, kecuali key-nya ternyata bermasalah.
        let ready = {
            let m = self.models.lock().unwrap();
            m.values().any(|f| matches!(f, Fetch::Ready(_))) || (self.hub.has_provider(SYNAPTIC) && !matches!(m.get(SYNAPTIC), Some(Fetch::Failed(_))))
        };
        let account = self.form.provider == SYNAPTIC;
        let signed = self.join != Join::Login && self.hub.account().is_some_and(|a| !a.session.is_empty());
        let page = if self.join != Join::No { 1 } else if ready { 2 } else if self.landing { 0 } else { 1 };
        // Isi diletakkan di tengah memakai tinggi dari gambar sebelumnya.
        let id = egui::Id::new(("tinggi", page, account));
        let tall = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(420.0);
        let room = ui.available_height();
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // Akun dan komputer lain tetap bisa dipilih dari halaman pertama.
            if self.join == Join::No && !(self.hub.other_accounts().is_empty() && self.hub.computers().is_empty()) {
                ui.add_space(self.bar.above_side(ui.ctx()));
                ui.allocate_ui(vec2(256.0, 52.0), |ui| self.switcher(ui, p));
            }
            ui.add_space(((room - tall) * 0.45).max(16.0));
            let top = ui.cursor().top();
            center(ui, if page == 2 { 520.0 } else { 380.0 }, |ui| match page {
                0 => self.landing(ui, p),
                1 => {
                    if round(ui, 38.0, Icon::Left, "Kembali", p.card, p.text) {
                        self.landing = self.join == Join::No;
                        self.join = Join::No;
                        self.choose(SYNAPTIC);
                    }
                    ui.add_space(6.0);
                    ui.label(RichText::new(if account && signed { "Pilih key" } else if account { "Masuk ke SynapticAI" } else { "Pakai API key" }).size(26.0).strong());
                    ui.label(RichText::new(if account && signed { "Key di akunmu yang akan dipakai aplikasi ini." } else if account { "Pakai akun yang sama dengan di toko." } else { "Pilih penyedia AI, lalu tempel key-nya." }).color(p.dim));
                    ui.add_space(10.0);
                    if account { self.account_form(ui, p) } else { self.key_form(ui, p) }
                }
                _ => {
                    ui.label(RichText::new("Pilih model").size(26.0).strong());
                    ui.label(RichText::new("Sudah tersambung. Model bisa diganti kapan saja.").color(p.dim));
                    ui.add_space(10.0);
                    self.model_list(ui, p, true);
                }
            });
            let now = ui.cursor().top() - top;
            if (now - tall).abs() > 1.0 {
                ui.data_mut(|d| d.insert_temp(id, now));
                ui.ctx().request_repaint();
            }
        });
    }

    fn landing(&mut self, ui: &mut Ui, p: Pal) {
        ui.horizontal(|ui| {
            ui.add_space((ui.available_width() - 4.0 * 56.0 - 3.0 * 10.0) / 2.0);
            ui.spacing_mut().item_spacing.x = 10.0;
            for (f, c) in [(0, 0), (1, 1), (5, 3), (2, 2)] {
                pic(ui, 56.0, f, c, Sense::hover());
            }
        });
        ui.add_space(18.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("Selamat datang").size(32.0).strong());
            ui.label(RichText::new("Synaptic Code membantu anda menyelesaikan pekerjaan").size(15.0).color(p.dim));
        });
        ui.add_space(22.0);
        let mut go = None;
        if wide(ui, p, true, true, "Masuk dengan akun SynapticAI") {
            go = Some(SYNAPTIC);
        }
        ui.add_space(2.0);
        if wide(ui, p, true, false, "Pakai API key") {
            // Kalau pi sudah punya key, mulai dari penyedia itu.
            let pi = self.hub.borrowed_keys();
            go = Some(model::PRESETS.iter().map(|x| x.id).find(|i| *i != SYNAPTIC && pi.contains_key(*i)).unwrap_or("openrouter"));
        }
        ui.add_space(2.0);
        if wide(ui, p, true, false, "Kendalikan komputer lain") {
            self.open_pair();
        }
        if let Some(id) = go {
            self.landing = false;
            self.choose(id);
        }
        ui.add_space(12.0);
        ui.vertical_centered(|ui| ui.label(dim(p, "Login dan key hanya disimpan di komputer ini.")));
    }

    pub(super) fn model_list(&mut self, ui: &mut Ui, p: Pal, everyone: bool) {
        let Some(a) = self.hub.agent(&self.sel) else { return };
        let mut q = if let Some(Modal::Models(q)) = &self.modal { q.clone() } else { ui.data(|d| d.get_temp(egui::Id::new("cari"))).unwrap_or_default() };
        let (cur_p, cur_m) = {
            let s = a.st.lock().unwrap();
            (s.cfg.provider.clone(), s.cfg.model.clone())
        };
        let mut again: Vec<&'static str> = vec![];
        let loading = self.models.lock().unwrap().values().any(|f| matches!(f, Fetch::Loading));
        let r = ui.horizontal(|ui| {
            let w = ui.available_width() - 122.0;
            let r = ui.allocate_ui(vec2(w, 44.0), |ui| input(ui, p, TextEdit::singleline(&mut q).hint_text("Cari model"))).inner;
            if ui.add_enabled(!loading, egui::Button::new(if loading { "Memuat..." } else { "Muat ulang" }).corner_radius(20).min_size(vec2(ui.available_width(), 44.0))).on_hover_text("Ambil daftar model terbaru dari penyedia").clicked() {
                again.extend(model::PRESETS.iter().map(|x| x.id).filter(|id| self.models.lock().unwrap().contains_key(*id)));
            }
            r
        }).inner;
        if !r.has_focus() && ui.memory(|m| m.focused().is_none()) {
            r.request_focus();
        }
        let have: Vec<_> = model::PRESETS.iter().filter(|x| self.hub.has_provider(x.id) && (x.id != "ollama" || cur_p == "ollama" || self.models.lock().unwrap().contains_key("ollama"))).collect();
        for x in &have {
            if !self.models.lock().unwrap().contains_key(x.id) {
                self.fetch(x.id);
            }
        }
        let mut pick: Option<(String, ModelInfo)> = None;
        ScrollArea::vertical().id_salt("model").max_height(380.0).min_scrolled_height(380.0).auto_shrink([false, true]).show(ui, |ui| {
            let m = self.models.lock().unwrap();
            let ql = q.to_lowercase();
            for x in &have {
                ui.label(dim(p, x.name));
                match m.get(x.id) {
                    Some(Fetch::Ready(l)) => {
                        let mut any = false;
                        for i in l.iter().filter(|i| i.id.to_lowercase().contains(&ql)) {
                            any = true;
                            if ui.add(egui::Button::selectable(cur_p == x.id && cur_m == i.id, &i.id).truncate().min_size(vec2(ui.available_width(), 36.0))).clicked() {
                                pick = Some((x.id.into(), i.clone()));
                            }
                        }
                        // Penyedia kadang menyembunyikan model dari daftar; izinkan nama ditulis sendiri.
                        if !any && !q.trim().is_empty() && ui.button(format!("Pakai \"{}\" apa adanya", q.trim())).clicked() {
                            pick = Some((x.id.into(), ModelInfo { id: q.trim().into(), context: None }));
                        }
                    }
                    Some(Fetch::Failed(e)) => {
                        ui.label(RichText::new(e).color(p.bad));
                        if ui.button("Coba lagi").clicked() {
                            again.push(x.id);
                        }
                    }
                    _ => {
                        ui.label(dim(p, "Memuat daftar model..."));
                    }
                }
            }
        });
        for id in again {
            self.fetch(id);
        }
        if let Some((prov, m)) = pick {
            for x in self.hub.all() {
                if x.id == a.id || (everyone && x.st.lock().unwrap().cfg.model.is_empty()) {
                    x.set_model(&prov, &m.id, m.context.unwrap_or(0));
                }
            }
            self.modal = None;
            self.focus = true;
        } else if let Some(Modal::Models(x)) = &mut self.modal {
            *x = q;
        } else {
            ui.data_mut(|d| d.insert_temp(egui::Id::new("cari"), q));
        }
    }
}
