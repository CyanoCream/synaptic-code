//! Uji layar HP terhadap toko tiruan. Jalankan: tests/layar.sh
use super::*;
use crate::adapters::{device::Desk, disk::File};
use synaptic_remote::client::Wifi;
use egui_kittest::{Harness, kittest::Queryable};
use std::time::Instant;
use synaptic_core::domain::place::Server;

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
/// Letak simpul dihitung dalam piksel layar, sedangkan ketukan memakai satuan egui.
fn tap(h: &mut H, r: egui::Rect) {
    let pos = r.center() / h.ctx.pixels_per_point();
    h.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
    }
}
fn press(h: &mut H, t: &str) {
    see(h, t);
    h.query_all_by_label_contains(t).last().unwrap().scroll_to_me();
    h.run_steps(4);
    let r = h.query_all_by_label_contains(t).last().unwrap().rect();
    tap(h, r);
    h.run_steps(4);
}
fn exact(h: &mut H, t: &str) {
    wait(h, t, |h| h.query_all_by_label(t).next().is_some());
    h.query_all_by_label(t).last().unwrap().scroll_to_me();
    h.run_steps(4);
    let r = h.query_all_by_label(t).last().unwrap().rect();
    tap(h, r);
    h.run_steps(4);
}
fn fill(h: &mut H, hint: &str, t: &str) {
    wait(h, hint, |h| h.query_all_by(|n| n.placeholder() == Some(hint)).next().is_some());
    h.query_all_by(|n| n.placeholder() == Some(hint)).next().unwrap().scroll_to_me();
    h.run_steps(4);
    let r = h.query_all_by(|n| n.placeholder() == Some(hint)).next().unwrap().rect();
    tap(h, r);
    h.run_steps(5);
    h.event(egui::Event::Text(t.into()));
    h.run_steps(4);
}
fn shot(h: &mut H, n: &str) {
    if let Ok(d) = std::env::var("SYNAPTIC_SHOTS") {
        h.run_steps(2);
        h.render().unwrap().save(format!("{d}/hp-{n}.png")).unwrap();
    }
}

#[test]
#[ignore = "butuh toko tiruan, lihat tests/layar.sh"]
fn login_sampai_agent_hp_bekerja() {
    let home = PathBuf::from(std::env::var("SYNAPTIC_HOME").unwrap()).join("hp");
    synaptic_core::adapters::store::set_home(home.clone());
    let work = home.join("Synaptic Code");
    std::fs::create_dir_all(work.join("Tugas")).unwrap();
    let hub = crate::hub(work.clone(), Box::<Desk>::default());
    let (h2, file) = (hub.clone(), File(home.join("komputer.json")));
    let mut h: H = Harness::builder().with_size(vec2(390.0, 800.0)).with_pixels_per_point(2.0).build_eframe(move |cc| {
        App::new(&cc.egui_ctx, h2, Remote::start(Box::new(Wifi), Box::new(file)), Box::<Desk>::default(), Box::new(|| None))
    });
    h.ctx.set_theme(egui::Theme::Light);
    h.run_steps(3);
    shot(&mut h, "1-selamat-datang");
    exact(&mut h, "Pakai API key");
    shot(&mut h, "2-api-key");
    exact(&mut h, "Kembali");
    exact(&mut h, "Kendalikan komputerku");
    fill(&mut h, "ABCD-EFGH-JKMN-PQRS", "pendek");
    exact(&mut h, "Hubungkan");
    see(&mut h, "16 huruf");
    shot(&mut h, "3-komputer");
    exact(&mut h, "Kembali");

    exact(&mut h, "Masuk dengan akun SynapticAI");
    fill(&mut h, "kamu@email.com", "uji@contoh.id");
    fill(&mut h, "Kata sandi akunmu", "salah");
    exact(&mut h, "Masuk");
    see(&mut h, "salah");
    h.state_mut().ai.password = "rahasia123".into();
    exact(&mut h, "Masuk");
    fill(&mut h, "123456", "123456");
    shot(&mut h, "4-login");
    exact(&mut h, "Masuk");
    see(&mut h, "Masuk sebagai");
    shot(&mut h, "5-pilih-key");
    press(&mut h, "Kerja, ");
    see(&mut h, "Buat agent pertamamu");
    assert!(hub.all().is_empty());
    shot(&mut h, "5b-belum-ada-agent");
    exact(&mut h, "Buat agent");
    fill(&mut h, "Misalnya: Rani", "Saku");
    exact(&mut h, "Buat agent");
    exact(&mut h, "Pilih model dulu");
    see(&mut h, "syn-cepat");
    shot(&mut h, "6-model");
    exact(&mut h, "syn-pro");
    see(&mut h, "Hai, aku Saku");
    exact(&mut h, "Kembali");
    see(&mut h, "Izinkan akses berkas");
    shot(&mut h, "7-beranda");
    exact(&mut h, "Buka pengaturan izin");
    assert!(h.query_by_label("Izinkan akses berkas").is_none());

    press(&mut h, "Saku, ");
    see(&mut h, "Hai, aku Saku");
    shot(&mut h, "8-obrolan-kosong");
    fill(&mut h, "Tulis tugas", "Buat berkas halo");
    exact(&mut h, "Kirim");
    see(&mut h, "Izinkan semua");
    assert!(!work.join("halo.txt").exists());
    shot(&mut h, "9-minta-izin");
    exact(&mut h, "Izinkan");
    wait(&mut h, "selesai", |_| !hub.any_busy());
    assert!(work.join("halo.txt").exists());
    shot(&mut h, "10-selesai");

    exact(&mut h, "Pilihan agent");
    see(&mut h, "Obrolan sebelumnya");
    shot(&mut h, "11-pilihan");
    press(&mut h, "Folder kerja, ");
    exact(&mut h, "Tugas");
    shot(&mut h, "12-folder");
    exact(&mut h, "Pakai folder ini");
    see(&mut h, "Atur agent");
    assert!(hub.all()[0].st.lock().unwrap().cfg.cwd.ends_with("Synaptic Code/Tugas"));
    press(&mut h, "Atur agent, ");
    shot(&mut h, "13-atur-agent");
    exact(&mut h, "Simpan");
    exact(&mut h, "Kembali");
    h.key_press(Key::BrowserBack);
    h.run_steps(4);

    // Agent di server: tidak dibuat sebelum sambungannya berhasil.
    exact(&mut h, "Tambah agent");
    fill(&mut h, "Misalnya: Rani", "Vira");
    press(&mut h, "Server (SSH), ");
    fill(&mut h, "203.0.113.10", "127.0.0.1:9");
    fill(&mut h, "Isi kata sandi", "rahasia");
    shot(&mut h, "14-server");
    exact(&mut h, "Buat agent");
    wait(&mut h, "gagal menyambung", |h| matches!(h.state().work.say, Some(Err(_))));
    shot(&mut h, "15-server-gagal");
    assert_eq!(hub.all().len(), 1);
    exact(&mut h, "Kembali");
    let place = Place::Ssh(Server::parse("203.0.113.10", "", "").unwrap());
    hub.add_agent(AgentCfg { name: "Vira".into(), face: 2, color: 4, cwd: "/root/toko".into(), place, ..Default::default() });
    see(&mut h, "Di server");
    shot(&mut h, "16-kelompok");
    h.ctx.set_theme(egui::Theme::Dark);
    shot(&mut h, "17-kelompok-gelap");
    press(&mut h, "Saku, ");
    shot(&mut h, "18-obrolan-gelap");
}
