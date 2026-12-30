//! Pilihan pengguna dan rahasia yang disimpan terpisah.
use super::account::{Account, upgrade_owner};
use super::place::Computer;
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
    /// Nama komputer ini saat dilihat dari perangkat lain. Kosong berarti nama dari sistem.
    pub device_name: String,
    /// Nama buatan pengguna untuk server SSH.
    pub server_names: BTreeMap<String, String>,
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Secrets {
    pub keys: BTreeMap<String, String>,
    pub telegram_token: String,
    /// Kode pasangan perangkat lain, sekaligus kunci sambungannya.
    pub remote_code: String,
    /// Akun yang sedang aktif. Key-nya ada di `keys`.
    pub account: Option<Account>,
    /// Akun lain yang juga sudah masuk, lengkap dengan key masing-masing.
    pub others: Vec<Account>,
    /// Komputer lain yang boleh dikendalikan dari sini.
    pub computers: Vec<Computer>,
    /// Kata sandi atau kunci SSH untuk tiap agent di server.
    pub ssh: BTreeMap<String, String>,
}

impl Secrets {
    /// Menyesuaikan simpanan dari versi lama: akun dengan email yang sama di beberapa toko menjadi satu.
    pub fn upgrade(&mut self) {
        self.account.iter_mut().chain(&mut self.others).for_each(Account::upgrade);
        for a in std::mem::take(&mut self.others) {
            match self.account.iter_mut().chain(&mut self.others).find(|x| x.owner() == a.owner()) {
                Some(x) => drop(x.add(a.shops)),
                None => self.others.push(a),
            }
        }
        self.computers.iter_mut().for_each(|c| upgrade_owner(&mut c.owner));
    }
}
