//! Percakapan: pesan, bagian-bagiannya, dan aturan yang menjaganya tetap utuh.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub enum Role {
    User,
    Assistant,
    Tool,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Image {
    pub mime: String,
    pub data: String,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(tag = "type")]
pub enum Part {
    Text { text: String },
    Image(Image),
    Reasoning { api: String, model: String, raw: Value, text: String },
    ToolCall { id: String, name: String, args: Value, extra: Option<Value> },
    ToolResult { id: String, name: String, text: String, images: Vec<Image>, is_error: bool },
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Msg {
    pub role: Role,
    pub parts: Vec<Part>,
}

impl Msg {
    pub fn user(text: impl Into<String>) -> Self {
        Self { role: Role::User, parts: vec![Part::Text { text: text.into() }] }
    }
    pub fn text(&self) -> String {
        self.parts.iter().filter_map(|p| if let Part::Text { text } = p { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("\n")
    }
    pub fn calls(&self) -> Vec<(String, String, Value)> {
        self.parts.iter().filter_map(|p| if let Part::ToolCall { id, name, args, .. } = p { Some((id.clone(), name.clone(), args.clone())) } else { None }).collect()
    }
}

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Session {
    pub id: String,
    #[serde(default)]
    pub agent: String,
    pub title: String,
    pub cwd: PathBuf,
    pub updated: u64,
    /// Pesan sebelum indeks ini sudah diringkas: tetap tampil, tetapi tidak dikirim ke AI.
    #[serde(default)]
    pub context_start: usize,
    pub messages: Vec<Arc<Msg>>,
}

#[derive(Clone, Deserialize)]
pub struct Entry {
    #[serde(default)]
    pub agent: String,
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub cwd: PathBuf,
    pub updated: u64,
}

const NO_IMAGE: &str = "[Image omitted: this model cannot see images]";

impl Session {
    pub fn new(id: String, agent: &str, cwd: PathBuf, now: u64) -> Self {
        Self { id, agent: agent.into(), title: "Obrolan baru".into(), cwd, updated: now, ..Default::default() }
    }

    pub fn push(&mut self, m: Msg, now: u64) {
        self.messages.push(Arc::new(m));
        self.updated = now;
    }

    /// Judul diambil dari baris pertama pesan pertama.
    pub fn name_after(&mut self, text: &str) {
        if !self.messages.is_empty() {
            return;
        }
        let t = text.strip_prefix("<skill name=\"").and_then(|r| r.split('"').next()).map(|n| format!("Skill {n}")).unwrap_or(text.into());
        self.title = t.lines().next().unwrap_or("").chars().take(60).collect();
        if self.title.is_empty() {
            self.title = "Gambar".into();
        }
    }

    /// Pesan yang masih dikirim ke AI.
    pub fn context(&self) -> Vec<Msg> {
        self.messages[self.context_start..].iter().map(|m| (**m).clone()).collect()
    }

    pub fn can_compact(&self) -> bool {
        self.messages.len() > self.context_start + 1
    }

    /// Catatan percakapan untuk diringkas. Bagian terbaru didahulukan bila terlalu panjang.
    pub fn transcript(&self, max: usize) -> String {
        let mut log = String::new();
        for m in &self.messages[self.context_start..] {
            for p in &m.parts {
                let (who, t, max) = match p {
                    Part::Text { text } => (if m.role == Role::User { "User" } else { "Assistant" }, text.clone(), 20_000),
                    Part::ToolCall { name, args, .. } => ("Tool call", format!("{name} {args}"), 2000),
                    Part::ToolResult { text, .. } => ("Tool result", text.clone(), 2000),
                    _ => continue,
                };
                log.push_str(&format!("[{who}]: {}\n\n", t.chars().take(max).collect::<String>()));
            }
        }
        let n = log.chars().count();
        if n > max { log.chars().skip(n - max).collect() } else { log }
    }

    pub fn replace_context(&mut self, summary: &str) {
        self.context_start = self.messages.len();
        self.messages.push(Arc::new(Msg::user(format!("<summary>\nThe earlier conversation was compacted into this summary:\n\n{summary}\n</summary>\n\nContinue from here."))));
    }

    /// Setiap panggilan alat wajib punya balasan; tutup yang menggantung karena aplikasi mati.
    pub fn repair(&mut self) {
        self.context_start = self.context_start.min(self.messages.len());
        let Some(last) = self.messages.last() else { return };
        if last.role == Role::Assistant {
            let parts: Vec<Part> = last
                .calls()
                .into_iter()
                .map(|(id, name, _)| Part::ToolResult { id, name, text: "Terhenti sebelum selesai.".into(), images: vec![], is_error: true })
                .collect();
            if !parts.is_empty() {
                self.messages.push(Arc::new(Msg { role: Role::Tool, parts }));
            }
        }
    }
}

/// Mengganti gambar dengan catatan; false bila memang tidak ada gambar.
pub fn strip_images(m: &mut [Msg]) -> bool {
    let mut hit = false;
    for p in m.iter_mut().flat_map(|m| m.parts.iter_mut()) {
        match p {
            Part::Image(_) => {
                *p = Part::Text { text: NO_IMAGE.into() };
                hit = true;
            }
            Part::ToolResult { images, text, .. } if !images.is_empty() => {
                images.clear();
                text.push_str(&format!("\n{NO_IMAGE}"));
                hit = true;
            }
            _ => {}
        }
    }
    hit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dangling_tool_call_gets_an_answer() {
        let mut s = Session::new("1".into(), "a", PathBuf::new(), 1);
        s.push(Msg { role: Role::Assistant, parts: vec![Part::ToolCall { id: "x".into(), name: "read".into(), args: Value::Null, extra: None }] }, 2);
        s.repair();
        assert!(matches!(&s.messages[1].parts[0], Part::ToolResult { id, is_error: true, .. } if id == "x"));
        s.repair();
        assert_eq!(s.messages.len(), 2);
    }

    #[test]
    fn compaction_hides_old_messages_from_the_model_only() {
        let mut s = Session::new("1".into(), "a", PathBuf::new(), 1);
        s.push(Msg::user("lama"), 2);
        s.replace_context("inti");
        assert_eq!((s.messages.len(), s.context().len()), (2, 1));
        assert!(s.context()[0].text().contains("inti"));
    }
}
