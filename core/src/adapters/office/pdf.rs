use super::{Block, Res};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use std::collections::{BTreeMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Berkas rusak tidak boleh menjatuhkan aplikasi.
fn safely<T>(f: impl FnOnce() -> Res<T>) -> Res<T> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err("This PDF is damaged and cannot be read.".into()))
}

fn load(b: &[u8]) -> Res<Document> {
    let d = Document::load_mem(b).map_err(|e| match e {
        lopdf::Error::InvalidPassword => "This PDF is password protected. Ask the user for an unprotected copy.".to_string(),
        e => format!("This PDF cannot be read: {e}"),
    })?;
    if d.is_encrypted() { Err("This PDF is password protected. Ask the user for an unprotected copy.".into()) } else { Ok(d) }
}

pub fn text(b: &[u8]) -> Res<String> {
    safely(|| {
        let d = load(b)?;
        let pages: Vec<u32> = d.get_pages().into_keys().collect();
        let mut out = String::new();
        let mut empty = true;
        for n in &pages {
            let t = d.extract_text(&[*n]).unwrap_or_default();
            empty &= t.trim().is_empty();
            out += &format!("[Page {n} of {}]\n{}\n", pages.len(), t.trim());
        }
        if empty {
            out += "\n(No text found. The pages are probably scanned images.)";
        }
        Ok(out)
    })
}

/// "1-3,5" menjadi nomor halaman sesuai urutan yang diminta.
fn choose(t: &str, total: u32) -> Res<Vec<u32>> {
    if t.trim().is_empty() {
        return Ok((1..=total).collect());
    }
    let mut v = vec![];
    for p in t.split(',') {
        let (a, b) = p.split_once('-').unwrap_or((p, p));
        let n = |x: &str| x.trim().parse::<u32>().ok().filter(|n| (1..=total).contains(n)).ok_or(format!("Page '{}' does not exist; the PDF has {total} pages.", p.trim()));
        let (a, b) = (n(a)?, n(b)?);
        if a <= b { v.extend(a..=b) } else { v.extend((b..=a).rev()) }
        if v.len() > 5000 {
            return Err("Too many pages.".into());
        }
    }
    Ok(v)
}

/// Halaman beserta sifat yang diwarisi dari kelompoknya.
fn page(d: &Document, id: ObjectId) -> Res<Dictionary> {
    let e = |e: lopdf::Error| format!("This PDF is damaged: {e}");
    let mut page = d.get_dictionary(id).map_err(e)?.clone();
    let mut up = page.clone();
    for _ in 0..64 {
        let Some(p) = up.get(b"Parent").ok().and_then(|p| p.as_reference().ok()).and_then(|p| d.get_dictionary(p).ok()) else { break };
        for k in ["Resources", "MediaBox", "CropBox", "Rotate"] {
            if let (false, Ok(v)) = (page.has(k.as_bytes()), p.get(k.as_bytes())) {
                page.set(k, v.clone());
            }
        }
        up = p.clone();
    }
    Ok(page)
}

/// PDF baru dari halaman pilihan, dan jumlah halamannya.
pub fn pages(inputs: &[(Vec<u8>, String)]) -> Res<(Vec<u8>, usize)> {
    safely(|| {
        let mut out = Document::with_version("1.7");
        let root = out.new_object_id();
        let mut kids: Vec<Object> = vec![];
        for (b, want) in inputs {
            let mut d = load(b)?;
            d.renumber_objects_with(out.max_id + 1);
            let all = d.get_pages();
            let want = choose(want, all.len() as u32)?;
            let mut made: Vec<(ObjectId, Dictionary)> = vec![];
            let mut used = HashSet::new();
            for n in want {
                let id = all[&n];
                let mut p = page(&d, id)?;
                p.set("Parent", root);
                // Halaman yang dipilih dua kali butuh nomor sendiri.
                let id = if used.insert(id) { id } else { d.new_object_id() };
                made.push((id, p));
            }
            // Halaman yang tidak dipilih benar-benar dibuang, bukan sekadar disembunyikan.
            for id in all.values() {
                d.objects.remove(id);
            }
            kids.extend(made.iter().map(|(id, _)| Object::Reference(*id)));
            d.objects.extend(made.into_iter().map(|(id, p)| (id, Object::Dictionary(p))));
            out.max_id = d.max_id;
            out.objects.extend(d.objects);
        }
        let n = kids.len();
        finish(out, root, kids).map(|b| (b, n))
    })
}

