use super::*;
use serde_json::json;

fn blocks_all() -> Value {
    json!({"blocks": [
        {"kind": "title", "text": "Laporan Penjualan"}, {"kind": "heading", "text": "Ringkasan"},
        {"kind": "text", "text": format!("Harga “naik” 5% – café. {}", "Kalimat panjang supaya terlipat ke baris berikutnya. ".repeat(6))},
        {"kind": "bullet", "text": "Poin satu"}, {"kind": "bullet", "text": "Poin dua & tiga <aman>"},
        {"kind": "table", "rows": (0..60).map(|i| if i == 0 { vec!["Barang".into(), "Jumlah".into(), "Catatan".into()] } else { vec![format!("Barang {i}"), (i * 7).to_string(), "stok gudang utama".into()] }).collect::<Vec<Vec<String>>>()}
    ]})
}

fn read(ext: &str, b: &[u8]) -> String {
    text(ext, b).unwrap().unwrap()
}

/// OFFICE_UJI=folder menyimpan hasilnya untuk dibuka dengan program lain.
fn keep(name: &str, b: &[u8]) {
    if let Ok(d) = std::env::var("OFFICE_UJI") {
        std::fs::write(std::path::Path::new(&d).join(name), b).unwrap();
    }
}

#[test]
fn word_round_trip_and_replacing_across_styles() {
    let b = create("docx", &blocks_all()).unwrap();
    keep("baru.docx", &b);
    let t = read("docx", &b);
    assert!(t.contains("Laporan Penjualan") && t.contains("Poin dua & tiga <aman>") && t.contains("| Barang 1 | 7 | stok gudang utama |"), "{t}");

    let ns = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";
    let raw = |body: &str| pack(&[("word/document.xml", format!("<w:document {ns}><w:body>{body}<w:sectPr/></w:body></w:document>")), ("word/header1.xml", format!("<w:hdr {ns}><w:p><w:r><w:t>PT Lama</w:t></w:r></w:p></w:hdr>")), ("word/media/x.bin", "tetap".into())]).unwrap();
    let b = raw("<w:p><w:pPr><w:tabs><w:tab w:val=\"left\"/></w:tabs></w:pPr><w:r><w:t>Kepada P</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>T La</w:t></w:r><w:r><w:t>ma, A dan B</w:t><w:tab/><w:t>x</w:t></w:r></w:p>");
    let a = json!({"replace": [{"find": "PT Lama", "with": "CV Baru & Co"}, {"find": "A", "with": "B"}, {"find": "B", "with": "A"}], "append": ["Baris\nbaru"]});
    let (n, note) = edit("docx", &b, &a).unwrap();
    assert_eq!(read("docx", &n), "Kepada CV Baru & Co, B dan A\tx\nBaris\nbaru\n\n[header1]\nCV Baru & Co");
    assert!(note.contains("4 occurrence") && Pack::open(&n).unwrap().get("word/document.xml").unwrap().contains("<w:b/>"));
    assert!(Pack::open(&n).unwrap().get("word/media/x.bin").unwrap().contains("tetap"));
    assert!(edit("docx", &b, &json!({"replace": [{"find": "tidak ada", "with": ""}]})).unwrap_err().contains("not found"));
    assert!(edit("docx", &b, &json!({"cells": [{"cell": "A1", "value": 1}]})).is_err());
}

#[test]
fn excel_round_trip_and_cell_edits() {
    let b = create("xlsx", &json!({"sheets": [{"name": "Data", "rows": [["Nama", "Harga"], ["Kopi", 15000], ["Teh", 8000.5], ["Total", "=SUM(B2:B3)"]]}, {"name": "Lain & Baru", "rows": []}]})).unwrap();
    keep("baru.xlsx", &b);
    assert!(read("xlsx", &b).contains("4: A=Total | B=(=SUM(B2:B3))"));
    let (n, _) = edit("xlsx", &b, &json!({"cells": [{"cell": "b2", "value": 17000}, {"cell": "D2", "value": "baru <1>"}, {"cell": "A3", "value": null}, {"sheet": "lain & baru", "cell": "C5", "value": true}], "add_rows": [{"values": ["Susu", 9000]}, {"values": ["Gula"]}]})).unwrap();
    keep("ubah.xlsx", &n);
    let t = read("xlsx", &n);
    assert!(t.contains("2: A=Kopi | B=17000 | D=baru <1>\n3: B=8000.5\n4: A=Total | B=(=SUM(B2:B3))\n5: A=Susu | B=9000\n6: A=Gula\n[Sheet: Lain & Baru]\n5: C=TRUE"), "{t}");
    assert!(edit("xlsx", &b, &json!({"cells": [{"sheet": "X", "cell": "A1", "value": 1}]})).unwrap_err().contains("Data"));
    assert!(create("xlsx", &json!({"sheets": [{"name": "a/b", "rows": []}]})).is_err());
}

