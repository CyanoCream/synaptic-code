//! Menemukan komputer di WiFi yang sama. Jawabannya tidak memuat nama atau data apa pun.
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

pub const PORT: u16 = 47615;
const ASK: &[u8] = b"synaptic-code?1";
const HERE: &[u8] = b"synaptic-code!1";

/// Dipanggil HP: semua komputer yang menjawab dalam waktu singkat.
pub fn find() -> Vec<SocketAddr> {
    let mut out = vec![];
    let Ok(s) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else { return out };
    let _ = s.set_broadcast(true);
    let _ = s.set_read_timeout(Some(Duration::from_millis(200)));
    let begin = Instant::now();
    let mut asked = 0;
    let mut b = [0; 32];
    while begin.elapsed() < Duration::from_millis(1200) {
        // Paket di WiFi bisa hilang, jadi tanya beberapa kali.
        if begin.elapsed() >= Duration::from_millis(300 * asked) {
            asked += 1;
            let _ = s.send_to(ASK, (Ipv4Addr::BROADCAST, PORT));
        }
        if let Ok((n, from)) = s.recv_from(&mut b) {
            let to = SocketAddr::new(from.ip(), PORT);
            if &b[..n] == HERE && !out.contains(&to) {
                out.push(to);
            }
        }
    }
    out
}

/// Dipanggil komputer: menjawab pencarian selama `on` masih true.
pub fn answer(on: impl Fn() -> bool) -> std::io::Result<()> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, PORT))?;
    s.set_read_timeout(Some(Duration::from_millis(500)))?;
    let mut b = [0; 32];
    while on() {
        if let Ok((n, from)) = s.recv_from(&mut b) {
            if &b[..n] == ASK {
                let _ = s.send_to(HERE, from);
            }
        }
    }
    Ok(())
}

/// Alamat komputer ini di jaringan rumah. Tidak ada data yang dikirim.
pub fn own_address() -> Option<IpAddr> {
    let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    s.local_addr().ok().map(|a| a.ip())
}
