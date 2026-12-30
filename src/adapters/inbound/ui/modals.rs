//! Jendela kecil di atas layar utama.
use super::*;

impl App {
    pub(super) fn modals(&mut self, ctx: &egui::Context, p: Pal) {
        let Some(m) = self.modal.take() else { return };
        // Dikembalikan lebih dulu supaya isi modal bisa menutup atau menggantinya sendiri.
        let id = egui::Id::new("modal");
        let max = ctx.content_rect().height() - 120.0;
        let mut close = false;
        let r = match m {
            Modal::Models(q) => {
                self.modal = Some(Modal::Models(q));
                dialog(p, id).show(ctx, |ui| {
                    ui.set_width(480.0);
                    ui.heading("Pilih model");
                    self.model_list(ui, p, false);
                    ui.horizontal(|ui| {
                        if ui.button("Tambah penyedia AI").clicked() {
                            self.open_settings(Tab::Ai);
                        }
                        close = ui.button("Tutup").clicked();
                    });
                })
            }
            Modal::Settings(tab) => {
                self.modal = Some(Modal::Settings(tab));
                dialog(p, id).show(ctx, |ui| {
                    ui.set_width(700.0);
                    ui.horizontal(|ui| {
                        ui.heading("Pengaturan");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| close = ui.button("Tutup").clicked());
                    });
                    ui.add_space(6.0);
                    let tall = (max - 90.0).min(500.0);
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(150.0);
                            ui.set_height(tall);
                            for (t, n) in [(Tab::Ai, "Koneksi AI"), (Tab::Look, "Tampilan"), (Tab::Telegram, "Telegram"), (Tab::Phone, "Perangkat"), (Tab::Browser, "Browser"), (Tab::Awake, "Tetap hidup"), (Tab::Skills, "Skill")] {
                                if ui.add(egui::Button::selectable(tab == t, n).min_size(vec2(150.0, 36.0))).clicked() && tab != t {
                                    self.open_settings(t);
                                }
                            }
                        });
                        ui.add_space(14.0);
                        ScrollArea::vertical().id_salt(tab as u8).max_height(tall).min_scrolled_height(tall).auto_shrink([false, false]).show(ui, |ui| {
                            // Sisakan tempat untuk batang gulir.
                            ui.set_max_width(ui.available_width() - 10.0);
                            ui.vertical(|ui| match tab {
                                Tab::Ai => self.connect_form(ui, p),
                                Tab::Look => self.look_tab(ui),
                                Tab::Telegram => self.telegram_tab(ui, p),
                                Tab::Phone => self.phone_tab(ui, p),
                                Tab::Browser => self.browser_tab(ui, p),
                                Tab::Awake => self.awake_tab(ui, p),
                                Tab::Skills => self.skills_tab(ui, p),
                            });
                        });
                    });
                })
            }
            Modal::Agent(mut c, new) => {
                // Sambungan ke server selesai dicoba di latar: tutup bila berhasil.
                if c.place != Place::Local || new {
                    let mut w = self.work.lock().unwrap();
                    if let Some(Some(Ok(id))) = w.clone() {
                        *w = None;
                        drop(w);
                        self.show_agent(&id);
                        return;
                    }
                }
                let wait = self.working();
                let mut done = false;
                let mut remove = false;
                let r = dialog(p, id).show(ctx, |ui| {
                    ui.set_width(460.0);
                    ui.heading(if new { "Agent baru" } else { "Atur agent" });
                    if wait {
                        ui.disable();
                    }
                    ScrollArea::vertical().max_height(max - 110.0).show(ui, |ui| {
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            for f in 0..avatar::FACES {
                                let r = pic(ui, 46.0, f, c.color, Sense::click());
                                if c.face == f {
                                    ui.painter().rect_stroke(r.rect.expand(2.0), 15, Stroke::new(2.0, p.accent), egui::StrokeKind::Outside);
                                }
                                if r.clicked() {
                                    c.face = f;
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            for (i, col) in avatar::COLORS.iter().enumerate() {
                                let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                                ui.painter().circle_filled(r.center(), 10.0, *col);
                                if c.color == i {
                                    ui.painter().circle_stroke(r.center(), 12.5, Stroke::new(2.0, p.accent));
                                }
                                if resp.clicked() {
                                    c.color = i;
                                }
                            }
                        });
                        ui.label(RichText::new("Nama").size(13.0));
                        input(ui, p, TextEdit::singleline(&mut c.name).char_limit(30));
                        self.server_form(ui, p, new);
                        ui.label(RichText::new("Tugasnya").size(13.0));
                        input(ui, p, TextEdit::multiline(&mut c.role).desired_rows(2).hint_text("Misalnya: khusus desain web, jawab singkat"));
                        ui.label("Sebelum mengubah berkas atau menjalankan perintah");
                        ui.radio_value(&mut c.approval, Approval::Ask, "Tanya dulu (disarankan)");
                        ui.radio_value(&mut c.approval, Approval::Auto, "Langsung kerjakan");
                        if c.approval == Approval::Auto {
                            ui.label(RichText::new(format!("Agent bisa menjalankan perintah apa pun di {} tanpa bertanya, termasuk menghapus berkas.", if self.server.on { "server itu" } else { "komputer ini" })).color(p.warn).size(12.5));
                        }
                        ui.horizontal(|ui| {
                            ui.label("Lama berpikir");
                            const T: [(&str, &str); 4] = [("", "Bawaan model"), ("low", "Sebentar"), ("medium", "Sedang"), ("high", "Mendalam")];
                            egui::ComboBox::from_id_salt("pikir").selected_text(T.iter().find(|t| t.0 == c.thinking).map(|t| t.1).unwrap_or("Bawaan model")).show_ui(ui, |ui| {
                                for (v, n) in T {
                                    ui.selectable_value(&mut c.thinking, v.to_string(), n);
                                }
                            });
                        });
                    });
                    ui.add_space(6.0);
                    self.work_line(ui, p, "Menyambung ke server...");
                    let full = self.server.complete(new);
                    ui.horizontal(|ui| {
                        done = primary(ui, p, !c.name.trim().is_empty() && full, if new { "Buat" } else { "Simpan" });
                        close = ui.button("Batal").clicked();
                        remove = !new && self.hub.all().len() > 1 && ui.button(RichText::new("Hapus agent").color(p.bad)).clicked();
                    });
                });
                if done {
                    if !new {
                        self.hub.edit_agent(&c);
                    }
                    if self.server.on && (new || self.server.changed(&c.place)) {
                        self.connect_server(&c, new);
                        self.modal = Some(Modal::Agent(c, new));
                        return;
                    }
                    if new {
                        let c = AgentCfg { place: Place::Local, ..*c };
                        let id = self.hub.add_agent(c).id.clone();
                        self.show_agent(&id);
                    }
                } else if remove {
                    self.modal = Some(Modal::Remove(c.id.clone()));
                    return;
                } else {
                    self.modal = Some(Modal::Agent(c, new));
                }
                r
            }
            Modal::Folder(aid, mut t) => {
                if let Some(Some(Ok(_))) = *self.work.lock().unwrap() {
                    self.focus = true;
                    return;
                }
                let wait = self.working();
                let r = dialog(p, id).show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui.heading("Folder di server");
                    ui.add_enabled_ui(!wait, |ui| {
                        let enter = field(ui, p, "Alamat folder", &mut t, "/root/proyek", false);
                        self.work_line(ui, p, "Memeriksa folder...");
                        ui.horizontal(|ui| {
                            if primary(ui, p, !t.trim().is_empty(), "Pakai folder ini") || (enter && !t.trim().is_empty()) {
                                let (aid, t) = (aid.clone(), PathBuf::from(t.trim()));
                                self.background(move |h| {
                                    h.agent(&aid).ok_or("Agent itu sudah tidak ada.")?.set_cwd(t)?;
                                    Ok(String::new())
                                });
                            }
                            close = ui.button("Batal").clicked();
                        });
                    });
                });
                self.modal = Some(Modal::Folder(aid, t));
                r
            }
            Modal::Pair => {
                self.modal = Some(Modal::Pair);
                dialog(p, id).show(ctx, |ui| {
                    ui.set_width(420.0);
                    self.pair_form(ui, p);
                })
            }
            Modal::Spot(s, mut name) => {
                let r = dialog(p, id).show(ctx, |ui| {
                    ui.set_width(400.0);
                    close = self.spot_form(ui, p, &s, &mut name);
                });
                self.modal = Some(Modal::Spot(s, name));
                r
            }
            Modal::Remove(aid) => {
                let r = dialog(p, id).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.heading("Hapus agent ini?");
                    ui.label("Agent berhenti dan hilang dari daftar, beserta akses ke obrolannya. Berkas proyekmu tidak dihapus.");
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new("Hapus").color(p.bad)).clicked() {
                            self.hub.remove_agent(&aid);
                            self.settle();
                            close = true;
                        }
                        close |= ui.button("Batal").clicked();
                    });
                });
                self.modal = Some(Modal::Remove(aid));
                r
            }
            Modal::DeleteChat(e) => {
                let r = dialog(p, id).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.heading("Hapus obrolan ini?");
                    ui.label(format!("\"{}\" akan hilang permanen. Berkas proyek tidak ikut terhapus.", e.title));
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new("Hapus").color(p.bad)).clicked() {
                            let r = self.hub.delete_chat(&e);
                            self.act(r);
                            self.history_for.0.clear();
                            close = true;
                        }
                        close |= ui.button("Batal").clicked();
                    });
                });
                self.modal = Some(Modal::DeleteChat(e));
                r
            }
            Modal::Quit => {
                let r = dialog(p, id).show(ctx, |ui| {
                    ui.set_width(400.0);
                    ui.heading("Keluar dari Synaptic Code?");
                    ui.label("Kalau keluar, agent berhenti dan tidak bisa dikendalikan dari perangkat lain atau Telegram. Kecilkan jendela kalau mau tetap berjalan.");
                    ui.horizontal(|ui| {
                        if primary(ui, p, true, "Kecilkan saja") {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                            close = true;
                        }
                        if ui.button("Keluar").clicked() {
                            self.quitting = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        close |= ui.button("Batal").clicked();
                    });
                });
                self.modal = Some(Modal::Quit);
                r
            }
        };
        if close || r.should_close() {
            self.modal = None;
            self.focus = true;
        }
    }

    /// Tempat kerja dipilih saat membuat agent. Setelah itu hanya alamat dan kata sandinya yang bisa diganti.
    fn server_form(&mut self, ui: &mut Ui, p: Pal, new: bool) {
        let f = &mut self.server;
        if new {
            ui.add_space(4.0);
            ui.label(RichText::new("Bekerja di").size(13.0));
            ui.columns(2, |c| {
                for (i, (v, t, info)) in [(false, "Komputer ini", "Berkas ada di sini"), (true, "Server (SSH)", "Berkas dan build di VPS")].into_iter().enumerate() {
                    if choice(&mut c[i], p, f.on == v, true, t, info) {
                        f.on = v;
                    }
                }
            });
        }
        if !f.on {
            return;
        }
        ui.columns(2, |c| {
            field(&mut c[0], p, "IP atau alamat", &mut f.address, "203.0.113.10", false);
            field(&mut c[1], p, "Port", &mut f.port, "22", false);
        });
        ui.columns(2, |c| {
            field(&mut c[0], p, "Nama pengguna", &mut f.user, "root", false);
            field(&mut c[1], p, "Kata sandi server", &mut f.secret, if new && !f.known { "Isi kata sandi" } else { "Sudah tersimpan" }, true);
        });
        if ui.add(egui::Button::new(dim(p, "Pakai berkas kunci SSH")).frame(false)).clicked() {
            if let Some(k) = rfd::FileDialog::new().set_title("Pilih berkas kunci SSH").pick_file() {
                match std::fs::read_to_string(&k) {
                    Ok(t) if t.contains("PRIVATE KEY") => f.secret = t,
                    _ => *self.work.lock().unwrap() = Some(Some(Err("Itu bukan kunci SSH pribadi.".into()))),
                }
            }
        }
        let f = &mut self.server;
        if new {
            field(ui, p, "Folder kerja (boleh kosong)", &mut f.folder, "/root/proyek", false);
        } else {
            check(ui, &mut f.trust, "Server ini baru dipasang ulang, percayai identitas barunya");
        }
        ui.label(dim(p, "Kata sandi hanya disimpan di komputer ini."));
    }

    fn connect_server(&mut self, c: &AgentCfg, new: bool) {
        let (c, f) = (c.clone(), self.server.clone());
        self.background(move |h| h.connect_server(c, &f, new));
    }
}
