//! Agent dikendalikan dari HP lewat WiFi yang sama. Port hanya terbuka selama fitur ini dinyalakan,
//! dan hanya HP yang tahu kodenya yang bisa membaca atau mengirim apa pun.
use crate::application::hub::Hub;
use crate::application::runner::{Agent, Handled};
use crate::domain::agent::{Decision, Origin};
use crate::domain::chat::Role;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use synaptic_remote::channel::Channel;
use synaptic_remote::{AgentView, Answer, Ask, Chat, Code, Item, State, ToPc, ToPhone, lan};

const MAX_PHONES: usize = 8;
/// Obrolan yang ditampilkan di HP: pesan terakhir saja supaya ringan.
const LAST: usize = 40;
const LONG: usize = 20_000;
const HEARTBEAT: Duration = Duration::from_secs(10);

pub fn spawn(hub: &Arc<Hub>) {
    let w = Arc::downgrade(hub);
    std::thread::spawn(move || {
        while let Some(h) = w.upgrade() {
            let code = h.remote_code().and_then(|c| Code::parse(&c));
            drop(h);
            let Some(code) = code else {
                std::thread::sleep(Duration::from_millis(500));
                continue;
            };
            let error = match serve(&w, &code) {
                Ok(()) => String::new(),
                Err(e) => format!("Belum bisa menerima HP: {e}"),
            };
            let failed = !error.is_empty();
            status(&w, |s| (s.address, s.error) = (String::new(), error));
            if failed {
                std::thread::sleep(Duration::from_secs(3));
            }
        }
    });
}

fn status(w: &Weak<Hub>, f: impl FnOnce(&mut crate::application::hub::RemoteStatus)) {
    if let Some(h) = w.upgrade() {
        f(&mut h.remote.lock().unwrap());
        h.wake_ui();
    }
}

/// Mematikan fitur atau mengganti kode langsung memutus semua HP.
fn active(w: &Weak<Hub>, code: &Code) -> bool {
    w.upgrade().and_then(|h| h.remote_code()).as_deref() == Some(code.as_str())
}

