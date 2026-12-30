//! Pusat aplikasi: daftar agent, pengaturan, sambungan AI, akun, dan bot.
use super::ports::{Ports, Workspace};
use super::runner::Agent;
use crate::domain::account::{Account, AccountError, AccountKey, shop_url};
use crate::domain::agent::{AgentCfg, Event};
use crate::domain::chat::{Entry, Image, Session};
use crate::domain::model::{Conn, ModelInfo, SYNAPTIC, connect};
use crate::domain::place::{Place, Server, ServerForm};
use crate::domain::settings::{Secrets, Settings};
use crate::domain::skill::Skill;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

#[derive(Default, Clone)]
pub struct BotStatus {
    pub online: bool,
    pub error: String,
    /// Kode sekali pakai untuk memasangkan akun Telegram.
    pub code: String,
    pub wrong: u32,
}

/// Keadaan sambungan HP untuk ditampilkan di Pengaturan.
#[derive(Default, Clone)]
pub struct RemoteStatus {
    pub phones: usize,
    pub address: String,
    pub error: String,
}

pub struct Hub {
    pub settings: Mutex<Settings>,
    pub(super) secrets: Mutex<Secrets>,
    agents: Mutex<Vec<Arc<Agent>>>,
    pub bot: Mutex<BotStatus>,
    pub remote: Mutex<RemoteStatus>,
    pub sink: Mutex<Option<Sender<Event>>>,
    pub repaint: OnceLock<Box<dyn Fn() + Send + Sync>>,
    pub(super) ports: Ports,
}

impl Hub {
    pub fn new(ports: Ports) -> Arc<Self> {
        Self::with(ports, AgentCfg::starters)
    }

    /// `starters` membuat agent awal bila belum ada satu pun.
    pub fn with(ports: Ports, starters: impl FnOnce(PathBuf) -> Vec<AgentCfg>) -> Arc<Self> {
        let mut settings = ports.store.settings();
        let mut cfgs = ports.store.agents();
        if cfgs.is_empty() {
            cfgs = starters(ports.workspace.default_project());
        }
        if !cfgs.iter().any(|c| c.id == settings.telegram_agent) {
            settings.telegram_agent = cfgs.iter().find(|c| c.id == "kurir").unwrap_or(&cfgs[0]).id.clone();
        }
        let hub = Arc::new(Self {
            settings: Mutex::new(settings),
            secrets: Mutex::new(ports.store.secrets()),
            agents: Mutex::new(vec![]),
            bot: Mutex::new(BotStatus { code: ports.clock.code(), ..Default::default() }),
            remote: Default::default(),
            sink: Mutex::new(None),
            repaint: OnceLock::new(),
            ports,
        });
        let agents: Vec<_> = cfgs.into_iter().map(|c| hub.make(c)).collect();
        *hub.agents.lock().unwrap() = agents;
        hub
    }

    fn make(self: &Arc<Self>, cfg: AgentCfg) -> Arc<Agent> {
        let session = self.session(&cfg.session, &cfg.id).unwrap_or_else(|| self.blank_session(&cfg));
        Agent::new(cfg, session, Arc::downgrade(self))
    }

    pub(super) fn blank_session(&self, cfg: &AgentCfg) -> Session {
        let now = self.ports.clock.now();
        Session::new(format!("{now}-{}", self.ports.clock.code().to_lowercase()), &cfg.id, cfg.cwd.clone(), now)
    }

    /// Hanya obrolan milik agent itu sendiri yang boleh dibuka.
    pub(super) fn session(&self, id: &str, agent: &str) -> Option<Session> {
        let mut s = self.ports.store.session(id).filter(|s| s.agent == agent)?;
        s.repair();
        Some(s)
    }

    // ---------- agent ----------

    pub fn agent(&self, id: &str) -> Option<Arc<Agent>> {
        self.agents.lock().unwrap().iter().find(|a| a.id == id).cloned()
    }

    pub fn all(&self) -> Vec<Arc<Agent>> {
        self.agents.lock().unwrap().clone()
    }

    pub fn add_agent(self: &Arc<Self>, mut cfg: AgentCfg) -> Arc<Agent> {
        cfg.id = format!("a-{}", self.ports.clock.code().to_lowercase());
        cfg.session = String::new();
        let a = self.make(cfg);
        self.agents.lock().unwrap().push(a.clone());
        self.save_agents();
        a
    }