/// Bentuk yang ditulis program lain: awalan x:, nomor tersirat, teks bersama, tanggal, dan rantai hitung.
#[test]
fn excel_from_other_programs_keeps_its_shape() {
    let ns = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let b = pack(&[
        ("[Content_Types].xml", content_types(&[("xl/calcChain.xml".into(), "x"), ("xl/workbook.xml".into(), "y")])),
        ("xl/workbook.xml", format!("<x:workbook xmlns:x=\"{ns}\" xmlns:r=\"{REL}\"><x:sheets><x:sheet name=\"S\" sheetId=\"1\" r:id=\"rId1\"/></x:sheets><x:definedNames/></x:workbook>")),
        ("xl/_rels/workbook.xml.rels", rels(&[("worksheet", "/xl/worksheets/s.xml".into()), ("calcChain", "calcChain.xml".into())])),
        ("xl/calcChain.xml", "<a/>".into()),
        ("xl/sharedStrings.xml", format!("<sst xmlns=\"{ns}\"><si><r><t>Ko</t></r><r><t>pi</t></r></si></sst>")),
        ("xl/styles.xml", format!("<styleSheet xmlns=\"{ns}\"><cellXfs><xf numFmtId=\"0\"/><xf numFmtId=\"14\"/></cellXfs></styleSheet>")),
        ("xl/worksheets/s.xml", format!("<x:worksheet xmlns:x=\"{ns}\"><x:dimension ref=\"A1:C3\"/><x:sheetData><x:row spans=\"1:3\"><x:c t=\"s\"><x:v>0</x:v></x:c><x:c r=\"C1\" s=\"1\"><x:v>45292</x:v></x:c></x:row><x:row r=\"3\"/><x:row r=\"4\"><x:c r=\"A4\"><x:f t=\"shared\" ref=\"A4:A5\" si=\"0\">1+1</x:f><x:v>2</x:v></x:c><x:c r=\"B4\" s=\"1\"><x:v>45293</x:v></x:c></x:row></x:sheetData></x:worksheet>")),
    ])
    .unwrap();
    assert!(read("xlsx", &b).contains("1: A=Kopi | C=2024-01-01\n4: A=2 (=1+1) | B=2024-01-02"));
    let (n, _) = edit("xlsx", &b, &json!({"cells": [{"cell": "B1", "value": 5}, {"cell": "A3", "value": "=1+2"}, {"cell": "C1", "value": "2024-01-05"}], "add_rows": [{"values": [1, "2024-02-01"]}]})).unwrap();
    assert!(read("xlsx", &n).contains("1: A=Kopi | B=5 | C=2024-01-05\n3: A=(=1+2)\n4: A=2 (=1+1) | B=2024-01-02\n5: A=1 | B=2024-02-01"), "{}", read("xlsx", &n));
    let mut p = Pack::open(&n).unwrap();
    assert!(!p.names().iter().any(|n| n.contains("calcChain")) && !p.get("[Content_Types].xml").unwrap().contains("calcChain") && !p.get("xl/_rels/workbook.xml.rels").unwrap().contains("calcChain"));
    assert!(p.get("xl/workbook.xml").unwrap().contains("<x:definedNames/><x:calcPr fullCalcOnLoad=\"1\"/>"));
    assert!(!p.get("xl/worksheets/s.xml").unwrap().contains("dimension"));
    assert!(edit("xlsx", &b, &json!({"cells": [{"cell": "A4", "value": 1}]})).unwrap_err().contains("shared"));
}

#[test]
fn pdf_create_merge_and_really_drop_pages() {
    let b = create("pdf", &blocks_all()).unwrap();
    keep("baru.pdf", &b);
    let t = read("pdf", &b);
    assert!(t.contains("[Page 1 of 3]") && t.contains("Laporan Penjualan") && t.contains("Barang 59"), "{t}");
    let secret = create("pdf", &json!({"blocks": [{"kind": "text", "text": "x\n".repeat(80)}, {"kind": "text", "text": "RAHASIA"}]})).unwrap();
    let (m, n) = pdf_pages(&[(b.clone(), "3,1,1".into()), (secret, "1".into())]).unwrap();
    keep("gabung.pdf", &m);
    let t = read("pdf", &m);
    assert_eq!(n, 4);
    assert!(t.find("Barang 59").unwrap() < t.find("Laporan").unwrap() && t.matches("Laporan Penjualan").count() == 2 && !t.contains("RAHASIA"));
    // Tiga halaman unik, jadi hanya tiga isi yang tersimpan.
    let d = lopdf::Document::load_mem(&m).unwrap();
    assert_eq!(d.objects.values().filter(|o| o.as_stream().is_ok_and(|s| !s.dict.has(b"Type"))).count(), 3);
    assert!(pdf_pages(&[(b, "9".into())]).unwrap_err().contains("3 pages"));
    assert!(text("pdf", b"%PDF-1.4 rusak").is_err());
    assert!(create("pdf", &json!({"blocks": [{"kind": "text", "text": "日本"}]})).unwrap_err().contains("docx"));
}
