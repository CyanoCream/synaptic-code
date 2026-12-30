//! Satu agent dikendalikan dari bot Telegram. Tertutup untuk semua orang kecuali pemilik yang sudah dipasangkan.
use crate::adapters::outbound::telegram::Bot;
use crate::application::hub::Hub;
use crate::application::runner::{Agent, Handled};
use crate::domain::agent::{Decision, Event, Origin};
use base64::Engine as _;
use serde_json::{Value, json};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

pub fn spawn(hub: &Arc<Hub>) {
    let (tx, rx) = mpsc::channel();
    *hub.sink.lock().unwrap() = Some(tx);
    let w = Arc::downgrade(hub);
    std::thread::spawn(move || deliver(w, rx));
    let w = Arc::downgrade(hub);
    std::thread::spawn(move || {
        let mut offset = 0i64;
        let mut current = String::new();
        while let Some(h) = w.upgrade() {
            let token = h.bot_token();
            if !h.settings.lock().unwrap().telegram_enabled || token.is_empty() {
                h.bot.lock().unwrap().online = false;
                drop(h);
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
            let bot = Bot::new(&token);
            if current != token {
                offset = 0;
                current = token;
                let _ = bot.call("setMyCommands", json!({"commands": [
                    {"command": "status", "description": "Keadaan agent"}, {"command": "stop", "description": "Hentikan pekerjaan"},
                    {"command": "new", "description": "Obrolan baru"}, {"command": "model", "description": "Lihat atau ganti model"},
                    {"command": "skill", "description": "Lihat skill"}, {"command": "project", "description": "Lihat atau ganti folder"},
                    {"command": "compact", "description": "Ringkas obrolan"}, {"command": "layar", "description": "Foto layar browser agent"},
                    {"command": "help", "description": "Bantuan"}]}));
            }
            match bot.call("getUpdates", json!({"offset": offset, "timeout": 20, "allowed_updates": ["message", "callback_query"]})) {
                Ok(v) => {
                    set_status(&h, true, "");
                    for u in v.as_array().into_iter().flatten() {
                        offset = u["update_id"].as_i64().unwrap_or(offset) + 1;
                        handle(&h, &bot, u);
                    }
                }
                Err(e) => {
                    set_status(&h, false, &e);
                    drop(h);
                    std::thread::sleep(Duration::from_secs(4));
                }
            }
        }
    });
}

fn set_status(h: &Hub, online: bool, error: &str) {
    let mut s = h.bot.lock().unwrap();
    let changed = s.online != online || s.error != error;
    s.online = online;
    s.error = error.into();
    drop(s);
    if changed {
        h.wake_ui();
    }
}

fn agent(h: &Hub) -> Option<Arc<Agent>> {
    let id = h.settings.lock().unwrap().telegram_agent.clone();
    h.agent(&id)
}

fn handle(h: &Arc<Hub>, bot: &Bot, u: &Value) {
    let owner = h.settings.lock().unwrap().telegram_owner;
    let q = &u["callback_query"];
    if !q.is_null() {
        let from = q["from"]["id"].as_i64();
        if owner.is_none() || from != owner {
            return;
        }
        let (d, id) = q["data"].as_str().unwrap_or("").split_once(':').unwrap_or(("", ""));
        let (dec, label) = match d {
            "y" => (Decision::Allow, "Diizinkan"),
            "a" => (Decision::AllowAll, "Semua diizinkan untuk tugas ini"),
            _ => (Decision::Deny, "Ditolak"),
        };
        let ok = agent(h).is_some_and(|a| a.decide(id, dec));
        let label = if ok { label } else { "Permintaan ini sudah tidak berlaku" };
        let _ = bot.call("answerCallbackQuery", json!({"callback_query_id": q["id"], "text": label}));
        let text = format!("{}\n\n{label}", q["message"]["text"].as_str().unwrap_or(""));
        let _ = bot.call("editMessageText", json!({"chat_id": q["message"]["chat"]["id"], "message_id": q["message"]["message_id"], "text": text}));
        return;
    }
    let m = &u["message"];
    let (Some(chat), Some(from)) = (m["chat"]["id"].as_i64(), m["from"]["id"].as_i64()) else { return };
    if m["chat"]["type"] != "private" {
        return;
    }
    let text = m["text"].as_str().or(m["caption"].as_str()).unwrap_or("").trim().to_string();
    let Some(owner) = owner else {
        return pair(h, bot, chat, from, &text);
    };
    // Orang lain tidak mendapat balasan apa pun.
    if from != owner {
        return;
    }
    let Some(a) = agent(h) else { return bot.say(chat, "Belum ada agent untuk bot ini. Pilih di aplikasi, Pengaturan, Telegram.") };
    // Bila pesan ditujukan ke /perintah@namabot, buang nama botnya.
    let text = match text.split_once('@') {
        Some((c, r)) if c.starts_with('/') && !c.contains(' ') => format!("{c}{}", r.find(' ').map(|i| &r[i..]).unwrap_or("")),
        _ => text,
    };
    match text.as_str() {
        "/start" => return bot.say(chat, "Halo! Tulis saja tugasnya, aku kerjakan di komputermu. Ketik /help untuk daftar perintah."),
        "/layar" => {
            match a.browser_shot().and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).map_err(|e| e.to_string())).and_then(|j| bot.photo(chat, &j)) {
                Ok(()) => {}
                Err(e) => bot.say(chat, &e),
            }
            return;
        }
        _ => {}
    }
    let mut images = vec![];
    if let Some(p) = m["photo"].as_array().and_then(|p| p.last()) {
        match bot.download(p["file_id"].as_str().unwrap_or("")) {
            Ok(i) => images.push(i),
            Err(e) => return bot.say(chat, &e),
        }
    } else if text.is_empty() {
        return bot.say(chat, "Saat ini aku hanya bisa menerima teks dan foto.");
    }
    match a.submit(&text, images, Origin::Telegram) {
        Ok(Handled::Reply(t)) => bot.say(chat, &t),
        Ok(Handled::Queued) => bot.say(chat, "Masuk antrean, kukerjakan setelah tugas sekarang selesai."),
        Ok(Handled::Started) => {}
        Err(e) => bot.say(chat, &e),
    }
    h.wake_ui();
}