    /// Menyimpan isi formulir saja: folder, model, dan obrolan bisa berubah dari tempat lain sementara itu.
    pub fn edit_agent(&self, c: &AgentCfg) {
        let Some(a) = self.agent(&c.id) else { return };
        {
            let mut s = a.st.lock().unwrap();
            (s.cfg.name, s.cfg.role, s.cfg.face, s.cfg.color, s.cfg.approval, s.cfg.thinking) = (c.name.clone(), c.role.clone(), c.face, c.color, c.approval, c.thinking.clone());
        }
        self.save_agents();
    }

    /// Agent hilang dari daftar; riwayat obrolannya tetap ada di disk.
    pub fn remove_agent(&self, id: &str) {
        let Some(a) = self.agent(id) else { return };
        a.stop();
        self.agents.lock().unwrap().retain(|x| x.id != id);
        let _ = self.change_secrets(|s| {
            s.ssh.remove(id);
        });
        self.leave(&a.st.lock().unwrap().cfg.place.clone());
        if let Some(first) = self.all().first() {
            let mut s = self.settings.lock().unwrap();
            if s.telegram_agent == id {
                s.telegram_agent = first.id.clone();
            }
        }
        self.save_agents();
        self.save_settings();
        std::thread::spawn(move || a.close_browser());
    }

    // ---------- server ----------

    pub(super) fn workspace(&self, cfg: &AgentCfg) -> Arc<dyn Workspace> {
        match &cfg.place {
            Place::Local => self.ports.workspace.clone(),
            Place::Ssh(s) => {
                let secret = self.secrets.lock().unwrap().ssh.get(&cfg.id).cloned().unwrap_or_default();
                self.ports.remotes.open(s, &secret)
            }
        }
    }

    /// Sambungan ditutup bila tidak ada agent lain di server itu.
    fn leave(&self, p: &Place) {
        if let Some(s) = p.server() {
            if !self.all().iter().any(|a| a.st.lock().unwrap().cfg.place == *p) {
                self.ports.remotes.close(s);
            }
        }
    }

    /// Agent baru yang berkas dan perintahnya ada di server. Sambungannya dicoba dulu.
    pub fn add_server_agent(self: &Arc<Self>, mut cfg: AgentCfg, server: &Server, secret: &str, folder: &str) -> Result<Arc<Agent>, String> {
        if secret.is_empty() {
            return Err("Isi kata sandi servernya dulu.".into());
        }
        let (server, home) = self.ports.remotes.check(server, secret)?;
        cfg.cwd = home.clone();
        if !folder.trim().is_empty() {
            let ws = self.ports.remotes.open(&server, secret);
            let p = ws.resolve(&home, folder);
            if !ws.is_dir(&p) {
                ws.create_dir(&p).map_err(|e| format!("Folder {} tidak bisa dibuat di server: {e}", p.display()))?;
            }
            cfg.cwd = ws.folder(&p)?;
        }
        cfg.place = Place::Ssh(server);
        let a = self.add_agent(cfg);
        self.change_secrets(|s| {
            s.ssh.insert(a.id.clone(), secret.into());
        })?;
        Ok(a)
    }

    /// Mengganti alamat atau kata sandi server. Kata sandi kosong berarti memakai yang tersimpan.
    /// `trust` menerima identitas server yang baru, misalnya setelah server dipasang ulang.
    pub fn change_server(&self, id: &str, server: &Server, secret: &str, trust: bool) -> Result<(), String> {
        let a = self.agent(id).ok_or("Agent itu sudah tidak ada.")?;
        let old = a.st.lock().unwrap().cfg.place.clone();
        let secret = if secret.is_empty() { self.secrets.lock().unwrap().ssh.get(id).cloned().unwrap_or_default() } else { secret.into() };
        let mut want = server.clone();
        if let Some(o) = old.server().filter(|o| !trust && o.host == want.host && o.port == want.port) {
            want.fingerprint = o.fingerprint.clone();
        }
        let (server, _) = self.ports.remotes.check(&want, &secret)?;
        {
            let mut s = a.st.lock().unwrap();
            if s.busy {
                return Err("Agent masih bekerja. Tunggu selesai atau hentikan dulu.".into());
            }
            s.cfg.place = Place::Ssh(server);
            s.error = None;
        }
        self.change_secrets(|s| {
            s.ssh.insert(id.into(), secret);
        })?;
        self.save_agents();
        self.leave(&old);
        Ok(())
    }