fn finish(mut d: Document, root: ObjectId, kids: Vec<Object>) -> Res<Vec<u8>> {
    let n = kids.len() as i64;
    d.objects.insert(root, Object::Dictionary(dictionary! { "Type" => "Pages", "Count" => n, "Kids" => kids }));
    let c = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    d.trailer.set("Root", c);
    d.prune_objects();
    let mut b = vec![];
    d.save_to(&mut b).map_err(|e| format!("Could not save the PDF: {e}"))?;
    Ok(b)
}

/// Lebar huruf Helvetica dan Helvetica-Bold, spasi sampai tilde, per seribu ukuran huruf.
const WIDTH: [[u16; 95]; 2] = [
    [
        278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584,
    ],
    [
        278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584,
    ],
];

const HIGH: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";

fn encode(t: &str) -> Res<Vec<u8>> {
    t.chars()
        .map(|c| match c {
            ' '..='~' | '\u{a0}'..='\u{ff}' => Ok(c as u8),
            '\t' => Ok(b' '),
            '\u{2212}' | '\u{2010}' | '\u{2011}' => Ok(b'-'),
            _ => HIGH.chars().position(|h| h == c && !c.is_control()).map(|i| 0x80 + i as u8).ok_or(format!("PDF creation does not support the character '{c}'. Remove it or create a docx instead.")),
        })
        .collect()
}

fn width(t: &[u8], bold: bool, size: f32) -> f32 {
    let w = |c: &u8| match c {
        b' '..=b'~' => WIDTH[bold as usize][(*c - b' ') as usize],
        0x85 | 0x89 | 0x97 | 0x99 | 0x8c | 0xc6 => 1000,
        0xc0..=0xde => 760,
        _ => 580,
    } as u32;
    t.iter().map(w).sum::<u32>() as f32 * size / 1000.0
}

fn wrap(t: &str, bold: bool, size: f32, max: f32) -> Res<Vec<Vec<u8>>> {
    let mut out = vec![];
    for l in t.lines() {
        let l = encode(l)?;
        let mut cur: Vec<u8> = vec![];
        for word in l.split(|c| *c == b' ') {
            let mut next = cur.clone();
            if !cur.is_empty() {
                next.push(b' ');
            }
            next.extend_from_slice(word);
            if width(&next, bold, size) <= max {
                cur = next;
                continue;
            }
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            // Kata yang lebih panjang dari barisnya dipotong.
            for c in word {
                cur.push(*c);
                if cur.len() > 1 && width(&cur, bold, size) > max {
                    cur.pop();
                    out.push(std::mem::replace(&mut cur, vec![*c]));
                }
            }
        }
        out.push(cur);
    }
    if out.is_empty() {
        out.push(vec![]);
    }
    Ok(out)
}

const W: f32 = 595.0;
const H: f32 = 842.0;
const EDGE: f32 = 62.0;

struct Paper {
    pages: Vec<Vec<Operation>>,
    y: f32,
}

