use super::{Block, Pack, Res, content_types, esc, pack, plain, rels, splice, xml};
use roxmltree::Node;
use serde_json::Value;
use std::collections::HashMap;
use std::ops::Range;

const NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

fn is(n: Node, name: &str) -> bool {
    n.is_element() && n.tag_name().name() == name && n.tag_name().namespace().is_some_and(|x| x.contains("wordprocessingml"))
}

/// Potongan teks satu paragraf. `at` kosong untuk tab dan ganti baris.
struct Seg {
    at: Option<Range<usize>>,
    text: String,
}

/// Isi paragraf ini saja; kotak teks di dalamnya adalah paragraf tersendiri.
fn segs(p: Node) -> Vec<Seg> {
    p.descendants()
        .filter(|n| ["t", "tab", "br", "cr"].iter().any(|k| is(*n, k)))
        // <w:tab> di pengaturan paragraf adalah letak tab, bukan isi.
        .filter(|n| n.parent().is_some_and(|r| is(r, "r")) && n.ancestors().find(|a| is(*a, "p")) == Some(p))
        .map(|n| match n.tag_name().name() {
            "t" => Seg { at: Some(n.range()), text: n.text().unwrap_or("").into() },
            "tab" => Seg { at: None, text: "\t".into() },
            _ => Seg { at: None, text: "\n".into() },
        })
        .collect()
}

fn fallback(n: Node) -> bool {
    n.ancestors().any(|a| a.tag_name().name() == "Fallback")
}

fn line(p: Node, out: &mut Vec<String>) {
    let t: String = segs(p).into_iter().map(|s| s.text).collect();
    if !t.trim().is_empty() {
        out.push(t);
    }
    // Kotak teks.
    for q in p.descendants().filter(|q| *q != p && is(*q, "p") && !fallback(*q)) {
        let t: String = segs(q).into_iter().map(|s| s.text).collect();
        if !t.trim().is_empty() {
            out.push(t);
        }
    }
}

fn walk(n: Node, out: &mut Vec<String>, depth: usize) {
    if depth > 60 {
        return;
    }
    for c in n.children() {
        if is(c, "p") {
            line(c, out);
        } else if is(c, "tr") {
            let cells = c.descendants().filter(|x| is(*x, "tc") && x.ancestors().find(|a| is(*a, "tr")) == Some(c));
            let row: Vec<String> = cells
                .map(|x| {
                    let mut v = vec![];
                    walk(x, &mut v, depth + 1);
                    v.join(" / ")
                })
                .collect();
            out.push(format!("| {} |", row.join(" | ")));
        } else if c.is_element() {
            walk(c, out, depth + 1);
        }
    }
}

/// Isi utama lebih dulu, lalu kepala, kaki, dan catatan kaki.
fn parts(k: &Pack) -> Vec<String> {
    let mut v: Vec<String> = k
        .names()
        .into_iter()
        .filter(|n| n.strip_prefix("word/").and_then(|n| n.strip_suffix(".xml")).is_some_and(|n| ["header", "footer", "footnotes", "endnotes"].iter().any(|p| n.starts_with(p))))
        .collect();
    v.sort();
    v.insert(0, "word/document.xml".into());
    v
}

pub fn text(k: &mut Pack) -> Res<String> {
    let mut out = vec![];
    for (i, name) in parts(k).iter().enumerate() {
        let t = k.get(name)?;
        let mut v = vec![];
        walk(xml(&t)?.root_element(), &mut v, 0);
        if i > 0 && !v.is_empty() {
            out.push(format!("\n[{}]", name.trim_start_matches("word/").trim_end_matches(".xml")));
        }
        out.extend(v);
    }
    Ok(if out.is_empty() { "(the document has no text)".into() } else { out.join("\n") })
}

/// Isi satu <w:t>, dengan tab dan ganti baris sebagai elemennya sendiri.
fn run_text(t: &str) -> String {
    let open = "<w:t xml:space=\"preserve\">";
    format!("{open}{}</w:t>", esc(t).replace("\r\n", "\n").replace('\n', &format!("</w:t><w:br/>{open}")).replace('\t', &format!("</w:t><w:tab/>{open}")))
}