    /// Menyambungkan agent ke server sesuai isi formulir, dan mengembalikan id agentnya.
    pub fn connect_server(self: &Arc<Self>, c: AgentCfg, f: &ServerForm, new: bool) -> Result<String, String> {
        let server = f.server()?;
        if new {
            return self.add_server_agent(c, &server, &f.secret, &f.folder).map(|a| a.id.clone());
        }
        self.change_server(&c.id, &server, &f.secret, f.trust).map(|_| c.id)
    }

    pub fn default_project(&self) -> PathBuf {
        self.ports.workspace.default_project()
    }

    pub fn save_agents(&self) {
        let cfgs: Vec<AgentCfg> = self.all().iter().map(|a| a.st.lock().unwrap().cfg.clone()).collect();
        if let Err(e) = self.ports.store.save_agents(&cfgs) {
            eprintln!("Gagal menyimpan agent: {e}");
        }
    }

    pub fn chats(&self, agent: &str) -> Vec<Entry> {
        self.ports.store.sessions(agent)
    }

    pub fn delete_chat(&self, e: &Entry) -> Result<(), String> {
        if let Some(a) = self.agent(&e.agent) {
            let current = a.st.lock().unwrap().session.id == e.id;
            if current {
                a.new_session()?;
            }
        }
        if self.ports.store.delete_session(&e.id) { Ok(()) } else { Err("Obrolan tidak bisa dihapus.".into()) }
    }

    // ---------- pengaturan ----------

    pub fn save_settings(&self) {
        let s = self.settings.lock().unwrap().clone();
        if let Err(e) = self.ports.store.save_settings(&s) {
            eprintln!("Gagal menyimpan pengaturan: {e}");
        }
    }

    pub fn change(&self, f: impl FnOnce(&mut Settings)) {
        f(&mut self.settings.lock().unwrap());
        self.save_settings();
    }

    fn change_secrets(&self, f: impl FnOnce(&mut Secrets)) -> Result<(), String> {
        let mut s = self.secrets.lock().unwrap();
        f(&mut s);
        self.ports.store.save_secrets(&s)
    }

    pub fn wake_ui(&self) {
        if let Some(f) = self.repaint.get() {
            f();
        }
    }

    pub fn any_busy(&self) -> bool {
        self.all().iter().any(|a| a.st.lock().unwrap().busy)
    }

    // ---------- sambungan AI ----------

    pub fn conn(&self, provider: &str, model: &str, thinking: &str) -> Result<Conn, String> {
        let (key, account) = {
            let s = self.secrets.lock().unwrap();
            (s.keys.get(provider).cloned().unwrap_or_default(), s.account.clone())
        };
        let s = self.settings.lock().unwrap();
        let url = if provider == SYNAPTIC { account.map(|a| a.base_url).unwrap_or_default() } else { s.custom_base_url.clone() };
        connect(provider, key, &url, s.custom_anthropic, model, thinking)
    }

    pub fn has_provider(&self, id: &str) -> bool {
        match id {
            "ollama" => true,
            "custom" => !self.settings.lock().unwrap().custom_base_url.is_empty(),
            _ => self.secrets.lock().unwrap().keys.get(id).is_some_and(|k| !k.is_empty()),
        }
    }

    /// Selalu mengambil daftar terbaru dari penyedia.
    pub fn models(&self, provider: &str) -> Result<Vec<ModelInfo>, String> {
        self.ports.llm.models(&self.conn(provider, "", "")?)
    }

    pub fn borrowed_keys(&self) -> BTreeMap<String, String> {
        self.ports.store.borrowed_keys()
    }

    /// Memeriksa kunci ke penyedianya dulu, baru disimpan. Kunci kosong berarti memakai yang sudah tersimpan.
    pub fn connect_provider(&self, id: &str, key: String, url: &str, anthropic: bool) -> Result<Vec<ModelInfo>, String> {
        let key = if key.is_empty() { self.secrets.lock().unwrap().keys.get(id).cloned().unwrap_or_default() } else { key };
        let l = self.check(&connect(id, key.clone(), url, anthropic, "", "")?)?;
        if id == "custom" {
            self.change(|s| (s.custom_base_url, s.custom_anthropic) = (url.trim().into(), anthropic));
        }
        if !key.is_empty() {
            self.change_secrets(|s| {
                s.keys.insert(id.into(), key);
            })?;
        }
        self.adopt(id);
        Ok(l)
    }

