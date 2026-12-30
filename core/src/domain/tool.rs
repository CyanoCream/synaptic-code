//! Alat yang boleh dipanggil AI, uraiannya untuk pengguna, dan tindakan mana yang butuh izin.
use super::chat::Image;
use serde_json::{Value, json};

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

/// Alat yang ditawarkan ke AI. `shell` adalah nama terminal di tempat agent bekerja.
pub fn specs(shell: &str, browser: bool) -> Vec<Value> {
    let s = |d: &str| json!({"type": "string", "description": d});
    let tool = |name: &str, d: &str, props: Value, req: Value| json!({"name": name, "description": d, "parameters": {"type": "object", "properties": props, "required": req, "additionalProperties": false}});
    let mut v = vec![
        tool("read", "Read the contents of a file. Supports text files, images (jpg, png, gif, webp), and the text of docx, xlsx and pdf files. For text files, output is truncated to 2000 lines or 50KB. Use offset/limit for large files; continue with offset until complete.",
            json!({"path": s("Path to the file to read (relative or absolute)"), "offset": {"type": "integer", "description": "Line number to start reading from (1-indexed)"}, "limit": {"type": "integer", "description": "Maximum number of lines to read"}}), json!(["path"])),
        tool(shell, &format!("Execute a {shell} command in the current working directory. Returns stdout and stderr, truncated to the last 2000 lines or 50KB. No interactive input is possible. Start long-running servers in the background with output redirected to a file."),
            json!({"command": s("Shell command to execute"), "timeout": {"type": "integer", "description": "Timeout in seconds (optional, default 600)"}}), json!(["command"])),
        tool("edit", "Edit a single file using exact text replacement. Every edits[].oldText must match a unique, non-overlapping region of the original file. If two changes affect the same block or nearby lines, merge them into one edit. Keep oldText as small as possible while still being unique.",
            json!({"path": s("Path to the file to edit"), "edits": {"type": "array", "items": {"type": "object", "properties": {"oldText": s("Exact text to replace; must be unique in the original file"), "newText": s("Replacement text")}, "required": ["oldText", "newText"], "additionalProperties": false}}}), json!(["path", "edits"])),
        tool("write", "Write content to a file. Creates the file if it doesn't exist, overwrites if it does. Automatically creates parent directories. Use only for new files or complete rewrites.",
            json!({"path": s("Path to the file to write"), "content": s("Content to write to the file")}), json!(["path", "content"])),
        tool("office_edit", "Edit an existing Word (docx) or Excel (xlsx) file while keeping its formatting. For docx use replace and append; for xlsx use cells and add_rows. Read the file first. All changes are applied together or not at all.",
            json!({"path": s("Path to the docx or xlsx file"),
                "replace": {"type": "array", "description": "docx: replace every occurrence of a text inside paragraphs", "items": {"type": "object", "properties": {"find": s("Exact text within one paragraph"), "with": s("Replacement text")}, "required": ["find", "with"], "additionalProperties": false}},
                "append": {"type": "array", "description": "docx: paragraphs added at the end", "items": {"type": "string"}},
                "cells": {"type": "array", "description": "xlsx: cells to set", "items": {"type": "object", "properties": {"sheet": s("Sheet name; the first sheet if omitted"), "cell": s("For example B7"), "value": {"description": "Number, boolean, text, null to clear, or a formula starting with ="}}, "required": ["cell", "value"], "additionalProperties": false}},
                "add_rows": {"type": "array", "description": "xlsx: rows added below the last filled row", "items": {"type": "object", "properties": {"sheet": s("Sheet name; the first sheet if omitted"), "values": {"type": "array", "items": {}}}, "required": ["values"], "additionalProperties": false}}}), json!(["path"])),
        tool("document_create", "Create a new docx, pdf or xlsx file; the type follows the extension of path. Use blocks for docx and pdf, sheets for xlsx.",
            json!({"path": s("Path ending in .docx, .pdf or .xlsx"),
                "blocks": {"type": "array", "items": {"type": "object", "properties": {"kind": {"type": "string", "enum": ["title", "heading", "text", "bullet", "table"]}, "text": s("Text of the block"), "rows": {"type": "array", "description": "table only; the first row is the header", "items": {"type": "array", "items": {"type": "string"}}}}, "required": ["kind"], "additionalProperties": false}},
                "sheets": {"type": "array", "items": {"type": "object", "properties": {"name": s("Sheet name"), "rows": {"type": "array", "description": "The first row is the header. Use JSON numbers for numbers and text starting with = for formulas", "items": {"type": "array", "items": {}}}}, "required": ["name", "rows"], "additionalProperties": false}}}), json!(["path"])),
        tool("pdf_pages", "Build a new PDF from pages of existing PDFs: merge files, extract, reorder or drop pages. The originals are not changed. Text inside a PDF cannot be edited; create a new document instead.",
            json!({"output": s("Path of the new PDF"), "inputs": {"type": "array", "items": {"type": "object", "properties": {"path": s("Path to a PDF"), "pages": s("For example 1-3,5; all pages if omitted")}, "required": ["path"], "additionalProperties": false}}}), json!(["output", "inputs"])),
    ];
    if browser {
        v.extend([
        tool("browser_open", "Open an http(s) URL in this agent's own browser (separate from the user's browser; logins persist) and return the page text with numbered interactive elements.", json!({"url": s("Full URL")}), json!(["url"])),
        tool("browser_read", "Read the current browser page again: text and numbered interactive elements.", json!({}), json!([])),
        tool("browser_click", "Click an element by its number from the latest browser output, then return the updated page.", json!({"ref": {"type": "integer"}}), json!(["ref"])),
        tool("browser_type", "Replace the text of a field by its number from the latest browser output. Set submit to press Enter afterwards.", json!({"ref": {"type": "integer"}, "text": s("Text to type"), "submit": {"type": "boolean"}}), json!(["ref", "text"])),
        tool("browser_screenshot", "Take a screenshot of the current browser page to check it visually.", json!({}), json!([])),
        ]);
    }
    v
}

