//! Tab di Pengaturan.
use super::*;

impl App {
    pub(super) fn open_settings(&mut self, t: Tab) {
        *self.work.lock().unwrap() = None;
        let cur = self.hub.agent(&self.sel).map(|a| a.st.lock().unwrap().cfg.provider.clone()).filter(|p| !p.is_empty());
        self.form = Form { provider: cur.unwrap_or(SYNAPTIC.into()), ..Default::default() };
        *self.account.lock().unwrap() = AccountView::default();
        {
            let s = self.hub.settings.lock().unwrap();
            self.form.url = s.custom_base_url.clone();
            self.form.anthropic = s.custom_anthropic;
        }
        if t == Tab::Awake {
            self.lid = self.hub.lid_stays_on();
        }
        self.modal = Some(Modal::Settings(t));
    }

    pub(super) fn look_tab(&mut self, ui: &mut Ui) {
        ui.label("Pilih warna aplikasi.");
        let mut t = self.hub.settings.lock().unwrap().theme;
        let old = t;
        for (v, n) in [(Theme::Light, "Terang"), (Theme::Dark, "Gelap"), (Theme::System, "Ikuti pengaturan komputer")] {
            ui.radio_value(&mut t, v, n);
        }
        if t != old {
            apply(ui.ctx(), t);
            self.hub.change(|s| s.theme = t);
        }
    }