    fn check(&self, c: &Conn) -> Result<Vec<ModelInfo>, String> {
        let l = self.ports.llm.models(c)?;
        if l.is_empty() { Err("Tersambung, tapi tidak ada model yang tersedia untuk kunci ini.".into()) } else { Ok(l) }
    }

    /// Agent yang belum punya model diarahkan ke penyedia yang baru tersambung.
    fn adopt(&self, id: &str) {
        for a in self.all() {
            let mut s = a.st.lock().unwrap();
            if s.cfg.model.is_empty() {
                s.cfg.provider = id.into();
            }
        }
    }

    pub fn remove_key(&self, id: &str) -> Result<(), String> {
        self.change_secrets(|s| {
            s.keys.remove(id);
        })
    }

    // ---------- akun SynapticAI ----------

    pub fn account(&self) -> Option<Account> {
        self.secrets.lock().unwrap().account.clone()
    }

    pub fn sign_in(&self, shop: &str, email: &str, password: &str, code: &str) -> Result<Vec<AccountKey>, AccountError> {
        let shop = shop_url(shop).map_err(AccountError::Other)?;
        let email = email.trim();
        if email.is_empty() || password.is_empty() {
            return Err(AccountError::Other("Isi email dan kata sandinya dulu.".into()));
        }
        let session = self.ports.accounts.sign_in(&shop, email, password, code.trim())?;
        let old = self.account();
        // Masuk lagi ke akun yang sama tidak melepas key yang sedang dipakai.
        let same = old.clone().filter(|a| a.shop == shop && a.email.eq_ignore_ascii_case(email));
        let switched = same.is_none() && old.is_some();
        let a = Account { shop, email: email.into(), session, ..same.unwrap_or_default() };
        self.change_secrets(|s| {
            s.account = Some(a);
            if switched {
                s.keys.remove(SYNAPTIC);
            }
        })
        .map_err(AccountError::Other)?;
        self.account_keys()
    }

    pub fn account_keys(&self) -> Result<Vec<AccountKey>, AccountError> {
        let a = self.account().filter(|a| !a.session.is_empty()).ok_or(AccountError::Expired)?;
        self.ports.accounts.keys(&a).inspect_err(|e| self.forget_expired(&a, e))
    }

    fn forget_expired(&self, used: &Account, e: &AccountError) {
        if *e == AccountError::Expired {
            // Key yang sudah dipilih tetap berlaku walau sesi situsnya habis.
            let _ = self.change_secrets(|s| {
                if let Some(a) = s.account.as_mut().filter(|a| a.session == used.session) {
                    a.session.clear();
                }
            });
        }
    }

    pub fn use_account_key(&self, k: &AccountKey) -> Result<Vec<ModelInfo>, String> {
        if let Some(why) = k.blocked() {
            return Err(format!("{why}."));
        }
        let a = self.account().filter(|a| !a.session.is_empty()).ok_or(AccountError::Expired)?;
        let key = self.ports.accounts.reveal(&a, &k.id).inspect_err(|e| self.forget_expired(&a, e))?;
        let l = self.check(&connect(SYNAPTIC, key.clone(), &k.base_url, false, "", "")?)?;
        self.change_secrets(|s| {
            // Pengguna bisa saja keluar selagi key diperiksa.
            if let Some(x) = s.account.as_mut().filter(|x| x.session == a.session) {
                (x.key_id, x.key_name, x.base_url) = (k.id.clone(), k.name.clone(), k.base_url.clone());
                s.keys.insert(SYNAPTIC.into(), key);
            }
        })?;
        // Key lain bisa punya daftar model lain; model yang tidak tersedia harus dipilih ulang.
        for a in self.all() {
            let mut s = a.st.lock().unwrap();
            if !s.busy && s.cfg.provider == SYNAPTIC && !l.iter().any(|m| m.id == s.cfg.model) {
                s.cfg.model.clear();
                s.cfg.context = 0;
            }
        }
        self.adopt(SYNAPTIC);
        self.save_agents();
        Ok(l)
    }

