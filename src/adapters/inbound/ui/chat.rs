//! Isi obrolan dan kotak tulis.
use super::*;

impl App {
    pub(super) fn header(&mut self, ui: &mut Ui, p: Pal, a: &Arc<Agent>) {
        let (cfg, busy, tokens) = {
            let s = a.st.lock().unwrap();
            (s.cfg.clone(), s.busy, s.tokens)
        };
        ui.horizontal(|ui| {
            if pic(ui, 34.0, cfg.face, cfg.color, Sense::click()).on_hover_text("Ubah agent").clicked() {
                self.modal = Some(Modal::Agent(Box::new(cfg.clone()), false));
            }
            ui.label(RichText::new(&cfg.name).size(16.0).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Atur").clicked() {
                    self.modal = Some(Modal::Agent(Box::new(cfg.clone()), false));
                }
                let auto = cfg.approval == Approval::Auto;
                if ui.button(RichText::new(if auto { "Otomatis" } else { "Tanya dulu" }).color(if auto { p.warn } else { p.text })).on_hover_text(if auto { "Agent bertindak tanpa minta izin. Klik untuk kembali bertanya dulu." } else { "Agent minta izin sebelum mengubah berkas atau menjalankan perintah. Klik untuk mode otomatis." }).clicked() {
                    a.st.lock().unwrap().cfg.approval = if auto { Approval::Ask } else { Approval::Auto };
                    self.hub.save_agents();
                }
                if ui.add_enabled(!busy, egui::Button::new(format!("Folder: {}", short(&cfg.cwd))).truncate()).on_hover_text(cfg.cwd.display().to_string()).clicked() {
                    self.pick_folder(a);
                }
                let m = if cfg.model.is_empty() { "Pilih model".to_string() } else { cfg.model.clone() };
                let mut r = ui.add(egui::Button::new(m).truncate());
                if cfg.context > 0 && tokens > 0 {
                    r = r.on_hover_text(format!("Memori obrolan terpakai {}%", tokens * 100 / cfg.context));
                }
                if r.clicked() {
                    self.modal = Some(Modal::Models(String::new()));
                }
            });
        });
    }

    pub(super) fn messages(&mut self, ui: &mut Ui, p: Pal, a: &Arc<Agent>) {
        struct View {
            cfg: AgentCfg,
            sid: String,
            msgs: Vec<Arc<Msg>>,
            total: usize,
            text: String,
            think: String,
            busy: bool,
            step: String,
            pending: Option<Pending>,
            error: Option<String>,
            notice: Option<String>,
            queued: usize,
        }
        let v = {
            let mut s = a.st.lock().unwrap();
            s.unread = false;
            let total = s.session.messages.len();
            let n = *self.shown.entry(s.session.id.clone()).or_insert(60);
            let mut from = total.saturating_sub(n);
            // Jangan mulai dari hasil alat yang pemanggilnya terpotong.
            while from > 0 && s.session.messages[from].role == Role::Tool {
                from -= 1;
            }
            View { cfg: s.cfg.clone(), sid: s.session.id.clone(), msgs: s.session.messages[from..].to_vec(), total, text: s.live_text.clone(), think: s.live_think.clone(), busy: s.busy, step: s.step.clone(), pending: s.pending.clone(), error: s.error.clone(), notice: s.notice.clone(), queued: s.queued() }
        };
        if v.total == 0 && !v.busy {
            ui.add_space((ui.available_height() * 0.22).max(10.0));
            ui.vertical_centered(|ui| {
                pic(ui, 96.0, v.cfg.face, v.cfg.color, Sense::hover());
                ui.add_space(6.0);
                ui.heading(format!("Hai, aku {}", v.cfg.name));
                ui.label(RichText::new("Tulis yang ingin kamu buat atau perbaiki.").color(p.dim));
                ui.label(dim(p, format!("Bekerja di {}", v.cfg.cwd.display())));
                if v.cfg.model.is_empty() {
                    ui.add_space(8.0);
                    if primary(ui, p, true, "Pilih model AI") {
                        self.modal = Some(Modal::Models(String::new()));
                    }
                }
                for (t, c) in [(&v.error, p.bad), (&v.notice, p.dim)] {
                    if let Some(t) = t {
                        ui.add_space(10.0);
                        ui.label(RichText::new(t).color(c));
                    }
                }
            });
            return;
        }
        let results: HashMap<&str, (&str, bool)> = v.msgs.iter().flat_map(|m| &m.parts).filter_map(|x| if let Part::ToolResult { id, text, is_error, .. } = x { Some((id.as_str(), (text.as_str(), *is_error))) } else { None }).collect();
        let first = v.total - v.msgs.len();
        ScrollArea::vertical().id_salt(("chat", &v.sid)).stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
            let w = ui.available_width().min(780.0);
            let side = ((ui.available_width() - w) / 2.0).max(0.0);
            Frame::new().inner_margin(Margin { left: side as i8, right: 0, top: 8, bottom: 8 }).show(ui, |ui| {
                ui.set_max_width(w - 10.0);
                ui.spacing_mut().interact_size.y = 20.0;
                if first > 0 && ui.button(format!("Tampilkan {first} pesan sebelumnya")).clicked() {
                    *self.shown.get_mut(&v.sid).unwrap() += 60;
                }
                for (i, m) in v.msgs.iter().enumerate() {
                    if m.role == Role::Tool {
                        continue;
                    }
                    ui.push_id((&v.sid, first + i), |ui| match m.role {
                        Role::User => user_bubble(ui, p, m),
                        Role::Assistant => {
                            let seen = |x: &&Part| match x {
                                Part::Text { text } | Part::Reasoning { text, .. } => !text.trim().is_empty(),
                                Part::ToolCall { .. } => true,
                                _ => false,
                            };
                            for (k, part) in m.parts.iter().filter(seen).enumerate() {
                                ui.push_id(k, |ui| match part {
                                    Part::Text { text } if !text.trim().is_empty() => {
                                        CommonMarkViewer::new().show(ui, &mut self.md, text);
                                    }
                                    Part::Reasoning { text, .. } if !text.trim().is_empty() => {
                                        egui::CollapsingHeader::new(dim(p, "Pemikiran")).show(ui, |ui| ui.label(dim(p, text)));
                                    }
                                    Part::ToolCall { id, name, args, .. } => tool_row(ui, p, name, args, results.get(id.as_str()).copied()),
                                    _ => {}
                                });
                            }
                        }
                        Role::Tool => {}
                    });
                }
                if !v.think.trim().is_empty() && v.text.is_empty() {
                    let n = v.think.chars().count();
                    ui.label(dim(p, v.think.chars().skip(n.saturating_sub(400)).collect::<String>()));
                }
                if !v.text.is_empty() {
                    ui.push_id("mengalir", |ui| CommonMarkViewer::new().show(ui, &mut self.md, &v.text));
                }
                if let Some(q) = &v.pending {
                    card(p).stroke(Stroke::new(1.5, p.warn)).show(ui, |ui| {
                        ui.spacing_mut().interact_size.y = 34.0;
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(format!("{} minta izin: {}", v.cfg.name, q.title)).strong());
                        ScrollArea::vertical().id_salt("rincian").max_height(220.0).show(ui, |ui| {
                            ui.label(RichText::new(&q.detail).monospace().size(12.5));
                        });
                        ui.horizontal_wrapped(|ui| {
                            if primary(ui, p, true, "Izinkan") {
                                a.decide(&q.id, Decision::Allow);
                            }
                            if ui.button("Izinkan semua untuk tugas ini").clicked() {
                                a.decide(&q.id, Decision::AllowAll);
                            }
                            if ui.button("Tolak").clicked() {
                                a.decide(&q.id, Decision::Deny);
                            }
                        });
                    });
                } else if v.busy {
                    ui.label(dim(p, format!("{}...", if v.step.is_empty() { "Bekerja" } else { &v.step })));
                }
                if v.queued > 0 {
                    ui.label(dim(p, format!("{} pesan menunggu giliran", v.queued)));
                }
                if let Some(e) = &v.error {
                    card(p).stroke(Stroke::new(1.0, p.bad)).show(ui, |ui| ui.label(RichText::new(e).color(p.bad)));
                }
                if let Some(n) = &v.notice {
                    card(p).show(ui, |ui| ui.label(n));
                }
            });
        });
    }

    pub(super) fn composer(&mut self, ui: &mut Ui, p: Pal, a: &Arc<Agent>) {
        let id = a.id.clone();
        let (busy, cwd) = {
            let s = a.st.lock().unwrap();
            (s.busy, s.cfg.cwd.clone())
        };
        if let Some(t) = self.toast.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(t).color(p.warn));
                if ui.small_button("Tutup").clicked() {
                    self.toast = None;
                }
            });
        }
        for f in ui.input(|i| i.raw.dropped_files.clone()) {
            if let Some(f) = f.path {
                self.attach(&id, &f);
            }
        }
        let mut draft = self.drafts.remove(&id).unwrap_or_default();
        let mut send = false;
        let edit_id = egui::Id::new(("tulis", &id));
        if draft.starts_with('/') && !draft.contains(char::is_whitespace) {
            if self.skills_for != cwd {
                self.skills = self.hub.skills(&cwd);
                self.skills_for = cwd.clone();
            }
            const CMD: [(&str, &str); 7] = [("/model", "ganti model"), ("/new", "obrolan baru"), ("/project", "ganti folder"), ("/compact", "ringkas obrolan"), ("/status", "keadaan agent"), ("/stop", "hentikan"), ("/help", "bantuan")];
            let all: Vec<(String, String)> = CMD.iter().map(|(a, b)| (a.to_string(), b.to_string())).chain(self.skills.iter().map(|s| (format!("/skill:{}", s.name), s.description.clone()))).filter(|(c, _)| c.starts_with(&draft) && *c != draft).collect();
            if !all.is_empty() {
                let tab = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab));
                ScrollArea::vertical().id_salt("saran").max_height(170.0).show(ui, |ui| {
                    for (k, (c, d)) in all.iter().enumerate() {
                        let d: String = d.chars().take(90).collect();
                        if ui.add(egui::Button::new((RichText::new(c).strong(), dim(p, d))).frame(false).truncate()).clicked() || (tab && k == 0) {
                            draft = format!("{c} ");
                            self.focus = true;
                            let mut st = egui::text_edit::TextEditState::load(ui.ctx(), edit_id).unwrap_or_default();
                            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(draft.chars().count()))));
                            st.store(ui.ctx(), edit_id);
                        }
                    }
                });
            }
        } else {
            self.skills_for = PathBuf::new();
        }
        if let Some(l) = self.images.get_mut(&id).filter(|l| !l.is_empty()) {
            ui.horizontal(|ui| {
                ui.label(dim(p, format!("{} gambar dilampirkan", l.len())));
                if ui.small_button("Hapus").clicked() {
                    l.clear();
                }
            });
        }
        card(p).fill(p.field).stroke(Stroke::NONE).corner_radius(18).show(ui, |ui| {
            let r = ScrollArea::vertical().id_salt("kotak").max_height(170.0).show(ui, |ui| {
                ui.add(TextEdit::multiline(&mut draft).id(edit_id).desired_rows(2).desired_width(f32::INFINITY).frame(Frame::NONE).hint_text("Tulis pesan, atau ketik / untuk perintah dan skill").return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter)))
            }).inner;
            if self.focus && self.modal.is_none() {
                r.request_focus();
                self.focus = false;
            }
            if r.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) && i.modifiers.is_none()) {
                send = true;
            }
            ui.horizontal(|ui| {
                if ui.button("Gambar").on_hover_text("Lampirkan gambar, atau seret ke jendela ini").clicked() {
                    for f in rfd::FileDialog::new().add_filter("Gambar", &["png", "jpg", "jpeg", "webp", "gif"]).pick_files().unwrap_or_default() {
                        self.attach(&id, &f);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let ready = !draft.trim().is_empty() || self.images.get(&id).is_some_and(|l| !l.is_empty());
                    if primary(ui, p, ready, if busy { "Antrekan" } else { "Kirim" }) {
                        send = true;
                    }
                    if busy && ui.button("Hentikan").clicked() {
                        a.stop();
                    }
                });
            });
        });
        if send && !(draft.trim().is_empty() && self.images.get(&id).is_none_or(|l| l.is_empty())) {
            self.focus = true;
            let t = draft.trim().to_string();
            // Di layar, dua perintah ini lebih enak lewat pemilih.
            if t == "/model" || t.starts_with("/model ") {
                self.modal = Some(Modal::Models(t[6..].trim().into()));
                draft.clear();
            } else if t == "/project" || t == "/folder" {
                draft.clear();
                self.pick_folder(a);
            } else {
                let img = self.images.remove(&id).unwrap_or_default();
                match a.submit(&t, img.clone(), Origin::Desktop) {
                    Ok(h) => {
                        draft.clear();
                        self.toast = None;
                        if let Handled::Reply(r) = h {
                            a.st.lock().unwrap().notice = Some(r);
                        }
                    }
                    Err(e) => {
                        self.images.insert(id.clone(), img);
                        self.toast = Some(e);
                    }
                }
            }
        }
        self.drafts.insert(id, draft);
    }

    pub(super) fn attach(&mut self, id: &str, f: &Path) {
        match self.hub.image(f) {
            Ok(i) => self.images.entry(id.into()).or_default().push(i),
            Err(e) => self.toast = Some(e),
        }
    }
}

