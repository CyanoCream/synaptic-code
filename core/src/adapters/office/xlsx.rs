use super::{Pack, REL, Res, content_types, esc, pack, plain, rels, splice, xml};
use roxmltree::Node;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const MAX_ROW: u32 = 1_048_576;
const MAX_COL: u32 = 16_384;

fn kid<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == name)
}

fn kids<'a, 'i>(n: Node<'a, 'i>, name: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(move |c| c.is_element() && c.tag_name().name() == name)
}

fn col_name(mut c: u32) -> String {
    let mut s = vec![];
    while c > 0 {
        s.push(b'A' + ((c - 1) % 26) as u8);
        c = (c - 1) / 26;
    }
    s.reverse();
    String::from_utf8(s).unwrap()
}

/// "B7" menjadi (7, 2).
fn cell_ref(t: &str) -> Option<(u32, u32)> {
    let t = t.trim().replace('$', "").to_ascii_uppercase();
    let n = t.find(|c: char| c.is_ascii_digit())?;
    let mut c: u32 = 0;
    for b in t[..n].bytes() {
        if !b.is_ascii_uppercase() || c > MAX_COL {
            return None;
        }
        c = c * 26 + (b - b'A') as u32 + 1;
    }
    let r: u32 = t[n..].parse().ok()?;
    ((1..=MAX_ROW).contains(&r) && (1..=MAX_COL).contains(&c)).then_some((r, c))
}

/// Tanggal di Excel adalah jumlah hari sejak 1899-12-30.
fn date(serial: f64, epoch: i64) -> Option<String> {
    if !(0.0..2_958_466.0).contains(&serial) {
        return None;
    }
    let mut secs = (serial.fract() * 86400.0).round() as i64;
    let mut days = serial.trunc() as i64;
    if secs == 86400 {
        (secs, days) = (0, days + 1);
    }
    let time = format!("{:02}:{:02}", secs / 3600, secs / 60 % 60);
    if serial < 1.0 {
        return Some(time);
    }
    // Hari ke tanggal, kalender Gregorian.
    let z = days + epoch + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    Some(if secs == 0 { format!("{y:04}-{m:02}-{d:02}") } else { format!("{y:04}-{m:02}-{d:02} {time}") })
}

/// "2026-01-31" menjadi angka tanggal Excel.
fn serial(t: &str, epoch: i64) -> Option<i64> {
    let v: Vec<&str> = t.split('-').collect();
    let [y, m, d] = v[..] else { return None };
    if (y.len(), m.len(), d.len()) != (4, 2, 2) {
        return None;
    }
    let (y, m, d): (i64, i64, i64) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    let y2 = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y2.div_euclid(400), y2.rem_euclid(400));
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let n = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468 - epoch;
    // Tanggal yang tidak ada, seperti 31 Februari, tidak kembali ke bentuk semula.
    (n > 60 && date(n as f64, epoch).as_deref() == Some(t)).then_some(n)
}

struct Book {
    /// (nama, alamat bagiannya)
    sheets: Vec<(String, String)>,
    strings: Vec<String>,
    /// Nomor gaya sel yang menampilkan tanggal.
    dates: HashSet<usize>,
    /// Hari ke-0 dihitung dari 1970-01-01.
    epoch: i64,
}

fn rich(n: Node) -> String {
    n.descendants().filter(|t| t.tag_name().name() == "t" && !t.ancestors().any(|a| a.tag_name().name() == "rPh")).filter_map(|t| t.text()).collect()
}

fn is_date(f: &str) -> bool {
    let (mut quoted, mut bracket, mut skip) = (false, false, false);
    for c in f.split(';').next().unwrap_or("").chars() {
        if std::mem::take(&mut skip) {
            continue;
        }
        match c {
            '\\' | '_' | '*' => skip = true,
            '"' => quoted = !quoted,
            '[' if !quoted => bracket = true,
            ']' => bracket = false,
            'y' | 'Y' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' if !quoted && !bracket => return true,
            _ => {}
        }
    }
    false
}

