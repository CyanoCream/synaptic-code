//! Word, Excel, dan PDF tanpa program lain, jadi jalan juga di HP.
//! Berkas yang diubah tidak disusun ulang: hanya potongan yang diminta yang diganti, sisanya disalin apa adanya.
mod docx;
mod pdf;
mod xlsx;

use serde_json::Value;
use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

pub use pdf::pages as pdf_pages;

type Res<T> = Result<T, String>;

const MAX_PART: u64 = 64 << 20;

/// None bila jenis berkasnya bukan dokumen.
pub fn text(ext: &str, b: &[u8]) -> Res<Option<String>> {
    Ok(Some(match ext {
        "docx" | "docm" => docx::text(&mut Pack::open(b)?)?,
        "xlsx" | "xlsm" => xlsx::text(&mut Pack::open(b)?)?,
        "pdf" => pdf::text(b)?,
        "doc" | "xls" | "ppt" => return Err(format!("Old .{ext} files are not supported. Ask the user to save it as .{ext}x first.")),
        _ => return Ok(None),
    }))
}

/// Berkas hasil ubahan dan catatan singkat tentang yang diubah.
pub fn edit(ext: &str, b: &[u8], a: &Value) -> Res<(Vec<u8>, String)> {
    let has = |k: &str| a[k].as_array().is_some_and(|l| !l.is_empty());
    let word = has("replace") || has("append");
    let sheet = has("cells") || has("add_rows");
    match ext {
        "docx" | "docm" if sheet => Err("cells and add_rows are for xlsx. Use replace or append for docx.".into()),
        "xlsx" | "xlsm" if word => Err("replace and append are for docx. Use cells or add_rows for xlsx.".into()),
        "docx" | "docm" if word => docx::edit(Pack::open(b)?, a),
        "xlsx" | "xlsm" if sheet => xlsx::edit(Pack::open(b)?, a),
        "docx" | "docm" | "xlsx" | "xlsm" => Err("Nothing to change. Send replace/append for docx or cells/add_rows for xlsx.".into()),
        "pdf" => Err("Text inside a PDF cannot be edited. Use pdf_pages to rearrange pages, or document_create to make a new document.".into()),
        _ => Err("office_edit only works on docx and xlsx.".into()),
    }
}

pub fn create(ext: &str, a: &Value) -> Res<Vec<u8>> {
    match ext {
        "docx" => docx::create(&blocks(a)?),
        "pdf" => pdf::create(&blocks(a)?),
        "xlsx" => xlsx::create(a),
        _ => Err("path must end in .docx, .pdf or .xlsx. Use write for text files.".into()),
    }
}

/// Isi dokumen baru, sama untuk Word dan PDF.
enum Block {
    Title(String),
    Heading(String),
    Text(String),
    Bullet(String),
    /// Baris pertama adalah judul kolom; semua baris sama panjang.
    Table(Vec<Vec<String>>),
}

fn blocks(a: &Value) -> Res<Vec<Block>> {
    let list = a["blocks"].as_array().filter(|l| !l.is_empty()).ok_or("Missing or invalid argument 'blocks'")?;
    list.iter()
        .enumerate()
        .map(|(i, b)| {
            let t = || b["text"].as_str().map(String::from).ok_or(format!("blocks[{i}].text is missing"));
            Ok(match b["kind"].as_str().unwrap_or("") {
                "title" => Block::Title(t()?),
                "heading" => Block::Heading(t()?),
                "text" => Block::Text(t()?),
                "bullet" => Block::Bullet(t()?),
                "table" => {
                    let mut rows: Vec<Vec<String>> = b["rows"].as_array().into_iter().flatten().map(|r| r.as_array().into_iter().flatten().map(plain).collect()).collect();
                    let n = rows.iter().map(Vec::len).max().filter(|n| *n > 0).ok_or(format!("blocks[{i}].rows is empty"))?;
                    if n > 40 {
                        return Err(format!("blocks[{i}] has too many columns. Use xlsx."));
                    }
                    rows.iter_mut().for_each(|r| r.resize(n, String::new()));
                    Block::Table(rows)
                }
                k => return Err(format!("blocks[{i}].kind '{k}' is unknown")),
            })
        })
        .collect()
}

fn plain(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        v => v.to_string(),
    }
}

/// Aman untuk isi maupun atribut XML; huruf kendali yang dilarang XML dibuang.
fn esc(t: &str) -> String {
    let mut o = String::with_capacity(t.len());
    for c in t.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\t' | '\n' => o.push(c),
            c if c < ' ' || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => o.push(c),
        }
    }
    o
}

fn xml(t: &str) -> Res<roxmltree::Document<'_>> {
    roxmltree::Document::parse(t).map_err(|e| format!("The document is damaged: {e}"))
}

