//! Panggilan ke Bot API Telegram.
use super::http::agent;
use super::store::random_code;
use crate::application::ports::Bots;
use crate::domain::chat::Image;
use base64::Engine as _;
use serde_json::{Value, json};
use std::time::Duration;

pub struct TelegramBots;

impl Bots for TelegramBots {
    fn verify(&self, token: &str) -> Result<String, String> {
        let me = Bot::new(token.trim()).call("getMe", json!({}))?;
        Ok(me["username"].as_str().unwrap_or("bot").to_string())
    }
}

#[derive(Clone)]
pub struct Bot {
    token: String,
}

impl Bot {
    pub fn new(token: &str) -> Self {
        Self { token: token.into() }
    }

    pub fn call(&self, method: &str, body: Value) -> Result<Value, String> {
        let r = agent(60)
            .post(format!("{}/bot{}/{method}", api(), self.token))
            .header("content-type", "application/json")
            .send(body.to_string());
        self.parse(r)
    }

    /// Token ada di dalam URL, jadi jangan pernah ikut tampil di pesan kesalahan.
    fn parse(&self, r: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Value, String> {
        let mut r = r.map_err(|e| format!("Telegram tidak bisa dihubungi: {e}").replace(&self.token, "***"))?;
        let v: Value = serde_json::from_str(&r.body_mut().read_to_string().unwrap_or_default()).unwrap_or(Value::Null);
        if v["ok"] == true {
            return Ok(v["result"].clone());
        }
        if let Some(s) = v["parameters"]["retry_after"].as_u64() {
            std::thread::sleep(Duration::from_secs(s.min(30)));
        }
        Err(match r.status().as_u16() {
            401 | 404 => "Token bot salah. Salin lagi dari BotFather.".into(),
            409 => "Bot ini sedang dipakai aplikasi lain. Satu bot hanya untuk satu aplikasi.".into(),
            _ => format!("Telegram menolak: {}", v["description"].as_str().unwrap_or("tidak diketahui")),
        })
    }

    pub fn say(&self, chat: i64, text: &str) {
        for part in chunks(text, 3900) {
            let b = json!({"chat_id": chat, "text": part, "link_preview_options": {"is_disabled": true}});
            if self.call("sendMessage", b.clone()).is_err() {
                std::thread::sleep(Duration::from_secs(1));
                let _ = self.call("sendMessage", b);
            }
        }
    }

    pub fn photo(&self, chat: i64, jpeg: &[u8]) -> Result<(), String> {
        let b = random_code();
        let mut body = format!("--{b}\r\nContent-Disposition: form-data; name=\"chat_id\"\r\n\r\n{chat}\r\n--{b}\r\nContent-Disposition: form-data; name=\"photo\"; filename=\"layar.jpg\"\r\nContent-Type: image/jpeg\r\n\r\n").into_bytes();
        body.extend_from_slice(jpeg);
        body.extend_from_slice(format!("\r\n--{b}--\r\n").as_bytes());
        let r = agent(60).post(format!("{}/bot{}/sendPhoto", api(), self.token)).header("content-type", format!("multipart/form-data; boundary={b}")).send(&body[..]);
        self.parse(r).map(|_| ())
    }

    pub fn download(&self, file_id: &str) -> Result<Image, String> {
        let f = self.call("getFile", json!({"file_id": file_id}))?;
        let p = f["file_path"].as_str().ok_or("Foto tidak bisa diambil.")?;
        let mut r = agent(60).get(format!("{}/file/bot{}/{p}", api(), self.token)).call().map_err(|_| "Foto tidak bisa diambil.")?;
        let b = r.body_mut().with_config().limit(5 << 20).read_to_vec().map_err(|_| "Foto terlalu besar.")?;
        Ok(Image { mime: "image/jpeg".into(), data: base64::engine::general_purpose::STANDARD.encode(b) })
    }
}

fn api() -> String {
    // Bisa diarahkan ke server tiruan saat pengujian.
    std::env::var("SYNAPTIC_TELEGRAM_API").unwrap_or_else(|_| "https://api.telegram.org".into())
}

fn chunks(t: &str, max: usize) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut n = 0;
    for l in t.split_inclusive('\n') {
        // Telegram menghitung panjang dalam satuan UTF-16.
        let w: usize = l.chars().map(char::len_utf16).sum();
        if n + w > max && n > 0 {
            out.push(std::mem::take(&mut cur));
            n = 0;
        }
        for c in l.chars() {
            if n + c.len_utf16() > max {
                out.push(std::mem::take(&mut cur));
                n = 0;
            }
            cur.push(c);
            n += c.len_utf16();
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out.retain(|x| !x.trim().is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_text_is_split() {
        let t = format!("{}\n{}", "a".repeat(3000), "😀".repeat(3000));
        let c = chunks(&t, 3900);
        assert!(c.iter().all(|x| x.encode_utf16().count() <= 3900));
        assert_eq!(c.concat(), t);
    }
}