fn user_bubble(ui: &mut Ui, p: Pal, m: &Msg) {
    let t = m.text();
    if t.starts_with("<summary>") {
        egui::CollapsingHeader::new(dim(p, "Obrolan sebelumnya sudah diringkas")).show(ui, |ui| ui.label(dim(p, t)));
        return;
    }
    // Isi skill panjang; cukup tampilkan namanya dan pesan pengguna.
    let t = match t.strip_prefix("<skill name=\"").and_then(|r| Some((r.split_once('"')?.0, t.rsplit_once("</skill>")?.1))) {
        Some((n, rest)) => format!("/skill:{n} {}", rest.trim()),
        None => t,
    };
    let n = m.parts.iter().filter(|x| matches!(x, Part::Image(_))).count();
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        Frame::new().fill(p.accent.gamma_multiply(0.16)).corner_radius(14).inner_margin(Margin::symmetric(13, 9)).show(ui, |ui| {
            // Lebar gelembung mengikuti isi, paling lebar 80%.
            let f = egui::TextStyle::Body.resolve(ui.style());
            let g = ui.painter().layout(t.trim().to_string(), f, p.text, ui.available_width() * 0.8);
            ui.set_max_width(g.size().x.ceil().max(70.0) + 1.0);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                if !t.trim().is_empty() {
                    ui.label(t.trim());
                }
                if n > 0 {
                    ui.label(dim(p, format!("{n} gambar")));
                }
            });
        });
    });
}

