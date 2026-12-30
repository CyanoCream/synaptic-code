//! Pusat aplikasi: daftar agent, pengaturan, sambungan AI, akun, dan bot.
use super::ports::{Ports, Workspace};
use super::runner::Agent;
use crate::domain::account::{Account, AccountError, AccountKey, Opened, Shop, upgrade_owner};
use crate::domain::agent::{AgentCfg, Event};
use crate::domain::chat::{Entry, Image, Session};
use crate::domain::model::{self, Conn, ModelInfo, OWN_KEY, SYNAPTIC, connect};
use crate::domain::place::{Computer, Place, Server, ServerForm};
use crate::domain::settings::{Secrets, Settings};
use crate::domain::skill::Skill;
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

/// Keadaan sambungan perangkat lain untuk ditampilkan di Pengaturan.
#[derive(Default, Clone)]
pub struct RemoteStatus {
    pub phones: usize,
    pub address: String,
    pub error: String,
}

type Starters = Box<dyn Fn(PathBuf) -> Vec<AgentCfg> + Send + Sync>;

pub struct Hub {
    pub settings: Mutex<Settings>,
    pub(super) secrets: Mutex<Secrets>,
    agents: Mutex<Vec<Arc<Agent>>>,
    pub bot: Mutex<BotStatus>,
    pub remote: Mutex<RemoteStatus>,
    pub sink: Mutex<Option<Sender<Event>>>,
    pub repaint: OnceLock<Box<dyn Fn() + Send + Sync>>,
    pub(super) ports: Ports,
    starters: Starters,
}

impl Hub {
    pub fn new(ports: Ports) -> Arc<Self> {
        Self::with(ports, AgentCfg::starters)
    }

    /// `starters` membuat agent awal untuk akun yang belum punya satu pun.
    pub fn with(ports: Ports, starters: impl Fn(PathBuf) -> Vec<AgentCfg> + Send + Sync + 'static) -> Arc<Self> {
        let mut cfgs = ports.store.agents();
        for c in &mut cfgs {
            upgrade_owner(&mut c.owner);
            // Penyedia dari versi lama yang sudah tidak didukung: modelnya dipilih ulang.
            if model::find(&c.provider).is_none() {
                (c.provider, c.model, c.context) = Default::default();
            }
        }
        let mut secrets = ports.store.secrets();
        secrets.upgrade();
        let hub = Arc::new(Self {
            settings: Mutex::new(ports.store.settings()),
            secrets: Mutex::new(secrets),
            agents: Mutex::new(vec![]),
            bot: Mutex::new(BotStatus { code: ports.clock.code(), ..Default::default() }),
            remote: Default::default(),
            sink: Mutex::new(None),
            repaint: OnceLock::new(),
            ports,
            starters: Box::new(starters),
        });
        let agents: Vec<_> = cfgs.into_iter().map(|c| hub.make(c)).collect();
        *hub.agents.lock().unwrap() = agents;
        hub.settle();
        let first = hub.all().iter().find(|a| a.id == "kurir").or(hub.all().first()).map(|a| a.id.clone());
        let mut s = hub.settings.lock().unwrap();
        if let (None, Some(id)) = (hub.agent(&s.telegram_agent), first) {
            s.telegram_agent = id;
        }
        drop(s);
        hub
    }

    /// Akun yang aktif selalu punya agent. Agent dari sebelum masuk akun ikut ke akun pertama yang belum punya agent.
    fn settle(self: &Arc<Self>) {
        if !self.all().is_empty() {
            return;
        }
        let owner = self.owner();
        let free: Vec<_> = self.everyone().into_iter().filter(|a| a.st.lock().unwrap().cfg.owner.is_empty()).collect();
        for a in &free {
            a.st.lock().unwrap().cfg.owner = owner.clone();
        }
        if free.is_empty() {
            for mut c in (self.starters)(self.ports.workspace.default_project()) {
                c.owner = owner.clone();
                if self.agent(&c.id).is_some() {
                    c.id = self.fresh_id();
                }
                let a = self.make(c);
                self.agents.lock().unwrap().push(a);
            }
        }
        if !owner.is_empty() {
            self.save_agents();
        }
    }

