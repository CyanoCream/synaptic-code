//! Satu agent yang bekerja: antrean tugas, putaran tanya AI lalu jalankan alat, dan izin pengguna.
use super::hub::Hub;
use super::ports::{BROWSER_GONE, BrowserTab};
use crate::domain::agent::{AgentCfg, Approval, Decision, Event, Origin, Pending};
use crate::domain::chat::{Image, Msg, Part, Role, Session, strip_images};
use crate::domain::model::{Conn, Delta, Failure, Reply};
use crate::domain::{skill, tool};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::Duration;

struct Job {
    text: String,
    images: Vec<Image>,
    origin: Origin,
}

#[derive(Default)]
pub struct State {
    pub cfg: AgentCfg,
    pub session: Session,
    pub live_text: String,
    pub live_think: String,
    pub busy: bool,
    pub step: String,
    pub pending: Option<Pending>,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub tokens: u64,
    pub unread: bool,
    decision: Option<Decision>,
    allow_all: bool,
    origin: Option<Origin>,
    queue: Vec<Job>,
}

impl State {
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    fn show(&mut self, n: Session) {
        self.cfg.session = n.id.clone();
        self.session = n;
        self.error = None;
        self.notice = None;
        self.tokens = 0;
    }
}

pub struct Agent {
    pub id: String,
    pub st: Mutex<State>,
    cv: Condvar,
    cancel: AtomicBool,
    browser: Mutex<Option<Box<dyn BrowserTab>>>,
    hub: Weak<Hub>,
}

pub enum Handled {
    /// Perintah aplikasi; teks balasannya untuk pengguna.
    Reply(String),
    Started,
    Queued,
}

impl Agent {
    pub(super) fn new(cfg: AgentCfg, session: Session, hub: Weak<Hub>) -> Arc<Self> {
        Arc::new(Self { id: cfg.id.clone(), st: Mutex::new(State { cfg, session, ..Default::default() }), cv: Condvar::new(), cancel: AtomicBool::new(false), browser: Mutex::new(None), hub })
    }

    fn hub(&self) -> Option<Arc<Hub>> {
        self.hub.upgrade()
    }

    fn open_hub(&self) -> Result<Arc<Hub>, String> {
        self.hub().ok_or("Aplikasi sedang ditutup.".into())
    }

    fn save(&self, s: &Session) -> Result<(), String> {
        match self.hub() {
            Some(h) if !s.messages.is_empty() => h.ports.store.save_session(s),
            _ => Ok(()),
        }
    }

    fn emit(&self, origin: Origin, e: Event) {
        if let Some(h) = self.hub() {
            if origin == Origin::Telegram {
                if let Some(s) = h.sink.lock().unwrap().as_ref() {
                    let _ = s.send(e);
                }
            }
            h.wake_ui();
        }
    }

