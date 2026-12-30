//! Obrolan, dengan tampilan yang sama untuk agent di HP, di server, dan di komputer.
use super::*;
use egui_commonmark::CommonMarkViewer;
use synaptic_remote::Answer;

impl App {
    /// Perintah untuk agent di HP dijalankan di sini; yang lain dikirim ke komputer.
    fn tell(&mut self, here: bool, m: ToPc) {
        if here {
            self.note = panel::handle(&self.hub, m, &mut String::new());
        } else {
            self.remote.view.lock().unwrap().note = None;
            self.remote.send(m);
        }
    }

    pub(super) fn chat(&mut self, ui: &mut Ui, p: Pal, v: &View, here: bool, id: &str) -> Go {
        let mut go = Go::Stay;
        let local = here.then(|| panel::state(&self.hub, id));
        let state = local.as_ref().unwrap_or(&v.state);
        let online = here || v.link == Link::Online;
        let Some(a) = state.agents.iter().find(|a| a.id == id) else { return Go::Home };
        let own = self.hub.agent(id).filter(|_| here);
        let (model, cwd) = own
            .map(|a| {
                let s = a.st.lock().unwrap();
                (s.cfg.model.clone(), s.cfg.cwd.clone())
            })
            .unwrap_or_default();
        egui::Panel::top("kepala").frame(Frame::new().inner_margin(Margin { bottom: 8, ..Default::default() })).show_separator_line(false).show(ui, |ui| {
            ui.horizontal(|ui| {
                if round(ui, 44.0, Icon::Left, "Kembali", p.card, p.text) {
                    go = Go::Back;
                }
                face(ui, 42.0, a.face, a.color);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width() - 54.0, 44.0), Sense::hover());
                line(ui, r.min + vec2(0.0, 2.0), r.width(), &a.name, 17.5, p.text);
                let sub = if !here { "Di komputer".to_string() } else if a.place.is_empty() { cwd.display().to_string().replace("/storage/emulated/0/", "") } else { a.place.clone() };
                line(ui, r.min + vec2(0.0, 25.0), r.width(), &sub, 13.0, p.dim);
                if here {
                    if round(ui, 44.0, Icon::Dots, "Pilihan agent", p.card, p.text) {
                        go = Go::To(Screen::More(a.id.clone(), self.hub.chats(&a.id)));
                    }
                } else if ui.add_enabled_ui(online && !a.busy, |ui| round(ui, 44.0, Icon::Plus, "Obrolan baru", p.card, p.text)).inner {
                    self.tell(here, ToPc::NewChat { agent: a.id.clone() });
                }
            });
            if !online {
                link(ui, p, &v.link);
            }
        });
        egui::Panel::bottom("tulis").frame(Frame::new().inner_margin(Margin::symmetric(0, 10))).show_separator_line(false).show(ui, |ui| {
            if let Some(q) = &a.ask {
                let mut answer = None;
                Frame::new().fill(p.card).corner_radius(26).inner_margin(16).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(format!("Butuh izin: {}", q.title)).strong());
                    ScrollArea::vertical().id_salt("izin").max_height(140.0).show(ui, |ui| ui.monospace(&q.detail));
                    ui.add_enabled_ui(online, |ui| {
                        ui.horizontal(|ui| {
                            if ui.add(egui::Button::new(RichText::new("Izinkan").color(p.on_accent)).fill(p.accent)).clicked() {
                                answer = Some(Answer::Allow);
                            }
                            if ui.add(egui::Button::new("Tolak").fill(p.line)).clicked() {
                                answer = Some(Answer::Deny);
                            }
                        });
                        if ui.add(egui::Button::new(RichText::new("Izinkan semua untuk tugas ini").size(14.0).color(p.dim)).frame(false)).clicked() {
                            answer = Some(Answer::AllowAll);
                        }
                    });
                });
                if let Some(answer) = answer {
                    self.tell(here, ToPc::Decide { agent: a.id.clone(), id: q.id.clone(), answer });
                }
            }
            let note = if here { self.note.clone() } else { v.note.clone() };
            if let Some(n) = note {
                ui.label(RichText::new(n).color(p.warn).size(14.0));
            }
            if here && model.is_empty() {
                let (t, to) = if self.has_ai() { ("Pilih model dulu", Go::To(Screen::Models { id: a.id.clone(), find: String::new() })) } else { ("Sambungkan AI dulu", Go::To(Screen::Ai)) };
                if wide(ui, p, true, true, t) {
                    go = to;
                }
                return;
            }
            if a.busy && here {
                ui.label(RichText::new("Biarkan aplikasi tetap terbuka sampai selesai.").size(13.0).color(p.dim));
            }
            let mut out = None;
            let draft = self.drafts.entry((here, a.id.clone())).or_default();
            Frame::new().fill(p.field).corner_radius(28).inner_margin(Margin { left: 18, right: 6, top: 6, bottom: 6 }).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let blank = draft.trim().is_empty();
                    let w = ui.available_width() - 54.0 - if blank { 64.0 } else { 0.0 };
                    ui.allocate_ui(vec2(w, 44.0), |ui| {
                        ScrollArea::vertical().id_salt("draf").max_height(130.0).show(ui, |ui| ui.add(TextEdit::multiline(draft).desired_rows(1).desired_width(w).frame(Frame::NONE).margin(Margin::symmetric(0, 11)).hint_text("Tulis tugas")));
                    });
                    if blank && ui.add_sized([54.0, 44.0], egui::Button::new(RichText::new("Tempel").size(13.5).color(p.dim)).frame(false).wrap_mode(egui::TextWrapMode::Extend)).clicked() {
                        if let Some(t) = self.device.clipboard() {
                            *draft = t;
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if a.busy && blank {
                            if ui.add_enabled_ui(online, |ui| round(ui, 44.0, Icon::Stop, "Hentikan", p.line, p.bad)).inner {
                                out = Some(ToPc::Stop { agent: a.id.clone() });
                            }
                        } else if ui.add_enabled_ui(online && !blank, |ui| round(ui, 44.0, Icon::Up, "Kirim", p.accent, p.on_accent)).inner {
                            out = Some(ToPc::Send { agent: a.id.clone(), text: std::mem::take(draft).trim().into() });
                        }
                    });
                });
            });
            if let Some(m) = out {
                self.tell(here, m);
            }
        });
        egui::CentralPanel::default().frame(Frame::new()).show(ui, |ui| {
            ScrollArea::vertical().id_salt((here, id)).auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
                if here && a.place.is_empty() && !self.device.files_allowed() {
                    self.files_card(ui, p);
                }
                // Kabar lama dari agent lain tidak ditampilkan sambil menunggu.
                let Some(c) = state.chat.as_ref().filter(|c| c.agent == a.id) else {
                    ui.label(RichText::new("Memuat obrolan...").color(p.dim));
                    return;
                };
                if c.items.is_empty() && !a.busy {
                    ui.add_space((ui.available_height() * 0.28).max(12.0));
                    ui.vertical_centered(|ui| {
                        face(ui, 84.0, a.face, a.color);
                        ui.label(RichText::new(format!("Hai, aku {}", a.name)).size(24.0).strong());
                        ui.label(RichText::new(if a.place.is_empty() && here { "Minta aku merapikan catatan, membuat dokumen, atau mengubah berkas di HP." } else { "Tulis tugas pertamamu di bawah." }).color(p.dim));
                    });
                }
                for (i, m) in c.items.iter().enumerate() {
                    ui.push_id(i, |ui| {
                        if m.mine {
                            mine(ui, p, &m.text, None);
                        } else {
                            soft(p).show(ui, |ui| {
                                ui.set_max_width(ui.available_width());
                                ui.spacing_mut().interact_size.y = 20.0;
                                CommonMarkViewer::new().show(ui, &mut self.md, &m.text);
                            });
                        }
                    });
                }
                if a.ask.is_none() && (a.busy || a.error.is_some()) {
                    let (t, c) = status(a, p);
                    ui.label(RichText::new(t).color(c).size(14.5));
                }
            });
        });
        go
    }
}