impl Book {
    fn open(k: &mut Pack) -> Res<Self> {
        let (w, r) = (k.get("xl/workbook.xml")?, k.get("xl/_rels/workbook.xml.rels")?);
        let (w, r) = (xml(&w)?, xml(&r)?);
        let target: HashMap<&str, String> = kids(r.root_element(), "Relationship")
            .filter_map(|n| {
                let t = n.attribute("Target")?;
                Some((n.attribute("Id")?, t.strip_prefix('/').map(String::from).unwrap_or(format!("xl/{t}"))))
            })
            .collect();
        let id = |n: Node| n.attributes().find(|a| a.name() == "id" && a.namespace().is_some()).map(|a| a.value().to_string());
        let sheets = kid(w.root_element(), "sheets").into_iter().flat_map(|s| kids(s, "sheet")).filter_map(|n| Some((n.attribute("name")?.to_string(), target.get(id(n)?.as_str())?.clone()))).filter(|(_, p)| p.contains("worksheets/")).collect();
        let old = kid(w.root_element(), "workbookPr").and_then(|n| n.attribute("date1904")).is_some_and(|v| v == "1" || v == "true");
        let names = k.names();
        let strings = match names.iter().find(|n| n.eq_ignore_ascii_case("xl/sharedStrings.xml")) {
            Some(n) => kids(xml(&k.get(n)?)?.root_element(), "si").map(rich).collect(),
            None => vec![],
        };
        let mut dates = HashSet::new();
        if names.iter().any(|n| n == "xl/styles.xml") {
            let t = k.get("xl/styles.xml")?;
            let s = xml(&t)?;
            let list = |a: &str| kid(s.root_element(), a);
            let custom: HashSet<&str> = list("numFmts").into_iter().flat_map(|n| kids(n, "numFmt")).filter(|n| is_date(n.attribute("formatCode").unwrap_or(""))).filter_map(|n| n.attribute("numFmtId")).collect();
            for (i, x) in list("cellXfs").into_iter().flat_map(|n| kids(n, "xf")).enumerate() {
                let f = x.attribute("numFmtId").unwrap_or("0");
                if custom.contains(f) || matches!(f.parse(), Ok(14..=22 | 45..=47)) {
                    dates.insert(i);
                }
            }
        }
        Ok(Self { sheets, strings, dates, epoch: if old { -24_107 } else { -25_569 } })
    }
    fn styled_date(&self, style: Option<&str>) -> bool {
        style.and_then(|s| s.parse().ok()).is_some_and(|s: usize| self.dates.contains(&s))
    }
    fn show(&self, c: Node) -> String {
        let v = kid(c, "v").and_then(|v| v.text()).unwrap_or("");
        let t = match c.attribute("t").unwrap_or("n") {
            "s" => v.trim().parse().ok().and_then(|i: usize| self.strings.get(i)).cloned().unwrap_or_default(),
            "inlineStr" => kid(c, "is").map(rich).unwrap_or_default(),
            "b" => if v == "1" { "TRUE" } else { "FALSE" }.into(),
            "n" if self.styled_date(c.attribute("s")) => v.parse().ok().and_then(|n| date(n, self.epoch)).unwrap_or(v.into()),
            _ => v.into(),
        };
        match kid(c, "f") {
            Some(f) if f.text().is_some() => format!("{t} (={})", f.text().unwrap()).trim().into(),
            Some(_) => format!("{t} (formula)").trim().into(),
            None => t,
        }
    }
}

/// Baris dengan nomornya; nomor yang tidak ditulis berarti lanjutan dari sebelumnya.
fn rows<'a, 'i>(data: Node<'a, 'i>) -> Vec<(u32, Node<'a, 'i>)> {
    let mut n = 0;
    kids(data, "row")
        .map(|r| {
            n = r.attribute("r").and_then(|v| v.parse().ok()).unwrap_or(n + 1);
            (n, r)
        })
        .collect()
}

fn cells<'a, 'i>(row: Node<'a, 'i>) -> Vec<(u32, Node<'a, 'i>)> {
    let mut n = 0;
    kids(row, "c")
        .map(|c| {
            n = c.attribute("r").and_then(cell_ref).map(|r| r.1).unwrap_or(n + 1);
            (n, c)
        })
        .collect()
}

