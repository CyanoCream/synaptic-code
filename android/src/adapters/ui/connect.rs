//! Menyambungkan AI: akun SynapticAI atau API key, lalu memilih model.
use super::*;
use synaptic_core::domain::account::{AccountError, AccountKey};
use synaptic_core::domain::model::ModelInfo;

pub(super) enum Fetch {
    Loading,
    Ready(Vec<ModelInfo>),
    Failed(String),
}

#[derive(Default)]
pub(super) struct Keys {
    loading: bool,
    list: Option<Result<Vec<AccountKey>, String>>,
    need_code: bool,
}

pub(super) struct Form {
    /// API key sendiri, bukan akun SynapticAI.
    pub own: bool,
    provider: &'static str,
    key: String,
    url: String,
    anthropic: bool,
    shop: String,
    email: String,
    pub(super) password: String,
    code: String,
}

impl Default for Form {
    fn default() -> Self {
        Self { own: false, provider: "openrouter", key: String::new(), url: String::new(), anthropic: false, shop: String::new(), email: String::new(), password: String::new(), code: String::new() }
    }
}

/// Setelah tersambung, langsung ke pilihan model bila masih ada agent yang belum punya.
fn next(h: &Hub, say: String) -> Done {
    match h.all().iter().find(|a| a.st.lock().unwrap().cfg.model.is_empty()) {
        Some(a) => Done::Go(Go::Instead(Screen::Models { id: a.id.clone(), find: String::new() })),
        None => Done::Say(say),
    }
}

impl App {
    pub(super) fn ai_form(&mut self, ui: &mut Ui, p: Pal) -> Go {
        ui.add_space(6.0);
        ui.columns(2, |c| {
            for (i, (own, t, info)) in [(false, "Akun SynapticAI", "Tinggal pilih key"), (true, "API key", "Tempel key sendiri")].into_iter().enumerate() {
                if choice(&mut c[i], p, self.ai.own == own, true, t, info) && self.ai.own != own {
                    self.ai.own = own;
                    self.work = Default::default();
                }
            }
        });
        if self.ai.own { self.key_form(ui, p) } else { self.account_form(ui, p) }
        Go::Stay
    }

