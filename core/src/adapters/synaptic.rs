//! Akun pelanggan di toko SynapticAI, memakai jalur yang sama dengan halaman login situsnya.
use super::http::agent;
use crate::application::ports::Accounts;
use crate::domain::account::{Account, AccountError, AccountKey};
use serde_json::{Value, json};

pub struct SynapticAccounts;

const COOKIE: &str = "ra_session=";

type Answer = (u16, Option<String>, Value);

/// `session` kosong berarti belum masuk. Pengalihan tidak diikuti supaya kata sandi tidak terkirim ke alamat lain.
fn call(shop: &str, session: &str, path: &str, body: Option<Value>) -> Result<Answer, AccountError> {
    let a = agent(30);
    let url = format!("{shop}/api{path}");
    let cookie = format!("{COOKIE}{session}");
    let r = match body {
        // Situs menolak permintaan tanpa Origin yang cocok.
        Some(b) => {
            let r = a.post(&url).config().max_redirects(0).max_redirects_will_error(false).build().header("origin", shop).header("content-type", "application/json");
            let r = if session.is_empty() { r } else { r.header("cookie", &cookie) };
            r.send(b.to_string())
        }
        None => a.get(&url).config().max_redirects(0).max_redirects_will_error(false).build().header("cookie", &cookie).call(),
    };
    let mut r = r.map_err(|e| AccountError::Other(format!("Toko tidak bisa dihubungi. Cek internet dan alamat tokonya. ({e})")))?;
    let code = r.status().as_u16();
    if (300..400).contains(&code) {
        let to = r.headers().get("location").and_then(|h| h.to_str().ok()).unwrap_or("alamat lain");
        return Err(AccountError::Other(format!("Toko ini pindah ke {to}. Pakai alamat itu.")));
    }
    let token = r.headers().get_all("set-cookie").iter().filter_map(|h| h.to_str().ok()?.strip_prefix(COOKIE)?.split(';').next().map(str::to_string)).find(|t| !t.is_empty());
    let v = serde_json::from_str(&r.body_mut().read_to_string().unwrap_or_default()).unwrap_or(Value::Null);
    Ok((code, token, v))
}

fn refused((code, _, v): &Answer) -> AccountError {
    let msg = v["message"].as_str().unwrap_or("");
    AccountError::Other(match (v["code"].as_str().unwrap_or(""), *code) {
        ("totp_needed", _) => return AccountError::NeedCode,
        ("not_revealable", _) => "Isi key ini tidak tersimpan di toko. Buat ulang key-nya di situs, lalu pilih lagi.".into(),
        _ if !msg.is_empty() => msg.into(),
        (_, 404) => "Toko tidak ditemukan. Cek lagi alamatnya.".into(),
        (_, 429) => "Terlalu banyak percobaan. Tunggu beberapa menit.".into(),
        (_, c) => format!("Toko sedang bermasalah (kode {c}). Coba lagi nanti."),
    })
}

/// Untuk permintaan setelah masuk: 401 berarti sesinya habis.
fn signed(a: &Account, path: &str, body: Option<Value>) -> Result<Value, AccountError> {
    let r = call(&a.shop, &a.session, path, body)?;
    match r.0 {
        200..=299 => Ok(r.2),
        401 => Err(AccountError::Expired),
        _ => Err(refused(&r)),
    }
}

fn key(v: &Value) -> Option<AccountKey> {
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let name = ["label", "productName", "planName", "keyPrefix"].iter().map(|k| s(k)).find(|t| !t.trim().is_empty()).unwrap_or("Key".into());
    Some(AccountKey {
        id: v["id"].as_str().map(str::to_string).or_else(|| v["id"].as_i64().map(|n| n.to_string()))?,
        name,
        prefix: s("keyPrefix"),
        base_url: s("baseUrl"),
        active: v["isActive"] == true && v["heldByShop"] != true,
        revealable: v["revealable"] == true,
        credit_usd: v["creditUsd"].as_f64(),
        token_cap: v["tokenCap"].as_i64(),
        used_token: v["usedToken"].as_i64(),
        state: s("state"),
    })
}