fn pair(h: &Hub, bot: &Bot, chat: i64, from: i64, text: &str) {
    let given = text.trim_start_matches("/start").trim_start_matches("/pair");
    if h.pair_bot(from, given) {
        bot.say(chat, "Terhubung. Hanya kamu yang bisa memakai bot ini. Tulis tugas pertamamu, atau /help.");
    } else {
        bot.say(chat, "Kirim kode yang tampil di aplikasi Synaptic Code, Pengaturan, Telegram.");
    }
    h.wake_ui();
}

/// Meneruskan kabar dari agent ke Telegram: satu pesan kemajuan yang diperbarui, lalu jawabannya.
fn deliver(w: std::sync::Weak<Hub>, rx: mpsc::Receiver<Event>) {
    let mut progress: Option<i64> = None;
    let mut next = String::new();
    let mut shown = String::new();
    let mut last = Instant::now();
    let mut working = false;
    loop {
        let ev = match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(e) => Some(e),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(_) => return,
        };
        let Some(h) = w.upgrade() else { return };
        let bot = Bot::new(&h.bot_token());
        // Di chat pribadi, id chat sama dengan id pengguna.
        let Some(chat) = h.settings.lock().unwrap().telegram_owner else { continue };
        drop(h);
        match ev {
            Some(Event::Step(s)) => {
                if !working {
                    last = Instant::now() - Duration::from_secs(9);
                    let _ = bot.call("sendChatAction", json!({"chat_id": chat, "action": "typing"}));
                }
                working = true;
                if s != "Berpikir" {
                    next = s;
                }
            }
            Some(Event::Text(t)) => {
                clear(&bot, chat, &mut progress);
                shown.clear();
                bot.say(chat, &t);
            }
            Some(Event::Ask(p)) => {
                clear(&bot, chat, &mut progress);
                let mut d: String = p.detail.chars().take(1500).collect();
                if d.len() < p.detail.len() {
                    d.push_str("\n...(terpotong, lengkapnya ada di aplikasi)");
                }
                let kb = json!({"inline_keyboard": [[{"text": "Izinkan", "callback_data": format!("y:{}", p.id)}, {"text": "Tolak", "callback_data": format!("n:{}", p.id)}], [{"text": "Izinkan semua untuk tugas ini", "callback_data": format!("a:{}", p.id)}]]});
                let _ = bot.call("sendMessage", json!({"chat_id": chat, "text": format!("Butuh izin: {}\n\n{d}", p.title), "reply_markup": kb}));
                working = false;
            }
            Some(Event::Finished(t)) => {
                clear(&bot, chat, &mut progress);
                if let Some(t) = t {
                    bot.say(chat, &t);
                }
                working = false;
                next.clear();
                shown.clear();
            }
            None => {}
        }
        if working && next != shown && last.elapsed() > Duration::from_secs(3) {
            last = Instant::now();
            shown = next.clone();
            let t = format!("{shown}...");
            match progress {
                Some(id) => {
                    let _ = bot.call("editMessageText", json!({"chat_id": chat, "message_id": id, "text": t}));
                }
                None => progress = bot.call("sendMessage", json!({"chat_id": chat, "text": t, "disable_notification": true})).ok().and_then(|m| m["message_id"].as_i64()),
            }
        }
    }
}

fn clear(bot: &Bot, chat: i64, p: &mut Option<i64>) {
    if let Some(id) = p.take() {
        let _ = bot.call("deleteMessage", json!({"chat_id": chat, "message_id": id}));
    }
}
