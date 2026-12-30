//! Sambungan ke SynapticAI dan modelnya.
use super::chat::Part;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Api {
    Chat,
    Responses,
    Anthropic,
}

/// Satu-satunya penyedia adalah SynapticAI; yang berbeda hanya asal key-nya.
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
}

/// Key dipilih dari akun yang sudah masuk; alamatnya mengikuti toko tempat key dibeli.
pub const SYNAPTIC: &str = "synapticai";
/// Key SynapticAI yang ditempel sendiri, tanpa akun.
pub const OWN_KEY: &str = "synapticai-key";

pub const PRESETS: &[Preset] = &[Preset { id: SYNAPTIC, name: "Akun SynapticAI" }, Preset { id: OWN_KEY, name: "API key SynapticAI" }];

pub fn find(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

#[derive(Clone)]
pub struct Conn {
    pub provider: String,
    pub api: Api,
    pub base: String,
    pub key: String,
    pub model: String,
    pub thinking: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelInfo {
    pub id: String,
    pub context: Option<u64>,
}

#[derive(Default, Debug)]
pub struct Reply {
    pub parts: Vec<Part>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub truncated: bool,
}

pub enum Delta<'a> {
    Text(&'a str),
    Think(&'a str),
}

#[derive(Debug)]
pub enum Failure {
    Cancelled,
    /// Pesan, kode HTTP (0 bila masalah jaringan), dan apakah layak dicoba lagi.
    Api { msg: String, status: u16, retry: bool },
}

pub fn connect(provider: &str, key: String, url: &str, model: &str, thinking: &str) -> Result<Conn, String> {
    let p = find(provider).ok_or("Masuk dulu ke akun SynapticAI atau isi API key di Pengaturan.")?;
    if key.is_empty() || url.is_empty() {
        return Err(if p.id == SYNAPTIC { "Masuk ke akun SynapticAI dulu, lalu pilih key yang mau dipakai." } else { "Isi API key SynapticAI dulu di Pengaturan." }.into());
    }
    Ok(Conn { provider: provider.into(), api: Api::Chat, base: url.trim_end_matches('/').into(), key, model: model.into(), thinking: thinking.into() })
}
