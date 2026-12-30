//! Yang disepakati perangkat pengendali dan komputer: isi pesan, kode pasangan, dan jalur terkunci di WiFi yang sama.
pub mod channel;
pub mod client;
pub mod lan;

use serde::{Deserialize, Serialize};

/// Dari pengendali (HP atau komputer lain) ke komputer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ToPc {
    /// Obrolan agent mana yang sedang dibuka di HP. Kosong berarti hanya daftar.
    Watch { agent: String },
    Send { agent: String, text: String },
    Decide { agent: String, id: String, answer: Answer },
    Stop { agent: String },
    NewChat { agent: String },
    /// Membuka obrolan lama. Hanya dikirim ke komputer yang memang memberi daftar obrolan.
    OpenChat { agent: String, id: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Answer {
    Allow,
    AllowAll,
    Deny,
}

/// Dari komputer ke pengendali.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ToPhone {
    State(State),
    /// Balasan singkat untuk permintaan terakhir.
    Note(String),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub agents: Vec<AgentView>,
    pub chat: Option<Chat>,
    #[serde(default)]
    pub machine: Machine,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Machine {
    pub name: String,
    /// macos, windows, atau linux
    pub os: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentView {
    pub id: String,
    pub name: String,
    pub face: usize,
    pub color: usize,
    /// Yang sedang dikerjakan, atau nama folder proyeknya.
    pub line: String,
    /// Alamat server tempatnya bekerja; kosong berarti di perangkat itu sendiri.
    #[serde(default)]
    pub place: String,
    pub busy: bool,
    pub error: Option<String>,
    pub ask: Option<Ask>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ask {
    pub id: String,
    pub title: String,
    pub detail: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Chat {
    pub agent: String,
    pub items: Vec<Item>,
    /// Obrolan yang sedang terbuka dan daftar obrolan agent itu, terbaru di atas.
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub past: Vec<Past>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Past {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub mine: bool,
    pub text: String,
}

/// Kode pasangan 16 huruf dan angka. Kode ini juga menjadi kunci sambungan, jadi harus acak dan rahasia.
#[derive(Clone, PartialEq, Eq)]
pub struct Code(String);

impl Code {
    pub const LEN: usize = 16;

    pub fn parse(t: &str) -> Option<Self> {
        let s: String = t.chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| c.to_ascii_uppercase()).collect();
        (s.len() == Self::LEN && s.chars().all(|c| c.is_ascii_alphanumeric())).then_some(Self(s))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Dibagi empat-empat supaya mudah disalin ke HP.
    pub fn pretty(&self) -> String {
        [&self.0[..4], &self.0[4..8], &self.0[8..12], &self.0[12..]].join("-")
    }

    pub(crate) fn key(&self) -> [u8; 32] {
        let mut k = *b"synaptic-remote-................";
        k[16..].copy_from_slice(self.0.as_bytes());
        k
    }
}
