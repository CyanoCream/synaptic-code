//! Menyambung langsung ke komputer di WiFi yang sama, tanpa server.
use crate::application::{Line, Network};
use crate::domain::Pc;
use std::net::{SocketAddr, ToSocketAddrs};
use synaptic_remote::channel::Channel;
use synaptic_remote::{Code, ToPc, ToPhone, lan};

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