fn serve(w: &Weak<Hub>, code: &Code) -> std::io::Result<()> {
    let l = TcpListener::bind((Ipv4Addr::UNSPECIFIED, lan::PORT))?;
    l.set_nonblocking(true)?;
    let (w2, c2) = (w.clone(), code.clone());
    // Bila pencarian otomatis gagal, HP masih bisa memakai alamat yang tampil di Pengaturan.
    let finder = std::thread::spawn(move || lan::answer(|| active(&w2, &c2)));
    let open = Arc::new(AtomicUsize::new(0));
    let mut looked: Option<Instant> = None;
    while active(w, code) {
        if looked.is_none_or(|t| t.elapsed() > HEARTBEAT) {
            looked = Some(Instant::now());
            let a = lan::own_address().map(|a| a.to_string()).unwrap_or_default();
            status(w, |s| (s.address, s.error) = (a, String::new()));
        }
        match l.accept() {
            Ok((tcp, _)) if open.load(SeqCst) < MAX_PHONES => {
                let slot = Slot::new(open.clone());
                let (w, code) = (w.clone(), code.clone());
                std::thread::spawn(move || {
                    let _slot = slot;
                    phone(&w, tcp, &code);
                });
            }
            Ok(_) => {}
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    let _ = finder.join();
    Ok(())
}

struct Slot(Arc<AtomicUsize>);

impl Slot {
    fn new(n: Arc<AtomicUsize>) -> Self {
        n.fetch_add(1, SeqCst);
        Self(n)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}

/// Dihitung di layar selama HP benar-benar tersambung.
struct Seen<'a>(&'a Weak<Hub>);

impl Drop for Seen<'_> {
    fn drop(&mut self) {
        status(self.0, |s| s.phones = s.phones.saturating_sub(1));
    }
}

fn phone(w: &Weak<Hub>, tcp: TcpStream, code: &Code) {
    let Ok(mut line) = Channel::accept(tcp, code) else { return };
    status(w, |s| s.phones += 1);
    let _seen = Seen(w);
    let mut watch = String::new();
    let mut last: Option<(State, Instant)> = None;
    while active(w, code) {
        let Ok(m) = line.poll::<ToPc>() else { return };
        let Some(h) = w.upgrade() else { return };
        if let Some(note) = m.and_then(|m| handle(&h, m, &mut watch)) {
            if line.send(&ToPhone::Note(note)).is_err() {
                return;
            }
        }
        let now = state(&h, &watch);
        drop(h);
        if last.as_ref().is_none_or(|(s, t)| *s != now || t.elapsed() > HEARTBEAT) {
            let m = ToPhone::State(now);
            if line.send(&m).is_err() {
                return;
            }
            let ToPhone::State(now) = m else { return };
            last = Some((now, Instant::now()));
        }
    }
}

fn handle(h: &Arc<Hub>, m: ToPc, watch: &mut String) -> Option<String> {
    let find = |id: &str| h.agent(id);
    let gone = || Some("Agent itu sudah tidak ada.".to_string());
    let note = match m {
        ToPc::Watch { agent } => {
            *watch = agent;
            return None;
        }
        ToPc::Send { agent, text } => {
            let Some(a) = find(&agent) else { return gone() };
            match a.submit(&text, vec![], Origin::Desktop) {
                Ok(Handled::Started) => None,
                Ok(Handled::Queued) => Some("Masuk antrean, dikerjakan setelah tugas sekarang selesai.".into()),
                Ok(Handled::Reply(t)) | Err(t) => Some(t),
            }
        }
        ToPc::Decide { agent, id, answer } => {
            let Some(a) = find(&agent) else { return gone() };
            let d = match answer {
                Answer::Allow => Decision::Allow,
                Answer::AllowAll => Decision::AllowAll,
                Answer::Deny => Decision::Deny,
            };
            (!a.decide(&id, d)).then(|| "Permintaan izin itu sudah tidak berlaku.".into())
        }
        ToPc::Stop { agent } => {
            let Some(a) = find(&agent) else { return gone() };
            a.stop();
            None
        }
        ToPc::NewChat { agent } => {
            let Some(a) = find(&agent) else { return gone() };
            a.new_session().err()
        }
    };
    h.wake_ui();
    note
}

fn state(h: &Hub, watch: &str) -> State {
    let all = h.all();
    let chat = all.iter().find(|a| a.id == watch).map(|a| chat(a));
    State { agents: all.iter().map(|a| view(a)).collect(), chat }
}

fn view(a: &Agent) -> AgentView {
    let s = a.st.lock().unwrap();
    let line = if s.busy { s.step.clone() } else { s.cfg.cwd.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() };
    AgentView {
        id: a.id.clone(),
        name: s.cfg.name.clone(),
        face: s.cfg.face,
        color: s.cfg.color,
        line: if line.is_empty() { "Siap".into() } else { line },
        busy: s.busy,
        error: s.error.clone(),
        ask: s.pending.as_ref().map(|p| Ask { id: p.id.clone(), title: p.title.clone(), detail: cut(&p.detail) }),
    }
}

fn chat(a: &Agent) -> Chat {
    let s = a.st.lock().unwrap();
    let item = |mine, t: &str| (!t.trim().is_empty()).then(|| Item { mine, text: cut(t) });
    let mut items: Vec<Item> = s.session.messages.iter().rev().filter(|m| m.role != Role::Tool).filter_map(|m| item(m.role == Role::User, &m.text())).take(LAST).collect();
    items.reverse();
    items.extend(item(false, &s.live_text));
    Chat { agent: a.id.clone(), items }
}

fn cut(t: &str) -> String {
    match t.char_indices().nth(LONG) {
        Some((i, _)) => format!("{}\n\n(terpotong, lengkapnya ada di komputer)", &t[..i]),
        None => t.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::outbound::store::random_code;

    #[test]
    fn generated_codes_are_valid_and_long_text_is_cut_safely() {
        assert!(Code::parse(&(random_code() + &random_code())).is_some());
        assert!(cut(&"é".repeat(LONG + 1)).ends_with("di komputer)"));
        assert_eq!(cut("halo"), "halo");
    }
}
