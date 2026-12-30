//! Akun pelanggan SynapticAI: toko tempat akun terdaftar dan key yang dimilikinya.
use serde::{Deserialize, Serialize};

const ROOT: &str = "synapticai.id";

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Account {
    /// Alamat toko, misalnya https://nama.synapticai.id
    pub shop: String,
    pub email: String,
    /// Tanda masuk dari situs. Kata sandi tidak pernah disimpan. Kosong berarti harus masuk lagi.
    pub session: String,
    pub key_id: String,
    pub key_name: String,
    pub base_url: String,
    /// Hanya terisi selama akun ini tidak aktif.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub key: String,
}

impl Account {
    /// Penanda pemilik agent dan obrolan. Akun yang sama tetap dikenali setelah keluar lalu masuk lagi.
    pub fn owner(&self) -> String {
        format!("{}|{}", self.shop, self.email.to_lowercase())
    }

    pub fn shop_name(&self) -> &str {
        self.shop.split("://").last().unwrap_or("")
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccountKey {
    pub id: String,
    pub name: String,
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

/// Menerima "nama-toko", "nama-toko.synapticai.id", domain sendiri, atau alamat lengkap yang disalin dari browser.
pub fn shop_url(input: &str) -> Result<String, String> {
    let t = input.trim().to_lowercase();
    let (scheme, rest) = t.split_once("://").unwrap_or(("https", &t));
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let name = host.split(':').next().unwrap_or("");
    let ok = !name.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'));
    if !ok {
        return Err("Isi alamat toko tempat kamu membeli key, misalnya nama-toko.synapticai.id".into());
    }
    let local = name == "localhost" || name.ends_with(".localhost") || name == "127.0.0.1";
    if local {
        return Ok(format!("http://{host}"));
    }
    if scheme != "https" {
        return Err("Alamat toko harus memakai https supaya kata sandimu aman.".into());
    }
    if [ROOT.to_string(), format!("www.{ROOT}"), format!("reseller.{ROOT}"), format!("dashboard.{ROOT}"), format!("admin.{ROOT}")].iter().any(|x| x == name) {
        return Err("Itu halaman untuk pemilik toko. Pakai alamat toko tempat kamu membeli key, misalnya nama-toko.synapticai.id".into());
    }
    Ok(if name.contains('.') { format!("https://{host}") } else { format!("https://{name}.{ROOT}") })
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
    fn shop_address_accepts_what_people_type() {
        for t in ["toko-a", "toko-a.synapticai.id", " https://Toko-A.synapticai.id/login?x=1 "] {
            assert_eq!(shop_url(t).unwrap(), "https://toko-a.synapticai.id");
        }
        assert_eq!(shop_url("ai.contoh.com").unwrap(), "https://ai.contoh.com");
        assert_eq!(shop_url("http://127.0.0.1:9000/").unwrap(), "http://127.0.0.1:9000");
        for t in ["", "synapticai.id", "http://toko.synapticai.id", "a@b.com", "https://x@evil.com"] {
            assert!(shop_url(t).is_err(), "{t}");
        }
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