pub fn text(k: &mut Pack) -> Res<String> {
    let b = Book::open(k)?;
    let mut out = vec!["(Each line: row number, then column=value.)".to_string()];
    for (name, part) in &b.sheets {
        out.push(format!("[Sheet: {name}]"));
        let t = k.get(part)?;
        let d = xml(&t)?;
        for (r, row) in kid(d.root_element(), "sheetData").map(rows).unwrap_or_default() {
            let v: Vec<String> = cells(row).into_iter().map(|(c, n)| (c, b.show(n))).filter(|(_, t)| !t.is_empty()).map(|(c, t)| format!("{}={}", col_name(c), t.replace('\n', "\\n"))).collect();
            if !v.is_empty() {
                out.push(format!("{r}: {}", v.join(" | ")));
            }
        }
    }
    Ok(out.join("\n"))
}

/// Isi sel tanpa pembungkusnya: (atribut jenis, isi).
fn content(px: &str, v: &Value, date: Option<i64>) -> Res<(&'static str, String)> {
    if let Some(d) = date {
        return Ok(("", format!("<{px}v>{d}</{px}v>")));
    }
    Ok(match v {
        Value::Null => ("", String::new()),
        Value::Number(n) => ("", format!("<{px}v>{n}</{px}v>")),
        Value::Bool(b) => (" t=\"b\"", format!("<{px}v>{}</{px}v>", *b as u8)),
        Value::String(s) if s.len() > 1 && s.starts_with('=') => ("", format!("<{px}f>{}</{px}f>", esc(&s[1..]))),
        Value::String(s) if s.is_empty() => ("", String::new()),
        Value::String(s) if s.encode_utf16().count() <= 32_767 => (" t=\"inlineStr\"", format!("<{px}is><{px}t xml:space=\"preserve\">{}</{px}t></{px}is>", esc(s))),
        Value::String(_) => return Err("A cell can hold at most 32767 characters.".into()),
        _ => return Err("A cell value must be text, a number, true/false or null.".into()),
    })
}

type Edits<'v> = BTreeMap<u32, BTreeMap<u32, (&'v Value, Option<String>)>>;

pub fn edit(mut k: Pack, a: &Value) -> Res<(Vec<u8>, String)> {
    let b = Book::open(&mut k)?;
    let find = |v: &Value| -> Res<usize> {
        match v["sheet"].as_str().filter(|s| !s.is_empty()) {
            None if b.sheets.is_empty() => Err("The workbook has no worksheets.".into()),
            None => Ok(0),
            Some(s) => b.sheets.iter().position(|x| x.0.to_lowercase() == s.to_lowercase()).ok_or_else(|| format!("Sheet '{s}' does not exist. Available: {}", b.sheets.iter().map(|s| s.0.as_str()).collect::<Vec<_>>().join(", "))),
        }
    };
    let mut set: BTreeMap<usize, Edits> = BTreeMap::new();
    let mut n = 0;
    for (i, c) in a["cells"].as_array().into_iter().flatten().enumerate() {
        let (row, col) = c["cell"].as_str().and_then(cell_ref).ok_or(format!("cells[{i}].cell must look like B7"))?;
        let v = c.get("value").ok_or(format!("cells[{i}].value is missing"))?;
        set.entry(find(c)?).or_default().entry(row).or_default().insert(col, (v, None));
        n += 1;
    }
    let mut add: BTreeMap<usize, Vec<&Vec<Value>>> = BTreeMap::new();
    for (i, r) in a["add_rows"].as_array().into_iter().flatten().enumerate() {
        add.entry(find(r)?).or_default().push(r["values"].as_array().filter(|v| v.len() <= MAX_COL as usize).ok_or(format!("add_rows[{i}].values must be a list"))?);
    }
    let mut note = vec![];
    if n > 0 {
        note.push(format!("Set {n} cell(s)."));
    }
    let touched: std::collections::BTreeSet<usize> = set.keys().chain(add.keys()).copied().collect();
    for i in touched {
        let (name, part) = &b.sheets[i];
        let t = k.get(part)?;
        let d = xml(&t)?;
        let mut e = set.remove(&i).unwrap_or_default();
        let new = add.remove(&i).unwrap_or_default();
        if !new.is_empty() {
            let first = add_rows(&d, &mut e, &new)?;
            note.push(format!("Added {} row(s) from row {first} in {name}.", new.len()));
        }
        let done = sheet(&t, &d, &b, &e)?;
        xml(&done)?;
        k.set(part, done);
    }
    recalculate(&mut k)?;
    note.push("Formulas recalculate when the file is opened in Excel.".into());
    Ok((k.save()?, note.join(" ")))
}