    fn fresh_id(&self) -> String {
        format!("a-{}", self.ports.clock.code().to_lowercase())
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

    /// Agent milik akun yang sedang aktif. Agent akun lain tetap berjalan, tapi tidak tampil.
    pub fn all(&self) -> Vec<Arc<Agent>> {
        let owner = self.owner();
        self.everyone().into_iter().filter(|a| a.st.lock().unwrap().cfg.owner == owner).collect()
    }

    fn everyone(&self) -> Vec<Arc<Agent>> {
        self.agents.lock().unwrap().clone()
    }

    pub fn add_agent(self: &Arc<Self>, mut cfg: AgentCfg) -> Arc<Agent> {
        cfg.id = self.fresh_id();
        cfg.owner = self.owner();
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
            if !self.everyone().iter().any(|a| a.st.lock().unwrap().cfg.place == *p) {
                self.ports.remotes.close(s);
            }
        }
    }

    fn known(&self, agent: &str) -> Option<(Server, String)> {
        let place = self.agent(agent)?.st.lock().unwrap().cfg.place.clone();
        Some((place.server()?.clone(), self.secrets.lock().unwrap().ssh.get(agent)?.clone()))
    }

    /// Agent baru yang berkas dan perintahnya ada di server. Sambungannya dicoba dulu.
    /// Kata sandi kosong berarti memakai yang tersimpan, bila `cfg` menyalin agent di server yang sama.
    pub fn add_server_agent(self: &Arc<Self>, mut cfg: AgentCfg, server: &Server, secret: &str, folder: &str) -> Result<Arc<Agent>, String> {
        let mut server = server.clone();
        let mut secret = secret.to_string();
        if let Some((old, saved)) = self.known(&cfg.id).filter(|(o, _)| secret.is_empty() && o.label() == server.label()) {
            (server.fingerprint, secret) = (old.fingerprint, saved);
        }
        let secret = secret.as_str();
        if secret.is_empty() {
            return Err("Isi kata sandi servernya dulu.".into());
        }
        let (server, home) = self.ports.remotes.check(&server, secret)?;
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
        let cfgs: Vec<AgentCfg> = self.everyone().iter().map(|a| a.st.lock().unwrap().cfg.clone()).collect();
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
        self.everyone().iter().any(|a| a.st.lock().unwrap().busy)
    }

    // ---------- sambungan AI ----------

    pub fn conn(&self, provider: &str, model: &str, thinking: &str) -> Result<Conn, String> {
        self.conn_for(&AgentCfg { provider: provider.into(), model: model.into(), thinking: thinking.into(), owner: self.owner(), ..Default::default() })
    }

    /// Agent selalu memakai key akunnya sendiri, juga bila akun lain yang sedang aktif.
    pub(super) fn conn_for(&self, c: &AgentCfg) -> Result<Conn, String> {
        let (key, url) = {
            let s = self.secrets.lock().unwrap();
            let shared = s.keys.get(&c.provider).cloned().unwrap_or_default();
            if c.provider != SYNAPTIC {
                (shared, self.ports.accounts.gateway())
            } else if let Some(a) = s.account.as_ref().filter(|a| a.owner() == c.owner) {
                (shared, a.base_url.clone())
            } else {
                s.others.iter().find(|a| a.owner() == c.owner).map(|a| (a.key.clone(), a.base_url.clone())).unwrap_or_default()
            }
        };
        connect(&c.provider, key, &url, &c.model, &c.thinking)
    }

    pub fn has_provider(&self, id: &str) -> bool {
        self.secrets.lock().unwrap().keys.get(id).is_some_and(|k| !k.is_empty())
    }

    /// Selalu mengambil daftar terbaru dari penyedia.
    pub fn models(&self, provider: &str) -> Result<Vec<ModelInfo>, String> {
        self.ports.llm.models(&self.conn(provider, "", "")?)
    }

    /// Memeriksa API key SynapticAI dulu, baru disimpan.
    pub fn connect_key(&self, key: String) -> Result<Vec<ModelInfo>, String> {
        let l = self.check(&connect(OWN_KEY, key.clone(), &self.ports.accounts.gateway(), "", "")?)?;
        self.change_secrets(|s| {
            s.keys.insert(OWN_KEY.into(), key);
        })?;
        self.adopt(OWN_KEY, &l);
        Ok(l)
    }

    fn check(&self, c: &Conn) -> Result<Vec<ModelInfo>, String> {
        let l = self.ports.llm.models(c)?;
        if l.is_empty() { Err("Tersambung, tapi tidak ada model yang tersedia untuk kunci ini.".into()) } else { Ok(l) }
    }