impl Paper {
    /// Turun setinggi `h`, pindah halaman bila tidak muat.
    fn down(&mut self, h: f32) {
        if self.y - h < EDGE {
            self.pages.push(vec![]);
            self.y = H - EDGE;
        }
        self.y -= h;
    }
    fn put(&mut self, x: f32, t: &[u8], bold: bool, size: f32) {
        if t.is_empty() {
            return;
        }
        let font = Object::Name(if bold { b"F2".to_vec() } else { b"F1".to_vec() });
        let y = self.y;
        self.pages.last_mut().unwrap().extend([
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec![font, size.into()]),
            Operation::new("Td", vec![x.into(), y.into()]),
            Operation::new("Tj", vec![Object::string_literal(t.to_vec())]),
            Operation::new("ET", vec![]),
        ]);
    }
    fn rule(&mut self) {
        let y = self.y;
        self.pages.last_mut().unwrap().extend([
            Operation::new("w", vec![0.6.into()]),
            Operation::new("G", vec![0.78.into()]),
            Operation::new("m", vec![EDGE.into(), y.into()]),
            Operation::new("l", vec![(W - EDGE).into(), y.into()]),
            Operation::new("S", vec![]),
        ]);
    }
    fn para(&mut self, t: &str, x: f32, bold: bool, size: f32, after: f32) -> Res<()> {
        for l in wrap(t, bold, size, W - EDGE - x)? {
            self.down(size * 1.4);
            self.put(x, &l, bold, size);
        }
        self.y -= after;
        Ok(())
    }
    fn table(&mut self, rows: &[Vec<String>]) -> Res<()> {
        let (size, gap) = (9.5, 10.0);
        let n = rows[0].len();
        // Kolom berisi panjang mendapat tempat lebih, tapi tidak menghabiskan yang lain.
        let mut want = vec![24.0_f32; n];
        for (i, r) in rows.iter().enumerate() {
            for (c, t) in r.iter().enumerate() {
                for l in t.lines() {
                    want[c] = want[c].max(width(&encode(l)?, i == 0, size) + gap).min(260.0);
                }
            }
        }
        let total: f32 = want.iter().sum();
        let cols: Vec<f32> = want.iter().map(|w| w * (W - 2.0 * EDGE) / total).collect();
        for (i, r) in rows.iter().enumerate() {
            let cells = r.iter().zip(&cols).map(|(t, w)| wrap(t, i == 0, size, (w - gap).max(size))).collect::<Res<Vec<_>>>()?;
            let tall = cells.iter().map(Vec::len).max().unwrap_or(1);
            if tall < 30 && self.y - (tall as f32 * 13.0 + 12.0) < EDGE {
                self.y = 0.0;
            }
            for l in 0..tall {
                self.down(if l == 0 { 17.0 } else { 13.0 });
                let mut x = EDGE;
                for (c, w) in cells.iter().zip(&cols) {
                    if let Some(t) = c.get(l) {
                        self.put(x, t, i == 0, size);
                    }
                    x += w;
                }
            }
            self.y -= 6.0;
            self.rule();
        }
        self.y -= 14.0;
        Ok(())
    }
}

pub fn create(blocks: &[Block]) -> Res<Vec<u8>> {
    let mut p = Paper { pages: vec![vec![]], y: H - EDGE };
    for b in blocks {
        match b {
            Block::Title(t) => p.para(t, EDGE, true, 22.0, 12.0)?,
            Block::Heading(t) => {
                p.y -= 8.0;
                // Judul tidak ditinggal sendirian di ujung halaman.
                if p.y < EDGE + 50.0 {
                    p.y = 0.0;
                }
                p.para(t, EDGE, true, 14.0, 5.0)?;
            }
            Block::Text(t) => p.para(t, EDGE, false, 11.0, 8.0)?,
            Block::Bullet(t) => {
                p.down(0.0);
                if p.y - 15.4 < EDGE {
                    p.y = 0.0;
                    p.down(0.0);
                }
                let y = p.y;
                p.y -= 15.4;
                p.put(EDGE + 6.0, &encode("•")?, false, 11.0);
                p.y = y;
                p.para(t, EDGE + 20.0, false, 11.0, 3.0)?;
            }
            Block::Table(r) => p.table(r)?,
        }
    }
    let mut d = Document::with_version("1.7");
    let root = d.new_object_id();
    let mut fonts = BTreeMap::new();
    for (k, n) in [("F1", "Helvetica"), ("F2", "Helvetica-Bold")] {
        fonts.insert(k, d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => n, "Encoding" => "WinAnsiEncoding" }));
    }
    let res = d.add_object(dictionary! { "Font" => dictionary! { "F1" => fonts["F1"], "F2" => fonts["F2"] } });
    let mut kids = vec![];
    for operations in p.pages {
        let mut s = Stream::new(dictionary! {}, Content { operations }.encode().map_err(|e| e.to_string())?);
        let _ = s.compress();
        let c = d.add_object(s);
        kids.push(d.add_object(dictionary! { "Type" => "Page", "Parent" => root, "Contents" => c, "Resources" => res, "MediaBox" => vec![0.into(), 0.into(), W.into(), H.into()] }).into());
    }
    finish(d, root, kids)
}