    pub fn sign_out(&self) -> Result<(), String> {
        let a = self.account();
        self.change_secrets(|s| {
            s.account = None;
            s.keys.remove(SYNAPTIC);
        })?;
        if let Some(a) = a.filter(|a| !a.session.is_empty()) {
            self.ports.accounts.sign_out(&a);
        }
        Ok(())
    }

    // ---------- bot ----------

    pub fn bot_token(&self) -> String {
        self.secrets.lock().unwrap().telegram_token.clone()
    }

    /// Token dari luar (server tanpa layar) hanya dipakai selama aplikasi berjalan.
    pub fn lend_bot_token(&self, t: String) {
        self.secrets.lock().unwrap().telegram_token = t;
        self.settings.lock().unwrap().telegram_enabled = true;
    }

    pub fn connect_bot(&self, token: &str) -> Result<(), String> {
        let name = self.ports.bots.verify(token)?;
        self.change_secrets(|s| s.telegram_token = token.trim().into())?;
        self.change(|s| (s.telegram_bot, s.telegram_enabled) = (name, true));
        Ok(())
    }

    pub fn disconnect_bot(&self) -> Result<(), String> {
        let r = self.change_secrets(|s| s.telegram_token.clear());
        self.change(|s| {
            s.telegram_enabled = false;
            s.telegram_owner = None;
            s.telegram_bot.clear();
        });
        r
    }

    pub fn unpair_bot(&self) {
        self.change(|s| s.telegram_owner = None);
        self.bot.lock().unwrap().code = self.ports.clock.code();
    }

    /// Mencocokkan kode dari Telegram. Kode hangus setelah dipakai atau setelah lima tebakan salah.
    pub fn pair_bot(&self, from: i64, given: &str) -> bool {
        let given = given.trim().to_uppercase();
        let ok = {
            let mut s = self.bot.lock().unwrap();
            let ok = !given.is_empty() && given == s.code;
            if !ok && !given.is_empty() {
                s.wrong += 1;
            }
            if ok || s.wrong >= 5 {
                s.code = self.ports.clock.code();
                s.wrong = 0;
            }
            ok
        };
        if ok {
            self.change(|s| s.telegram_owner = Some(from));
        }
        ok
    }

    // ---------- HP ----------

    /// Kode pasangan, hanya selama kendali dari HP dinyalakan.
    pub fn remote_code(&self) -> Option<String> {
        if !self.settings.lock().unwrap().remote_enabled {
            return None;
        }
        Some(self.secrets.lock().unwrap().remote_code.clone()).filter(|c| !c.is_empty())
    }

    pub fn set_remote(&self, on: bool) -> Result<(), String> {
        if on && self.secrets.lock().unwrap().remote_code.is_empty() {
            self.renew_remote()?;
        }
        self.change(|s| s.remote_enabled = on);
        Ok(())
    }

    /// Kode baru membuat semua HP yang lama terputus.
    pub fn renew_remote(&self) -> Result<(), String> {
        let code = self.ports.clock.code() + &self.ports.clock.code();
        self.change_secrets(|s| s.remote_code = code)
    }

    // ---------- skill, gambar, browser, daya ----------

    pub fn skills(&self, cwd: &Path) -> Vec<Skill> {
        self.ports.skills.list(cwd)
    }

    pub fn create_skill(&self, name: &str, description: &str, body: &str) -> Result<(), String> {
        self.ports.skills.create(name.trim(), description, body)
    }

    pub fn image(&self, p: &Path) -> Result<Image, String> {
        self.ports.workspace.image(p)
    }

    pub fn browser_available(&self) -> bool {
        self.ports.browsers.available()
    }

    pub fn lid_stays_on(&self) -> Option<bool> {
        self.ports.power.lid_stays_on()
    }

    pub fn set_lid(&self, stay_on: bool) -> Result<(), String> {
        self.ports.power.set_lid(stay_on)
    }

    /// Selalu tahan sleep selama agent bekerja; di luar itu ikuti pilihan pengguna.
    pub fn guard_sleep(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        std::thread::spawn(move || {
            while let Some(h) = weak.upgrade() {
                let want = h.settings.lock().unwrap().keep_awake || h.any_busy();
                h.ports.power.keep_awake(want);
                drop(h);
                std::thread::sleep(Duration::from_secs(2));
            }
        });
    }

    pub fn shutdown(&self) {
        for a in self.all() {
            a.stop();
            a.close_browser();
        }
        self.ports.power.keep_awake(false);
    }
}
