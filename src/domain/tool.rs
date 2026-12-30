//! Alat yang boleh dipanggil AI, uraiannya untuk pengguna, dan tindakan mana yang butuh izin.
use super::chat::Image;
use serde_json::{Value, json};

pub const SHELL: &str = if cfg!(windows) { "powershell" } else { "bash" };

#[derive(Default)]
pub struct Out {
    pub text: String,
    pub images: Vec<Image>,
}

impl From<String> for Out {
    fn from(text: String) -> Self {
        Self { text, images: vec![] }
    }
}

pub fn specs() -> Vec<Value> {
    let s = |d: &str| json!({"type": "string", "description": d});
    let tool = |name: &str, d: &str, props: Value, req: Value| json!({"name": name, "description": d, "parameters": {"type": "object", "properties": props, "required": req, "additionalProperties": false}});
    vec![
        tool("read", "Read the contents of a file. Supports text files and images (jpg, png, gif, webp). For text files, output is truncated to 2000 lines or 50KB. Use offset/limit for large files; continue with offset until complete.",
            json!({"path": s("Path to the file to read (relative or absolute)"), "offset": {"type": "integer", "description": "Line number to start reading from (1-indexed)"}, "limit": {"type": "integer", "description": "Maximum number of lines to read"}}), json!(["path"])),
        tool(SHELL, &format!("Execute a {SHELL} command in the current working directory. Returns stdout and stderr, truncated to the last 2000 lines or 50KB. No interactive input is possible. Start long-running servers in the background with output redirected to a file."),
            json!({"command": s("Shell command to execute"), "timeout": {"type": "integer", "description": "Timeout in seconds (optional, default 600)"}}), json!(["command"])),
        tool("edit", "Edit a single file using exact text replacement. Every edits[].oldText must match a unique, non-overlapping region of the original file. If two changes affect the same block or nearby lines, merge them into one edit. Keep oldText as small as possible while still being unique.",
            json!({"path": s("Path to the file to edit"), "edits": {"type": "array", "items": {"type": "object", "properties": {"oldText": s("Exact text to replace; must be unique in the original file"), "newText": s("Replacement text")}, "required": ["oldText", "newText"], "additionalProperties": false}}}), json!(["path", "edits"])),
        tool("write", "Write content to a file. Creates the file if it doesn't exist, overwrites if it does. Automatically creates parent directories. Use only for new files or complete rewrites.",
            json!({"path": s("Path to the file to write"), "content": s("Content to write to the file")}), json!(["path", "content"])),
        tool("browser_open", "Open an http(s) URL in this agent's own browser (separate from the user's browser; logins persist) and return the page text with numbered interactive elements.", json!({"url": s("Full URL")}), json!(["url"])),
        tool("browser_read", "Read the current browser page again: text and numbered interactive elements.", json!({}), json!([])),
        tool("browser_click", "Click an element by its number from the latest browser output, then return the updated page.", json!({"ref": {"type": "integer"}}), json!(["ref"])),
        tool("browser_type", "Replace the text of a field by its number from the latest browser output. Set submit to press Enter afterwards.", json!({"ref": {"type": "integer"}, "text": s("Text to type"), "submit": {"type": "boolean"}}), json!(["ref", "text"])),
        tool("browser_screenshot", "Take a screenshot of the current browser page to check it visually.", json!({}), json!([])),
    ]
}

pub fn describe(name: &str, a: &Value) -> String {
    let short = |k: &str| {
        let t = a[k].as_str().unwrap_or("").lines().next().unwrap_or("").to_string();
        if t.chars().count() > 90 { t.chars().take(90).collect::<String>() + "..." } else { t }
    };
    match name {
        "read" => format!("Membaca {}", short("path")),
        "write" => format!("Menulis {}", short("path")),
        "edit" => format!("Mengubah {}", short("path")),
        "bash" | "powershell" => format!("Menjalankan {}", short("command")),
        "browser_open" => format!("Membuka {}", short("url")),
        "browser_read" => "Membaca halaman web".into(),
        "browser_click" => "Mengeklik di browser".into(),
        "browser_type" => "Mengetik di browser".into(),
        "browser_screenshot" => "Melihat layar browser".into(),
        n => n.into(),
    }
}

/// Tindakan yang butuh izin pada mode "Tanya dulu": judul dan rincian untuk ditampilkan.
/// `file` adalah alamat lengkap berkasnya, `trusted` berarti berada di folder proyek atau folder skill.
pub fn needs_permission(name: &str, a: &Value, file: &str, trusted: bool) -> Option<(String, String)> {
    let arg = |k: &str| a[k].as_str().unwrap_or("").to_string();
    match name {
        "read" => (!trusted).then(|| ("Membaca berkas di luar folder proyek".into(), file.into())),
        "write" => Some(("Menulis berkas".into(), format!("{file}\n\n{}", arg("content")))),
        "edit" => {
            let d: Vec<String> = a["edits"].as_array().into_iter().flatten().map(|e| format!("- {}\n+ {}", e["oldText"].as_str().unwrap_or("").replace('\n', "\n- "), e["newText"].as_str().unwrap_or("").replace('\n', "\n+ "))).collect();
            Some(("Mengubah berkas".into(), format!("{file}\n\n{}", d.join("\n\n"))))
        }
        "browser_open" => Some(("Membuka halaman web".into(), arg("url"))),
        "browser_click" => Some(("Mengeklik di browser".into(), format!("Elemen nomor {}", a["ref"]))),
        "browser_type" => Some(("Mengetik di browser".into(), arg("text"))),
        n if n == SHELL => Some(("Menjalankan perintah".into(), arg("command"))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_changing_tool_asks_first() {
        let free = ["browser_read", "browser_screenshot"];
        for t in specs() {
            let n = t["name"].as_str().unwrap();
            assert_eq!(needs_permission(n, &json!({}), "/x", false).is_none(), free.contains(&n), "{n}");
        }
        assert!(needs_permission("read", &json!({}), "/x", true).is_none());
        assert!(needs_permission("write", &json!({}), "/x", true).is_some());
    }
}