pub fn edit(mut k: Pack, a: &Value) -> Res<(Vec<u8>, String)> {
    let mut finds = vec![];
    for (i, r) in a["replace"].as_array().into_iter().flatten().enumerate() {
        match (r["find"].as_str().filter(|f| !f.is_empty()), r["with"].as_str()) {
            (Some(f), Some(w)) => finds.push((f, w)),
            _ => return Err(format!("replace[{i}] needs find and with")),
        }
    }
    let mut hits = vec![0; finds.len()];
    for (i, name) in parts(&k).iter().enumerate() {
        let t = k.get(name)?;
        let d = xml(&t)?;
        if d.root_element().lookup_prefix(d.root_element().tag_name().namespace().unwrap_or("")) != Some("w") {
            return Err("This docx uses an unusual structure that cannot be edited safely.".into());
        }
        let mut cuts = vec![];
        for p in d.descendants().filter(|n| is(*n, "p")) {
            replace(p, &finds, &mut hits, &mut cuts)?;
        }
        if i == 0 {
            append(&d, a, &mut cuts)?;
        }
        if !cuts.is_empty() {
            let new = splice(&t, cuts)?;
            xml(&new)?;
            k.set(name, new);
        }
    }
    if let Some(i) = hits.iter().position(|h| *h == 0) {
        return Err(format!("replace[{i}].find was not found inside one paragraph: \"{}\". Read the file again and copy the text exactly.", finds[i].0));
    }
    let added = a["append"].as_array().map_or(0, Vec::len);
    let mut note = vec![];
    if !hits.is_empty() {
        note.push(format!("Replaced {} occurrence(s).", hits.iter().sum::<usize>()));
    }
    if added > 0 {
        note.push(format!("Added {added} paragraph(s)."));
    }
    Ok((k.save()?, note.join(" ")))
}

/// Satu kalimat sering terpecah menjadi beberapa potongan bergaya; pengganti memakai gaya potongan pertamanya.
fn replace(p: Node, finds: &[(&str, &str)], hits: &mut [usize], cuts: &mut Vec<(usize, usize, String)>) -> Res<()> {
    let mut list = segs(p);
    let full: String = list.iter().map(|s| s.text.as_str()).collect();
    let mut found = vec![];
    for (i, (f, w)) in finds.iter().enumerate() {
        for (at, _) in full.match_indices(f) {
            found.push((at, at + f.len(), *w));
            if !fallback(p) {
                hits[i] += 1;
            }
        }
    }
    if found.is_empty() {
        return Ok(());
    }
    found.sort_by_key(|f| f.0);
    if found.windows(2).any(|w| w[0].1 > w[1].0) {
        return Err("Two replacements touch the same text. Merge them into one.".into());
    }
    let mut starts = vec![];
    let mut n = 0;
    for s in &list {
        starts.push(n);
        n += s.text.len();
    }
    let mut changed = HashMap::new();
    for (a, b, w) in found.into_iter().rev() {
        let mut first = true;
        for (i, s) in list.iter_mut().enumerate() {
            let (x, y) = (a.max(starts[i]), b.min(starts[i] + full_len(&starts, i, full.len())));
            if x >= y {
                continue;
            }
            if s.at.is_none() {
                return Err("find may not include a tab or line break. Replace the text around it instead.".into());
            }
            s.text.replace_range(x - starts[i]..y - starts[i], if first { w } else { "" });
            first = false;
            changed.insert(i, ());
        }
    }
    for i in changed.into_keys() {
        let r = list[i].at.clone().unwrap();
        cuts.push((r.start, r.end, run_text(&list[i].text)));
    }
    Ok(())
}

/// Panjang asli potongan ke-i. Penggantian dari belakang tidak menggeser yang di depannya.
fn full_len(starts: &[usize], i: usize, total: usize) -> usize {
    starts.get(i + 1).copied().unwrap_or(total) - starts[i]
}

fn append(d: &roxmltree::Document, a: &Value, cuts: &mut Vec<(usize, usize, String)>) -> Res<()> {
    let Some(list) = a["append"].as_array().filter(|l| !l.is_empty()) else { return Ok(()) };
    let body = d.root_element().children().find(|n| is(*n, "body")).ok_or("The document has no body.")?;
    let raw = &d.input_text()[body.range()];
    let at = match body.children().filter(|n| n.is_element()).last().filter(|n| is(*n, "sectPr")) {
        Some(s) => s.range().start,
        None => body.range().start + raw.rfind("</").ok_or("The document is empty.")?,
    };
    let new = list.iter().map(|t| format!("<w:p><w:r>{}</w:r></w:p>", run_text(&plain(t)))).collect();
    cuts.push((at, at, new));
    Ok(())
}

