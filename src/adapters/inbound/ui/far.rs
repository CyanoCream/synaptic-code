//! Layar untuk komputer lain. Agent, berkas, dan obrolannya ada di sana; di sini hanya ditampilkan dan diberi perintah.
use super::*;
use crate::domain::place::Computer;
use synaptic_remote::client::{Link, Memory, Pc, Remote, View, Wifi};
use synaptic_remote::{AgentView, Answer, ToPc};

pub(super) struct Far {
    pub code: String,
    remote: Arc<Remote>,
    sel: String,
}

/// Daftar komputer sudah disimpan bersama akunnya.
struct Kept(Pc);

impl Memory for Kept {
    fn load(&self) -> Option<Pc> {
        Some(self.0.clone())
    }
    fn save(&self, _: Option<&Pc>) -> Result<(), String> {
        Ok(())
    }
}

/// Merapikan kode yang diketik.
pub(super) fn check(c: &mut Computer) -> Result<(), String> {
    let pc = Pc::new(&c.code, &c.address)?;
    (c.code, c.address, c.name) = (pc.code, pc.address, c.name.trim().into());
    Ok(())
}

impl Far {
    pub fn open(hub: &Arc<Hub>, c: &Computer) -> Self {
        let remote = Remote::start(Box::new(Wifi), Box::new(Kept(Pc { code: c.code.clone(), address: c.address.clone() })));
        let h = hub.clone();
        let _ = remote.repaint.set(Box::new(move || h.wake_ui()));
        Self { code: c.code.clone(), remote, sel: String::new() }
    }

    pub fn link(&self) -> Link {
        self.remote.view.lock().unwrap().link.clone()
    }
}

impl Drop for Far {
    fn drop(&mut self) {
        // Sambungannya berhenti sendiri setelah pasangannya dilepas.
        let _ = self.remote.forget();
    }
}

