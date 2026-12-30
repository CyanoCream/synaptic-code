//! Akun pelanggan SynapticAI, lewat situsnya.
use super::http::agent;
use crate::application::ports::Accounts;
use crate::domain::account::{AccountError, AccountKey, Opened, Shop};
use serde_json::{Value, json};

pub struct SynapticAccounts {
    /// Situs utama: tempat masuk tanpa menyebut toko.
    site: String,
    gateway: String,
}

impl Default for SynapticAccounts {
    fn default() -> Self {
        // Uji layar memakai toko tiruan. Aplikasi yang dibagikan selalu memakai alamat asli.
        match std::env::var("SYNAPTIC_TEST_SHOP") {
            Ok(t) if cfg!(debug_assertions) => Self { gateway: format!("{t}/v1"), site: t },
            _ => Self { site: "https://synapticai.id".into(), gateway: "https://api.synapticai.id/v1".into() },
        }
    }
}

type Answer = (u16, Value);

/// `session` kosong berarti belum masuk. Pengalihan tidak diikuti supaya kata sandi tidak terkirim ke alamat lain.
fn call(shop: &str, session: &str, path: &str, body: Option<Value>) -> Result<Answer, AccountError> {
    let a = agent(30);
    let url = format!("{shop}/api{path}");
    let cookie = format!("ra_session={session}");
    let r = match body {
        // Situs menolak permintaan tanpa Origin yang cocok.
        Some(b) => {
            let r = a.post(&url).config().max_redirects(0).max_redirects_will_error(false).build().header("origin", shop).header("content-type", "application/json");
            let r = if session.is_empty() { r } else { r.header("cookie", &cookie) };
            r.send(b.to_string())
        }
        None => a.get(&url).config().max_redirects(0).max_redirects_will_error(false).build().header("cookie", &cookie).call(),
    };
    let mut r = r.map_err(|e| AccountError::Other(format!("SynapticAI tidak bisa dihubungi. Cek internetnya. ({e})")))?;
    let code = r.status().as_u16();
    if (300..400).contains(&code) {
        return Err(AccountError::Other("Alamat toko ini sedang dialihkan. Coba lagi nanti.".into()));
    }
    let v = serde_json::from_str(&r.body_mut().read_to_string().unwrap_or_default()).unwrap_or(Value::Null);
    Ok((code, v))
}

fn refused((code, v): &Answer) -> AccountError {
    let msg = v["message"].as_str().unwrap_or("");
    AccountError::Other(match (v["code"].as_str().unwrap_or(""), *code) {
        ("totp_needed", _) => return AccountError::NeedCode,
        ("not_revealable", _) => "Isi key ini tidak tersimpan di toko. Buat ulang key-nya di situs, lalu pilih lagi.".into(),
        ("invalid_credentials", _) => "Email atau kata sandi salah. Pakai akun pembeli, bukan akun pemilik toko.".into(),
        _ if !msg.is_empty() => msg.into(),
        (_, 429) => "Terlalu banyak percobaan. Tunggu beberapa menit.".into(),
        (_, c) => format!("SynapticAI sedang bermasalah (kode {c}). Coba lagi nanti."),
    })
}

/// Untuk permintaan setelah masuk: 401 berarti sesinya habis.
fn signed(s: &Shop, path: &str, body: Option<Value>) -> Result<Value, AccountError> {
    let r = call(&s.url, &s.session, path, body)?;
    match r.0 {
        200..=299 => Ok(r.1),
        401 => Err(AccountError::Expired),
        _ => Err(refused(&r)),
    }
}

fn key(shop: &Shop, v: &Value) -> Option<AccountKey> {
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let name = ["label", "productName", "planName", "keyPrefix"].iter().map(|k| s(k)).find(|t| !t.trim().is_empty()).unwrap_or("Key".into());
    Some(AccountKey {
        id: v["id"].as_str().map(str::to_string).or_else(|| v["id"].as_i64().map(|n| n.to_string()))?,
        name,
        shop: shop.clone(),
        prefix: s("keyPrefix"),
        base_url: Some(s("baseUrl")).filter(|u| !u.is_empty()).unwrap_or(format!("{}/v1", shop.url)),
        active: v["isActive"] == true && v["heldByShop"] != true,
        revealable: v["revealable"] == true,
        credit_usd: v["creditUsd"].as_f64(),
        token_cap: v["tokenCap"].as_i64(),
        used_token: v["usedToken"].as_i64(),
        state: s("state"),
    })
}

impl Accounts for SynapticAccounts {
    fn gateway(&self) -> String {
        self.gateway.clone()
    }

    fn sign_in(&self, email: &str, password: &str, code: &str) -> Result<Opened, AccountError> {
        let r = call(&self.site, "", "/auth/app-login", Some(json!({"email": email, "password": password, "code": code})))?;
        if !(200..300).contains(&r.0) {
            return Err(refused(&r));
        }
        let list = |k: &str| r.1[k].as_array().cloned().unwrap_or_default();
        let s = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
        // Tanda masuk hanya boleh dikirim lewat sambungan yang aman.
        let safe = |x: &Shop| !x.session.is_empty() && (x.url.starts_with("https://") || !self.site.starts_with("https://"));
        let shops: Vec<_> = list("accounts").iter().map(|v| Shop { url: s(v, "shopUrl"), name: s(v, "shopName"), session: s(v, "token") }).filter(safe).collect();
        if shops.is_empty() {
            return Err(AccountError::Other("Jawaban dari SynapticAI tidak bisa dibaca. Coba lagi nanti.".into()));
        }
        Ok(Opened { shops, need_code: list("needCode").iter().filter_map(|v| Some(v.as_str()?.to_string())).collect() })
    }