/// Mengganti potongan teks sekaligus: (awal, akhir, pengganti). Sisipan di titik yang sama tetap berurutan.
fn splice(t: &str, mut cuts: Vec<(usize, usize, String)>) -> Res<String> {
    cuts.sort_by_key(|c| (c.0, c.1));
    let mut o = String::with_capacity(t.len() + 1024);
    let mut pos = 0;
    for (a, b, new) in cuts {
        if a < pos {
            return Err("The requested changes overlap.".into());
        }
        o.push_str(&t[pos..a]);
        o.push_str(&new);
        pos = b;
    }
    o.push_str(&t[pos..]);
    Ok(o)
}

/// Berkas Office adalah zip berisi XML.
struct Pack<'a> {
    zip: ZipArchive<Cursor<&'a [u8]>>,
    /// None berarti bagian itu dibuang.
    new: HashMap<String, Option<String>>,
}

impl<'a> Pack<'a> {
    fn open(b: &'a [u8]) -> Res<Self> {
        if b.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
            return Err("This document is password protected or in the old Office format. Ask the user to save an unprotected copy first.".into());
        }
        let zip = ZipArchive::new(Cursor::new(b)).map_err(|_| "This is not a valid Office document.")?;
        Ok(Self { zip, new: HashMap::new() })
    }
    fn names(&self) -> Vec<String> {
        self.zip.file_names().filter_map(|n| n.ok()).map(|n| n.to_string()).collect()
    }
    fn get(&mut self, name: &str) -> Res<String> {
        if let Some(Some(t)) = self.new.get(name) {
            return Ok(t.clone());
        }
        let f = self.zip.by_name(name).map_err(|_| format!("The document has no {name}."))?;
        let mut b = vec![];
        f.take(MAX_PART + 1).read_to_end(&mut b).map_err(|e| format!("The document is damaged: {e}"))?;
        if b.len() as u64 > MAX_PART {
            return Err("The document is too large to open.".into());
        }
        let t = String::from_utf8(b).map_err(|_| "The document uses an unsupported text encoding.")?;
        Ok(match t.strip_prefix('\u{feff}') {
            Some(t) => t.into(),
            None => t,
        })
    }
    fn set(&mut self, name: &str, t: String) {
        self.new.insert(name.into(), Some(t));
    }
    fn remove(&mut self, name: &str) {
        self.new.insert(name.into(), None);
    }
    fn save(mut self) -> Res<Vec<u8>> {
        let e = |e: &dyn std::fmt::Display| format!("Could not save the document: {e}");
        let mut w = ZipWriter::new(Cursor::new(vec![]));
        for i in 0..self.zip.len() {
            let f = self.zip.by_index_raw(i).map_err(|x| e(&x))?;
            let name = f.name().map_err(|x| e(&x))?.to_string();
            match self.new.get(&name) {
                None => w.raw_copy_file(f).map_err(|x| e(&x))?,
                Some(None) => {}
                Some(Some(t)) => {
                    w.start_file(name, SimpleFileOptions::default()).map_err(|x| e(&x))?;
                    w.write_all(t.as_bytes()).map_err(|x| e(&x))?;
                }
            }
        }
        Ok(w.finish().map_err(|x| e(&x))?.into_inner())
    }
}

fn pack(parts: &[(&str, String)]) -> Res<Vec<u8>> {
    let mut w = ZipWriter::new(Cursor::new(vec![]));
    for (n, t) in parts {
        w.start_file(*n, SimpleFileOptions::default()).map_err(|e| e.to_string())?;
        w.write_all(format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{t}").as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(w.finish().map_err(|e| e.to_string())?.into_inner())
}

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const PKG: &str = "http://schemas.openxmlformats.org/package/2006";
const MIME: &str = "application/vnd.openxmlformats-officedocument";

/// Daftar isi paket: (alamat bagian, jenisnya).
fn content_types(parts: &[(String, &str)]) -> String {
    let o: String = parts.iter().map(|(p, t)| format!("<Override PartName=\"/{p}\" ContentType=\"{MIME}.{t}+xml\"/>")).collect();
    format!("<Types xmlns=\"{PKG}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>{o}</Types>")
}

/// Hubungan antarbagian: (jenis, tujuan), bernomor rId1 dan seterusnya.
fn rels(list: &[(&str, String)]) -> String {
    let r: String = list.iter().enumerate().map(|(i, (k, t))| format!("<Relationship Id=\"rId{}\" Type=\"{REL}/{k}\" Target=\"{t}\"/>", i + 1)).collect();
    format!("<Relationships xmlns=\"{PKG}/relationships\">{r}</Relationships>")
}

#[cfg(test)]
mod tests;