    /// Key lain bisa punya daftar model lain; model yang tidak tersedia harus dipilih ulang.
    /// Agent yang belum punya model diarahkan ke key yang baru tersambung.
    fn adopt(&self, id: &str, l: &[ModelInfo]) {
        for a in self.all() {
            let mut s = a.st.lock().unwrap();
            if !s.busy && s.cfg.provider == id && !l.iter().any(|m| m.id == s.cfg.model) {
                s.cfg.model.clear();
                s.cfg.context = 0;
            }
            if s.cfg.model.is_empty() {
                s.cfg.provider = id.into();
            }
        }
        self.save_agents();
    }

    pub fn remove_key(&self) -> Result<(), String> {
        self.change_secrets(|s| {
            s.keys.remove(OWN_KEY);
        })
    }

    // ---------- akun SynapticAI ----------

    pub fn account(&self) -> Option<Account> {
        self.secrets.lock().unwrap().account.clone()
    }

    /// Masuk ke semua toko yang email dan kata sandinya cocok. Email yang sudah masuk hanya bertambah tokonya.
    /// Hasil kedua: nama toko yang masih minta kode 6 angka.
    pub fn sign_in(self: &Arc<Self>, email: &str, password: &str, code: &str) -> Result<(Vec<AccountKey>, Vec<String>), AccountError> {
        let email = email.trim();
        if email.is_empty() || password.is_empty() {
            return Err(AccountError::Other("Isi email dan kata sandinya dulu.".into()));
        }
        let Opened { shops, need_code } = self.ports.accounts.sign_in(email, password, code.trim())?;
        for s in self.activate(Some(Account::new(email, shops))).map_err(AccountError::Other)? {
            self.ports.accounts.sign_out(&s);
        }
        Ok((self.account_keys()?, need_code))
    }

    /// Penanda akun yang sedang aktif; kosong berarti tanpa akun.
    pub fn owner(&self) -> String {
        self.secrets.lock().unwrap().account.as_ref().map(|a| a.owner()).unwrap_or_default()
    }

    /// Akun lain yang bisa dipilih tanpa masuk lagi.
    pub fn other_accounts(&self) -> Vec<Account> {
        self.secrets.lock().unwrap().others.clone()
    }

    /// Ada agent yang dipakai tanpa akun.
    pub fn has_guest(&self) -> bool {
        self.everyone().iter().any(|a| {
            let s = a.st.lock().unwrap();
            s.cfg.owner.is_empty() && !s.cfg.model.is_empty()
        })
    }

    /// Berpindah akun. Agent, obrolan, dan key tiap akun tetap terpisah.
    pub fn switch_account(self: &Arc<Self>, owner: &str) -> Result<(), String> {
        let to = self.other_accounts().into_iter().find(|a| a.owner() == owner);
        if to.is_none() && !owner.is_empty() {
            return Err("Akun itu sudah tidak ada. Masuk lagi, ya.".into());
        }
        self.activate(to).map(|_| ())
    }

    /// Akun lama disimpan beserta key-nya. Masuk lagi ke akun yang sama tidak melepas key yang sudah dipilih.
    /// Hasilnya sesi toko yang sudah diganti dengan yang baru.
    fn activate(self: &Arc<Self>, to: Option<Account>) -> Result<Vec<Shop>, String> {
        let mut replaced = vec![];
        self.change_secrets(|s| {
            if let Some(mut old) = s.account.take() {
                old.key = s.keys.remove(SYNAPTIC).unwrap_or_default();
                s.others.push(old);
            }
            let Some(mut new) = to else { return };
            if let Some(i) = s.others.iter().position(|a| a.owner() == new.owner()) {
                let shops = std::mem::replace(&mut new, s.others.remove(i)).shops;
                replaced = new.add(shops);
            }
            let key = std::mem::take(&mut new.key);
            if !key.is_empty() {
                s.keys.insert(SYNAPTIC.into(), key);
            }
            s.account = Some(new);
        })?;
        self.settle();
        Ok(replaced)
    }

