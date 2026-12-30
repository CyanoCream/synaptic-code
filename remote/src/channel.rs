//! Sambungan TCP yang dikunci dengan Noise (NNpsk0). Tanpa kode yang sama, tidak ada satu pesan pun yang bisa dibaca atau dikirim.
use super::Code;
use serde::{Serialize, de::DeserializeOwned};
use snow::{Builder, HandshakeState, TransportState};
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

const PATTERN: &str = "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s";
const CHUNK: usize = 60_000;
const MAX: usize = 8 * 1024 * 1024;
const PATIENCE: Duration = Duration::from_secs(5);
/// Lama `poll` menunggu bila belum ada pesan.
const TICK: Duration = Duration::from_millis(150);

pub struct Channel {
    tcp: TcpStream,
    noise: TransportState,
    raw: Vec<u8>,
    part: Vec<u8>,
}

impl Channel {
    /// Dipanggil HP.
    pub fn connect(to: SocketAddr, code: &Code) -> Result<Self, String> {
        let mut tcp = TcpStream::connect_timeout(&to, PATIENCE).map_err(|_| "Komputer tidak menjawab. Pastikan Synaptic Code terbuka di sana.")?;
        prepare(&tcp)?;
        let mut hs = start(code, true)?;
        shake_out(&mut tcp, &mut hs)?;
        shake_in(&mut tcp, &mut hs).map_err(|_| "Kodenya tidak cocok dengan komputer ini.")?;
        Self::ready(tcp, hs)
    }

    /// Dipanggil komputer untuk setiap sambungan masuk.
    pub fn accept(mut tcp: TcpStream, code: &Code) -> Result<Self, String> {
        prepare(&tcp)?;
        let mut hs = start(code, false)?;
        shake_in(&mut tcp, &mut hs)?;
        shake_out(&mut tcp, &mut hs)?;
        Self::ready(tcp, hs)
    }

    fn ready(tcp: TcpStream, hs: HandshakeState) -> Result<Self, String> {
        tcp.set_read_timeout(Some(TICK)).map_err(text)?;
        Ok(Self { tcp, noise: hs.into_transport_mode().map_err(text)?, raw: vec![], part: vec![] })
    }

    pub fn send<T: Serialize>(&mut self, m: &T) -> Result<(), String> {
        let all = serde_json::to_vec(m).map_err(text)?;
        if all.len() > MAX {
            return Err("Pesan terlalu besar.".into());
        }
        let n = all.chunks(CHUNK).count();
        let mut out = vec![0; CHUNK + 64];
        for (i, c) in all.chunks(CHUNK).enumerate() {
            // Byte pertama menandai apakah pesannya masih bersambung.
            let mut plain = vec![(i + 1 < n) as u8];
            plain.extend_from_slice(c);
            let len = self.noise.write_message(&plain, &mut out).map_err(text)?;
            write_frame(&mut self.tcp, &out[..len])?;
        }
        Ok(())
    }

    /// None berarti belum ada pesan utuh. Err berarti sambungannya sudah tidak bisa dipakai.
    pub fn poll<T: DeserializeOwned>(&mut self) -> Result<Option<T>, String> {
        let mut buf = [0; 16 * 1024];
        loop {
            while let Some(f) = self.frame() {
                let mut plain = vec![0; f.len()];
                let n = self.noise.read_message(&f, &mut plain).map_err(text)?;
                let (more, body) = plain[..n].split_first().ok_or("Pesan kosong.")?;
                self.part.extend_from_slice(body);
                if self.part.len() > MAX {
                    return Err("Pesan terlalu besar.".into());
                }
                if *more == 0 {
                    return serde_json::from_slice(&std::mem::take(&mut self.part)).map(Some).map_err(|_| "Versi aplikasi di HP dan komputer berbeda. Perbarui keduanya.".into());
                }
            }
            match self.tcp.read(&mut buf) {
                Ok(0) => return Err("Sambungan ditutup.".into()),
                Ok(n) => self.raw.extend_from_slice(&buf[..n]),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Ok(None),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(text(e)),
            }
        }
    }