/// Menaruh baris baru di bawah baris berisi terakhir, dengan gaya baris itu. Mengembalikan nomor baris pertamanya.
fn add_rows<'v>(d: &roxmltree::Document, e: &mut Edits<'v>, new: &[&'v Vec<Value>]) -> Res<u32> {
    let list = kid(d.root_element(), "sheetData").map(rows).unwrap_or_default();
    let filled = |r: &Node| cells(*r).iter().any(|(_, c)| ["v", "f", "is"].iter().any(|k| kid(*c, k).is_some()));
    let last = list.iter().filter(|(_, r)| filled(r)).max_by_key(|x| x.0);
    // Baris judul biasanya di baris 1; gayanya tidak ditiru.
    let style: HashMap<u32, String> = last.filter(|l| l.0 > 1).map(|l| cells(l.1)).unwrap_or_default().into_iter().filter_map(|(c, n)| Some((c, n.attribute("s")?.to_string()))).collect();
    let typed = e.iter().filter(|(_, c)| c.values().any(|v| !v.0.is_null())).map(|(r, _)| *r).max();
    let first = last.map_or(0, |l| l.0).max(typed.unwrap_or(0)) + 1;
    if first as usize + new.len() > MAX_ROW as usize {
        return Err("The sheet is full.".into());
    }
    for (i, vals) in new.iter().enumerate() {
        let row = e.entry(first + i as u32).or_default();
        for (c, v) in vals.iter().enumerate() {
            row.insert(c as u32 + 1, (v, style.get(&(c as u32 + 1)).cloned()));
        }
    }
    Ok(first)
}

/// Menyisipkan di akhir isi elemen, juga bila elemennya kosong (`<row/>`).
fn at_end(raw: &str, n: Node, inner: String, cuts: &mut Vec<(usize, usize, String)>) {
    let r = n.range();
    let tag = &raw[r.clone()];
    if tag.ends_with("/>") {
        let name = tag[1..].split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
        cuts.push((r.end - 2, r.end, format!(">{inner}</{name}>")));
    } else {
        let at = r.start + tag.rfind("</").unwrap_or(tag.len());
        cuts.push((at, at, inner));
    }
}

fn sheet(raw: &str, d: &roxmltree::Document, b: &Book, e: &Edits) -> Res<String> {
    let data = kid(d.root_element(), "sheetData").ok_or("The sheet has no data area.")?;
    let tag = raw[data.range()].split(|c: char| c.is_whitespace() || c == '/' || c == '>').next().unwrap_or("");
    let px = tag.trim_start_matches('<').trim_end_matches("sheetData");
    let make = |r: u32, c: u32, v: &Value, s: Option<&str>| -> Res<String> {
        let day = v.as_str().filter(|_| b.styled_date(s)).and_then(|t| serial(t, b.epoch));
        let (kind, inner) = content(px, v, day)?;
        let s = s.map(|s| format!(" s=\"{}\"", esc(s))).unwrap_or_default();
        Ok(format!("<{px}c r=\"{}{r}\"{s}{kind}>{inner}</{px}c>", col_name(c)))
    };
    let mut cuts = vec![];
    if let Some(n) = kid(d.root_element(), "dimension") {
        cuts.push((n.range().start, n.range().end, String::new()));
    }
    // Setelah ada sisipan, nomor yang tadinya tersirat harus ditulis.
    let number = |n: Node, tag: &str, r: String| {
        let at = n.range().start + 1 + px.len() + tag.len();
        (at, at, format!(" r=\"{r}\""))
    };
    let old = rows(data);
    if old.windows(2).any(|w| w[0].0 >= w[1].0) {
        return Err("The sheet has rows in an unusual order and cannot be edited safely.".into());
    }
    for (r, n) in &old {
        if n.attribute("r").is_none() {
            cuts.push(number(*n, "row", r.to_string()));
        }
        let Some(want) = e.get(r) else { continue };
        if let Some(s) = n.attribute_node("spans") {
            cuts.push((s.range().start, s.range().end, String::new()));
        }
        let have = cells(*n);
        for (c, x) in &have {
            let Some((v, _)) = want.get(c) else {
                if x.attribute("r").is_none() {
                    cuts.push(number(*x, "c", format!("{}{r}", col_name(*c))));
                }
                continue;
            };
            if kid(*x, "f").is_some_and(|f| f.has_attribute("ref")) {
                return Err(format!("{}{r} holds a formula shared with other cells. Change it in Excel, or write the formula to those cells separately.", col_name(*c)));
            }
            cuts.push((x.range().start, x.range().end, make(*r, *c, v, x.attribute("s"))?));
        }
        let mut tail = String::new();
        for (c, (v, s)) in want.iter().filter(|(c, _)| !have.iter().any(|h| h.0 == **c)) {
            // Sel baru mengikuti gaya barisnya bila ada.
            let cell = make(*r, *c, v, s.as_deref().or(n.attribute("s")))?;
            match have.iter().find(|h| h.0 > *c) {
                Some((_, x)) => cuts.push((x.range().start, x.range().start, cell)),
                None => tail += &cell,
            }
        }
        if !tail.is_empty() {
            at_end(raw, *n, tail, &mut cuts);
        }
    }
    let mut tail = String::new();
    for (r, want) in e.iter().filter(|(r, _)| old.binary_search_by_key(*r, |o| o.0).is_err()) {
        let mut row = format!("<{px}row r=\"{r}\">");
        for (c, (v, s)) in want {
            row += &make(*r, *c, v, s.as_deref())?;
        }
        row += &format!("</{px}row>");
        match old.iter().find(|o| o.0 > *r) {
            Some((_, n)) => cuts.push((n.range().start, n.range().start, row)),
            None => tail += &row,
        }
    }
    if !tail.is_empty() {
        at_end(raw, data, tail, &mut cuts);
    }
    splice(raw, cuts)
}

