//! Penyedia AI yang dikenal, model, dan sambungan ke sana.
use super::chat::Part;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Api {
    Chat,
    Responses,
    Anthropic,
}

pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub base: &'static str,
    pub api: Api,
    /// Halaman untuk membuat kunci API.
    pub key_url: &'static str,
    pub note: &'static str,
}

const fn p(id: &'static str, name: &'static str, base: &'static str, api: Api, key_url: &'static str, note: &'static str) -> Preset {
    Preset { id, name, base, api, key_url, note }
}

/// Penyedia ini memakai login akun; alamatnya mengikuti toko tempat akun terdaftar.
pub const SYNAPTIC: &str = "synapticai";

// Alamat mengikuti katalog penyedia pi 1.12.0.
pub const PRESETS: &[Preset] = &[
    p(SYNAPTIC, "SynapticAI", "", Api::Chat, "https://synapticai.id", "Masuk dengan akunmu, tanpa menyalin kunci"),
    p("openrouter", "OpenRouter", "https://openrouter.ai/api/v1", Api::Chat, "https://openrouter.ai/keys", "Satu kunci untuk banyak model"),
    p("sumopod", "SumoPod AI", "https://ai.sumopod.com/v1", Api::Chat, "https://ai.sumopod.com", "Penyedia Indonesia, banyak model"),
    p("anthropic", "Anthropic (Claude)", "https://api.anthropic.com", Api::Anthropic, "https://platform.claude.com/settings/keys", "Model Claude"),
    p("openai", "OpenAI (GPT)", "https://api.openai.com/v1", Api::Responses, "https://platform.openai.com/api-keys", "Model GPT"),
    p("google", "Google Gemini", "https://generativelanguage.googleapis.com/v1beta/openai", Api::Chat, "https://aistudio.google.com/apikey", "Model Gemini"),
    p("deepseek", "DeepSeek", "https://api.deepseek.com", Api::Chat, "https://platform.deepseek.com/api_keys", "Model DeepSeek"),
    p("groq", "Groq", "https://api.groq.com/openai/v1", Api::Chat, "https://console.groq.com/keys", "Respons sangat cepat"),
    p("xai", "xAI (Grok)", "https://api.x.ai/v1", Api::Responses, "https://console.x.ai", "Model Grok"),
    p("mistral", "Mistral", "https://api.mistral.ai/v1", Api::Chat, "https://console.mistral.ai/api-keys", "Model Mistral"),
    p("moonshotai", "Moonshot (Kimi)", "https://api.moonshot.ai/v1", Api::Chat, "https://platform.moonshot.ai/console/api-keys", "Model Kimi"),
    p("kimi-coding", "Kimi Coding", "https://api.kimi.com/coding/v1", Api::Chat, "https://www.kimi.com/code", "Paket coding Kimi"),
    p("zai", "Z.AI (GLM)", "https://api.z.ai/api/coding/paas/v4", Api::Chat, "https://z.ai/manage-apikey/apikey-list", "Paket coding GLM"),
    p("minimax", "MiniMax", "https://api.minimax.io/anthropic", Api::Anthropic, "https://platform.minimax.io", "Model MiniMax"),
    p("together", "Together AI", "https://api.together.ai/v1", Api::Chat, "https://api.together.ai/settings/api-keys", "Model open source"),
    p("cerebras", "Cerebras", "https://api.cerebras.ai/v1", Api::Chat, "https://cloud.cerebras.ai", "Respons sangat cepat"),
    p("nvidia", "NVIDIA", "https://integrate.api.nvidia.com/v1", Api::Chat, "https://build.nvidia.com", "Model open source"),
    p("ollama", "Ollama (di komputer ini)", "http://127.0.0.1:11434/v1", Api::Chat, "", "Gratis, tanpa kunci API"),
    p("custom", "Lainnya", "", Api::Chat, "", "Isi alamat server sendiri"),
];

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

/// `url` hanya dipakai penyedia yang alamatnya diisi pengguna atau berasal dari akun.
pub fn connect(provider: &str, key: String, url: &str, anthropic: bool, model: &str, thinking: &str) -> Result<Conn, String> {
    let p = find(provider).ok_or("Pilih penyedia AI dulu di Pengaturan.")?;
    let (base, api) = match p.id {
        "custom" => (url.trim(), if anthropic { Api::Anthropic } else { Api::Chat }),
        SYNAPTIC if key.is_empty() || url.is_empty() => return Err("Masuk ke akun SynapticAI dulu, lalu pilih key yang mau dipakai.".into()),
        SYNAPTIC => (url, p.api),
        _ => (p.base, p.api),
    };
    if !base.starts_with("http://") && !base.starts_with("https://") {
        return Err("Isi alamat server AI, diawali https://".into());
    }
    if key.is_empty() && !matches!(p.id, "ollama" | "custom") {
        return Err(format!("Kunci API {} belum diisi.", p.name));
    }
    Ok(Conn { provider: provider.into(), api, base: base.trim_end_matches('/').into(), key, model: model.into(), thinking: thinking.into() })
}
