//! Pihak yang mengendalikan, di HP maupun di komputer lain: mencari komputernya, menyambung ulang, dan meneruskan perintah pengguna.
use crate::channel::Channel;
use crate::{Code, State, ToPc, ToPhone, lan};
use serde::{Deserialize, Serialize};
use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Pc {
    pub code: String,
    /// Kosong berarti dicari sendiri di WiFi.
    #[serde(default)]
    pub address: String,
}

impl Pc {
    pub fn new(code: &str, address: &str) -> Result<Self, String> {
        let code = Code::parse(code).ok_or("Kodenya 16 huruf dan angka. Lihat di komputer yang mau dikendalikan: Pengaturan, lalu Perangkat.")?;
        Ok(Self { code: code.as_str().into(), address: address.trim().into() })
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Link {
    /// Belum ada komputer yang dipasangkan.
    Unpaired,
    Searching,
    Online,
    /// Terputus beserta alasannya; akan dicoba lagi sendiri.
    Offline(String),
}

pub trait Line: Send {
    fn send(&mut self, m: &ToPc) -> Result<(), String>;
    /// Menunggu sebentar; None bila belum ada kabar.
    fn poll(&mut self) -> Result<Option<ToPhone>, String>;
}

pub trait Network: Send + Sync {
    fn dial(&self, pc: &Pc) -> Result<Box<dyn Line>, String>;
}

pub trait Memory: Send + Sync {
    fn load(&self) -> Option<Pc>;
    fn save(&self, pc: Option<&Pc>) -> Result<(), String>;
}

#[derive(Clone)]
pub struct View {
    pub link: Link,
    pub state: State,
    pub note: Option<String>,
}

pub struct Remote {
    pub view: Mutex<View>,
    pub repaint: OnceLock<Box<dyn Fn() + Send + Sync>>,
    pc: Mutex<Option<Pc>>,
    watch: Mutex<String>,
    out: Sender<ToPc>,
    memory: Box<dyn Memory>,
}

/// Komputer memberi kabar paling lama tiap 10 detik; lebih dari ini berarti terputus.
const SILENCE: Duration = Duration::from_secs(25);

impl Remote {
    pub fn start(net: Box<dyn Network>, memory: Box<dyn Memory>) -> Arc<Self> {
        let pc = memory.load();
        let (out, commands) = channel();
        let link = if pc.is_some() { Link::Searching } else { Link::Unpaired };
        let r = Arc::new(Self { view: Mutex::new(View { link, state: State::default(), note: None }), repaint: OnceLock::new(), pc: Mutex::new(pc), watch: Default::default(), out, memory });
        let w = Arc::downgrade(&r);
        std::thread::spawn(move || {
            while let Some(r) = w.upgrade() {
                r.round(net.as_ref(), &commands);
            }
        });
        r
    }

    pub fn pair(&self, pc: Pc) -> Result<(), String> {
        self.memory.save(Some(&pc))?;
        *self.pc.lock().unwrap() = Some(pc);
        self.show(Link::Searching);
        Ok(())
    }

    pub fn forget(&self) -> Result<(), String> {
        self.memory.save(None)?;
        *self.pc.lock().unwrap() = None;
        self.watch.lock().unwrap().clear();
        *self.view.lock().unwrap() = View { link: Link::Unpaired, state: State::default(), note: None };
        Ok(())
    }

    pub fn open(&self, agent: &str) {
        *self.watch.lock().unwrap() = agent.into();
        self.send(ToPc::Watch { agent: agent.into() });
    }

    pub fn send(&self, m: ToPc) {
        let _ = self.out.send(m);
    }

    fn round(&self, net: &dyn Network, commands: &Receiver<ToPc>) {
        let Some(pc) = self.pc.lock().unwrap().clone() else {
            return std::thread::sleep(Duration::from_millis(200));
        };
        let same = || self.pc.lock().unwrap().as_ref() == Some(&pc);
        let r = net.dial(&pc).and_then(|line| self.talk(line, commands, &same));
        if let (Err(e), true) = (r, same()) {
            self.show(Link::Offline(e));
            let t = Instant::now();
            while same() && t.elapsed() < Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }

    fn talk(&self, mut line: Box<dyn Line>, commands: &Receiver<ToPc>, same: &dyn Fn() -> bool) -> Result<(), String> {
        // Perintah lama dari saat terputus tidak boleh tiba-tiba dijalankan.
        while commands.try_recv().is_ok() {}
        line.send(&ToPc::Watch { agent: self.watch.lock().unwrap().clone() })?;
        let mut heard = Instant::now();
        while same() {
            while let Ok(m) = commands.try_recv() {
                line.send(&m)?;
            }
            match line.poll()? {
                Some(m) => {
                    heard = Instant::now();
                    if !same() {
                        break;
                    }
                    let mut v = self.view.lock().unwrap();
                    v.link = Link::Online;
                    match m {
                        ToPhone::State(s) => v.state = s,
                        ToPhone::Note(t) => v.note = Some(t),
                    }
                    drop(v);
                    self.wake();
                }
                None if heard.elapsed() > SILENCE => return Err("Komputer tidak memberi kabar.".into()),
                None => {}
            }
        }
        Ok(())
    }

    fn show(&self, l: Link) {
        self.view.lock().unwrap().link = l;
        self.wake();
    }

    fn wake(&self) {
        if let Some(f) = self.repaint.get() {
            f();
        }
    }
}

/// Menyambung langsung ke komputer di WiFi yang sama, tanpa server.
pub struct Wifi;

impl Network for Wifi {
    fn dial(&self, pc: &Pc) -> Result<Box<dyn Line>, String> {
        let code = Code::parse(&pc.code).ok_or("Kode tersimpan rusak. Pasangkan ulang.")?;
        let found: Vec<SocketAddr> = if pc.address.is_empty() {
            lan::find()
        } else {
            let a = pc.address.as_str();
            if a.contains(':') { a.to_socket_addrs() } else { (a, lan::PORT).to_socket_addrs() }.map_err(|_| "Alamat komputernya tidak dikenali.")?.collect()
        };
        let mut last = "Komputer belum ditemukan. Pastikan WiFi-nya sama dan Synaptic Code terbuka.".to_string();
        // Bisa ada beberapa komputer di satu WiFi; yang kodenya cocok yang dipakai.
        for to in found {
            match Channel::connect(to, &code) {
                Ok(c) => return Ok(Box::new(Wire(c))),
                Err(e) => last = e,
            }
        }
        Err(last)
    }
}

struct Wire(Channel);

impl Line for Wire {
    fn send(&mut self, m: &ToPc) -> Result<(), String> {
        self.0.send(m)
    }
    fn poll(&mut self) -> Result<Option<ToPhone>, String> {
        self.0.poll()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct World {
        sent: Mutex<Vec<ToPc>>,
        up: Mutex<bool>,
    }
    struct Fake(Arc<World>);

    impl Line for Fake {
        fn send(&mut self, m: &ToPc) -> Result<(), String> {
            self.0.sent.lock().unwrap().push(m.clone());
            Ok(())
        }
        fn poll(&mut self) -> Result<Option<ToPhone>, String> {
            std::thread::sleep(Duration::from_millis(5));
            if *self.0.up.lock().unwrap() { Ok(Some(ToPhone::State(State::default()))) } else { Err("putus".into()) }
        }
    }
    impl Network for Fake {
        fn dial(&self, _: &Pc) -> Result<Box<dyn Line>, String> {
            if *self.0.up.lock().unwrap() { Ok(Box::new(Fake(self.0.clone()))) } else { Err("mati".into()) }
        }
    }
    impl Memory for Fake {
        fn load(&self) -> Option<Pc> {
            None
        }
        fn save(&self, _: Option<&Pc>) -> Result<(), String> {
            Ok(())
        }
    }

    fn until(r: &Remote, f: impl Fn(&Link) -> bool) {
        let t = Instant::now();
        while !f(&r.view.lock().unwrap().link) {
            assert!(t.elapsed() < Duration::from_secs(6));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn old_commands_are_not_replayed_after_a_reconnect() {
        let w = Arc::new(World::default());
        let r = Remote::start(Box::new(Fake(w.clone())), Box::new(Fake(w.clone())));
        assert!(Pc::new("pendek", "").is_err());
        r.pair(Pc::new("abcd-efgh-jkmn-pqrs", "").unwrap()).unwrap();
        until(&r, |l| matches!(l, Link::Offline(_)));
        r.send(ToPc::Send { agent: "syna".into(), text: "hapus".into() });
        *w.up.lock().unwrap() = true;
        until(&r, |l| *l == Link::Online);
        r.open("syna");
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(*w.sent.lock().unwrap(), [ToPc::Watch { agent: String::new() }, ToPc::Watch { agent: "syna".into() }]);
        r.forget().unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(r.view.lock().unwrap().link, Link::Unpaired);
    }
}