/// Hasil rumus yang tersimpan sudah basi: minta Excel menghitung ulang saat dibuka.
fn recalculate(k: &mut Pack) -> Res<()> {
    let drop = |k: &mut Pack, part: &str, attr: &str| -> Res<()> {
        let t = k.get(part)?;
        let d = xml(&t)?;
        let cuts: Vec<_> = d.root_element().children().filter(|n| n.attribute(attr).is_some_and(|v| v.ends_with("calcChain.xml"))).map(|n| (n.range().start, n.range().end, String::new())).collect();
        let new = splice(&t, cuts)?;
        k.set(part, new);
        Ok(())
    };
    if k.names().iter().any(|n| n == "xl/calcChain.xml") {
        drop(k, "[Content_Types].xml", "PartName")?;
        drop(k, "xl/_rels/workbook.xml.rels", "Target")?;
        k.remove("xl/calcChain.xml");
    }
    let t = k.get("xl/workbook.xml")?;
    let d = xml(&t)?;
    let root = d.root_element();
    let cut = if let Some(c) = kid(root, "calcPr") {
        match c.attribute_node("fullCalcOnLoad") {
            Some(a) => (a.range().start, a.range().end, "fullCalcOnLoad=\"1\"".to_string()),
            None => {
                let raw = &t[c.range()];
                let at = c.range().start + raw.find("calcPr").unwrap() + 6;
                (at, at, " fullCalcOnLoad=\"1\"".into())
            }
        }
    } else {
        // Urutan elemen di sini diatur ketat oleh Excel.
        let Some(after) = ["definedNames", "externalReferences", "functionGroups", "sheets"].iter().find_map(|n| kid(root, n)) else { return Ok(()) };
        let raw = &t[after.range()];
        let px = raw[1..].split(after.tag_name().name()).next().unwrap_or("");
        (after.range().end, after.range().end, format!("<{px}calcPr fullCalcOnLoad=\"1\"/>"))
    };
    let new = splice(&t, vec![cut])?;
    k.set("xl/workbook.xml", new);
    Ok(())
}

