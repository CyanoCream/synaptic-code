//! Uji layar sungguhan terhadap toko tiruan. Jalankan: tests/layar.sh
use super::*;
use crate::application::ports::Store;
use crate::domain::chat::{Entry, Session};
use crate::domain::place::Server;
use crate::domain::settings::{Secrets, Settings};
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

/// Penyimpanan komputer kedua, terpisah dari berkas milik uji ini.
struct Mem(Settings, Mutex<Secrets>, Vec<AgentCfg>, Mutex<Vec<Session>>);

impl Store for Mem {
    fn settings(&self) -> Settings {
        self.0.clone()
    }
    fn save_settings(&self, _: &Settings) -> Result<(), String> {
        Ok(())
    }
    fn secrets(&self) -> Secrets {
        self.1.lock().unwrap().clone()
    }
    fn save_secrets(&self, s: &Secrets) -> Result<(), String> {
        *self.1.lock().unwrap() = s.clone();
        Ok(())
    }
    fn agents(&self) -> Vec<AgentCfg> {
        self.2.clone()
    }
    fn save_agents(&self, _: &[AgentCfg]) -> Result<(), String> {
        Ok(())
    }
    fn session(&self, id: &str) -> Option<Session> {
        self.3.lock().unwrap().iter().find(|s| s.id == id).cloned()
    }
    fn save_session(&self, s: &Session) -> Result<(), String> {
        let mut l = self.3.lock().unwrap();
        l.retain(|x| x.id != s.id);
        l.insert(0, s.clone());
        Ok(())
    }
    fn sessions(&self, agent: &str) -> Vec<Entry> {
        self.3.lock().unwrap().iter().filter(|s| s.agent == agent).map(|s| Entry { agent: s.agent.clone(), id: s.id.clone(), title: s.title.clone(), cwd: s.cwd.clone(), updated: s.updated }).collect()
    }
    fn delete_session(&self, _: &str) -> bool {
        false
    }
}

const SWITCH: &str = "Ganti akun atau perangkat";
const CODE: &str = "ABCDEFGHJKMNPQRS";

/// Komputer kedua dengan akun yang sama; hanya menerima sambungan dari mesin ini sendiri.
fn second_computer(hub: &Hub, work: PathBuf) -> (Arc<Hub>, String) {
    std::fs::create_dir_all(&work).unwrap();
    let mut keys = crate::store::DiskStore.secrets();
    (keys.remote_code, keys.computers, keys.others) = (CODE.into(), vec![], vec![]);
    let set = Settings { remote_enabled: true, device_name: "Laptop kantor".into(), ..hub.settings.lock().unwrap().clone() };
    let agent = AgentCfg { id: "kantor".into(), name: "Kira".into(), face: 3, color: 2, cwd: work, provider: SYNAPTIC.into(), model: "syn-pro".into(), owner: hub.owner(), ..Default::default() };
    let two = Hub::new(crate::application::ports::Ports { store: Box::new(Mem(set, Mutex::new(keys), vec![agent], Default::default())), ..crate::ports() });
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = l.local_addr().unwrap().to_string();
    let w = Arc::downgrade(&two);
    std::thread::spawn(move || {
        for tcp in l.incoming().flatten() {
            let w = w.clone();
            std::thread::spawn(move || crate::adapters::inbound::remote::phone(&w, tcp, &synaptic_remote::Code::parse(CODE).unwrap()));
        }
    });
    (two, at)
}