    /// Key dari semua toko yang masih terbuka.
    pub fn account_keys(&self) -> Result<Vec<AccountKey>, AccountError> {
        let shops: Vec<_> = self.account().into_iter().flat_map(|a| a.shops).filter(|s| !s.session.is_empty()).collect();
        let all: Vec<_> = std::thread::scope(|t| {
            let l: Vec<_> = shops.iter().map(|s| t.spawn(|| self.ports.accounts.keys(s).inspect_err(|e| self.forget_expired(s, e)))).collect();
            l.into_iter().map(|h| h.join().unwrap_or(Err(AccountError::Other("Daftar key tidak bisa dimuat.".into())))).collect()
        });
        let (mut out, mut open) = (vec![], false);
        for r in all {
            match r {
                Ok(l) => {
                    open = true;
                    out.extend(l);
                }
                Err(AccountError::Expired) => {}
                Err(e) => return Err(e),
            }
        }
        if open { Ok(out) } else { Err(AccountError::Expired) }
    }

    fn forget_expired(&self, used: &Shop, e: &AccountError) {
        if *e == AccountError::Expired {
            // Key yang sudah dipilih tetap berlaku walau sesi situsnya habis.
            let _ = self.change_secrets(|s| {
                for x in s.account.iter_mut().flat_map(|a| &mut a.shops).filter(|x| x.session == used.session) {
                    x.session.clear();
                }
            });
        }
    }

    pub fn use_account_key(&self, k: &AccountKey) -> Result<Vec<ModelInfo>, String> {
        if let Some(why) = k.blocked() {
            return Err(format!("{why}."));
        }
        let owner = self.owner();
        let shop = self.account().and_then(|a| a.shops.into_iter().find(|s| s.url == k.shop.url && !s.session.is_empty())).ok_or(AccountError::Expired)?;
        let key = self.ports.accounts.reveal(&shop, &k.id).inspect_err(|e| self.forget_expired(&shop, e))?;
        let l = self.check(&connect(SYNAPTIC, key.clone(), &k.base_url, "", "")?)?;
        let mut still = false;
        self.change_secrets(|s| {
            // Pengguna bisa saja keluar atau berganti akun selagi key diperiksa.
            if let Some(x) = s.account.as_mut().filter(|x| x.owner() == owner) {
                still = true;
                (x.key_id, x.key_name, x.base_url) = (k.id.clone(), k.name.clone(), k.base_url.clone());
                s.keys.insert(SYNAPTIC.into(), key);
            }
        })?;
        if !still {
            return Err("Akunnya sudah berganti. Pilih key lagi, ya.".into());
        }
        self.adopt(SYNAPTIC, &l);
        Ok(l)
    }

    /// Keluar dari akun yang aktif. Agent dan obrolannya muncul lagi bila masuk lagi ke akun yang sama.
    pub fn sign_out(self: &Arc<Self>) -> Result<(), String> {
        let a = self.account();
        self.change_secrets(|s| {
            s.account = None;
            s.keys.remove(SYNAPTIC);
        })?;
        self.activate(self.other_accounts().pop())?;
        for s in a.iter().flat_map(|a| &a.shops).filter(|s| !s.session.is_empty()) {
            self.ports.accounts.sign_out(s);
        }
        Ok(())
    }

    // ---------- komputer lain ----------

    /// Komputer yang dipasangkan oleh akun yang sedang aktif.
    pub fn computers(&self) -> Vec<Computer> {
        let owner = self.owner();
        self.secrets.lock().unwrap().computers.iter().filter(|c| c.owner == owner).cloned().collect()
    }

    pub fn add_computer(&self, mut c: Computer) -> Result<(), String> {
        c.owner = self.owner();
        if self.secrets.lock().unwrap().remote_code == c.code {
            return Err("Itu kode komputer ini sendiri. Ketik kode dari komputer yang lain.".into());
        }
        self.change_secrets(|s| {
            s.computers.retain(|x| x.owner != c.owner || x.code != c.code);
            s.computers.push(c);
        })
    }

    pub fn change_computer(&self, code: &str, f: impl FnOnce(&mut Computer)) -> Result<(), String> {
        let owner = self.owner();
        self.change_secrets(|s| {
            if let Some(c) = s.computers.iter_mut().find(|c| c.owner == owner && c.code == code) {
                f(c);
            }
        })
    }

    pub fn remove_computer(&self, code: &str) -> Result<(), String> {
        let owner = self.owner();
        self.change_secrets(|s| s.computers.retain(|c| c.owner != owner || c.code != code))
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

    // ---------- dikendalikan perangkat lain ----------

    /// Kode pasangan, hanya selama kendali dari perangkat lain dinyalakan.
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

    /// Kode baru membuat semua perangkat yang lama terputus.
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
        for a in self.everyone() {
            a.stop();
            a.close_browser();
        }
        self.ports.power.keep_awake(false);
    }
}