pub fn create(blocks: &[Block]) -> Res<Vec<u8>> {
    let p = |style: &str, t: &str| format!("<w:p><w:pPr>{style}</w:pPr><w:r>{}</w:r></w:p>", run_text(t));
    let mut b = String::new();
    for x in blocks {
        match x {
            Block::Title(t) => b += &p("<w:pStyle w:val=\"Title\"/>", t),
            Block::Heading(t) => b += &p("<w:pStyle w:val=\"Heading1\"/>", t),
            Block::Text(t) => b += &p("", t),
            Block::Bullet(t) => b += &p("<w:pStyle w:val=\"ListBullet\"/>", t),
            Block::Table(rows) => {
                let w = 9070 / rows[0].len();
                b += "<w:tbl><w:tblPr><w:tblStyle w:val=\"TableGrid\"/><w:tblW w:w=\"5000\" w:type=\"pct\"/></w:tblPr><w:tblGrid>";
                b += &format!("<w:gridCol w:w=\"{w}\"/>").repeat(rows[0].len());
                b += "</w:tblGrid>";
                for (i, r) in rows.iter().enumerate() {
                    b += if i == 0 { "<w:tr><w:trPr><w:tblHeader/></w:trPr>" } else { "<w:tr>" };
                    for c in r {
                        let bold = if i == 0 { "<w:rPr><w:b/></w:rPr>" } else { "" };
                        b += &format!("<w:tc><w:tcPr><w:tcW w:w=\"{w}\" w:type=\"dxa\"/></w:tcPr><w:p><w:pPr><w:spacing w:before=\"40\" w:after=\"40\"/></w:pPr><w:r>{bold}{}</w:r></w:p></w:tc>", run_text(c));
                    }
                    b += "</w:tr>";
                }
                b += "</w:tbl><w:p/>";
            }
        }
    }
    let style = |id: &str, name: &str, ppr: &str, rpr: &str| format!("<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/><w:pPr>{ppr}</w:pPr><w:rPr>{rpr}</w:rPr></w:style>");
    let edge: String = ["top", "left", "bottom", "right", "insideH", "insideV"].iter().map(|e| format!("<w:{e} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"BFBFBF\"/>")).collect();
    let styles = format!(
        "<w:styles xmlns:w=\"{NS}\"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" w:cs=\"Calibri\"/><w:sz w:val=\"22\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"140\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style>{}{}{}<w:style w:type=\"table\" w:styleId=\"TableGrid\"><w:name w:val=\"Table Grid\"/><w:tblPr><w:tblBorders>{edge}</w:tblBorders><w:tblCellMar><w:left w:w=\"100\" w:type=\"dxa\"/><w:right w:w=\"100\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr></w:style></w:styles>",
        style("Title", "Title", "<w:spacing w:after=\"240\"/>", "<w:b/><w:sz w:val=\"44\"/>"),
        style("Heading1", "heading 1", "<w:keepNext/><w:spacing w:before=\"280\" w:after=\"100\"/><w:outlineLvl w:val=\"0\"/>", "<w:b/><w:sz w:val=\"28\"/>"),
        style("ListBullet", "List Bullet", "<w:numPr><w:numId w:val=\"1\"/></w:numPr><w:spacing w:after=\"60\"/>", ""),
    );
    let numbering = format!("<w:numbering xmlns:w=\"{NS}\"><w:abstractNum w:abstractNumId=\"0\"><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/><w:numFmt w:val=\"bullet\"/><w:lvlText w:val=\"•\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"454\" w:hanging=\"284\"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num></w:numbering>");
    let doc = format!("<w:document xmlns:w=\"{NS}\"><w:body>{b}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1418\" w:right=\"1418\" w:bottom=\"1418\" w:left=\"1418\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>");
    pack(&[
        ("[Content_Types].xml", content_types(&[("word/document.xml".into(), "wordprocessingml.document.main"), ("word/styles.xml".into(), "wordprocessingml.styles"), ("word/numbering.xml".into(), "wordprocessingml.numbering")])),
        ("_rels/.rels", rels(&[("officeDocument", "word/document.xml".into())])),
        ("word/document.xml", doc),
        ("word/_rels/document.xml.rels", rels(&[("styles", "styles.xml".into()), ("numbering", "numbering.xml".into())])),
        ("word/styles.xml", styles),
        ("word/numbering.xml", numbering),
    ])
}
