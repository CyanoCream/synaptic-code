//! Yang dibutuhkan aplikasi dari dunia luar. Pelaksananya ada di `adapters/outbound`.
use crate::domain::account::{Account, AccountError, AccountKey};
use crate::domain::agent::AgentCfg;
use crate::domain::chat::{Entry, Image, Msg, Session};
use crate::domain::model::{Conn, Delta, Failure, ModelInfo, Reply};
use crate::domain::place::{Machine, Server};
use crate::domain::settings::{Secrets, Settings};
use crate::domain::skill::Skill;
use crate::domain::tool::Out;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

pub trait Llm: Send + Sync {
    fn models(&self, c: &Conn) -> Result<Vec<ModelInfo>, String>;
    fn stream(&self, c: &Conn, system: &str, msgs: &[Msg], tools: &[Value], cancel: &AtomicBool, on: &mut dyn FnMut(Delta)) -> Result<Reply, Failure>;
}

pub trait Store: Send + Sync {
    fn settings(&self) -> Settings;
    fn save_settings(&self, s: &Settings) -> Result<(), String>;
    fn secrets(&self) -> Secrets;
    fn save_secrets(&self, s: &Secrets) -> Result<(), String>;
    fn agents(&self) -> Vec<AgentCfg>;
    fn save_agents(&self, a: &[AgentCfg]) -> Result<(), String>;
    fn session(&self, id: &str) -> Option<Session>;
    fn save_session(&self, s: &Session) -> Result<(), String>;
    fn sessions(&self, agent: &str) -> Vec<Entry>;
    fn delete_session(&self, id: &str) -> bool;
    /// Kunci yang sudah ada di pi pada komputer ini.
    fn borrowed_keys(&self) -> BTreeMap<String, String>;
}

pub trait SkillLibrary: Send + Sync {
    fn dirs(&self, cwd: &Path) -> Vec<PathBuf>;
    fn list(&self, cwd: &Path) -> Vec<Skill>;
    fn read(&self, s: &Skill) -> Result<String, String>;
    fn create(&self, name: &str, description: &str, body: &str) -> Result<(), String>;
}

/// Berkas dan terminal tempat agent bekerja.
pub trait Workspace: Send + Sync {
    fn machine(&self) -> Machine;
    /// Memastikan tempat kerjanya bisa dijangkau.
    fn ready(&self) -> Result<(), String>;
    fn default_project(&self) -> PathBuf;
    fn resolve(&self, cwd: &Path, p: &str) -> PathBuf;
    fn inside(&self, p: &Path, dir: &Path) -> bool;
    fn is_dir(&self, p: &Path) -> bool;
    fn create_dir(&self, p: &Path) -> Result<(), String>;
    /// Alamat resmi sebuah folder yang ada.
    fn folder(&self, p: &Path) -> Result<PathBuf, String>;
    /// AGENTS.md atau CLAUDE.md, dari folder terluar ke folder proyek.
    fn instructions(&self, cwd: &Path) -> Vec<(PathBuf, String)>;
    fn image(&self, p: &Path) -> Result<Image, String>;
    fn run(&self, cwd: &Path, name: &str, args: &Value, cancel: &AtomicBool) -> Result<Out, String>;
}

/// Server yang dijangkau lewat SSH.
pub trait Remotes: Send + Sync {
    /// Menyambung untuk pertama kali. Mengembalikan server lengkap dengan identitasnya, dan folder utamanya.
    fn check(&self, s: &Server, secret: &str) -> Result<(Server, PathBuf), String>;
    /// Belum menyambung; sambungan dibuat saat pertama dipakai.
    fn open(&self, s: &Server, secret: &str) -> Arc<dyn Workspace>;
    fn close(&self, s: &Server);
}

/// Awal pesan kesalahan bila jendela browser sudah tidak ada.
pub const BROWSER_GONE: &str = "Browser connection";

pub trait BrowserTab: Send {
    fn visible(&self) -> bool;
    fn open(&mut self, url: &str) -> Result<String, String>;
    fn read(&mut self) -> Result<String, String>;
    fn click(&mut self, r: u64) -> Result<String, String>;
    fn type_text(&mut self, r: u64, text: &str, submit: bool) -> Result<String, String>;
    /// JPEG dalam base64.
    fn screenshot(&mut self) -> Result<String, String>;
    fn close(&mut self);
}

pub trait Browsers: Send + Sync {
    fn available(&self) -> bool;
    /// Tiap agent mendapat profil sendiri, terpisah dari browser pengguna.
    fn launch(&self, agent: &str, visible: bool) -> Result<Box<dyn BrowserTab>, String>;
}

pub trait Power: Send + Sync {
    /// Selalu dipanggil dari satu thread yang sama.
    fn keep_awake(&self, on: bool);
    /// Apakah laptop tetap hidup saat ditutup. None bila tidak diketahui.
    fn lid_stays_on(&self) -> Option<bool>;
    fn set_lid(&self, stay_on: bool) -> Result<(), String>;
}

/// Akun pelanggan di toko SynapticAI.
pub trait Accounts: Send + Sync {
    /// Mengembalikan tanda masuk.
    fn sign_in(&self, shop: &str, email: &str, password: &str, code: &str) -> Result<String, AccountError>;
    fn keys(&self, a: &Account) -> Result<Vec<AccountKey>, AccountError>;
    fn reveal(&self, a: &Account, key_id: &str) -> Result<String, AccountError>;
    fn sign_out(&self, a: &Account);
}

pub trait Bots: Send + Sync {
    /// Memeriksa token dan mengembalikan nama bot.
    fn verify(&self, token: &str) -> Result<String, String>;
}

pub trait Clock: Send + Sync {
    fn now(&self) -> u64;
    /// Kode acak yang aman dan mudah diketik.
    fn code(&self) -> String;
}

pub struct Ports {
    pub llm: Box<dyn Llm>,
    pub store: Box<dyn Store>,
    pub skills: Box<dyn SkillLibrary>,
    pub workspace: Arc<dyn Workspace>,
    pub remotes: Box<dyn Remotes>,
    pub browsers: Box<dyn Browsers>,
    pub power: Box<dyn Power>,
    pub accounts: Box<dyn Accounts>,
    pub bots: Box<dyn Bots>,
    pub clock: Box<dyn Clock>,
}