#[test]
#[ignore = "butuh toko tiruan, lihat tests/layar.sh"]
fn login_sampai_dua_agent_bekerja() {
    let work = PathBuf::from(std::env::var("SYNAPTIC_HOME").unwrap()).join("proyek");
    std::fs::create_dir_all(&work).unwrap();
    let hub = Hub::new(crate::ports());
    let h2 = hub.clone();
    let mut h: H = Harness::builder().with_size(vec2(1080.0, 740.0)).with_pixels_per_point(1.0).build_eframe(move |cc| start(&cc.egui_ctx, h2));
    h.run_steps(3);
    shot(&mut h, "1-selamat-datang");
    exact(&mut h, "Pakai API key");
    see(&mut h, "Hubungkan");
    assert!(h.query_by_label_contains("OpenRouter").is_none());
    fill(&mut h, "Tempel API key di sini", "sk-syn-k2");
    shot(&mut h, "1b-api-key");
    exact(&mut h, "Hubungkan");
    see(&mut h, "Buat agent pertamamu");
    assert_eq!(hub.conn(OWN_KEY, "", "").unwrap().key, "sk-syn-k2");
    hub.remove_key().unwrap();
    h.state_mut().models.lock().unwrap().clear();
    h.run_steps(3);
    exact(&mut h, "Kembali");
    exact(&mut h, "Masuk dengan akun SynapticAI");
    see(&mut h, "Kata sandi");
    shot(&mut h, "1c-login");

    fill(&mut h, "kamu@email.com", "uji@contoh.id");
    fill(&mut h, "Kata sandi akunmu", "salah");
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
    see(&mut h, "Buat agent pertamamu");
    assert!(hub.all().is_empty(), "tidak ada agent sebelum pengguna membuatnya");
    shot(&mut h, "3b-belum-ada-agent");
    exact(&mut h, "Buat agent");
    see(&mut h, "Agent baru");
    shot(&mut h, "3c-agent-baru");
    exact(&mut h, "Buat");
    see(&mut h, "syn-pro");
    shot(&mut h, "4-pilih-model");
    assert!(h.query_by_label_contains("syn-baru").is_none());
    exact(&mut h, "Muat ulang");
    see(&mut h, "syn-baru");
    exact(&mut h, "syn-pro");
    see(&mut h, "Hai, aku");
    see(&mut h, "Kuota Kerja: Sisa $4.50");
    // Agent kedua memakai model yang sama tanpa bertanya lagi.
    exact(&mut h, "Tambah agent");
    exact(&mut h, "Buat");
    see(&mut h, "Agent 2, ");
    assert!(hub.all().len() == 2 && hub.all()[1].st.lock().unwrap().cfg.model == "syn-pro");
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
    // Toko kedua memakai kata sandi lain, jadi baru terbuka setelah kata sandinya diisi.
    assert!(h.query_by_label_contains("Toko Dua").is_none());
    exact(&mut h, "Key dari toko lain");
    fill(&mut h, "Kata sandi akunmu", "sandi-dua");
    shot(&mut h, "8b-toko-lain");
    exact(&mut h, "Buka toko");
    press(&mut h, "Kunci dua, Toko Dua");
    see(&mut h, "Key Kunci dua dipakai");
    shot(&mut h, "8c-dua-toko");
    press(&mut h, "Kerja, Toko Satu");
    see(&mut h, "Key Kerja dipakai");
    exact(&mut h, "Tampilan");
    exact(&mut h, "Terang");
    assert!(hub.settings.lock().unwrap().theme == Theme::Light);
    shot(&mut h, "9-tampilan-terang");
    for (t, f) in [("Telegram", "10-telegram"), ("Perangkat", "10b-perangkat"), ("Browser", "11-browser"), ("Tetap hidup", "12-tetap-hidup"), ("Skill", "13-skill")] {
        exact(&mut h, t);
        shot(&mut h, f);
    }
    exact(&mut h, "Tutup");
    shot(&mut h, "14-selesai-terang");
    press(&mut h, "Atur agent");
    shot(&mut h, "15-atur-agent");
    exact(&mut h, "Batal");

    // Agent di server: tidak dibuat sebelum sambungannya berhasil.
    let before = hub.all().len();
    exact(&mut h, "Tambah agent");
    press(&mut h, "Server (SSH)");
    fill(&mut h, "203.0.113.10", "127.0.0.1:9");
    fill(&mut h, "Isi kata sandi", "rahasia");
    shot(&mut h, "16-agent-server");
    exact(&mut h, "Buat");
    wait(&mut h, "gagal menyambung", |h| matches!(&*h.state().work.lock().unwrap(), Some(Some(Err(_)))));
    shot(&mut h, "17-server-gagal");
    assert_eq!(hub.all().len(), before);
    exact(&mut h, "Batal");
    let server = Server::parse("203.0.113.10", "", "").unwrap();
    hub.add_agent(AgentCfg { name: "Vira".into(), face: 2, color: 4, cwd: "/root/toko".into(), place: Place::Ssh(server), ..Default::default() });
    hub.change(|s| s.theme = Theme::Dark);
    apply(&h.ctx.clone(), Theme::Dark);
    press(&mut h, SWITCH);
    press(&mut h, "root@203.0.113.10, Server SSH");
    see(&mut h, "Vira, ");
    shot(&mut h, "18-kelompok");

    // Server punya daftar sendiri, dan namanya bisa diganti.
    assert!(h.query_by_label_contains(&format!("{n}, ")).is_none(), "agent komputer ini tidak boleh tercampur dengan agent server");
    press(&mut h, SWITCH);
    shot(&mut h, "18a-pemilih");
    exact(&mut h, "Atur root@203.0.113.10");
    h.state_mut().modal = Some(Modal::Spot(Spot::Server("root@203.0.113.10".into()), "VPS toko".into()));
    exact(&mut h, "Simpan");
    press(&mut h, "Ganti akun atau perangkat, VPS toko");
    press(&mut h, ", Komputer ini");
    see(&mut h, &format!("{n}, "));
    assert!(h.query_by_label_contains("Vira, ").is_none());

    // Komputer lain: agent dan obrolannya terpisah, dan pekerjaannya terjadi di sana.
    let (two, at) = second_computer(&hub, work.join("jauh"));
    press(&mut h, SWITCH);
    exact(&mut h, "Hubungkan komputer lain");
    fill(&mut h, "ABCD-EFGH-JKMN-PQRS", "salah");
    exact(&mut h, "Hubungkan");
    see(&mut h, "Kodenya 16 huruf");
    h.state_mut().form.pc.code = CODE.to_lowercase();
    fill(&mut h, "Dicari sendiri di WiFi", &at);
    shot(&mut h, "18b-hubungkan");
    exact(&mut h, "Hubungkan");
    see(&mut h, "Kira, ");
    see(&mut h, "Ganti akun atau perangkat, Laptop kantor");
    assert!(h.query_by_label_contains(&format!("{n}, ")).is_none());
    h.run_steps(3);
    h.event(egui::Event::Text("Buat berkas halo".into()));
    h.run_steps(3);
    exact(&mut h, "Kirim");
    see(&mut h, "Kira minta izin");
    shot(&mut h, "18c-komputer-lain-izin");
    exact(&mut h, "Izinkan");
    see(&mut h, "sudah dibuat");
    assert!(work.join("jauh/halo.txt").exists());
    wait(&mut h, "agent jauh selesai", |_| !two.agent("kantor").unwrap().st.lock().unwrap().busy);
    see(&mut h, "Obrolan");
    shot(&mut h, "18d-komputer-lain");
    exact(&mut h, "Baru");
    see(&mut h, "Hai, aku Kira");
    exact(&mut h, "Buat berkas halo");
    see(&mut h, "sudah dibuat");
    assert!(hub.all().iter().all(|a| a.st.lock().unwrap().cfg.name != "Kira"));

    // Akun kedua mulai dengan agent, komputer, dan key sendiri; akun pertama kembali utuh.
    let first = hub.owner();
    press(&mut h, SWITCH);
    shot(&mut h, "18e-pemilih-lengkap");
    exact(&mut h, "Tambah akun");
    fill(&mut h, "kamu@email.com", "dua@contoh.id");
    fill(&mut h, "Kata sandi akunmu", "rahasia123");
    exact(&mut h, "Masuk");
    fill(&mut h, "123456", "123456");
    exact(&mut h, "Masuk");
    press(&mut h, "Belajar");
    see(&mut h, "Buat agent pertamamu");
    assert!(hub.all().is_empty());
    exact(&mut h, "Buat agent");
    exact(&mut h, "Buat");
    exact(&mut h, "syn-belajar");
    see(&mut h, "Hai, aku");
    see(&mut h, "Kuota Belajar: Sisa 75% token");
    assert!(hub.owner() != first && hub.computers().is_empty());
    assert!(hub.all().iter().all(|a| a.st.lock().unwrap().cfg.name != "Vira"));
    press(&mut h, SWITCH);
    shot(&mut h, "18f-akun-kedua");
    press(&mut h, "uji@contoh.id, ");
    wait(&mut h, "akun pertama kembali", |h| h.state().owner == first);
    see(&mut h, &format!("{n}, "));
    assert_eq!(hub.computers().len(), 1);
    press(&mut h, SWITCH);
    press(&mut h, "Laptop kantor, ");
    see(&mut h, "Kira, ");
    press(&mut h, SWITCH);
    exact(&mut h, "Atur Laptop kantor");
    exact(&mut h, "Lepas komputer ini");
    see(&mut h, &format!("{n}, "));
    assert!(hub.computers().is_empty());
    press(&mut h, SWITCH);
    press(&mut h, "VPS toko, ");
    see(&mut h, "Vira, ");

    // Jendela Windows dan Linux: tombol buatan sendiri tetap bisa dipakai saat ada jendela kecil.
    h.state_mut().bar.own = true;
    h.run_steps(3);
    shot(&mut h, "19-windows-linux");
    for modal in [false, true] {
        if modal {
            exact(&mut h, "Pengaturan");
            shot(&mut h, "20-windows-linux-pengaturan");
        }
        for (t, want) in [("Kecilkan jendela", egui::ViewportCommand::Minimized(true)), ("Besarkan jendela", egui::ViewportCommand::Maximized(true)), ("Tutup jendela", egui::ViewportCommand::Close)] {
            h.get_by_label(t).click();
            let sent = (0..4).any(|_| {
                h.step();
                h.output().viewport_output.values().any(|v| v.commands.contains(&want))
            });
            assert!(sent, "{t} tidak bekerja, jendela kecil terbuka: {modal}");
        }
    }
    exact(&mut h, "Tutup");
    apply(&h.ctx.clone(), Theme::Light);
    shot(&mut h, "21-windows-linux-terang");
}
