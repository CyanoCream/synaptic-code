//! Tempat agent bekerja: perangkat ini, atau server yang dibuka lewat SSH.
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Default, Debug)]
pub enum Place {
    #[default]
    Local,
    Ssh(Server),
}

impl Place {
    pub fn server(&self) -> Option<&Server> {
        match self {
            Place::Local => None,
            Place::Ssh(s) => Some(s),
        }
    }
}

/// Kata sandinya tidak ada di sini; itu disimpan bersama rahasia lain.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Server {
    pub host: String,
    pub port: u16,
    pub user: String,
    /// Identitas server saat pertama tersambung. Bila berubah, sambungan ditolak.
    pub fingerprint: String,
}

impl Server {
    /// Menerima "1.2.3.4", "nama.com:2222", dan "user@1.2.3.4" seperti yang biasa disalin orang.
    pub fn parse(address: &str, user: &str, port: &str) -> Result<Self, String> {
        let a = address.trim().trim_start_matches("ssh://").trim_start_matches("ssh ").trim().trim_end_matches('/');
        let (u, a) = a.rsplit_once('@').map(|(u, a)| (u, a)).unwrap_or(("", a));
        let (host, p) = match a.strip_prefix('[').and_then(|r| r.split_once(']')) {
            Some((h, rest)) => (h, rest.trim_start_matches(':')),
            None if a.matches(':').count() == 1 => a.split_once(':').unwrap(),
            None => (a, ""),
        };
        if host.is_empty() || host.starts_with('-') || host.contains(|c: char| c.is_whitespace() || c == '/') {
            return Err("Isi IP atau alamat servernya, misalnya 203.0.113.10.".into());
        }
        let port = if p.is_empty() { port.trim() } else { p };
        let port = if port.is_empty() { 22 } else { port.parse().ok().filter(|p| *p > 0).ok_or("Port harus angka 1 sampai 65535. Biasanya 22.")? };
        let user = if user.trim().is_empty() { u } else { user.trim() };
        Ok(Self { host: host.into(), port, user: if user.is_empty() { "root" } else { user }.into(), fingerprint: String::new() })
    }

    pub fn label(&self) -> String {
        let port = if self.port == 22 { String::new() } else { format!(":{}", self.port) };
        format!("{}@{}{port}", self.user, self.host)
    }
}

/// Komputer lain yang dipasangkan dengan kodenya. Kode itu rahasia.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Computer {
    /// Akun yang memasangkan; komputer ini tidak tampil di akun lain.
    pub owner: String,
    /// Nama buatan pengguna, atau nama yang dikirim komputernya.
    pub name: String,
    pub os: String,
    pub code: String,
    /// Kosong berarti dicari sendiri di WiFi.
    pub address: String,
}

/// Isian server pada formulir agent.
#[derive(Clone, Default)]
pub struct ServerForm {
    pub on: bool,
    pub address: String,
    pub port: String,
    pub user: String,
    /// Kata sandi atau isi kunci SSH. Kosong berarti yang tersimpan tidak diganti.
    pub secret: String,
    pub folder: String,
    pub trust: bool,
    /// Kata sandi server ini sudah tersimpan dari agent lain di server yang sama.
    pub known: bool,
}

impl ServerForm {
    pub fn of(p: &Place) -> Self {
        match p.server() {
            Some(s) => Self { on: true, address: s.host.clone(), port: s.port.to_string(), user: s.user.clone(), ..Default::default() },
            None => Self { port: "22".into(), user: "root".into(), ..Default::default() },
        }
    }

    pub fn server(&self) -> Result<Server, String> {
        Server::parse(&self.address, &self.user, &self.port)
    }

    pub fn complete(&self, new: bool) -> bool {
        !self.on || (!self.address.trim().is_empty() && (!new || self.known || !self.secret.is_empty()))
    }

    pub fn changed(&self, old: &Place) -> bool {
        self.trust || !self.secret.is_empty() || old.server().is_some_and(|o| self.server().map_or(true, |n| n.label() != o.label()))
    }
}

/// Yang perlu diketahui AI tentang mesin tempat perintahnya dijalankan.
#[derive(Clone, Debug)]
pub struct Machine {
    pub os: String,
    pub shell: &'static str,
    /// Keterangan tambahan untuk AI, boleh kosong.
    pub note: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_people_paste() {
        let l = |a, u, p| Server::parse(a, u, p).map(|s| s.label());
        assert_eq!(l(" 203.0.113.10 ", "", ""), Ok("root@203.0.113.10".into()));
        assert_eq!(l("ssh budi@vps.id:2222", "", ""), Ok("budi@vps.id:2222".into()));
        assert_eq!(l("budi@vps.id", "sari", "22"), Ok("sari@vps.id".into()));
        assert_eq!(l("::1", "a", "2200"), Ok("a@::1:2200".into()));
        assert!(l("", "", "").is_err() && l("a b", "", "").is_err() && l("a", "", "x").is_err() && l("-oProxy", "", "").is_err());
    }
}
