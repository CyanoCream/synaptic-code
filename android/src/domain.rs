//! Komputer yang dipasangkan dan keadaan sambungannya.
use serde::{Deserialize, Serialize};
use synaptic_remote::Code;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Pc {
    pub code: String,
    /// Kosong berarti dicari sendiri di WiFi.
    #[serde(default)]
    pub address: String,
}

impl Pc {
    pub fn new(code: &str, address: &str) -> Result<Self, String> {
        let code = Code::parse(code).ok_or("Kodenya 16 huruf dan angka. Lihat di komputer: Pengaturan, lalu HP.")?;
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
