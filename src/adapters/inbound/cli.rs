//! Mode tanpa jendela: server yang dikendalikan dari Telegram, atau satu tugas lalu keluar.
use crate::application::hub::Hub;
use crate::application::runner::Handled;
use crate::domain::agent::{Decision, Origin};
use crate::domain::chat::Role;
use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

/// Tulis ke layar terminal tanpa ikut mati kalau penerimanya sudah ditutup.
fn say(t: &str) {
    let mut o = std::io::stdout();
    let _ = writeln!(o, "{t}").and_then(|_| o.flush());
}

pub fn headless(hub: &Arc<Hub>) {
    say("Synaptic Code berjalan tanpa jendela. Tekan Ctrl+C untuk berhenti.");
    let mut last = String::new();
    loop {
        let (s, t) = (hub.settings.lock().unwrap().clone(), hub.bot.lock().unwrap().clone());
        let line = if !s.telegram_enabled {
            "Telegram belum aktif. Isi SYNAPTIC_TELEGRAM_TOKEN atau atur dulu lewat aplikasi.".to_string()
        } else if !t.online {
            format!("Menghubungkan ke Telegram... {}", t.error)
        } else if s.telegram_owner.is_none() {
            format!("Kirim kode ini ke bot untuk memasangkan: {}", t.code)
        } else {
            "Telegram terhubung.".into()
        };
        if line != last {
            say(&line);
            last = line;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

pub fn one_shot(hub: &Arc<Hub>, prompt: &str, id: Option<String>, yes: bool) -> i32 {
    let Some(a) = id.map(|i| hub.agent(&i)).unwrap_or_else(|| hub.all().first().cloned()) else {
        eprintln!("Agent tidak ditemukan.");
        return 2;
    };
    match a.submit(prompt, vec![], Origin::Desktop) {
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
        Ok(Handled::Reply(t)) => {
            say(&t);
            return 0;
        }
        Ok(_) => {}
    }
    let mut step = String::new();
    loop {
        std::thread::sleep(Duration::from_millis(50));
        let s = a.st.lock().unwrap();
        if s.step != step && !s.step.is_empty() {
            step = s.step.clone();
            eprintln!("  {step}");
        }
        if let Some(p) = s.pending.clone() {
            drop(s);
            if !yes {
                eprintln!("Ditolak karena tanpa --yes: {}", p.title);
            }
            a.decide(&p.id, if yes { Decision::Allow } else { Decision::Deny });
            continue;
        }
        if !s.busy {
            if let Some(m) = s.session.messages.iter().rev().find(|m| m.role == Role::Assistant) {
                say(&m.text());
            }
            let code = if let Some(e) = &s.error {
                eprintln!("{e}");
                1
            } else {
                0
            };
            drop(s);
            hub.shutdown();
            return code;
        }
    }
}