    pub(super) fn telegram_tab(&mut self, ui: &mut Ui, p: Pal) {
        let s = self.hub.settings.lock().unwrap().clone();
        let has = !self.hub.bot_token().is_empty();
        if !has {
            ui.label("Kendalikan agent dari HP lewat bot Telegram milikmu sendiri.");
            ui.label("1. Buka @BotFather di Telegram, kirim /newbot, lalu ikuti petunjuknya.");
            ui.label("2. Salin token yang diberikan, lalu tempel di sini.");
            ui.hyperlink_to("Buka BotFather", "https://t.me/BotFather");
            field(ui, p, "Token bot", &mut self.form.token, "Tempel token dari BotFather", true);
            if primary(ui, p, !self.working() && !self.form.token.trim().is_empty(), "Hubungkan bot") {
                let t = std::mem::take(&mut self.form.token).trim().to_string();
                self.background(move |h| {
                    h.connect_bot(&t)?;
                    Ok("Bot terhubung.".into())
                });
            }
            self.work_line(ui, p, "Memeriksa token...");
            return;
        }
        let st = self.hub.bot.lock().unwrap().clone();
        let mut on = s.telegram_enabled;
        if check(ui, &mut on, format!("Bot @{} aktif", s.telegram_bot)).changed() {
            self.hub.change(|s| s.telegram_enabled = on);
        }
        if on && !st.error.is_empty() {
            ui.label(RichText::new(&st.error).color(p.bad));
        }
        ui.horizontal(|ui| {
            ui.label("Dijawab oleh");
            let all: Vec<_> = self.hub.all().iter().map(|a| (a.id.clone(), a.st.lock().unwrap().cfg.name.clone())).collect();
            let cur = all.iter().find(|a| a.0 == s.telegram_agent).map(|a| a.1.clone()).or_else(|| Some(format!("{} (akun lain)", self.hub.agent(&s.telegram_agent)?.st.lock().unwrap().cfg.name))).unwrap_or_default();
            egui::ComboBox::from_id_salt("bot").selected_text(cur).show_ui(ui, |ui| {
                for (i, n) in all {
                    if ui.selectable_label(i == s.telegram_agent, n).clicked() {
                        self.hub.change(|s| s.telegram_agent = i);
                    }
                }
            });
        });
        ui.label(dim(p, "Agent lain tetap bisa kamu pakai di sini pada waktu yang sama."));
        ui.add_space(4.0);
        if s.telegram_owner.is_some() {
            ui.label(RichText::new("Akun Telegram kamu sudah dipasangkan. Orang lain tidak dilayani.").color(p.good));
        } else if on {
            soft(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(format!("Kirim kode ini ke @{} dari akun Telegram kamu:", s.telegram_bot));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&st.code).monospace().size(24.0).strong());
                    if ui.button("Salin").clicked() {
                        ui.ctx().copy_text(st.code.clone());
                    }
                });
                ui.hyperlink_to("Buka bot", format!("https://t.me/{}", s.telegram_bot));
                ui.label(dim(p, "Jangan bagikan kodenya. Yang mengirim kode ini bisa mengendalikan agent di komputermu."));
            });
        }
        ui.horizontal(|ui| {
            if s.telegram_owner.is_some() && ui.button("Ganti akun Telegram").clicked() {
                self.hub.unpair_bot();
            }
            if ui.button("Lepas bot").clicked() {
                let r = self.hub.disconnect_bot();
                self.act(r);
                *self.work.lock().unwrap() = None;
            }
        });
        ui.label(dim(p, "Supaya bot menjawab saat kamu pergi, aktifkan juga tab Tetap hidup."));
    }

    pub(super) fn phone_tab(&mut self, ui: &mut Ui, p: Pal) {
        ui.label("Kendalikan agent di komputer ini dari Synaptic Code di komputer lain atau HP Android. Sambungannya langsung lewat WiFi yang sama, tanpa server.");
        let mut name = self.hub.settings.lock().unwrap().device_name.clone();
        ui.label(RichText::new("Nama komputer ini").size(13.0));
        if input(ui, p, TextEdit::singleline(&mut name).char_limit(40).hint_text(crate::adapters::outbound::device::system_name())).changed() {
            self.hub.change(|s| s.device_name = name);
        }
        let mut on = self.hub.settings.lock().unwrap().remote_enabled;
        if check(ui, &mut on, "Izinkan perangkat lain mengendalikan agent di sini").changed() {
            let r = self.hub.set_remote(on);
            self.act(r);
        }
        if ui.button("Kendalikan komputer lain dari sini").clicked() {
            self.open_pair();
        }
        let Some(code) = self.hub.remote_code() else { return };
        let st = self.hub.remote.lock().unwrap().clone();
        if !st.error.is_empty() {
            ui.label(RichText::new(&st.error).color(p.bad));
        } else if st.phones > 0 {
            ui.label(RichText::new(format!("{} perangkat terhubung.", st.phones)).color(p.good));
        } else {
            ui.label(dim(p, "Belum ada perangkat yang terhubung."));
        }
        soft(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label("Ketik kode ini di perangkat yang akan mengendalikan:");
            let pretty = synaptic_remote::Code::parse(&code).map(|c| c.pretty()).unwrap_or(code);
            ui.label(RichText::new(pretty).monospace().size(22.0).strong());
            if !st.address.is_empty() {
                ui.label(dim(p, format!("Kalau komputer ini tidak ketemu, isi alamat {} di sana.", st.address)));
            }
            ui.label(dim(p, "Jangan bagikan kodenya. Yang punya kode ini dan berada di WiFi yang sama bisa mengendalikan agent di komputermu."));
        });
        if ui.button("Ganti kode dan putuskan semuanya").clicked() {
            let r = self.hub.renew_remote();
            self.act(r);
        }
        ui.label(dim(p, "Saat pertama dinyalakan, komputer bisa bertanya soal akses jaringan. Pilih izinkan."));
    }

    pub(super) fn browser_tab(&mut self, ui: &mut Ui, p: Pal) {
        ui.label("Tiap agent punya browser sendiri. Login dan riwayatnya terpisah dari browser yang biasa kamu pakai, dan terpisah antar agent.");
        if self.hub.browser_available() {
            ui.label(RichText::new("Browser ditemukan dan siap dipakai.").color(p.good));
        } else {
            ui.label(RichText::new("Belum ada Chrome, Edge, atau Brave di komputer ini. Pasang salah satunya dulu.").color(p.bad));
        }
        let mut hidden = self.hub.settings.lock().unwrap().browser_hidden;
        let a = ui.radio_value(&mut hidden, false, "Tampilkan jendela browser agent, supaya kamu bisa login sendiri di sana").changed();
        let b = ui.radio_value(&mut hidden, true, "Sembunyikan, bekerja di belakang layar").changed();
        if a || b {
            self.hub.change(|s| s.browser_hidden = hidden);
        }
    }

    pub(super) fn awake_tab(&mut self, ui: &mut Ui, p: Pal) {
        let mut on = self.hub.settings.lock().unwrap().keep_awake;
        if check(ui, &mut on, "Cegah komputer tidur selama aplikasi ini terbuka").changed() {
            self.hub.change(|s| s.keep_awake = on);
        }
        ui.label(dim(p, "Layar tetap boleh mati. Agent dan bot Telegram terus berjalan. Saat agent sedang bekerja, komputer otomatis ditahan supaya tidak tidur."));
        ui.add_space(8.0);
        if cfg!(target_os = "linux") {
            ui.label(dim(p, "Laptop juga tetap hidup saat ditutup, selama pilihan di atas aktif dan sistemnya memakai systemd."));
        } else {
            ui.label(RichText::new("Saat laptop ditutup").strong());
            ui.label("Laptop biasanya tidur begitu ditutup. Ini bisa diubah untuk seluruh sistem, hanya saat laptop dicolok ke listrik di Windows.");
            if let Some(l) = self.lid {
                ui.label(RichText::new(if l { "Sekarang: tetap hidup saat ditutup." } else { "Sekarang: tidur saat ditutup." }).color(if l { p.good } else { p.dim }));
            }
            let busy = self.working();
            ui.horizontal(|ui| {
                for (v, t) in [(true, "Tetap hidup saat ditutup"), (false, "Kembalikan seperti semula")] {
                    if ui.add_enabled(!busy, egui::Button::new(t)).clicked() {
                        self.lid = None;
                        self.background(move |h| h.set_lid(v).map(|_| "Pengaturan sistem sudah diubah.".into()));
                    }
                }
            });
            self.work_line(ui, p, "Menunggu persetujuan sistem...");
            if !busy && self.lid.is_none() && self.work.lock().unwrap().is_some() {
                self.lid = self.hub.lid_stays_on();
            }
            ui.label(RichText::new("Jangan masukkan laptop yang masih hidup ke dalam tas, karena bisa panas dan baterainya cepat habis.").color(p.warn).size(12.5));
        }
        ui.add_space(8.0);
        ui.label(dim(p, "Kalau laptop benar-benar mati atau tidur, tidak ada aplikasi yang bisa berjalan. Untuk 24 jam penuh, jalankan Synaptic Code di komputer yang selalu hidup dengan perintah synaptic-code --headless."));
    }

    pub(super) fn skills_tab(&mut self, ui: &mut Ui, p: Pal) {
        ui.label("Skill adalah petunjuk kerja yang bisa dipakai ulang. Panggil dengan /skill:nama, atau biarkan agent memakainya sendiri saat cocok.");
        let cwd = self.hub.agent(&self.sel).map(|a| a.st.lock().unwrap().cfg.cwd.clone()).unwrap_or_default();
        if self.skills_for != cwd {
            self.skills = self.hub.skills(&cwd);
            self.skills_for = cwd;
        }
        for s in &self.skills {
            ui.label(RichText::new(format!("/skill:{}", s.name)).strong());
            ui.label(dim(p, s.description.chars().take(200).collect::<String>()));
        }
        egui::CollapsingHeader::new("Buat skill baru").default_open(self.skills.is_empty()).show(ui, |ui| {
            let f = &mut self.form.skill;
            field(ui, p, "Nama", &mut f.0, "buat-laporan", false);
            field(ui, p, "Kapan dipakai", &mut f.1, "Saat diminta membuat laporan", false);
            ui.label(RichText::new("Langkah-langkah").size(13.0));
            input(ui, p, TextEdit::multiline(&mut f.2).hint_text("1. Baca data...").desired_rows(5));
            if primary(ui, p, true, "Simpan skill") {
                let r = self.hub.create_skill(&f.0, &f.1, &f.2).map(|_| "Skill tersimpan.".to_string());
                if r.is_ok() {
                    self.form.skill = Default::default();
                    self.skills_for = PathBuf::new();
                }
                *self.work.lock().unwrap() = Some(Some(r));
            }
            self.work_line(ui, p, "");
        });
    }
}