    fn key_form(&mut self, ui: &mut Ui, p: Pal) {
        let Some(x) = model::find(self.ai.provider) else { return };
        ui.add_space(2.0);
        ui.label(RichText::new("Penyedia").size(13.0));
        let mut to = None;
        ui.scope(|ui| {
            let w = &mut ui.visuals_mut().widgets;
            for v in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
                (v.weak_bg_fill, v.corner_radius) = (p.field, 22.into());
            }
            egui::ComboBox::from_id_salt("penyedia").width(ui.available_width()).height(360.0).selected_text(x.name).show_ui(ui, |ui| {
                for y in model::PRESETS.iter().filter(|y| y.id != SYNAPTIC && y.id != "ollama") {
                    let t = if self.hub.has_provider(y.id) { format!("{} (tersambung)", y.name) } else { y.name.into() };
                    if ui.selectable_label(y.id == x.id, t).clicked() {
                        to = Some(y.id);
                    }
                }
            });
        });
        if let Some(id) = to {
            self.ai.provider = id;
            self.ai.key.clear();
            self.work = Default::default();
            return;
        }
        if x.id == "custom" {
            field(ui, p, "Alamat server AI", &mut self.ai.url, "https://contoh.com/v1", false);
            if choice(ui, p, self.ai.anthropic, true, "Format Anthropic", "Pilih bila server memakainya") {
                self.ai.anthropic = !self.ai.anthropic;
            }
        }
        let has = self.hub.has_provider(x.id);
        let mut key = std::mem::take(&mut self.ai.key);
        self.paste(ui, p, "API key", &mut key, if has { "Sudah tersimpan. Isi untuk mengganti." } else { "Tempel API key di sini" });
        self.ai.key = key;
        if !x.key_url.is_empty() {
            ui.hyperlink_to(RichText::new("Belum punya? Buat di sini").size(14.0), x.key_url);
        }
        self.work_line(ui, p, "Memeriksa key...");
        let busy = self.working();
        if wide(ui, p, !busy && (x.id == "custom" || has || !self.ai.key.trim().is_empty()), true, "Hubungkan") {
            let (key, url, anth, models) = (std::mem::take(&mut self.ai.key).trim().to_string(), self.ai.url.trim().to_string(), self.ai.anthropic, self.models.clone());
            self.background(move |h| {
                let l = h.connect_provider(x.id, key, &url, anth)?;
                let n = l.len();
                models.lock().unwrap().insert(x.id.into(), Fetch::Ready(l));
                Ok(next(h, format!("Berhasil. {n} model siap dipakai.")))
            });
        }
        if has && x.id != "custom" && wide(ui, p, !busy, false, "Hapus key ini") {
            self.work.say = Some(self.hub.remove_key(x.id).map(|_| "Key dihapus dari HP ini.".into()));
            self.models.lock().unwrap().remove(x.id);
        }
    }

    /// Masuk dengan akun pelanggan, lalu pilih key miliknya.
    fn account_form(&mut self, ui: &mut Ui, p: Pal) {
        let acc = self.hub.account();
        let busy = self.working();
        let Some(a) = acc.clone().filter(|a| !a.session.is_empty()) else {
            if let Some(a) = acc {
                if self.ai.shop.is_empty() && self.ai.email.is_empty() {
                    (self.ai.shop, self.ai.email) = (a.shop, a.email);
                }
                ui.label(RichText::new("Sesi akunmu sudah berakhir. Masuk lagi untuk melihat atau mengganti key.").color(p.warn).size(14.0));
            }
            let need = self.keys.lock().unwrap().need_code;
            let mut f = std::mem::take(&mut self.ai);
            field(ui, p, "Alamat toko", &mut f.shop, "nama-toko.synapticai.id", false);
            field(ui, p, "Email", &mut f.email, "kamu@email.com", false);
            self.paste(ui, p, "Kata sandi", &mut f.password, "Kata sandi akun tokomu");
            if need {
                field(ui, p, "Kode 6 angka dari aplikasi autentikator", &mut f.code, "123456", false);
            }
            self.ai = f;
            let f = &self.ai;
            let ready = !busy && ![&f.shop, &f.email, &f.password].iter().any(|t| t.trim().is_empty()) && (!need || !f.code.trim().is_empty());
            self.work_line(ui, p, "Memeriksa akun...");
            ui.add_space(4.0);
            if wide(ui, p, ready, true, "Masuk") {
                self.sign_in();
            }
            return;
        };
        self.ai.password.clear();
        self.ai.code.clear();
        ui.label(RichText::new(format!("Masuk sebagai {}", a.email)).size(14.5));
        let (loading, list) = {
            let k = self.keys.lock().unwrap();
            (k.loading, k.list.clone())
        };
        if list.is_none() && !loading {
            self.load_keys();
        }
        match list {
            None => {
                ui.label(RichText::new("Memuat daftar key...").color(p.dim));
            }
            Some(Err(e)) => {
                ui.label(RichText::new(e).color(p.bad));
            }
            Some(Ok(l)) if l.is_empty() => {
                ui.label("Akun ini belum punya key. Beli dulu di toko, lalu tekan Muat ulang key.");
            }
            Some(Ok(l)) => {
                for k in l {
                    let why = k.blocked();
                    let info = [k.prefix.clone(), k.quota(), why.unwrap_or("").into()].into_iter().filter(|t| !t.is_empty() && *t != k.name).collect::<Vec<_>>().join(", ");
                    let on = k.id == a.key_id && self.hub.has_provider(SYNAPTIC);
                    if choice(ui, p, on, !busy && why.is_none(), &k.name, &info) {
                        self.use_key(k);
                    }
                }
            }
        }
        self.work_line(ui, p, "Menyiapkan key...");
        ui.add_space(4.0);
        if wide(ui, p, !busy && !loading, false, "Muat ulang key") {
            self.load_keys();
        }
        if wide(ui, p, !busy, false, "Keluar dari akun") {
            self.models.lock().unwrap().remove(SYNAPTIC);
            *self.keys.lock().unwrap() = Default::default();
            self.background(|h| h.sign_out().map(|_| Done::Say("Kamu sudah keluar. Key dihapus dari HP ini.".into())));
        }
    }

    fn load_keys(&self) {
        self.keys.lock().unwrap().loading = true;
        let (k, h) = (self.keys.clone(), self.hub.clone());
        std::thread::spawn(move || {
            let r = h.account_keys().map_err(String::from);
            {
                let mut k = k.lock().unwrap();
                (k.loading, k.list) = (false, Some(r));
            }
            h.wake_ui();
        });
    }

    fn sign_in(&mut self) {
        let f = &self.ai;
        let (shop, email, pass, code, keys) = (f.shop.clone(), f.email.clone(), f.password.clone(), f.code.clone(), self.keys.clone());
        self.background(move |h| match h.sign_in(&shop, &email, &pass, &code) {
            Ok(l) => {
                *keys.lock().unwrap() = Keys { list: Some(Ok(l)), ..Default::default() };
                Ok(Done::Say("Berhasil masuk. Pilih key yang mau dipakai.".into()))
            }
            Err(e) => {
                keys.lock().unwrap().need_code |= e == AccountError::NeedCode;
                Err(e.into())
            }
        });
    }

    fn use_key(&mut self, k: AccountKey) {
        let models = self.models.clone();
        self.background(move |h| {
            let l = h.use_account_key(&k)?;
            let n = l.len();
            models.lock().unwrap().insert(SYNAPTIC.into(), Fetch::Ready(l));
            Ok(next(h, format!("Key {} dipakai. {n} model siap.", k.name)))
        });
    }

    fn fetch(&self, id: &'static str) {
        let mut m = self.models.lock().unwrap();
        if matches!(m.get(id), Some(Fetch::Loading)) {
            return;
        }
        m.insert(id.into(), Fetch::Loading);
        let (m, h) = (self.models.clone(), self.hub.clone());
        std::thread::spawn(move || {
            let f = h.models(id).map_or_else(Fetch::Failed, Fetch::Ready);
            m.lock().unwrap().insert(id.into(), f);
            h.wake_ui();
        });
    }

    pub(super) fn model_list(&mut self, ui: &mut Ui, p: Pal, id: &str, find: &mut String) -> Go {
        let Some(a) = self.hub.agent(id) else { return Go::Home };
        let (cur_p, cur_m) = {
            let s = a.st.lock().unwrap();
            (s.cfg.provider.clone(), s.cfg.model.clone())
        };
        let have: Vec<_> = model::PRESETS.iter().filter(|x| x.id != "ollama" && self.hub.has_provider(x.id)).collect();
        ui.add_space(6.0);
        input(ui, p, TextEdit::singleline(find).hint_text("Cari model"));
        let loading = self.models.lock().unwrap().values().any(|f| matches!(f, Fetch::Loading));
        let again = wide(ui, p, !loading, false, if loading { "Memuat..." } else { "Muat ulang" });
        for x in &have {
            if again || !self.models.lock().unwrap().contains_key(x.id) {
                self.fetch(x.id);
            }
        }
        let mut pick = None;
        let q = find.trim().to_lowercase();
        let m = self.models.lock().unwrap();
        for x in &have {
            group(ui, p, x.name);
            match m.get(x.id) {
                Some(Fetch::Ready(l)) => {
                    let mut any = false;
                    for i in l.iter().filter(|i| i.id.to_lowercase().contains(&q)) {
                        any = true;
                        if model_row(ui, p, cur_p == x.id && cur_m == i.id, &i.id) {
                            pick = Some((x.id, i.id.clone(), i.context.unwrap_or(0)));
                        }
                    }
                    // Penyedia kadang menyembunyikan model dari daftar; izinkan nama ditulis sendiri.
                    if !any && !q.is_empty() && model_row(ui, p, false, &format!("Pakai \"{}\" apa adanya", find.trim())) {
                        pick = Some((x.id, find.trim().into(), 0));
                    }
                }
                Some(Fetch::Failed(e)) => {
                    ui.label(RichText::new(e).color(p.bad).size(14.0));
                }
                _ => {
                    ui.label(RichText::new("Memuat daftar model...").color(p.dim).size(14.0));
                }
            }
        }
        drop(m);
        let Some((prov, m, size)) = pick else { return Go::Stay };
        for x in self.hub.all() {
            if x.id == a.id || x.st.lock().unwrap().cfg.model.is_empty() {
                x.set_model(prov, &m, size);
            }
        }
        // Dari penyambungan pertama, lanjut ke beranda; selain itu kembali ke halaman sebelumnya.
        Go::Back
    }
}

fn model_row(ui: &mut Ui, p: Pal, on: bool, t: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
    ui.painter().rect(r, 20, if resp.is_pointer_button_down_on() { p.line } else { p.field }, if on { Stroke::new(1.5, p.accent) } else { Stroke::NONE }, StrokeKind::Inside);
    line(ui, r.min + vec2(18.0, 15.0), r.width() - 36.0, t, 15.0, p.text);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, t));
    resp.clicked()
}