    fn keys(&self, a: &Shop) -> Result<Vec<AccountKey>, AccountError> {
        let mut out = vec![];
        for page in 1..=20 {
            let v = signed(a, &format!("/customer/keys?limit=100&page={page}"), None)?;
            let items = v["items"].as_array().ok_or(AccountError::Other("Daftar key dari toko tidak bisa dibaca.".into()))?;
            out.extend(items.iter().filter_map(|v| key(a, v)));
            if items.is_empty() || page * 100 >= v["total"].as_i64().unwrap_or(0) {
                break;
            }
        }
        Ok(out)
    }

    fn reveal(&self, a: &Shop, id: &str) -> Result<String, AccountError> {
        if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(AccountError::Other("Key tidak dikenal.".into()));
        }
        let v = signed(a, &format!("/customer/keys/{id}/reveal"), Some(json!({})))?;
        v["keyValue"].as_str().filter(|k| !k.is_empty()).map(str::to_string).ok_or(AccountError::Other("Toko tidak mengirim isi key.".into()))
    }

    fn sign_out(&self, a: &Shop) {
        let _ = signed(a, "/auth/logout", Some(json!({})));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    /// Toko tiruan: menjawab satu permintaan per sambungan dan mengembalikan yang diterimanya.
    fn shop(answers: Vec<(&'static str, &'static str)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let me = url.clone();
        let t = std::thread::spawn(move || {
            answers
                .into_iter()
                .map(|(head, body)| {
                    let (mut s, _) = l.accept().unwrap();
                    let mut r = BufReader::new(s.try_clone().unwrap());
                    let (mut got, mut n) = (String::new(), 0);
                    loop {
                        let mut line = String::new();
                        r.read_line(&mut line).unwrap();
                        if let Some(v) = line.to_lowercase().strip_prefix("content-length:") {
                            n = v.trim().parse().unwrap();
                        }
                        if line.trim().is_empty() {
                            break;
                        }
                        got += &line;
                    }
                    let body = body.replace("SITUS", &me);
                    let mut b = vec![0; n];
                    r.read_exact(&mut b).unwrap();
                    write!(s, "HTTP/1.1 {head}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
                    got + &String::from_utf8(b).unwrap()
                })
                .collect()
        });
        (url, t)
    }

    #[test]
    fn signs_in_lists_and_reveals() {
        let (url, t) = shop(vec![
            ("401 Unauthorized", r#"{"code":"totp_needed","message":"kode"}"#),
            ("200 OK", r#"{"accounts":[{"token":"abc","email":"a@b.c","shop":"satu","shopName":"Toko Satu","shopUrl":"SITUS"},{"token":"","shopUrl":"SITUS"}],"needCode":["Toko Dua"]}"#),
            ("200 OK", r#"{"items":[{"id":"k1","label":"Kerja","kind":"router","keyPrefix":"sk-syn-1","revealable":true,"isActive":true,"creditUsd":4.5,"state":"active"}],"total":1}"#),
            ("200 OK", r#"{"keyValue":"sk-syn-rahasia"}"#),
            ("401 Unauthorized", r#"{"code":"unauthorized","message":"x"}"#),
            ("307 Temporary Redirect\r\nlocation: https://baru.contoh.com/", ""),
        ]);
        let s = SynapticAccounts { site: url.clone(), gateway: String::new() };
        assert_eq!(s.sign_in("a@b.c", "pw", ""), Err(AccountError::NeedCode));
        let o = s.sign_in("a@b.c", "pw", "123456").unwrap();
        assert_eq!((o.shops.len(), o.shops[0].name.as_str(), o.need_code), (1, "Toko Satu", vec!["Toko Dua".to_string()]));
        let a = o.shops[0].clone();
        let k = s.keys(&a).unwrap();
        assert_eq!((k.len(), k[0].name.as_str(), k[0].base_url.clone(), k[0].blocked()), (1, "Kerja", format!("{url}/v1"), None));
        assert_eq!(s.reveal(&a, "k1").unwrap(), "sk-syn-rahasia");
        assert_eq!(s.keys(&a), Err(AccountError::Expired));
        // Kata sandi tidak boleh ikut terbawa ke alamat lain.
        assert!(matches!(s.sign_in("a@b.c", "pw", ""), Err(AccountError::Other(m)) if m.contains("dialihkan")));
        let got = t.join().unwrap();
        assert!(got[1].starts_with("POST /api/auth/app-login") && got[1].contains(&format!("origin: {url}")) && got[1].contains("123456"));
        assert!(got[2].contains("cookie: ra_session=abc"));
        assert!(got[3].starts_with("POST /api/customer/keys/k1/reveal"));
    }
}
