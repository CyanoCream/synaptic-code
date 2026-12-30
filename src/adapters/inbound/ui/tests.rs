//! Uji layar sungguhan terhadap toko tiruan. Jalankan: tests/layar.sh
use super::*;
use egui_kittest::{Harness, kittest::Queryable};
use std::time::Instant;

type H = Harness<'static, App>;

fn wait(h: &mut H, what: &str, ok: impl Fn(&H) -> bool) {
    let t = Instant::now();
    while !ok(h) {
        if t.elapsed() > Duration::from_secs(12) {
            shot(h, "gagal");
            panic!("tidak muncul: {what}");
        }
        std::thread::sleep(Duration::from_millis(30));
        h.run_steps(2);
    }
    h.run_steps(3);
}
fn see(h: &mut H, t: &str) {
    wait(h, t, |h| h.query_all_by_label_contains(t).next().is_some());
}
fn press(h: &mut H, t: &str) {
    see(h, t);
    h.query_all_by_label_contains(t).last().unwrap().click();
    h.run_steps(4);
}
fn exact(h: &mut H, t: &str) {
    wait(h, t, |h| h.query_all_by_label(t).next().is_some());
    h.query_all_by_label(t).last().unwrap().click();
    h.run_steps(4);
}
fn fill(h: &mut H, hint: &str, t: &str) {
    wait(h, hint, |h| h.query_all_by(|n| n.placeholder() == Some(hint)).next().is_some());
    h.query_all_by(|n| n.placeholder() == Some(hint)).next().unwrap().click();
    h.run_steps(5);
    h.event(egui::Event::Text(t.into()));
    h.run_steps(4);
}
fn shot(h: &mut H, n: &str) {
    if let Ok(d) = std::env::var("SYNAPTIC_SHOTS") {
        h.run_steps(2);
        h.render().unwrap().save(format!("{d}/{n}.png")).unwrap();
    }
}

#[test]
#[ignore = "butuh toko tiruan, lihat tests/layar.sh"]
fn login_sampai_dua_agent_bekerja() {
    let shop = std::env::var("SYNAPTIC_TEST_SHOP").unwrap();
    let work = PathBuf::from(std::env::var("SYNAPTIC_HOME").unwrap()).join("proyek");
    std::fs::create_dir_all(&work).unwrap();
    let hub = Hub::new(crate::ports());
    let h2 = hub.clone();
    let mut h: H = Harness::builder().with_size(vec2(1080.0, 740.0)).with_pixels_per_point(1.0).build_eframe(move |cc| start(&cc.egui_ctx, h2));
    h.run_steps(3);
    shot(&mut h, "1-selamat-datang");
    exact(&mut h, "Pakai API key sendiri");
    see(&mut h, "Hubungkan");
    shot(&mut h, "1b-api-key");
    press(&mut h, "Kembali");
    exact(&mut h, "Masuk dengan akun SynapticAI");
    see(&mut h, "Kata sandi");
    shot(&mut h, "1c-login");

    fill(&mut h, "nama-toko.synapticai.id", &shop);
    fill(&mut h, "kamu@email.com", "uji@contoh.id");
    fill(&mut h, "Kata sandi akun tokomu", "salah");
    exact(&mut h, "Masuk");
    see(&mut h, "salah");
    h.state_mut().form.password = "rahasia123".into();
    exact(&mut h, "Masuk");
    fill(&mut h, "123456", "123456");
    shot(&mut h, "2-kode");
    exact(&mut h, "Masuk");
    see(&mut h, "Pilih key");
    shot(&mut h, "3-pilih-key");
    press(&mut h, "Lama");
    assert!(!hub.has_provider(SYNAPTIC), "key kedaluwarsa tidak boleh terpilih");
    press(&mut h, "Kerja");
    see(&mut h, "syn-pro");
    shot(&mut h, "4-pilih-model");
    assert!(h.query_by_label_contains("syn-baru").is_none());
    exact(&mut h, "Muat ulang");
    see(&mut h, "syn-baru");
    exact(&mut h, "syn-pro");
    see(&mut h, "Hai, aku");
    shot(&mut h, "5-obrolan-kosong");

    // Dua agent diberi tugas; keduanya menunggu izin pada saat yang sama.
    let all = hub.all();
    for (i, a) in all.iter().take(2).enumerate() {
        let d = work.join(i.to_string());
        std::fs::create_dir_all(&d).unwrap();
        a.set_cwd(d).unwrap();
        let n = a.st.lock().unwrap().cfg.name.clone();
        press(&mut h, &format!("{n}, "));
        h.run_steps(3);
        h.event(egui::Event::Text("Buat berkas halo".into()));
        h.run_steps(3);
        exact(&mut h, "Kirim");
        see(&mut h, "Izinkan semua");
    }
    assert!(all.iter().take(2).all(|a| a.st.lock().unwrap().pending.is_some()));
    shot(&mut h, "6-minta-izin");
    exact(&mut h, "Izinkan");
    see(&mut h, "sudah dibuat");
    wait(&mut h, "agent kedua selesai", |_| !all[1].st.lock().unwrap().busy);
    assert!(work.join("1/halo.txt").exists() && !work.join("0/halo.txt").exists());
    let n = all[0].st.lock().unwrap().cfg.name.clone();
    press(&mut h, &format!("{n}, "));
    exact(&mut h, "Tolak");
    wait(&mut h, "agent pertama selesai", |_| !all[0].st.lock().unwrap().busy);
    assert!(!work.join("0/halo.txt").exists());
    let n = all[1].st.lock().unwrap().cfg.name.clone();
    press(&mut h, &format!("{n}, "));
    shot(&mut h, "7-selesai-gelap");

    exact(&mut h, "Pengaturan");
    see(&mut h, "Masuk sebagai");
    shot(&mut h, "8-pengaturan-akun");
    exact(&mut h, "Tampilan");
    exact(&mut h, "Terang");
    assert!(hub.settings.lock().unwrap().theme == Theme::Light);
    shot(&mut h, "9-tampilan-terang");
    for (t, f) in [("Telegram", "10-telegram"), ("HP", "10b-hp"), ("Browser", "11-browser"), ("Tetap hidup", "12-tetap-hidup"), ("Skill", "13-skill")] {
        exact(&mut h, t);
        shot(&mut h, f);
    }
    exact(&mut h, "Tutup");
    shot(&mut h, "14-selesai-terang");
    press(&mut h, "Atur");
    shot(&mut h, "15-atur-agent");
}