fn tool_row(ui: &mut Ui, p: Pal, name: &str, args: &serde_json::Value, res: Option<(&str, bool)>) {
    let bad = res.is_some_and(|r| r.1);
    let t = format!("{}{}", describe(name, args), if bad { " (gagal)" } else { "" });
    egui::CollapsingHeader::new(RichText::new(t).size(13.0).color(if bad { p.bad } else { p.dim })).show(ui, |ui| {
        card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                let mono = |ui: &mut Ui, t: &str| {
                    let s: String = t.chars().take(12_000).collect();
                    ui.label(RichText::new(s).monospace().size(12.0));
                };
                match name {
                    "bash" | "powershell" => mono(ui, &format!("$ {}", args["command"].as_str().unwrap_or(""))),
                    "write" => mono(ui, args["content"].as_str().unwrap_or("")),
                    "edit" => {
                        for e in args["edits"].as_array().into_iter().flatten() {
                            for (k, sign, c) in [("oldText", "-", p.bad), ("newText", "+", p.good)] {
                                let s: String = e[k].as_str().unwrap_or("").lines().take(200).map(|l| format!("{sign} {l}\n")).collect();
                                ui.label(RichText::new(s.trim_end()).monospace().size(12.0).color(c));
                            }
                        }
                    }
                    _ => {}
                }
                if let Some((t, _)) = res {
                    mono(ui, t);
                }
            });
        });
    });
}
