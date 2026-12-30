//! Alat berkas yang sama untuk perangkat ini dan server: hanya cara mengambil dan menaruh isinya yang berbeda.
use super::office;
use crate::domain::chat::Image;
use crate::domain::tool::Out;
use base64::Engine as _;
use serde_json::Value;
use std::path::{Path, PathBuf};

const MAX_LINES: usize = 2000;
const MAX_BYTES: usize = 50 * 1024;
/// Berkas lebih besar dari ini tidak diambil utuh.
pub const MAX_FILE: u64 = 64 << 20;

pub trait Files {
    fn at(&self, cwd: &Path, p: &str) -> PathBuf;
    /// Gagal bila berupa folder atau lebih besar dari `max`.
    fn get(&self, p: &Path, max: u64) -> Result<Vec<u8>, String>;
    /// Membuat folder induknya bila belum ada.
    fn put(&self, p: &Path, data: &[u8]) -> Result<(), String>;
    fn exists(&self, p: &Path) -> bool;
}

/// None bila `name` bukan alat berkas.
pub fn run(f: &dyn Files, cwd: &Path, name: &str, a: &Value, shell: &str) -> Option<Result<Out, String>> {
    Some(match name {
        "read" => read(f, cwd, a, shell),
        "write" => write(f, cwd, a),
        "edit" => edit(f, cwd, a),
        "office_edit" => office_edit(f, cwd, a),
        "document_create" => create(f, cwd, a),
        "pdf_pages" => pdf_pages(f, cwd, a),
        _ => return None,
    })
}

pub fn mime(p: &Path) -> Option<&'static str> {
    Some(match p.extension()?.to_str()?.to_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    })
}

pub fn s<'a>(a: &'a Value, k: &str) -> Result<&'a str, String> {
    a[k].as_str().ok_or_else(|| format!("Missing or invalid argument '{k}'. Send valid JSON matching the tool schema."))
}

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn read(f: &dyn Files, cwd: &Path, a: &Value, shell: &str) -> Result<Out, String> {
    let p = f.at(cwd, s(a, "path")?);
    if let Some(mime) = mime(&p) {
        return Ok(Out { text: format!("Image {} ({mime})", p.display()), images: vec![image(f.get(&p, MAX_IMAGE)?, mime)?] });
    }
    let b = f.get(&p, MAX_FILE)?;
    let b = match office::text(&ext(&p), &b)? {
        Some(t) => t.into_bytes(),
        None if b.iter().take(8000).any(|c| *c == 0) => return Err("This is a binary file, not text.".into()),
        None => b,
    };
    let t = String::from_utf8_lossy(&b);
    let lines: Vec<&str> = t.lines().collect();
    let start = a["offset"].as_u64().unwrap_or(1).max(1) as usize - 1;
    if start > 0 && start >= lines.len() {
        return Err(format!("Offset is beyond the end of the file ({} lines).", lines.len()));
    }
    let limit = a["limit"].as_u64().map(|x| x as usize).unwrap_or(MAX_LINES).min(MAX_LINES);
    let mut out = String::new();
    let mut n = 0;
    for l in lines.iter().skip(start).take(limit) {
        if out.len() + l.len() > MAX_BYTES {
            if n == 0 {
                return Err(format!("Line {} is longer than 50KB. Use {shell} to read part of it.", start + 1));
            }
            break;
        }
        out.push_str(l);
        out.push('\n');
        n += 1;
    }
    if start + n < lines.len() {
        out.push_str(&format!("\n[Showing lines {}-{} of {}. Use offset={} to continue.]", start + 1, start + n, lines.len(), start + n + 1));
    }
    Ok(out.into())
}

pub const MAX_IMAGE: u64 = 4_500_000;

pub fn image(b: Vec<u8>, mime: &str) -> Result<Image, String> {
    if b.len() as u64 > MAX_IMAGE {
        return Err("Gambar terlalu besar (maksimal 4,5 MB).".into());
    }
    Ok(Image { mime: mime.into(), data: base64::engine::general_purpose::STANDARD.encode(b) })
}

fn office_edit(f: &dyn Files, cwd: &Path, a: &Value) -> Result<Out, String> {
    let p = f.at(cwd, s(a, "path")?);
    let (data, note) = office::edit(&ext(&p), &f.get(&p, MAX_FILE)?, a)?;
    f.put(&p, &data)?;
    Ok(format!("{note} Saved {}", p.display()).into())
}

