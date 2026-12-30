//! Alur kerja diuji dengan dunia luar tiruan: tanpa jaringan, tanpa disk.
use super::hub::Hub;
use super::ports::*;
use super::runner::Agent;
use crate::domain::account::{AccountError, AccountKey, Opened, Shop};
use crate::domain::agent::{AgentCfg, Decision, Origin};
use crate::domain::chat::{Entry, Image, Msg, Part, Role, Session};
use crate::domain::model::{Conn, Delta, Failure, ModelInfo, OWN_KEY, Reply, SYNAPTIC};
use crate::domain::place::{Computer, Machine, Place, Server};
use crate::domain::settings::{Secrets, Settings};
use crate::domain::skill::Skill;
use crate::domain::tool::Out;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Barrier, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct World {
    secrets: Mutex<Secrets>,
    agents: Mutex<Vec<AgentCfg>>,
    ran: Mutex<Vec<String>>,
    count: AtomicU64,
    /// Bila diisi, dua permintaan AI harus terjadi bersamaan supaya keduanya bisa lanjut.
    meet: Option<Barrier>,
    expired: AtomicBool,
    identity: Mutex<String>,
}

struct Fake(Arc<World>);

impl Llm for Fake {
    fn models(&self, c: &Conn) -> Result<Vec<ModelInfo>, String> {
        Ok(if c.key == "kosong" { vec![] } else { vec![ModelInfo { id: format!("model-{}", c.key), context: None }] })
    }
    /// Pesan pertama: minta menulis berkas. Setelah alat dijawab: selesai.
    fn stream(&self, _: &Conn, _: &str, msgs: &[Msg], _: &[Value], _: &AtomicBool, on: &mut dyn FnMut(Delta)) -> Result<Reply, Failure> {
        let part = match msgs.last().unwrap() {
            m if m.role == Role::Tool => Part::Text { text: if matches!(m.parts[0], Part::ToolResult { is_error: true, .. }) { "batal" } else { "beres" }.into() },
            _ => Part::ToolCall { id: "t1".into(), name: "write".into(), args: json!({"path": "a.txt", "content": "x"}), extra: None },
        };
        if let (Some(b), Part::ToolCall { .. }) = (&self.0.meet, &part) {
            b.wait();
        }
        on(Delta::Text("..."));
        Ok(Reply { parts: vec![part], ..Default::default() })
    }
}

impl Store for Fake {
    fn settings(&self) -> Settings {
        Settings::default()
    }
    fn save_settings(&self, _: &Settings) -> Result<(), String> {
        Ok(())
    }
    fn secrets(&self) -> Secrets {
        self.0.secrets.lock().unwrap().clone()
    }
    fn save_secrets(&self, s: &Secrets) -> Result<(), String> {
        *self.0.secrets.lock().unwrap() = s.clone();
        Ok(())
    }
    fn agents(&self) -> Vec<AgentCfg> {
        self.0.agents.lock().unwrap().clone()
    }
    fn save_agents(&self, _: &[AgentCfg]) -> Result<(), String> {
        Ok(())
    }
    fn session(&self, _: &str) -> Option<Session> {
        None
    }
    fn save_session(&self, _: &Session) -> Result<(), String> {
        Ok(())
    }
    fn sessions(&self, agent: &str) -> Vec<Entry> {
        if agent != "terpakai" {
            return vec![];
        }
        vec![Entry { agent: agent.into(), id: "1".into(), title: "Obrolan".into(), cwd: PathBuf::new(), updated: 1 }]
    }
    fn delete_session(&self, _: &str) -> bool {
        true
    }
}