impl Accounts for SynapticAccounts {
    fn sign_in(&self, shop: &str, email: &str, password: &str, code: &str) -> Result<String, AccountError> {
        let r = call(shop, "", "/auth/login", Some(json!({"email": email, "password": password, "code": code})))?;
        match (&r.1, r.0) {
            (Some(t), 200..=299) => Ok(t.clone()),
            (None, 200..=299) => Err(AccountError::Other("Alamat itu bukan toko SynapticAI.".into())),
            _ => Err(refused(&r)),
        }
    }

    fn keys(&self, a: &Account) -> Result<Vec<AccountKey>, AccountError> {
        let mut out = vec![];
        for page in 1..=20 {
            let v = signed(a, &format!("/customer/keys?limit=100&page={page}"), None)?;
            let items = v["items"].as_array().ok_or(AccountError::Other("Daftar key dari toko tidak bisa dibaca.".into()))?;
            out.extend(items.iter().filter_map(key));
            if items.is_empty() || page * 100 >= v["total"].as_i64().unwrap_or(0) {
                break;
            }
        }
        for k in out.iter_mut().filter(|k| k.base_url.is_empty()) {
            k.base_url = format!("{}/v1", a.shop);
        }
        Ok(out)
    }

    fn reveal(&self, a: &Account, id: &str) -> Result<String, AccountError> {
        if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(AccountError::Other("Key tidak dikenal.".into()));
        }
        let v = signed(a, &format!("/customer/keys/{id}/reveal"), Some(json!({})))?;
        v["keyValue"].as_str().filter(|k| !k.is_empty()).map(str::to_string).ok_or(AccountError::Other("Toko tidak mengirim isi key.".into()))
    }

    fn sign_out(&self, a: &Account) {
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
            ("200 OK\r\nset-cookie: lain=1\r\nset-cookie: ra_session=abc; Path=/; HttpOnly", r#"{"user":{}}"#),
            ("200 OK", r#"{"items":[{"id":"k1","label":"Kerja","kind":"router","keyPrefix":"sk-syn-1","revealable":true,"isActive":true,"creditUsd":4.5,"state":"active"}],"total":1}"#),
            ("200 OK", r#"{"keyValue":"sk-syn-rahasia"}"#),
            ("401 Unauthorized", r#"{"code":"unauthorized","message":"x"}"#),
            ("307 Temporary Redirect\r\nlocation: https://baru.contoh.com/", ""),
        ]);
        let s = SynapticAccounts;
        assert_eq!(s.sign_in(&url, "a@b.c", "pw", ""), Err(AccountError::NeedCode));
        let session = s.sign_in(&url, "a@b.c", "pw", "123456").unwrap();
        let a = Account { shop: url.clone(), session, ..Default::default() };
        let k = s.keys(&a).unwrap();
        assert_eq!((k.len(), k[0].name.as_str(), k[0].base_url.clone(), k[0].blocked()), (1, "Kerja", format!("{url}/v1"), None));
        assert_eq!(s.reveal(&a, "k1").unwrap(), "sk-syn-rahasia");
        assert_eq!(s.keys(&a), Err(AccountError::Expired));
        // Kata sandi tidak boleh ikut terbawa ke alamat lain.
        assert!(matches!(s.sign_in(&url, "a@b.c", "pw", ""), Err(AccountError::Other(m)) if m.contains("baru.contoh.com")));
        let got = t.join().unwrap();
        assert!(got[1].starts_with("POST /api/auth/login") && got[1].contains(&format!("origin: {url}")) && got[1].contains("123456"));
        assert!(got[2].contains("cookie: ra_session=abc"));
        assert!(got[3].starts_with("POST /api/customer/keys/k1/reveal"));
    }
}
