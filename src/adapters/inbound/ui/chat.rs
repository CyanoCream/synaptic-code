//! Isi obrolan dan kotak tulis.
use super::*;

impl App {
    pub(super) fn header(&mut self, ui: &mut Ui, p: Pal, a: &Arc<Agent>) {
        let (cfg, busy, tokens) = {
            let s = a.st.lock().unwrap();
            (s.cfg.clone(), s.busy, s.tokens)
        };
        ui.horizontal(|ui| {
            if pic(ui, 38.0, cfg.face, cfg.color, Sense::click()).on_hover_text("Ubah agent").clicked() {
                self.open_agent(cfg.clone(), false);
            }
            ui.label(RichText::new(&cfg.name).size(16.0).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().button_padding.x = 10.0;
                ui.spacing_mut().item_spacing.x = 2.0;
                if round(ui, 34.0, Icon::Dots, "Atur agent", Color32::TRANSPARENT, p.dim) {
                    self.open_agent(cfg.clone(), false);
                }
                // Tulisan polos yang baru berlatar saat ditunjuk.
                let plain = |t: &str, c: Color32| egui::Button::new(RichText::new(t).size(13.0).color(c)).fill(Color32::TRANSPARENT).truncate();
                let auto = cfg.approval == Approval::Auto;
                if ui.add(plain(if auto { "Otomatis" } else { "Tanya dulu" }, if auto { p.warn } else { p.dim })).on_hover_text(if auto { "Agent bertindak tanpa minta izin. Klik untuk kembali bertanya dulu." } else { "Agent minta izin sebelum mengubah berkas atau menjalankan perintah. Klik untuk mode otomatis." }).clicked() {
                    a.st.lock().unwrap().cfg.approval = if auto { Approval::Ask } else { Approval::Auto };
                    self.hub.save_agents();
                }
                let at = cfg.place.server().map(|s| format!("{}, di {}", cfg.cwd.display(), s.label())).unwrap_or_else(|| cfg.cwd.display().to_string());
                if ui.add_enabled(!busy, plain(&format!("Folder: {}", short(&cfg.cwd)), p.dim)).on_hover_text(at).clicked() {
                    self.pick_folder(a);
                }
                let m = if cfg.model.is_empty() { "Pilih model" } else { &cfg.model };
                let mut r = ui.add(plain(m, p.text));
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
                ui.label(dim(p, match v.cfg.place.server() {
                    Some(s) => format!("Bekerja di server {}, folder {}", s.label(), v.cfg.cwd.display()),
                    None => format!("Bekerja di {}", v.cfg.cwd.display()),
                }));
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
                // Di jendela sempit, sisakan tempat untuk batang gulir.
                ui.set_max_width(if side > 10.0 { w } else { w - 10.0 });
                ui.spacing_mut().interact_size.y = 20.0;
                ui.spacing_mut().item_spacing.y = 10.0;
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
                                        soft(p).show(ui, |ui| CommonMarkViewer::new().show(ui, &mut self.md, text));
                                    }
                                    Part::Reasoning { text, .. } if !text.trim().is_empty() => {
                                        fold(ui, p, "Pemikiran", false, |ui| {
                                            ui.label(dim(p, text));
                                        });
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
                    ui.push_id("mengalir", |ui| soft(p).show(ui, |ui| CommonMarkViewer::new().show(ui, &mut self.md, &v.text)));
                }
                if let Some(q) = &v.pending {
                    if let Some(d) = ask_card(ui, p, &v.cfg.name, &q.title, &q.detail) {
                        a.decide(&q.id, d);
                    }
                } else if v.busy {
                    ui.label(dim(p, format!("{}...", if v.step.is_empty() { "Bekerja" } else { &v.step })));
                }
                if v.queued > 0 {
                    ui.label(dim(p, format!("{} pesan menunggu giliran", v.queued)));
                }
                if let Some(e) = &v.error {
                    soft(p).show(ui, |ui| ui.label(RichText::new(e).color(p.bad)));
                }
                if let Some(n) = &v.notice {
                    soft(p).show(ui, |ui| ui.label(n));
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
        let ready = !draft.trim().is_empty() || self.images.get(&id).is_some_and(|l| !l.is_empty());
        let two = busy && ready;
        let f = Frame::new().fill(p.field).corner_radius(26).inner_margin(Margin { left: 52, right: if two { 92 } else { 54 }, top: 16, bottom: 16 }).show(ui, |ui| {
            let r = ScrollArea::vertical().id_salt("kotak").max_height(170.0).show(ui, |ui| {
                ui.add(TextEdit::multiline(&mut draft).id(edit_id).desired_rows(1).desired_width(f32::INFINITY).frame(Frame::NONE).hint_text("Tulis pesan, atau ketik / untuk perintah dan skill").return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter)))
            }).inner;
            if self.focus && self.modal.is_none() {
                r.request_focus();
                self.focus = false;
            }
            if r.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) && i.modifiers.is_none()) {
                send = true;
            }
        });
        // Tombol bulat menempel di bawah, juga saat tulisannya beberapa baris.
        let box_ = f.response.rect;
        let at = |x: f32| egui::Rect::from_center_size(egui::pos2(x, box_.bottom() - 26.0), vec2(36.0, 36.0));
        if round_at(ui, at(box_.left() + 27.0), Icon::Plus, "Gambar", Color32::TRANSPARENT, p.dim).clicked() {
            for f in rfd::FileDialog::new().add_filter("Gambar", &["png", "jpg", "jpeg", "webp", "gif"]).pick_files().unwrap_or_default() {
                self.attach(&id, &f);
            }
        }
        if busy && round_at(ui, at(box_.right() - 27.0), Icon::Stop, "Hentikan", p.text, p.bg).clicked() {
            a.stop();
        }
        if !busy || ready {
            let r = at(box_.right() - if two { 67.0 } else { 27.0 });
            ui.add_enabled_ui(ready, |ui| send |= round_at(ui, r, Icon::Up, if busy { "Antrekan" } else { "Kirim" }, p.accent, p.on_accent).clicked());
        }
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

/// Permintaan izin, sama untuk agent di sini dan di komputer lain.
pub(super) fn ask_card(ui: &mut Ui, p: Pal, name: &str, title: &str, detail: &str) -> Option<Decision> {
    let mut d = None;
    soft(p).inner_margin(18).show(ui, |ui| {
        ui.spacing_mut().interact_size.y = 36.0;
        ui.set_width(ui.available_width());
        ui.label(RichText::new(format!("{name} minta izin")).size(12.5).color(p.warn));
        ui.label(RichText::new(title).strong());
        ScrollArea::vertical().id_salt("rincian").max_height(220.0).show(ui, |ui| {
            ui.label(RichText::new(detail).monospace().size(12.5));
        });
        ui.horizontal_wrapped(|ui| {
            if primary(ui, p, true, "Izinkan") {
                d = Some(Decision::Allow);
            }
            if ui.add(egui::Button::new("Izinkan semua untuk tugas ini").fill(p.line)).clicked() {
                d = Some(Decision::AllowAll);
            }
            if ui.add(egui::Button::new("Tolak").fill(p.line)).clicked() {
                d = Some(Decision::Deny);
            }
        });
    });
    d
}

fn user_bubble(ui: &mut Ui, p: Pal, m: &Msg) {
    let t = m.text();
    if t.starts_with("<summary>") {
        fold(ui, p, "Obrolan sebelumnya sudah diringkas", false, |ui| {
            ui.label(dim(p, &t));
        });
        return;
    }
    // Isi skill panjang; cukup tampilkan namanya dan pesan pengguna.
    let t = match t.strip_prefix("<skill name=\"").and_then(|r| Some((r.split_once('"')?.0, t.rsplit_once("</skill>")?.1))) {
        Some((n, rest)) => format!("/skill:{n} {}", rest.trim()),
        None => t,
    };
    let n = m.parts.iter().filter(|x| matches!(x, Part::Image(_))).count();
    mine(ui, p, t.trim(), (n > 0).then(|| format!("{n} gambar")));
}

fn tool_row(ui: &mut Ui, p: Pal, name: &str, args: &serde_json::Value, res: Option<(&str, bool)>) {
    let bad = res.is_some_and(|r| r.1);
    let t = format!("{}{}", describe(name, args), if bad { " (gagal)" } else { "" });
    fold(ui, p, &t, bad, |ui| {
        soft(p).show(ui, |ui| {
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