    pub(super) fn close_browser(&self) {
        // Pekerjaan yang dibatalkan bisa masih memegang browser sesaat.
        for _ in 0..50 {
            if let Ok(mut b) = self.browser.try_lock() {
                if let Some(mut b) = b.take() {
                    b.close();
                }
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    pub fn stop(&self) {
        let mut s = self.st.lock().unwrap();
        s.queue.clear();
        if s.busy {
            self.cancel.store(true, SeqCst);
        }
        self.cv.notify_all();
    }

    /// Mengembalikan false bila permintaan izin itu sudah tidak berlaku.
    pub fn decide(&self, id: &str, d: Decision) -> bool {
        let mut s = self.st.lock().unwrap();
        if s.pending.as_ref().is_none_or(|p| p.id != id) || s.decision.is_some() {
            return false;
        }
        s.decision = Some(d);
        self.cv.notify_all();
        true
    }

    pub fn new_session(&self) -> Result<(), String> {
        let hub = self.open_hub()?;
        {
            let mut s = self.st.lock().unwrap();
            if s.busy {
                return Err("Agent masih bekerja. Hentikan dulu dengan /stop.".into());
            }
            let n = hub.blank_session(&s.cfg);
            s.show(n);
        }
        hub.save_agents();
        Ok(())
    }

    pub fn open_session(&self, id: &str) -> Result<(), String> {
        let hub = self.open_hub()?;
        let n = hub.session(id, &self.id).ok_or("Obrolan itu tidak bisa dibuka.")?;
        {
            let mut s = self.st.lock().unwrap();
            if s.busy {
                return Err("Agent masih bekerja.".into());
            }
            // Folder di server diperiksa saat agent mulai bekerja, supaya layar tidak menunggu jaringan.
            if s.cfg.place.server().is_some() || hub.ports.workspace.is_dir(&n.cwd) {
                s.cfg.cwd = n.cwd.clone();
            }
            s.show(n);
        }
        hub.save_agents();
        Ok(())
    }

    pub fn set_cwd(&self, p: PathBuf) -> Result<(), String> {
        let hub = self.open_hub()?;
        let cfg = self.st.lock().unwrap().cfg.clone();
        let ws = hub.workspace(&cfg);
        ws.ready()?;
        let p = ws.folder(&p)?;
        {
            let mut s = self.st.lock().unwrap();
            if s.busy {
                return Err("Agent masih bekerja. Tunggu selesai atau hentikan dulu.".into());
            }
            s.cfg.cwd = p.clone();
            s.session.cwd = p.clone();
        }
        if cfg.place.server().is_none() {
            hub.change(|s| {
                s.recent.retain(|x| *x != p && ws.is_dir(x));
                s.recent.insert(0, p);
                s.recent.truncate(8);
            });
        }
        hub.save_agents();
        Ok(())
    }

    /// Perintah garis miring yang sama untuk aplikasi dan Telegram; selain itu dikirim ke AI.
    pub fn submit(self: &Arc<Self>, text: &str, images: Vec<Image>, origin: Origin) -> Result<Handled, String> {
        let text = text.trim();
        let hub = self.open_hub()?;
        let (word, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
        let rest = rest.trim();
        let mut send = text.to_string();
        match word {
            "/new" | "/baru" => {
                self.new_session()?;
                return Ok(Handled::Reply("Obrolan baru dimulai.".into()));
            }
            "/stop" => {
                self.stop();
                return Ok(Handled::Reply("Dihentikan.".into()));
            }
            "/help" | "/bantuan" => {
                return Ok(Handled::Reply(
                    "/model: lihat atau ganti model\n/skill: lihat skill, /skill:nama untuk memakainya\n/project: lihat atau ganti folder kerja\n/new: obrolan baru\n/compact: ringkas obrolan panjang\n/status: keadaan agent\n/stop: hentikan pekerjaan".into(),
                ));
            }
            "/status" => {
                let s = self.st.lock().unwrap();
                let st = if s.pending.is_some() { "menunggu izinmu" } else if s.busy { "sedang bekerja" } else { "siap" };
                return Ok(Handled::Reply(format!("{}: {st}\nModel: {}\nFolder: {}\nAntrean: {}", s.cfg.name, if s.cfg.model.is_empty() { "belum dipilih" } else { &s.cfg.model }, s.cfg.cwd.display(), s.queue.len())));
            }
            "/model" => return self.model_command(&hub, rest).map(Handled::Reply),
            "/project" | "/folder" => {
                let cfg = self.st.lock().unwrap().cfg.clone();
                if rest.is_empty() {
                    let cur = cfg.cwd.display().to_string();
                    if let Some(s) = cfg.place.server() {
                        return Ok(Handled::Reply(format!("Folder sekarang: {cur} di {}", s.label())));
                    }
                    let list: String = hub.settings.lock().unwrap().recent.iter().map(|p| format!("\n/project {}", p.display())).collect();
                    return Ok(Handled::Reply(format!("Folder sekarang: {cur}\n\nTerakhir dipakai:{}", if list.is_empty() { " belum ada".into() } else { list })));
                }
                self.set_cwd(hub.workspace(&cfg).resolve(Path::new("/"), rest))?;
                return Ok(Handled::Reply(format!("Folder kerja sekarang {rest}")));
            }
            "/skill" | "/skills" => {
                let cwd = self.st.lock().unwrap().cfg.cwd.clone();
                let l = hub.skills(&cwd);
                if l.is_empty() {
                    return Ok(Handled::Reply("Belum ada skill. Buat di Pengaturan, tab Skill.".into()));
                }
                return Ok(Handled::Reply(l.iter().map(|s| format!("/skill:{}\n{}", s.name, s.description)).collect::<Vec<_>>().join("\n\n")));
            }
            "/compact" => {
                let me = self.clone();
                {
                    let mut s = self.st.lock().unwrap();
                    if s.busy {
                        return Err("Agent masih bekerja.".into());
                    }
                    if !s.session.can_compact() {
                        return Ok(Handled::Reply("Obrolannya masih pendek, belum perlu diringkas.".into()));
                    }
                    s.busy = true;
                    s.origin = Some(origin);
                    self.cancel.store(false, SeqCst);
                }
                std::thread::spawn(move || {
                    let r = me.compact().map(|_| Some("Obrolan sudah diringkas.".to_string()));
                    me.finish(origin, r);
                    me.drain();
                });
                return Ok(Handled::Started);
            }
            w if w.starts_with("/skill:") => {
                let cwd = self.st.lock().unwrap().cfg.cwd.clone();
                let n = &w[7..];
                let s = hub.skills(&cwd).into_iter().find(|s| s.name == n).ok_or(format!("Skill {n} tidak ditemukan. Ketik /skill untuk melihat daftar."))?;
                send = skill::invoke(&s, &hub.ports.skills.read(&s)?, rest);
            }
            _ => {}
        }
        if send.is_empty() && images.is_empty() {
            return Err("Tulis pesannya dulu.".into());
        }
        let (p, m, t) = {
            let s = self.st.lock().unwrap();
            (s.cfg.provider.clone(), s.cfg.model.clone(), s.cfg.thinking.clone())
        };
        hub.conn(&p, &m, &t)?;
        if m.is_empty() {
            return Err("Pilih model AI dulu.".into());
        }
        {
            let mut s = self.st.lock().unwrap();
            s.queue.push(Job { text: send, images, origin });
            s.notice = None;
            s.error = None;
            if s.busy {
                return Ok(Handled::Queued);
            }
        }
        self.drain();
        Ok(Handled::Started)
    }

    /// Mulai pekerja bila ada antrean dan belum ada yang jalan.
    fn drain(self: &Arc<Self>) {
        let mut s = self.st.lock().unwrap();
        if s.busy || s.queue.is_empty() {
            return;
        }
        s.busy = true;
        self.cancel.store(false, SeqCst);
        let job = s.queue.remove(0);
        drop(s);
        let me = self.clone();
        std::thread::spawn(move || {
            let origin = job.origin;
            // Kesalahan tak terduga di satu agent tidak boleh membuatnya macet selamanya.
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| me.run(job))).unwrap_or_else(|_| Err(Failure::Api { msg: "Terjadi kesalahan di dalam aplikasi.".into(), status: 0, retry: false }));
            me.finish(origin, r.map(|_| None));
            me.drain();
        });
    }

    fn finish(&self, origin: Origin, r: Result<Option<String>, Failure>) {
        let (err, note) = match r {
            Ok(n) => (None, n),
            Err(Failure::Cancelled) => (None, Some("Dihentikan.".to_string())),
            Err(Failure::Api { msg, .. }) => (Some(msg), None),
        };
        {
            let mut s = self.st.lock().unwrap_or_else(|e| e.into_inner());
            s.session.repair();
            s.live_text.clear();
            s.live_think.clear();
            s.step.clear();
            s.pending = None;
            s.decision = None;
            s.allow_all = false;
            s.origin = None;
            s.busy = false;
            s.unread = true;
            s.error = err.clone();
            s.notice = note.clone();
            let _ = self.save(&s.session);
        }
        self.emit(origin, Event::Finished(err.map(|e| format!("Ada masalah: {e}")).or(note)));
    }

    fn model_command(&self, hub: &Hub, q: &str) -> Result<String, String> {
        let (p, m) = {
            let s = self.st.lock().unwrap();
            (s.cfg.provider.clone(), s.cfg.model.clone())
        };
        let l = hub.models(&p)?;
        let hit: Vec<_> = l.iter().filter(|x| x.id.to_lowercase().contains(&q.to_lowercase())).collect();
        let pick = l.iter().find(|x| x.id == q).or(if hit.len() == 1 { Some(hit[0]) } else { None });
        if let Some(x) = pick.filter(|_| !q.is_empty()) {
            self.set_model(&p, &x.id, x.context.unwrap_or(0));
            return Ok(format!("Model sekarang {}", x.id));
        }
        if hit.is_empty() {
            return Err(format!("Tidak ada model yang cocok dengan \"{q}\"."));
        }
        let shown: String = hit.iter().take(40).map(|x| format!("\n/model {}", x.id)).collect();
        let more = if hit.len() > 40 { format!("\n...dan {} lagi. Ketik /model diikuti sebagian nama.", hit.len() - 40) } else { String::new() };
        Ok(format!("Model sekarang: {}\n{shown}{more}", if m.is_empty() { "belum dipilih" } else { &m }))
    }

    pub fn set_model(&self, provider: &str, model: &str, context: u64) {
        {
            let mut s = self.st.lock().unwrap();
            s.cfg.provider = provider.into();
            s.cfg.model = model.into();
            s.cfg.context = context;
        }
        self.hub().map(|h| h.save_agents());
    }

    fn push(&self, m: Msg) {
        let now = self.hub().map(|h| h.ports.clock.now()).unwrap_or_default();
        let mut s = self.st.lock().unwrap();
        s.session.push(m, now);
        s.live_text.clear();
        s.live_think.clear();
        if let Err(e) = self.save(&s.session) {
            s.notice = Some(format!("Obrolan belum tersimpan ke disk: {e}"));
        }
    }

    fn run(self: &Arc<Self>, job: Job) -> Result<(), Failure> {
        let api = |m: String| Failure::Api { msg: m, status: 0, retry: false };
        let hub = self.hub().ok_or(Failure::Cancelled)?;
        // Tempat kerja diperiksa tanpa memegang kunci keadaan: server bisa lama menjawab.
        let mut cfg = {
            let mut s = self.st.lock().unwrap();
            s.origin = Some(job.origin);
            s.cfg.clone()
        };
        if let Some(s) = cfg.place.server() {
            self.step(job.origin, &format!("Menyambung ke {}", s.host));
        }
        let ws = hub.workspace(&cfg);
        ws.ready().map_err(api)?;
        if cfg.cwd.as_os_str().is_empty() {
            cfg.cwd = ws.default_project();
        }
        if cfg.place.server().is_none() && cfg.cwd == ws.default_project() {
            ws.create_dir(&cfg.cwd).map_err(|e| api(format!("Folder proyek tidak bisa dibuat: {e}")))?;
        }
        if !ws.is_dir(&cfg.cwd) {
            return Err(api(format!("Folder {} tidak ada lagi. Pilih folder lain.", cfg.cwd.display())));
        }
        {
            let mut s = self.st.lock().unwrap();
            s.cfg.cwd = cfg.cwd;
            s.session.cwd = s.cfg.cwd.clone();
            s.cfg.session = s.session.id.clone();
            s.session.name_after(&job.text);
        }
        hub.save_agents();
        drop(hub);
        let mut parts = vec![];
        if !job.text.is_empty() {
            parts.push(Part::Text { text: job.text });
        }
        parts.extend(job.images.into_iter().map(Part::Image));
        self.push(Msg { role: Role::User, parts });
        self.emit(job.origin, Event::Step("Berpikir".into()));

        for _ in 0..300 {
            let (tokens, context) = {
                let s = self.st.lock().unwrap();
                (s.tokens, s.cfg.context_size())
            };
            if tokens > context / 4 * 3 {
                self.step(job.origin, "Meringkas obrolan yang panjang");
                self.compact()?;
            }
            let reply = self.ask_model(job.origin)?;
            let msg = Msg { role: Role::Assistant, parts: reply.parts };
            let (text, calls) = (msg.text(), msg.calls());
            self.st.lock().unwrap().tokens = reply.input_tokens + reply.output_tokens;
            self.push(msg);
            if !text.trim().is_empty() {
                self.emit(job.origin, Event::Text(text));
            }
            if calls.is_empty() {
                if reply.truncated {
                    return Err(api("Jawaban terpotong karena terlalu panjang. Minta agent melanjutkan, atau pecah tugasnya.".into()));
                }
                return Ok(());
            }
            let mut out = vec![];
            for (id, name, args) in calls {
                let r = if self.cancel.load(SeqCst) { Err("Stopped by the user.".into()) } else { self.tool(job.origin, &name, &args) };
                let (text, images, is_error) = match r {
                    Ok(o) => (o.text, o.images, false),
                    Err(e) => (e, vec![], true),
                };
                out.push(Part::ToolResult { id, name, text, images, is_error });
            }
            self.push(Msg { role: Role::Tool, parts: out });
            if self.cancel.load(SeqCst) {
                return Err(Failure::Cancelled);
            }
        }
        Err(api("Agent berhenti setelah 300 langkah supaya biaya tidak membengkak. Ketik \"lanjut\" untuk meneruskan.".into()))
    }

    fn step(&self, origin: Origin, t: &str) {
        self.st.lock().unwrap().step = t.into();
        self.emit(origin, Event::Step(t.into()));
    }

    fn connection(&self) -> Result<(Arc<Hub>, Conn, AgentCfg), Failure> {
        let cfg = self.st.lock().unwrap().cfg.clone();
        let hub = self.hub().ok_or(Failure::Cancelled)?;
        let c = hub.conn(&cfg.provider, &cfg.model, &cfg.thinking).map_err(|msg| Failure::Api { msg, status: 0, retry: false })?;
        Ok((hub, c, cfg))
    }

    fn ask_model(&self, origin: Origin) -> Result<Reply, Failure> {
        let (hub, conn, cfg) = self.connection()?;
        let ws = hub.workspace(&cfg);
        let m = ws.machine();
        // Berkas skill ada di perangkat ini, jadi agent di server tidak bisa membukanya sendiri.
        let skills = if cfg.place.server().is_some() { vec![] } else { hub.skills(&cfg.cwd) };
        let system = cfg.system_prompt(&m, &ws.instructions(&cfg.cwd), &skills);
        let mut msgs = self.st.lock().unwrap().session.context();
        let specs = tool::specs(m.shell, hub.browser_available());
        let mut tries = 0;
        loop {
            self.step(origin, "Berpikir");
            let r = hub.ports.llm.stream(&conn, &system, &msgs, &specs, &self.cancel, &mut |d| {
                let mut s = self.st.lock().unwrap();
                match d {
                    Delta::Text(t) => s.live_text.push_str(t),
                    Delta::Think(t) => s.live_think.push_str(t),
                }
                drop(s);
                hub.wake_ui();
            });
            match r {
                Err(Failure::Api { retry: true, .. }) if tries < 3 => {
                    tries += 1;
                    self.step(origin, &format!("Penyedia AI sibuk, mencoba lagi ({tries}/3)"));
                    for _ in 0..(20 << tries) {
                        if self.cancel.load(SeqCst) {
                            return Err(Failure::Cancelled);
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
                // Model tanpa penglihatan menolak gambar; kirim ulang tanpa gambar.
                Err(Failure::Api { msg, status: 400..=422, .. }) if ["image", "vision", "multimodal"].iter().any(|k| msg.to_lowercase().contains(k)) && strip_images(&mut msgs) => {}
                r => return r,
            }
        }
    }

    fn compact(&self) -> Result<(), Failure> {
        let (hub, mut conn, cfg) = self.connection()?;
        conn.thinking.clear();
        // Sisakan ruang untuk model berkonteks kecil: kira-kira dua huruf per token.
        let log = self.st.lock().unwrap().session.transcript(cfg.context_size() as usize * 2);
        let ask = format!("<conversation>\n{log}</conversation>\n\nSummarize this conversation so that another coding assistant can continue the work without it. Use these headings: Goal, Constraints & Preferences, Progress (done, in progress, blocked), Key Decisions, Next Steps, Critical Context. Keep exact file paths, function names, commands, and error messages. Do not continue the conversation and do not answer questions in it.");
        let r = hub.ports.llm.stream(&conn, "You summarize coding sessions precisely.", &[Msg::user(ask)], &[], &self.cancel, &mut |_| {})?;
        let sum = Msg { role: Role::Assistant, parts: r.parts }.text();
        if sum.trim().is_empty() {
            return Err(Failure::Api { msg: "Ringkasan kosong, obrolan tidak diubah.".into(), status: 0, retry: false });
        }
        let mut s = self.st.lock().unwrap();
        s.session.replace_context(&sum);
        s.tokens = 0;
        let _ = self.save(&s.session);
        Ok(())
    }

    fn permit(&self, origin: Origin, title: String, detail: String) -> Result<(), String> {
        let p = Pending { id: self.open_hub()?.ports.clock.code(), title, detail };
        {
            let mut s = self.st.lock().unwrap();
            if s.cfg.approval == Approval::Auto || s.allow_all {
                return Ok(());
            }
            s.decision = None;
            s.pending = Some(p.clone());
        }
        self.emit(origin, Event::Ask(p));
        let mut s = self.st.lock().unwrap();
        loop {
            if self.cancel.load(SeqCst) {
                s.pending = None;
                return Err("Stopped by the user.".into());
            }
            if let Some(d) = s.decision.take() {
                s.pending = None;
                s.allow_all |= d == Decision::AllowAll;
                return if d == Decision::Deny { Err("The user denied this action. Do not retry it or work around it; ask what they want instead.".into()) } else { Ok(()) };
            }
            s = self.cv.wait_timeout(s, Duration::from_millis(500)).unwrap().0;
        }
    }

    fn tool(&self, origin: Origin, name: &str, a: &Value) -> Result<tool::Out, String> {
        if let Some(bad) = a["_invalid"].as_str() {
            return Err(format!("The arguments were not valid JSON: {}", bad.chars().take(300).collect::<String>()));
        }
        let cfg = self.st.lock().unwrap().cfg.clone();
        let cwd = &cfg.cwd;
        self.step(origin, &tool::describe(name, a));
        let hub = self.open_hub()?;
        let ws = hub.workspace(&cfg);
        let file = ws.resolve(cwd, a["path"].as_str().unwrap_or(""));
        // Hanya membaca yang bergantung pada letak berkas; tindakan lain selalu minta izin.
        let trusted = name == "read" && (ws.inside(&file, cwd) || (cfg.place.server().is_none() && hub.ports.skills.dirs(cwd).iter().any(|d| ws.inside(&file, d))));
        if let Some((t, d)) = tool::needs_permission(name, a, &file.display().to_string(), trusted) {
            let t = cfg.place.server().map(|s| format!("{t} di {}", s.label())).filter(|_| !name.starts_with("browser_")).unwrap_or(t);
            self.permit(origin, t, d)?;
        }
        if name.starts_with("browser_") { self.browse(&hub, name, a) } else { ws.run(cwd, name, a, &self.cancel) }
    }

    fn browse(&self, hub: &Hub, name: &str, a: &Value) -> Result<tool::Out, String> {
        let visible = !hub.settings.lock().unwrap().browser_hidden;
        let mut g = self.browser.lock().unwrap_or_else(|e| e.into_inner());
        if g.as_ref().is_some_and(|b| b.visible() != visible) {
            g.take().unwrap().close();
        }
        let r = a["ref"].as_u64().or_else(|| a["ref"].as_str()?.trim_matches(['[', ']']).parse().ok());
        for attempt in 0..2 {
            if g.is_none() {
                *g = Some(hub.ports.browsers.launch(&self.id, visible)?);
            }
            let b = g.as_mut().unwrap();
            let out = match name {
                "browser_open" => b.open(a["url"].as_str().unwrap_or("")).map(Into::into),
                "browser_read" => b.read().map(Into::into),
                "browser_click" => b.click(r.ok_or("Missing ref")?).map(Into::into),
                "browser_type" => b.type_text(r.ok_or("Missing ref")?, a["text"].as_str().unwrap_or(""), a["submit"].as_bool().unwrap_or(false)).map(Into::into),
                "browser_screenshot" => b.screenshot().map(|data| tool::Out { text: "Screenshot of the current page".into(), images: vec![Image { mime: "image/jpeg".into(), data }] }),
                n => return Err(format!("Unknown tool: {n}")),
            };
            match out {
                // Jendela browser ditutup pengguna: buka lagi, tapi hanya ulangi hal yang aman diulang.
                Err(e) if e.starts_with(BROWSER_GONE) => {
                    *g = None;
                    if attempt == 1 || name != "browser_open" {
                        return Err("The browser was closed. Use browser_open to open the page again.".into());
                    }
                }
                o => return o,
            }
        }
        unreachable!()
    }

    /// Tangkapan layar browser untuk perintah /layar di Telegram.
    pub fn browser_shot(&self) -> Result<String, String> {
        let mut g = self.browser.try_lock().map_err(|_| "Browser sedang dipakai agent. Coba lagi sebentar.")?;
        g.as_mut().ok_or("Agent belum membuka browser.")?.screenshot()
    }
}
