//! Pilihan pengguna dan rahasia yang disimpan terpisah.
use super::account::Account;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, Debug)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub custom_base_url: String,
    pub custom_anthropic: bool,
    pub telegram_enabled: bool,
    pub telegram_owner: Option<i64>,
    pub telegram_bot: String,
    /// Agent yang menjawab lewat bot.
    pub telegram_agent: String,
    /// Boleh dikendalikan dari HP di WiFi yang sama.
    pub remote_enabled: bool,
    pub keep_awake: bool,
    pub browser_hidden: bool,
    pub recent: Vec<PathBuf>,
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Secrets {
    pub keys: BTreeMap<String, String>,
    pub telegram_token: String,
    /// Kode pasangan HP, sekaligus kunci sambungannya.
    pub remote_code: String,
    pub account: Option<Account>,
    /// Kata sandi atau kunci SSH untuk tiap agent di server.
    pub ssh: BTreeMap<String, String>,
}
