//! Penyimpanan di folder data aplikasi. Rahasia dipisah dari pengaturan biasa.
use crate::application::ports::{Clock, Store};
use crate::domain::agent::AgentCfg;
use crate::domain::chat::{Entry, Session};
use crate::domain::model;
use crate::domain::settings::{Secrets, Settings};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub struct DiskStore;

fn save<T: Serialize + ?Sized>(name: &str, v: &T) -> Result<(), String> {
    serde_json::to_vec_pretty(v).map_err(std::io::Error::from).and_then(|b| write_private(&home().join(name), &b)).map_err(|e| format!("Tidak bisa menyimpan ke disk: {e}"))
}

impl Store for DiskStore {
    fn settings(&self) -> Settings {
        load("settings.json")
    }
    fn save_settings(&self, s: &Settings) -> Result<(), String> {
        save("settings.json", s)
    }
    fn secrets(&self) -> Secrets {
        load("auth.json")
    }
    fn save_secrets(&self, s: &Secrets) -> Result<(), String> {
        save("auth.json", s)
    }
    fn agents(&self) -> Vec<AgentCfg> {
        load("agents.json")
    }
    fn save_agents(&self, a: &[AgentCfg]) -> Result<(), String> {
        save("agents.json", a)
    }
    fn session(&self, id: &str) -> Option<Session> {
        serde_json::from_slice(&std::fs::read(file(id)?).ok()?).ok()
    }
    fn save_session(&self, s: &Session) -> Result<(), String> {
        let p = file(&s.id).ok_or("id obrolan tidak valid")?;
        serde_json::to_vec(s).map_err(std::io::Error::from).and_then(|b| write_private(&p, &b)).map_err(|e| e.to_string())
    }
    fn sessions(&self, agent: &str) -> Vec<Entry> {
        let mut v: Vec<Entry> = std::fs::read_dir(dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
            .filter(|e: &Entry| e.agent == agent)
            .collect();
        v.sort_by_key(|e| std::cmp::Reverse(e.updated));
        v
    }
    fn delete_session(&self, id: &str) -> bool {
        file(id).is_some_and(|p| std::fs::remove_file(p).is_ok())
    }
    fn borrowed_keys(&self) -> BTreeMap<String, String> {
        pi_keys()
    }
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> u64 {
        now()
    }
    fn code(&self) -> String {
        random_code()
    }
}

static HOME: OnceLock<PathBuf> = OnceLock::new();

/// Dipanggil sekali sebelum apa pun dibaca, oleh sistem yang menentukan sendiri folder data aplikasi.
pub fn set_home(p: PathBuf) {
    let _ = HOME.set(p);
}

pub fn home() -> PathBuf {
    if let Some(p) = HOME.get() {
        return p.clone();
    }
    if let Some(p) = std::env::var_os("SYNAPTIC_HOME") {
        return PathBuf::from(p);
    }
    dirs::config_dir().or_else(dirs::home_dir).unwrap_or_else(|| ".".into()).join("synaptic-code")
}

/// Tulis atomik; berkas hanya bisa dibaca pemiliknya di macOS dan Linux.
pub fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

fn load<T: for<'a> Deserialize<'a> + Default>(name: &str) -> T {
    let p = home().join(name);
    match std::fs::read(&p) {
        Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|_| {
            // Jangan pernah menimpa berkas yang rusak tanpa cadangan.
            let _ = std::fs::copy(&p, p.with_extension("rusak.json"));
            T::default()
        }),
        Err(_) => T::default(),
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn dir() -> PathBuf {
    home().join("sessions")
}

fn file(id: &str) -> Option<PathBuf> {
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then(|| dir().join(format!("{id}.json")))
}

/// Kunci API yang sudah ada di pi (hanya kunci biasa, bukan login langganan).
fn pi_keys() -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Some(h) = dirs::home_dir() else { return out };
    let Ok(b) = std::fs::read(h.join(".pi/agent/auth.json")) else { return out };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&b) else { return out };
    for (id, c) in v.as_object().into_iter().flatten() {
        if c["type"] == "api_key" && model::find(id).is_some() {
            if let Some(k) = c["key"].as_str().filter(|k| !k.is_empty() && !k.starts_with(['$', '!'])) {
                out.insert(id.clone(), k.to_string());
            }
        }
    }
    out
}

pub fn random_code() -> String {
    const A: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    let mut b = [0u8; 8];
    getrandom::fill(&mut b).expect("sumber acak sistem");
    b.iter().map(|x| A[*x as usize % A.len()] as char).collect()
}