pub fn describe(name: &str, a: &Value) -> String {
    let short = |k: &str| {
        let t = a[k].as_str().unwrap_or("").lines().next().unwrap_or("").to_string();
        if t.chars().count() > 90 { t.chars().take(90).collect::<String>() + "..." } else { t }
    };
    match name {
        "read" => format!("Membaca {}", short("path")),
        "write" => format!("Menulis {}", short("path")),
        "edit" | "office_edit" => format!("Mengubah {}", short("path")),
        "document_create" => format!("Membuat {}", short("path")),
        "pdf_pages" => format!("Menyusun {}", short("output")),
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
        "office_edit" => {
            let list = |k: &str| a[k].as_array().cloned().unwrap_or_default();
            let mut d: Vec<String> = list("replace").iter().map(|r| format!("- {}\n+ {}", plain(&r["find"]), plain(&r["with"]))).collect();
            d.extend(list("append").iter().map(|t| format!("+ {}", plain(t))));
            d.extend(list("cells").iter().map(|c| format!("{} {} = {}", plain(&c["sheet"]), plain(&c["cell"]), plain(&c["value"])).trim().to_string()));
            d.extend(list("add_rows").iter().map(|r| format!("+ {}", line(&r["values"]))));
            Some(("Mengubah dokumen".into(), format!("{file}\n\n{}", d.join("\n"))))
        }
        "document_create" => {
            let mut d = vec![];
            for b in a["blocks"].as_array().into_iter().flatten() {
                d.push(plain(&b["text"]));
                d.extend(b["rows"].as_array().into_iter().flatten().map(line));
            }
            for s in a["sheets"].as_array().into_iter().flatten() {
                d.push(format!("[{}]", plain(&s["name"])));
                d.extend(s["rows"].as_array().into_iter().flatten().map(line));
            }
            Some(("Membuat dokumen".into(), format!("{file}\n\n{}", d.join("\n"))))
        }
        "pdf_pages" => {
            let from: Vec<String> = a["inputs"].as_array().into_iter().flatten().map(|i| format!("{} {}", plain(&i["path"]), i["pages"].as_str().map(|p| format!("(halaman {p})")).unwrap_or_default()).trim().to_string()).collect();
            Some(("Membuat PDF".into(), format!("{}\n\nDari:\n{}", arg("output"), from.join("\n"))))
        }
        "browser_open" => Some(("Membuka halaman web".into(), arg("url"))),
        "browser_click" => Some(("Mengeklik di browser".into(), format!("Elemen nomor {}", a["ref"]))),
        "browser_type" => Some(("Mengetik di browser".into(), arg("text"))),
        "bash" | "powershell" => Some(("Menjalankan perintah".into(), arg("command"))),
        _ => None,
    }
}

fn plain(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

fn line(row: &Value) -> String {
    row.as_array().into_iter().flatten().map(plain).collect::<Vec<_>>().join(" | ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_changing_tool_asks_first() {
        let free = ["browser_read", "browser_screenshot"];
        for t in specs("bash", true).into_iter().chain(specs("powershell", false)) {
            let n = t["name"].as_str().unwrap();
            assert_eq!(needs_permission(n, &json!({}), "/x", false).is_none(), free.contains(&n), "{n}");
        }
        assert!(needs_permission("read", &json!({}), "/x", true).is_none());
        assert!(needs_permission("write", &json!({}), "/x", true).is_some());
    }
}