impl SkillLibrary for Fake {
    fn dirs(&self, _: &Path) -> Vec<PathBuf> {
        vec![]
    }
    fn list(&self, _: &Path) -> Vec<Skill> {
        vec![]
    }
    fn read(&self, _: &Skill) -> Result<String, String> {
        Err("tidak ada".into())
    }
    fn create(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
}

impl Remotes for Fake {
    fn check(&self, s: &Server, secret: &str) -> Result<(Server, PathBuf), String> {
        let now = self.0.identity.lock().unwrap().clone();
        match secret {
            "salah" => Err("ditolak".into()),
            _ if !s.fingerprint.is_empty() && s.fingerprint != now => Err("identitas berubah".into()),
            _ => Ok((Server { fingerprint: now, ..s.clone() }, "/home/budi".into())),
        }
    }
    fn open(&self, s: &Server, secret: &str) -> Arc<dyn Workspace> {
        self.0.ran.lock().unwrap().push(format!("buka {} {secret}", s.label()));
        Arc::new(Fake(self.0.clone()))
    }
    fn close(&self, s: &Server) {
        self.0.ran.lock().unwrap().push(format!("tutup {}", s.label()));
    }
}

impl Workspace for Fake {
    fn machine(&self) -> Machine {
        Machine { os: "linux".into(), shell: "bash", note: String::new() }
    }
    fn ready(&self) -> Result<(), String> {
        Ok(())
    }
    fn default_project(&self) -> PathBuf {
        "/proyek".into()
    }
    fn resolve(&self, cwd: &Path, p: &str) -> PathBuf {
        cwd.join(p)
    }
    fn inside(&self, p: &Path, dir: &Path) -> bool {
        p.starts_with(dir)
    }
    fn is_dir(&self, _: &Path) -> bool {
        true
    }
    fn create_dir(&self, _: &Path) -> Result<(), String> {
        Ok(())
    }
    fn folder(&self, p: &Path) -> Result<PathBuf, String> {
        Ok(p.into())
    }
    fn instructions(&self, _: &Path) -> Vec<(PathBuf, String)> {
        vec![]
    }
    fn image(&self, _: &Path) -> Result<Image, String> {
        Err("tidak ada".into())
    }
    fn run(&self, _: &Path, name: &str, _: &Value, _: &AtomicBool) -> Result<Out, String> {
        self.0.ran.lock().unwrap().push(name.into());
        Ok("ok".to_string().into())
    }
}

impl Browsers for Fake {
    fn available(&self) -> bool {
        false
    }
    fn launch(&self, _: &str, _: bool) -> Result<Box<dyn BrowserTab>, String> {
        Err("tidak ada".into())
    }
}

impl Power for Fake {
    fn keep_awake(&self, _: bool) {}
    fn lid_stays_on(&self) -> Option<bool> {
        None
    }
    fn set_lid(&self, _: bool) -> Result<(), String> {
        Ok(())
    }
}

fn shop(n: &str) -> Shop {
    Shop { url: format!("https://{n}.synapticai.id"), name: n.into(), session: format!("sesi-{n}") }
}

impl Accounts for Fake {
    fn gateway(&self) -> String {
        "https://api.synapticai.id/v1".into()
    }
    fn sign_in(&self, _: &str, password: &str, code: &str) -> Result<Opened, AccountError> {
        match (password, code) {
            ("dua-langkah", "") => Err(AccountError::NeedCode),
            ("salah", _) => Err(AccountError::Other("Email atau kata sandi salah.".into())),
            ("lain", _) => Ok(Opened { shops: vec![shop("lain")], need_code: vec!["terkunci".into()] }),
            _ => Ok(Opened { shops: vec![shop("toko")], ..Default::default() }),
        }
    }
    fn keys(&self, s: &Shop) -> Result<Vec<AccountKey>, AccountError> {
        if self.0.expired.load(SeqCst) && s.name == "toko" {
            return Err(AccountError::Expired);
        }
        let k = |id: &str, state: &str| AccountKey { id: id.into(), name: id.into(), shop: s.clone(), base_url: format!("{}/v1", s.url), active: true, revealable: true, state: state.into(), ..Default::default() };
        Ok(if s.name == "toko" { vec![k("satu", "active"), k("dua", "active"), k("mati", "expired")] } else { vec![k("tiga", "active")] })
    }
    fn reveal(&self, _: &Shop, id: &str) -> Result<String, AccountError> {
        Ok(id.into())
    }
    fn sign_out(&self, _: &Shop) {}
}

impl Bots for Fake {
    fn verify(&self, _: &str) -> Result<String, String> {
        Ok("bot".into())
    }
}

impl Clock for Fake {
    fn now(&self) -> u64 {
        1
    }
    fn code(&self) -> String {
        format!("KODE{}", self.0.count.fetch_add(1, SeqCst))
    }
}

fn hub(w: World) -> (Arc<Hub>, Arc<World>) {
    let w = Arc::new(w);
    let f = || Fake(w.clone());
    let ports = Ports { llm: Box::new(f()), store: Box::new(f()), skills: Box::new(f()), workspace: Arc::new(f()), remotes: Box::new(f()), browsers: Box::new(f()), power: Box::new(f()), accounts: Box::new(f()), bots: Box::new(f()), clock: Box::new(f()) };
    (Hub::new(ports), w)
}

fn add(h: &Arc<Hub>, name: &str) -> Arc<Agent> {
    h.add_agent(AgentCfg { name: name.into(), cwd: h.default_project(), ..Default::default() })
}

fn ready(w: World) -> (Arc<Hub>, Arc<World>) {
    let (h, w) = hub(w);
    h.connect_key("k".into()).unwrap();
    for n in ["satu", "dua"] {
        add(&h, n).set_model(OWN_KEY, "model-k", 0);
    }
    (h, w)
}

fn until(a: &Agent, what: &str, f: impl Fn(&super::runner::State) -> bool) {
    let t = Instant::now();
    while !f(&a.st.lock().unwrap()) {
        assert!(t.elapsed() < Duration::from_secs(5), "menunggu {what} terlalu lama");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn answer(a: &Agent, d: Decision) -> String {
    until(a, "izin", |s| s.pending.is_some());
    let id = a.st.lock().unwrap().pending.clone().unwrap().id;
    assert!(!a.decide("salah", d));
    assert!(a.decide(&id, d));
    until(a, "selesai", |s| !s.busy);
    a.st.lock().unwrap().session.messages.last().unwrap().text()
}

#[test]
fn nothing_changes_without_permission() {
    let (h, w) = ready(World::default());
    let a = h.all()[0].clone();
    a.submit("tulis", vec![], Origin::Desktop).unwrap();
    assert_eq!(answer(&a, Decision::Deny), "batal");
    assert!(w.ran.lock().unwrap().is_empty());
    a.submit("tulis", vec![], Origin::Desktop).unwrap();
    assert_eq!(answer(&a, Decision::Allow), "beres");
    assert_eq!(*w.ran.lock().unwrap(), ["write"]);
}

#[test]
fn two_agents_work_at_the_same_time() {
    let (h, w) = ready(World { meet: Some(Barrier::new(2)), ..Default::default() });
    let (a, b) = (h.all()[0].clone(), h.all()[1].clone());
    a.submit("satu", vec![], Origin::Desktop).unwrap();
    b.submit("dua", vec![], Origin::Telegram).unwrap();
    // Izin yang belum dijawab di satu agent tidak menahan agent lain.
    assert_eq!(answer(&b, Decision::Allow), "beres");
    assert!(a.st.lock().unwrap().busy);
    assert_eq!(answer(&a, Decision::Allow), "beres");
    assert_eq!(w.ran.lock().unwrap().len(), 2);
}

#[test]
fn stop_ends_a_waiting_agent() {
    let (h, w) = ready(World::default());
    let a = h.all()[0].clone();
    a.submit("tulis", vec![], Origin::Desktop).unwrap();
    until(&a, "izin", |s| s.pending.is_some());
    a.stop();
    until(&a, "berhenti", |s| !s.busy);
    assert!(a.st.lock().unwrap().pending.is_none());
    assert!(w.ran.lock().unwrap().is_empty());
}

#[test]
fn account_login_then_choose_a_key() {
    let (h, w) = hub(World::default());
    assert!(h.conn(SYNAPTIC, "", "").is_err());
    assert_eq!(h.sign_in("a@b.c", "dua-langkah", "").unwrap_err(), AccountError::NeedCode);
    assert!(h.sign_in("a@b.c", "salah", "").is_err());
    assert!(h.account().is_none());
    let keys = h.sign_in("a@b.c", "dua-langkah", "123456").unwrap().0;
    assert!(h.use_account_key(&keys[2]).is_err());
    h.use_account_key(&keys[1]).unwrap();
    let c = h.conn(SYNAPTIC, "", "").unwrap();
    assert_eq!((c.base.as_str(), c.key.as_str()), ("https://toko.synapticai.id/v1", "dua"));

    // Ganti key: model yang tidak ada di key baru harus dipilih ulang.
    let a = add(&h, "satu");
    a.set_model(SYNAPTIC, "model-dua", 0);
    h.use_account_key(&keys[0]).unwrap();
    assert!(a.st.lock().unwrap().cfg.model.is_empty());

    // Sesi habis: key tetap bisa dipakai, dan masuk lagi tidak melepasnya.
    w.expired.store(true, SeqCst);
    assert_eq!(h.account_keys().unwrap_err(), AccountError::Expired);
    assert!(!h.account().unwrap().signed());
    assert!(h.conn(SYNAPTIC, "", "").is_ok());
    w.expired.store(false, SeqCst);
    h.sign_in("A@b.c", "benar", "").unwrap();
    assert_eq!(h.conn(SYNAPTIC, "", "").unwrap().key, "satu");

    // Akun lain tidak mewarisi key akun lama, dan kata sandi tidak ikut tersimpan.
    h.sign_in("lain@b.c", "benar", "").unwrap();
    assert!(h.conn(SYNAPTIC, "", "").is_err());
    assert!(!serde_json::to_string(&*w.secrets.lock().unwrap()).unwrap().contains("benar"));

    // Kembali ke akun pertama tanpa kata sandi, dan key-nya masih ada.
    let first = h.other_accounts()[0].owner();
    h.switch_account(&first).unwrap();
    assert_eq!(h.conn(SYNAPTIC, "", "").unwrap().key, "satu");
    // Keluar dari satu akun pindah ke akun lain yang masih masuk, lalu tidak ada lagi.
    h.sign_out().unwrap();
    assert_eq!(h.account().unwrap().email, "lain@b.c");
    assert!(h.conn(SYNAPTIC, "", "").is_err());
    h.sign_out().unwrap();
    assert!(h.account().is_none());
    assert!(!serde_json::to_string(&*w.secrets.lock().unwrap()).unwrap().contains("satu"));
}

#[test]
fn one_email_shows_the_keys_of_every_shop_it_opened() {
    let (h, w) = hub(World::default());
    h.sign_in("a@b.c", "benar", "").unwrap();
    // Toko dengan kata sandi lain menambah akun yang sama, bukan membuat akun baru.
    let (keys, wait) = h.sign_in("a@b.c", "lain", "").unwrap();
    assert_eq!(keys.iter().map(|k| k.id.as_str()).collect::<Vec<_>>(), ["satu", "dua", "mati", "tiga"]);
    assert!(wait == ["terkunci"] && h.other_accounts().is_empty());
    h.use_account_key(&keys[3]).unwrap();
    assert_eq!(h.conn(SYNAPTIC, "", "").unwrap().base, "https://lain.synapticai.id/v1");
    // Satu toko yang sesinya habis tidak menutup toko lainnya.
    w.expired.store(true, SeqCst);
    assert_eq!(h.account_keys().unwrap().len(), 1);
    let a = h.account().unwrap();
    assert!(a.signed() && a.shops[0].session.is_empty());
    assert!(h.use_account_key(&keys[0]).is_err());
}

#[test]
fn a_pasted_key_stays_apart_from_the_account() {
    let (h, _) = ready(World::default());
    let keys = h.sign_in("a@b.c", "benar", "").unwrap().0;
    h.use_account_key(&keys[0]).unwrap();
    let c = h.conn(OWN_KEY, "", "").unwrap();
    assert_eq!((c.base.as_str(), c.key.as_str(), h.conn(SYNAPTIC, "", "").unwrap().key.as_str()), ("https://api.synapticai.id/v1", "k", "satu"));
    h.remove_key().unwrap();
    assert!(!h.has_provider(OWN_KEY) && h.has_provider(SYNAPTIC));
}

#[test]
fn data_from_the_first_version_still_fits() {
    let old = r#"{"account":{"shop":"https://a.id","email":"a@b.c","session":"1"},"others":[{"shop":"https://b.id","email":"A@b.c","session":"2"},{"shop":"https://b.id","email":"x@b.c","session":"3"}]}"#;
    let w = World::default();
    *w.secrets.lock().unwrap() = serde_json::from_str(old).unwrap();
    let c = |id: &str, owner: &str, provider: &str| AgentCfg { id: id.into(), owner: owner.into(), provider: provider.into(), model: "m".into(), ..Default::default() };
    *w.agents.lock().unwrap() = vec![c("satu", "https://a.id|a@b.c", SYNAPTIC), c("dua", "https://b.id|a@b.c", "openrouter")];
    let (h, _) = hub(w);
    assert_eq!((h.account().unwrap().shops.len(), h.other_accounts().len()), (2, 1));
    let models: Vec<_> = h.all().iter().map(|a| a.st.lock().unwrap().cfg.model.clone()).collect();
    assert_eq!(models, ["m", ""]);
}

#[test]
fn accounts_keep_their_agents_and_keys_apart() {
    let (h, _) = hub(World::default());
    let ids = |h: &Hub| h.all().iter().map(|a| a.id.clone()).collect::<Vec<_>>();
    assert!(ids(&h).is_empty(), "aplikasi baru mulai tanpa agent");
    add(&h, "satu");
    let start = ids(&h);
    let keys = h.sign_in("a@b.c", "benar", "").unwrap().0;
    assert_eq!(ids(&h), start, "agent dari sebelum masuk akun ikut ke akun pertama");
    h.use_account_key(&keys[0]).unwrap();
    let mine = h.all()[0].clone();
    mine.set_model(SYNAPTIC, "model-satu", 0);
    h.add_computer(Computer { name: "Kantor".into(), code: "K".into(), ..Default::default() }).unwrap();

    let keys = h.sign_in("lain@b.c", "benar", "").unwrap().0;
    assert!(ids(&h).is_empty(), "akun kedua mulai kosong");
    assert!(h.computers().is_empty() && !h.has_provider(SYNAPTIC));
    h.use_account_key(&keys[1]).unwrap();
    // Agent akun pertama tetap bekerja dengan key-nya sendiri dan modelnya tidak ikut dilepas.
    let cfg = mine.st.lock().unwrap().cfg.clone();
    assert_eq!((h.conn_for(&cfg).unwrap().key.as_str(), cfg.model.as_str()), ("satu", "model-satu"));
    assert_eq!(h.conn(SYNAPTIC, "", "").unwrap().key, "dua");

    let first = h.other_accounts()[0].owner();
    h.switch_account(&first).unwrap();
    assert_eq!((ids(&h), h.computers().len()), (start.clone(), 1));
    h.sign_out().unwrap();
    h.sign_in("a@b.c", "benar", "").unwrap();
    assert_eq!(ids(&h), start, "agent muncul lagi setelah masuk lagi");
    assert!(h.switch_account("tidak ada").is_err());
}

#[test]
fn a_second_agent_on_a_known_server_reuses_its_password() {
    let (h, w) = ready(World::default());
    *w.identity.lock().unwrap() = "asli".into();
    let s = Server::parse("vps.id", "budi", "").unwrap();
    let a = h.add_server_agent(AgentCfg::default(), &s, "rahasia", "").unwrap();
    let like = a.st.lock().unwrap().cfg.clone();
    let b = h.add_server_agent(like.clone(), &s, "", "").unwrap();
    assert_eq!(w.secrets.lock().unwrap().ssh[&b.id], "rahasia");
    // Kata sandi tidak pernah dikirim ke alamat lain, dan identitas server yang berubah tetap ditolak.
    assert!(h.add_server_agent(like.clone(), &Server::parse("lain.id", "budi", "").unwrap(), "", "").is_err());
    *w.identity.lock().unwrap() = "lain".into();
    assert!(h.add_server_agent(like, &s, "", "").is_err());
}

#[test]
fn a_key_that_fails_is_not_saved() {
    let (h, w) = hub(World::default());
    assert!(h.connect_key("kosong".into()).is_err());
    assert!(w.secrets.lock().unwrap().keys.is_empty());
}

#[test]
fn telegram_code_burns_after_five_wrong_guesses() {
    let (h, _) = hub(World::default());
    let first = h.bot.lock().unwrap().code.clone();
    for _ in 0..5 {
        assert!(!h.pair_bot(7, "NGAWUR"));
    }
    assert!(!h.pair_bot(7, &first));
    let now = h.bot.lock().unwrap().code.clone();
    assert!(h.pair_bot(7, &now.to_lowercase()));
    assert_eq!(h.settings.lock().unwrap().telegram_owner, Some(7));
}

#[test]
fn phone_code_exists_only_while_enabled_and_can_be_renewed() {
    let (h, w) = hub(World::default());
    assert_eq!(h.remote_code(), None);
    h.set_remote(true).unwrap();
    let first = h.remote_code().unwrap();
    assert!(!first.is_empty());
    h.set_remote(false).unwrap();
    assert_eq!(h.remote_code(), None);
    h.set_remote(true).unwrap();
    assert_eq!(h.remote_code().unwrap(), first);
    h.renew_remote().unwrap();
    assert_ne!(h.remote_code().unwrap(), first);
    assert_eq!(w.secrets.lock().unwrap().remote_code, h.remote_code().unwrap());
}

#[test]
fn server_agent_works_on_its_server_and_keeps_the_password_apart() {
    let (h, w) = ready(World::default());
    *w.identity.lock().unwrap() = "asli".into();
    let s = Server::parse("vps.id", "budi", "").unwrap();
    assert!(h.add_server_agent(AgentCfg::default(), &s, "salah", "").is_err());
    assert!(h.add_server_agent(AgentCfg::default(), &s, "", "").is_err());
    assert_eq!(h.all().len(), 2);
    let a = h.add_server_agent(AgentCfg { name: "Awan".into(), ..Default::default() }, &s, "rahasia", "web").unwrap();
    let cfg = a.st.lock().unwrap().cfg.clone();
    assert_eq!(cfg.cwd, PathBuf::from("/home/budi/web"));
    assert!(!serde_json::to_string(&cfg).unwrap().contains("rahasia"));
    assert_eq!(cfg.place.server().unwrap().fingerprint, "asli");

    a.set_model(OWN_KEY, "model-k", 0);
    w.ran.lock().unwrap().clear();
    a.submit("tulis", vec![], Origin::Desktop).unwrap();
    assert_eq!(answer(&a, Decision::Allow), "beres");
    let ran = w.ran.lock().unwrap().clone();
    assert!(ran.contains(&"write".into()) && ran.contains(&"buka budi@vps.id rahasia".into()), "{ran:?}");

    // Server yang identitasnya berubah ditolak sampai pengguna menerimanya sendiri.
    *w.identity.lock().unwrap() = "lain".into();
    assert!(h.change_server(&a.id, &s, "", false).is_err());
    h.change_server(&a.id, &s, "", true).unwrap();
    assert!(matches!(&a.st.lock().unwrap().cfg.place, Place::Ssh(s) if s.fingerprint == "lain"));
    h.remove_agent(&a.id);
    assert!(w.secrets.lock().unwrap().ssh.is_empty());
    assert_eq!(w.ran.lock().unwrap().last().unwrap(), "tutup budi@vps.id");
}

/// Arah ketergantungan: adapters -> application -> domain, tidak pernah sebaliknya.
#[test]
fn inner_layers_do_not_know_the_outside() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let outside = ["crate::adapters", "std::fs", "std::net", "std::process", "ureq", "eframe", "egui", "tungstenite", "dirs::home_dir", "rfd::", "synaptic_remote"];
    for (layer, extra) in [("domain", Some("crate::application")), ("application", None)] {
        for f in std::fs::read_dir(root.join(layer)).unwrap().flatten().map(|f| f.path()).filter(|f| !f.ends_with("tests.rs")) {
            let t = std::fs::read_to_string(&f).unwrap();
            for bad in outside.iter().copied().chain(extra) {
                assert!(!t.contains(bad), "{} memakai {bad}", f.display());
            }
        }
    }
}

#[test]
fn unused_samples_from_old_versions_disappear() {
    let w = World::default();
    let c = |id: &str, name: &str, role: &str| AgentCfg { id: id.into(), name: name.into(), role: role.into(), cwd: Fake(Default::default()).default_project(), model: "m".into(), provider: SYNAPTIC.into(), ..Default::default() };
    let (syna, kurir) = (c("syna", "Syna", "Teman ngoding utama"), c("kurir", "Kurir", "Menjawab lewat bot Telegram"));
    let moved = AgentCfg { id: "pindah".into(), cwd: "/proyek/lain".into(), ..syna.clone() };
    let chatted = AgentCfg { id: "terpakai".into(), ..syna.clone() };
    *w.agents.lock().unwrap() = vec![syna, kurir, moved, chatted, c("rani", "Rani", "")];
    let (h, _) = hub(w);
    let ids: Vec<_> = h.all().iter().map(|a| a.id.clone()).collect();
    assert_eq!(ids, ["pindah", "terpakai", "rani"]);
}