    fn frame(&mut self) -> Option<Vec<u8>> {
        let n = u16::from_be_bytes([*self.raw.first()?, *self.raw.get(1)?]) as usize;
        if self.raw.len() < 2 + n {
            return None;
        }
        let f = self.raw[2..2 + n].to_vec();
        self.raw.drain(..2 + n);
        Some(f)
    }
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn start(code: &Code, phone: bool) -> Result<HandshakeState, String> {
    let key = code.key();
    let b = Builder::new(PATTERN.parse().map_err(text)?).psk(0, &key).map_err(text)?;
    if phone { b.build_initiator() } else { b.build_responder() }.map_err(text)
}

fn prepare(t: &TcpStream) -> Result<(), String> {
    t.set_nonblocking(false).map_err(text)?;
    t.set_nodelay(true).map_err(text)?;
    t.set_write_timeout(Some(PATIENCE)).map_err(text)?;
    t.set_read_timeout(Some(PATIENCE)).map_err(text)
}

fn write_frame(t: &mut TcpStream, b: &[u8]) -> Result<(), String> {
    let mut f = (b.len() as u16).to_be_bytes().to_vec();
    f.extend_from_slice(b);
    t.write_all(&f).map_err(text)
}

fn shake_out(t: &mut TcpStream, hs: &mut HandshakeState) -> Result<(), String> {
    let mut b = [0; 256];
    let n = hs.write_message(&[], &mut b).map_err(text)?;
    write_frame(t, &b[..n])
}

fn shake_in(t: &mut TcpStream, hs: &mut HandshakeState) -> Result<(), String> {
    let mut len = [0; 2];
    t.read_exact(&mut len).map_err(text)?;
    let n = u16::from_be_bytes(len) as usize;
    if n > 256 {
        return Err("Bukan Synaptic Code.".into());
    }
    let mut f = vec![0; n];
    t.read_exact(&mut f).map_err(text)?;
    hs.read_message(&f, &mut [0; 256]).map_err(text).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Item, ToPc, ToPhone};
    use std::net::TcpListener;

    fn code(t: &str) -> Code {
        Code::parse(t).unwrap()
    }

    fn pair(phone: &str) -> (Result<Channel, String>, Result<Channel, String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = l.local_addr().unwrap();
        let pc = std::thread::spawn(move || Channel::accept(l.accept().unwrap().0, &code("ABCD-EFGH-JKMN-PQRS")));
        let phone = Channel::connect(to, &code(phone));
        (phone, pc.join().unwrap())
    }

    fn wait<T: DeserializeOwned>(c: &mut Channel) -> T {
        (0..40).find_map(|_| c.poll().unwrap()).unwrap()
    }

    #[test]
    fn same_code_talks_both_ways() {
        let (phone, pc) = pair("abcd efgh jkmn pqrs");
        let (mut phone, mut pc) = (phone.unwrap(), pc.unwrap());
        assert_eq!(pc.poll::<ToPc>(), Ok(None));
        let m = ToPc::Send { agent: "syna".into(), text: "halo".into() };
        phone.send(&m).unwrap();
        assert_eq!(wait::<ToPc>(&mut pc), m);
        // Lebih besar dari satu potongan.
        let big = ToPhone::State(crate::State { chat: Some(crate::Chat { agent: "syna".into(), items: vec![Item { mine: false, text: "é".repeat(200_000) }], ..Default::default() }), ..Default::default() });
        let sent = big.clone();
        let t = std::thread::spawn(move || pc.send(&sent).unwrap());
        assert_eq!(wait::<ToPhone>(&mut phone), big);
        t.join().unwrap();
    }

    #[test]
    fn another_code_gets_nothing() {
        let (phone, pc) = pair("ABCD-EFGH-JKMN-PQRT");
        assert!(phone.is_err() && pc.is_err());
        assert!(Code::parse("ABCD").is_none() && Code::parse("ABCD-EFGH-JKMN-PQR!").is_none());
    }
}