pub fn create(a: &Value) -> Res<Vec<u8>> {
    let list = a["sheets"].as_array().filter(|l| !l.is_empty()).ok_or("Missing or invalid argument 'sheets'")?;
    let mut seen = HashSet::new();
    let mut parts = vec![];
    let mut names = String::new();
    for (i, s) in list.iter().enumerate() {
        let name = s["name"].as_str().unwrap_or("").trim();
        if name.is_empty() || name.chars().count() > 31 || name.contains(['[', ']', ':', '*', '?', '/', '\\']) || name.starts_with('\'') || name.ends_with('\'') {
            return Err(format!("sheets[{i}].name must be 1-31 characters without []:*?/\\"));
        }
        if !seen.insert(name.to_lowercase()) {
            return Err(format!("Two sheets are named '{name}'"));
        }
        names += &format!("<sheet name=\"{}\" sheetId=\"{}\" r:id=\"rId{}\"/>", esc(name), i + 1, i + 1);
        let mut wide: Vec<usize> = vec![];
        let mut body = String::new();
        for (r, row) in s["rows"].as_array().into_iter().flatten().enumerate() {
            let row = row.as_array().filter(|x| x.len() <= MAX_COL as usize).ok_or(format!("sheets[{i}].rows[{r}] must be a list"))?;
            body += &format!("<row r=\"{}\">", r + 1);
            for (c, v) in row.iter().enumerate() {
                wide.resize(wide.len().max(c + 1), 8);
                wide[c] = wide[c].max(plain(v).chars().count().min(60));
                let (kind, inner) = content("", v, None)?;
                let bold = if r == 0 { " s=\"1\"" } else { "" };
                body += &format!("<c r=\"{}{}\"{bold}{kind}>{inner}</c>", col_name(c as u32 + 1), r + 1);
            }
            body += "</row>";
        }
        let cols: String = wide.iter().enumerate().map(|(c, w)| format!("<col min=\"{0}\" max=\"{0}\" width=\"{1}\" customWidth=\"1\"/>", c + 1, w + 3)).collect();
        let cols = if cols.is_empty() { cols } else { format!("<cols>{cols}</cols>") };
        parts.push(format!("<worksheet xmlns=\"{NS}\"><sheetViews><sheetView workbookViewId=\"0\"><pane ySplit=\"1\" topLeftCell=\"A2\" activePane=\"bottomLeft\" state=\"frozen\"/></sheetView></sheetViews>{cols}<sheetData>{body}</sheetData></worksheet>"));
    }
    let files: Vec<String> = (1..=parts.len()).map(|i| format!("worksheets/sheet{i}.xml")).collect();
    let mut types = vec![("xl/workbook.xml".to_string(), "spreadsheetml.sheet.main"), ("xl/styles.xml".to_string(), "spreadsheetml.styles")];
    types.extend(files.iter().map(|f| (format!("xl/{f}"), "spreadsheetml.worksheet")));
    let mut links: Vec<(&str, String)> = files.iter().map(|f| ("worksheet", f.clone())).collect();
    links.push(("styles", "styles.xml".into()));
    let styles = format!("<styleSheet xmlns=\"{NS}\"><fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font><font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"2\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/><xf numFmtId=\"0\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyFont=\"1\"/></cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>");
    let mut out = vec![
        ("[Content_Types].xml", content_types(&types)),
        ("_rels/.rels", rels(&[("officeDocument", "xl/workbook.xml".into())])),
        ("xl/workbook.xml", format!("<workbook xmlns=\"{NS}\" xmlns:r=\"{REL}\"><sheets>{names}</sheets><calcPr fullCalcOnLoad=\"1\"/></workbook>")),
        ("xl/_rels/workbook.xml.rels", rels(&links)),
        ("xl/styles.xml", styles),
    ];
    let paths: Vec<String> = files.iter().map(|f| format!("xl/{f}")).collect();
    out.extend(paths.iter().map(String::as_str).zip(parts));
    pack(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_cell_names() {
        assert_eq!((cell_ref("AB12"), cell_ref("xfd1"), cell_ref("A0"), cell_ref("7"), cell_ref("ZZZZ1")), (Some((12, 28)), Some((1, 16384)), None, None, None));
        assert_eq!((col_name(1), col_name(26), col_name(28), col_name(16384)), ("A".into(), "Z".into(), "AB".into(), "XFD".into()));
        assert_eq!(date(45292.5, -25_569).unwrap(), "2024-01-01 12:00");
        assert_eq!((serial("2024-01-01", -25_569), serial("2024-02-31", -25_569)), (Some(45292), None));
        assert!(is_date("dd/mm/yyyy") && !is_date("\"Rp\"#,##0") && !is_date("[Red]0.00"));
    }
}