impl App {
    /// Panel samping dan obrolan komputer lain. Dipanggil hanya selama tempat itu yang dipilih.
    pub(super) fn far_body(&mut self, ui: &mut Ui, p: Pal) {
        let Some(far) = &mut self.far else { return };
        let v = far.remote.view.lock().unwrap().clone();
        if !v.state.agents.iter().any(|a| a.id == far.sel) {
            if let Some(a) = v.state.agents.first() {
                far.sel = a.id.clone();
                far.remote.open(&a.id);
            }
        }
        let (code, m) = (far.code.clone(), &v.state.machine);
        let known = self.hub.computers().into_iter().find(|c| c.code == code).unwrap_or_default();
        if !m.name.is_empty() && (known.name.is_empty() || known.os != m.os) {
            let r = self.hub.change_computer(&code, |c| {
                c.os = m.os.clone();
                if c.name.is_empty() {
                    c.name = m.name.clone();
                }
            });
            self.act(r);
        }
        egui::Panel::left("samping").exact_size(256.0).resizable(false).frame(Frame::new().fill(p.side).inner_margin(12)).show_separator_line(false).show(ui, |ui| self.far_side(ui, p, &v));
        // Tempatnya bisa baru saja diganti lewat pemilih.
        let Some(sel) = self.far.as_ref().map(|f| f.sel.clone()) else { return };
        let Some(a) = v.state.agents.iter().find(|a| a.id == sel) else {
            egui::CentralPanel::default().frame(Frame::new().fill(p.bg)).show(ui, |ui| self.far_wait(ui, p, &v.link));
            return;
        };
        egui::Panel::top("kepala").frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 18, right: self.bar.beside_head(), top: 10, bottom: 10 })).show_separator_line(false).show(ui, |ui| {
            ui.horizontal(|ui| {
                pic(ui, 38.0, a.face, a.color, Sense::hover());
                ui.label(RichText::new(&a.name).size(16.0).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (t, c) = match &v.link {
                        Link::Online => ("Terhubung".to_string(), p.good),
                        Link::Offline(e) => (e.clone(), p.bad),
                        _ => ("Menyambung...".into(), p.dim),
                    };
                    ui.add(egui::Label::new(RichText::new(&t).size(12.5).color(c)).truncate()).on_hover_text(t);
                });
            });
        });
        egui::Panel::bottom("tulis").frame(Frame::new().fill(p.bg).inner_margin(Margin { left: 16, right: 16, top: 6, bottom: 14 })).show_separator_line(false).show(ui, |ui| center(ui, 780.0, |ui| self.far_composer(ui, p, &v, a)));
        egui::CentralPanel::default().frame(Frame::new().fill(p.bg).inner_margin(Margin::symmetric(16, 0))).show(ui, |ui| self.far_messages(ui, p, &v, a));
    }

    fn far_wait(&mut self, ui: &mut Ui, p: Pal, l: &Link) {
        ui.add_space(ui.available_height() * 0.32);
        ui.vertical_centered(|ui| {
            match l {
                Link::Offline(e) => {
                    ui.heading("Belum terhubung");
                    ui.label(RichText::new(e).color(p.dim));
                    ui.label(dim(p, "Dicoba lagi sendiri. Pastikan izinnya menyala di Pengaturan, Perangkat, di komputer itu."));
                }
                Link::Online => {
                    ui.heading("Belum ada agent di komputer itu");
                    ui.label(dim(p, "Buat agentnya di sana dulu, nanti langsung muncul di sini."));
                }
                _ => {
                    ui.heading("Menyambung...");
                    ui.label(dim(p, "Mencari komputernya di WiFi yang sama."));
                }
            }
            ui.add_space(10.0);
            if ui.button("Kembali ke komputer ini").clicked() {
                self.go(Spot::Here);
            }
        });
    }

    fn far_side(&mut self, ui: &mut Ui, p: Pal, v: &View) {
        ui.add_space(self.bar.above_side(ui.ctx()));
        self.switcher(ui, p);
        let Some(sel) = self.far.as_ref().map(|f| f.sel.clone()) else { return };
        ui.add_space(2.0);
        let mut open = None;
        ScrollArea::vertical().id_salt("agent").max_height((ui.available_height() * 0.55).max(140.0)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            for a in &v.state.agents {
                let (t, c) = if a.ask.is_some() {
                    ("Butuh izinmu", p.warn)
                } else if a.busy {
                    (if a.line.is_empty() { "Bekerja" } else { a.line.as_str() }, p.good)
                } else if a.error.is_some() {
                    ("Ada masalah", p.bad)
                } else {
                    (if a.place.is_empty() { a.line.as_str() } else { a.place.as_str() }, p.dim)
                };
                if agent_line(ui, p, a.id == sel, (a.face, a.color), &a.name, t, c, false) {
                    open = Some(a.id.clone());
                }
            }
        });
        let Some(far) = &mut self.far else { return };
        if let Some(id) = open {
            far.remote.open(&id);
            far.sel = id;
            self.focus = true;
        }
        let online = v.link == Link::Online;
        ui.add_space(4.0);
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            if ui.add(egui::Button::new("Pengaturan").min_size(vec2(ui.available_width(), 32.0))).clicked() {
                self.open_settings(Tab::Ai);
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                let Some(chat) = v.state.chat.as_ref().filter(|c| c.agent == sel) else { return };
                let mut out = None;
                ui.horizontal(|ui| {
                    ui.label(dim(p, "Obrolan"));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add_enabled(online, egui::Button::new(RichText::new("Baru").size(12.5)).fill(p.field).min_size(vec2(0.0, 28.0))).clicked() {
                            out = Some(ToPc::NewChat { agent: sel.clone() });
                        }
                    });
                });
                ScrollArea::vertical().id_salt("riwayat").auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for e in &chat.past {
                        if ui.add_enabled(online, egui::Button::selectable(e.id == chat.id, RichText::new(&e.title).size(13.0)).truncate().corner_radius(14).min_size(vec2(ui.available_width(), 32.0))).clicked() && e.id != chat.id {
                            out = Some(ToPc::OpenChat { agent: sel.clone(), id: e.id.clone() });
                        }
                    }
                });
                if let Some(m) = out {
                    self.tell(m);
                    self.focus = true;
                }
            });
        });
    }

    fn tell(&self, m: ToPc) {
        if let Some(f) = &self.far {
            f.remote.view.lock().unwrap().note = None;
            f.remote.send(m);
        }
    }

    fn far_messages(&mut self, ui: &mut Ui, p: Pal, v: &View, a: &AgentView) {
        let Some(chat) = v.state.chat.as_ref().filter(|c| c.agent == a.id) else {
            ui.add_space(20.0);
            ui.label(dim(p, "Memuat obrolan..."));
            return;
        };
        if chat.items.is_empty() && !a.busy {
            ui.add_space((ui.available_height() * 0.22).max(10.0));
            ui.vertical_centered(|ui| {
                pic(ui, 96.0, a.face, a.color, Sense::hover());
                ui.add_space(6.0);
                ui.heading(format!("Hai, aku {}", a.name));
                ui.label(RichText::new("Tugasmu dikerjakan di komputer itu.").color(p.dim));
                if let Some(e) = &a.error {
                    ui.add_space(10.0);
                    ui.label(RichText::new(e).color(p.bad));
                }
            });
            return;
        }
        let mut answer = None;
        ScrollArea::vertical().id_salt(("jauh", &chat.id)).stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
            let w = ui.available_width().min(780.0);
            let side = ((ui.available_width() - w) / 2.0).max(0.0);
            Frame::new().inner_margin(Margin { left: side as i8, right: 0, top: 8, bottom: 8 }).show(ui, |ui| {
                ui.set_max_width(if side > 10.0 { w } else { w - 10.0 });
                ui.spacing_mut().interact_size.y = 20.0;
                ui.spacing_mut().item_spacing.y = 10.0;
                for (i, m) in chat.items.iter().enumerate() {
                    ui.push_id(i, |ui| {
                        if m.mine {
                            mine(ui, p, m.text.trim(), None);
                        } else {
                            soft(p).show(ui, |ui| CommonMarkViewer::new().show(ui, &mut self.md, &m.text));
                        }
                    });
                }
                if let Some(q) = &a.ask {
                    ui.add_enabled_ui(v.link == Link::Online, |ui| answer = ask_card(ui, p, &a.name, &q.title, &q.detail).map(|d| (q.id.clone(), d)));
                } else if a.busy {
                    ui.label(dim(p, format!("{}...", if a.line.is_empty() { "Bekerja" } else { &a.line })));
                }
                if let Some(e) = &a.error {
                    soft(p).show(ui, |ui| ui.label(RichText::new(e).color(p.bad)));
                }
            });
        });
        if let Some((id, d)) = answer {
            let answer = match d {
                Decision::Allow => Answer::Allow,
                Decision::AllowAll => Answer::AllowAll,
                Decision::Deny => Answer::Deny,
            };
            self.tell(ToPc::Decide { agent: a.id.clone(), id, answer });
        }
    }

    fn far_composer(&mut self, ui: &mut Ui, p: Pal, v: &View, a: &AgentView) {
        if let Some(n) = &v.note {
            ui.label(RichText::new(n).color(p.warn));
        }
        let online = v.link == Link::Online;
        let key = format!("{}/{}", self.far.as_ref().map(|f| f.code.as_str()).unwrap_or(""), a.id);
        let mut draft = self.drafts.remove(&key).unwrap_or_default();
        let ready = online && !draft.trim().is_empty();
        let two = a.busy && ready;
        let mut send = false;
        let f = Frame::new().fill(p.field).corner_radius(26).inner_margin(Margin { left: 20, right: if two { 92 } else { 54 }, top: 16, bottom: 16 }).show(ui, |ui| {
            let r = ScrollArea::vertical().id_salt("kotak").max_height(170.0).show(ui, |ui| {
                ui.add(TextEdit::multiline(&mut draft).id(egui::Id::new(("tulis", &key))).desired_rows(1).desired_width(f32::INFINITY).frame(Frame::NONE).hint_text("Tulis pesan untuk agent di komputer itu").return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter)))
            }).inner;
            if self.focus && self.modal.is_none() {
                r.request_focus();
                self.focus = false;
            }
            send = r.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) && i.modifiers.is_none());
        });
        let box_ = f.response.rect;
        let at = |x: f32| egui::Rect::from_center_size(egui::pos2(box_.right() - x, box_.bottom() - 26.0), vec2(36.0, 36.0));
        if a.busy {
            ui.add_enabled_ui(online, |ui| {
                if round_at(ui, at(27.0), Icon::Stop, "Hentikan", p.text, p.bg).clicked() {
                    self.tell(ToPc::Stop { agent: a.id.clone() });
                }
            });
        }
        if !a.busy || ready {
            ui.add_enabled_ui(ready, |ui| send |= round_at(ui, at(if two { 67.0 } else { 27.0 }), Icon::Up, if a.busy { "Antrekan" } else { "Kirim" }, p.accent, p.on_accent).clicked());
        }
        if send && ready {
            self.tell(ToPc::Send { agent: a.id.clone(), text: draft.trim().into() });
            draft.clear();
            self.focus = true;
        }
        self.drafts.insert(key, draft);
    }
}
