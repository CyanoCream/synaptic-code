//! Akun pelanggan SynapticAI. Satu email bisa terdaftar di beberapa toko, dan semuanya tampil sebagai satu akun.
use serde::{Deserialize, Serialize};

/// Toko tempat akun ini sudah dibuka dengan kata sandinya.
#[derive(Clone, Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Shop {
    /// Misalnya https://nama.synapticai.id
    pub url: String,
    pub name: String,
    /// Tanda masuk dari situs. Kata sandi tidak pernah disimpan. Kosong berarti harus masuk lagi.
    pub session: String,
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Account {
    pub email: String,
    pub shops: Vec<Shop>,
    pub key_id: String,
    pub key_name: String,
    pub base_url: String,
    /// Hanya terisi selama akun ini tidak aktif.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// Dari versi 0.2.0, yang mengenal satu toko saja per akun.
    #[serde(rename = "shop", skip_serializing)]
    old_shop: String,
    #[serde(rename = "session", skip_serializing)]
    old_session: String,
}

/// Hasil masuk: toko yang terbuka, dan nama toko yang masih minta kode 6 angka.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Opened {
    pub shops: Vec<Shop>,
    pub need_code: Vec<String>,
}

impl Account {
    pub fn new(email: &str, shops: Vec<Shop>) -> Self {
        Self { email: email.into(), shops, ..Default::default() }
    }

    /// Penanda pemilik agent dan obrolan. Akun yang sama tetap dikenali setelah keluar lalu masuk lagi.
    pub fn owner(&self) -> String {
        self.email.to_lowercase()
    }

    pub fn signed(&self) -> bool {
        self.shops.iter().any(|s| !s.session.is_empty())
    }

    pub fn shop_names(&self) -> String {
        self.shops.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")
    }

    /// Menambah atau memperbarui toko. Hasilnya sesi lama yang sudah diganti.
    pub fn add(&mut self, shops: Vec<Shop>) -> Vec<Shop> {
        let mut old = vec![];
        for s in shops {
            match self.shops.iter_mut().find(|x| x.url == s.url) {
                Some(x) if x.session != s.session => old.push(std::mem::replace(x, s)),
                Some(_) => {}
                None => self.shops.push(s),
            }
        }
        old.retain(|s| !s.session.is_empty());
        old
    }

    pub fn upgrade(&mut self) {
        let (url, session) = (std::mem::take(&mut self.old_shop), std::mem::take(&mut self.old_session));
        if !url.is_empty() && self.shops.is_empty() {
            let name = url.split("://").last().unwrap_or("").to_string();
            self.shops.push(Shop { url, name, session });
        }
    }
}

/// Penanda pemilik dari versi 0.2.0 berbentuk "alamat toko|email".
pub fn upgrade_owner(o: &mut String) {
    if let Some((_, email)) = o.rsplit_once('|') {
        *o = email.into();
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccountKey {
    pub id: String,
    pub name: String,
    /// Toko tempat key ini dibeli.
    pub shop: Shop,
    pub prefix: String,
    pub base_url: String,
    pub active: bool,
    pub revealable: bool,
    pub credit_usd: Option<f64>,
    pub token_cap: Option<i64>,
    pub used_token: Option<i64>,
    /// active, disabled, expired, exhausted
    pub state: String,
}

#[derive(Debug, PartialEq)]
pub enum AccountError {
    /// Akun memakai verifikasi dua langkah: minta kode 6 angka.
    NeedCode,
    /// Tanda masuk sudah tidak berlaku.
    Expired,
    Other(String),
}

impl From<AccountError> for String {
    fn from(e: AccountError) -> Self {
        match e {
            AccountError::NeedCode => "Masukkan kode 6 angka dari aplikasi autentikator.".into(),
            AccountError::Expired => "Sesi akunmu sudah berakhir. Masuk lagi, ya.".into(),
            AccountError::Other(t) => t,
        }
    }
}

impl AccountKey {
    /// Alasan key tidak bisa dipakai; None berarti siap.
    pub fn blocked(&self) -> Option<&'static str> {
        match self.state.as_str() {
            "expired" => Some("Masa berlaku habis"),
            "exhausted" => Some("Kuota habis"),
            _ if !self.active || self.state == "disabled" => Some("Dinonaktifkan"),
            _ if !self.revealable => Some("Isi key tidak tersimpan di toko. Buat ulang key ini di situs dulu"),
            _ => None,
        }
    }

    pub fn quota(&self) -> String {
        if let Some(c) = self.credit_usd {
            return format!("Sisa ${c:.2}");
        }
        self.left().map(|l| format!("Sisa {}% token", (l * 100.0).round())).unwrap_or_default()
    }

    /// Bagian token yang tersisa, 0 sampai 1. Kredit dolar tidak punya batas atas, jadi tidak punya bagian.
    pub fn left(&self) -> Option<f32> {
        let cap = self.token_cap.filter(|c| *c > 0 && self.credit_usd.is_none())?;
        Some(((cap - self.used_token.unwrap_or(0).max(0)).max(0) as f64 / cap as f64) as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shop_is_added_or_renewed() {
        let s = |u: &str, t: &str| Shop { url: u.into(), name: u.into(), session: t.into() };
        let mut a = Account::new("A@b.c", vec![s("satu", "1")]);
        assert_eq!(a.add(vec![s("satu", "2"), s("dua", "3")]), [s("satu", "1")]);
        assert_eq!((a.owner().as_str(), a.shops.len(), a.add(vec![s("dua", "3")]).len()), ("a@b.c", 2, 0));
    }

    #[test]
    fn accounts_from_the_first_version_still_open() {
        let mut a: Account = serde_json::from_str(r#"{"shop":"https://toko.synapticai.id","email":"a@b.c","session":"tok","key_id":"k"}"#).unwrap();
        a.upgrade();
        assert_eq!(a.shops, [Shop { url: "https://toko.synapticai.id".into(), name: "toko.synapticai.id".into(), session: "tok".into() }]);
        let mut o = "https://toko.synapticai.id|a@b.c".to_string();
        upgrade_owner(&mut o);
        assert_eq!(o, a.owner());
    }

    #[test]
    fn unusable_keys_explain_why() {
        let k = AccountKey { active: true, revealable: true, state: "active".into(), token_cap: Some(200), used_token: Some(50), ..Default::default() };
        assert_eq!((k.blocked(), k.quota().as_str()), (None, "Sisa 75% token"));
        assert_eq!((k.left(), AccountKey { credit_usd: Some(4.5), ..k.clone() }.left()), (Some(0.75), None));
        assert!(AccountKey { state: "expired".into(), ..k.clone() }.blocked().is_some());
        assert!(AccountKey { revealable: false, ..k.clone() }.blocked().is_some());
        assert!(AccountKey { active: false, ..k }.blocked().is_some());
    }
}
