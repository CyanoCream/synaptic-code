//! Agent dikendalikan dari HP lewat WiFi yang sama. Port hanya terbuka selama fitur ini dinyalakan,
//! dan hanya HP yang tahu kodenya yang bisa membaca atau mengirim apa pun.
use crate::application::hub::Hub;
use crate::adapters::outbound::panel::{handle, state};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use synaptic_remote::channel::Channel;
use synaptic_remote::{Code, State, ToPc, ToPhone, lan};

const MAX_PHONES: usize = 8;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::outbound::store::random_code;

    #[test]
    fn generated_codes_are_valid() {
        assert!(Code::parse(&(random_code() + &random_code())).is_some());
    }
}