fn create(f: &dyn Files, cwd: &Path, a: &Value) -> Result<Out, String> {
    let p = f.at(cwd, s(a, "path")?);
    if f.exists(&p) {
        return Err(format!("{} already exists. Choose a new name so nothing is overwritten.", p.display()));
    }
    let data = office::create(&ext(&p), a)?;
    f.put(&p, &data)?;
    Ok(format!("Created {} ({} bytes)", p.display(), data.len()).into())
}

fn pdf_pages(f: &dyn Files, cwd: &Path, a: &Value) -> Result<Out, String> {
    let out = f.at(cwd, s(a, "output")?);
    if ext(&out) != "pdf" {
        return Err("output must end in .pdf".into());
    }
    if f.exists(&out) {
        return Err(format!("{} already exists. Choose a new name so nothing is overwritten.", out.display()));
    }
    let mut list = vec![];
    for i in a["inputs"].as_array().filter(|l| !l.is_empty()).ok_or("Missing or invalid argument 'inputs'")? {
        let p = f.at(cwd, s(i, "path")?);
        list.push((f.get(&p, MAX_FILE).map_err(|e| format!("{}: {e}", p.display()))?, i["pages"].as_str().unwrap_or("").to_string()));
    }
    let (data, n) = office::pdf_pages(&list)?;
    f.put(&out, &data)?;
    Ok(format!("Created {} with {n} pages", out.display()).into())
}

fn write(f: &dyn Files, cwd: &Path, a: &Value) -> Result<Out, String> {
    let p = f.at(cwd, s(a, "path")?);
    let c = s(a, "content")?;
    f.put(&p, c.as_bytes())?;
    Ok(format!("Wrote {} bytes to {}", c.len(), p.display()).into())
}

fn edit(f: &dyn Files, cwd: &Path, a: &Value) -> Result<Out, String> {
    let p = f.at(cwd, s(a, "path")?);
    let t = String::from_utf8(f.get(&p, MAX_FILE)?).map_err(|_| "This is not a UTF-8 text file.")?;
    let edits = a["edits"].as_array().filter(|e| !e.is_empty()).ok_or("Missing or invalid argument 'edits'")?;
    let crlf = t.contains("\r\n");
    let fix = |x: &str| if crlf { x.replace("\r\n", "\n").replace('\n', "\r\n") } else { x.to_string() };
    let mut spans = vec![];
    for (i, e) in edits.iter().enumerate() {
        let (old, new) = (fix(s(e, "oldText")?), fix(s(e, "newText")?));
        if old.is_empty() {
            return Err(format!("edits[{i}].oldText is empty"));
        }
        let mut m = t.match_indices(&old);
        let at = m.next().ok_or_else(|| format!("edits[{i}].oldText was not found in {}. Read the file again and copy the text exactly.", p.display()))?.0;
        if m.next().is_some() {
            return Err(format!("edits[{i}].oldText matches more than once. Add surrounding lines to make it unique."));
        }
        spans.push((at, at + old.len(), new));
    }
    spans.sort_by_key(|x| x.0);
    if spans.windows(2).any(|w| w[0].1 > w[1].0) {
        return Err("Edits overlap. Merge them into one edit.".into());
    }
    let mut out = String::with_capacity(t.len());
    let mut pos = 0;
    for (a, b, new) in &spans {
        out.push_str(&t[pos..*a]);
        out.push_str(new);
        pos = *b;
    }
    out.push_str(&t[pos..]);
    if out == t {
        return Err("The edit does not change anything.".into());
    }
    f.put(&p, out.as_bytes())?;
    Ok(format!("Applied {} edit(s) to {}", spans.len(), p.display()).into())
}

/// Bagian akhir keluaran perintah; true bila ada yang dipotong.
pub fn tail(t: &str) -> (String, bool) {
    let lines: Vec<&str> = t.lines().collect();
    let mut start = lines.len();
    let mut size = 0;
    while start > 0 && lines.len() - start < MAX_LINES && size + lines[start - 1].len() < MAX_BYTES {
        start -= 1;
        size += lines[start].len() + 1;
    }
    if start == lines.len() && start > 0 {
        // Satu baris raksasa: simpan ujungnya saja.
        let l = lines[start - 1];
        let mut i = l.len() - MAX_BYTES.min(l.len());
        while !l.is_char_boundary(i) {
            i += 1;
        }
        return (l[i..].to_string(), true);
    }
    (lines[start..].join("\n"), start > 0)
}

