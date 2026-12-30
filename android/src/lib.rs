//! Synaptic Code untuk Android. Berkas ini satu-satunya tempat yang memilih pelaksana untuk tiap port.
mod adapters;
mod application;

use adapters::{device, disk::File, ui};
use application::Device;
use std::path::PathBuf;
use std::sync::Arc;
use synaptic_core::adapters::{llm, skills, ssh, store, synaptic, workspace};
use synaptic_core::application::{hub::Hub, ports};
use synaptic_core::domain::agent::AgentCfg;
use synaptic_remote::client::{Remote, Wifi};

/// Bagian layar yang tertutup bilah sistem atau papan ketik, dalam piksel: atas dan batas bawah.
type Insets = Box<dyn Fn() -> Option<(i32, i32)>>;

/// `project` adalah folder kerja awal untuk agent yang jalan di HP.
fn hub(project: PathBuf, power: Box<dyn ports::Power>) -> Arc<Hub> {
    let ports = ports::Ports {
        llm: Box::new(llm::HttpLlm),
        store: Box::new(store::DiskStore),
        skills: Box::new(skills::SkillFiles),
        workspace: Arc::new(workspace::LocalWorkspace(Some(project))),
        remotes: Box::<ssh::SshRemotes>::default(),
        browsers: Box::new(device::NoBrowsers),
        power,
        accounts: Box::<synaptic::SynapticAccounts>::default(),
        bots: Box::new(device::NoBots),
        clock: Box::new(store::SystemClock),
    };
    Hub::with(ports, |cwd| vec![AgentCfg::phone_starter(cwd)])
}

fn run(options: eframe::NativeOptions, data: PathBuf, hub: Arc<Hub>, device: Box<dyn Device>, insets: Insets) -> eframe::Result {
    let remote = Remote::start(Box::new(Wifi), Box::new(File(data.join("komputer.json"))));
    hub.guard_sleep();
    let h = hub.clone();
    let r = eframe::run_native("Synaptic Code", options, Box::new(move |cc| Ok(Box::new(ui::App::new(&cc.egui_ctx, h, remote, device, insets)))));
    hub.shutdown();
    r
}

/// Membuka tampilan HP di komputer, supaya bisa dicoba tanpa Android.
#[cfg(not(target_os = "android"))]
pub fn preview(data: PathBuf) -> eframe::Result {
    store::set_home(data.clone());
    let viewport = eframe::egui::ViewportBuilder::default().with_inner_size([390.0, 800.0]);
    let hub = hub(data.join("Synaptic Code"), Box::<device::Desk>::default());
    run(eframe::NativeOptions { viewport, ..Default::default() }, data, hub, Box::<device::Desk>::default(), Box::new(|| None))
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_tag("SynapticCode").with_max_level(log::LevelFilter::Info));
    let Some(data) = app.internal_data_path() else {
        return log::error!("Folder data aplikasi tidak tersedia.");
    };
    if std::env::var_os("TMPDIR").is_none() {
        // Folder sementara bawaan Android tidak bisa ditulisi aplikasi.
        let tmp = data.join("tmp");
        let _ = std::fs::create_dir_all(&tmp);
        // Belum ada thread lain dari aplikasi ini yang membaca lingkungan proses.
        unsafe { std::env::set_var("TMPDIR", tmp) };
    }
    store::set_home(data.clone());
    let hub = hub("/storage/emulated/0/Synaptic Code".into(), Box::new(device::Awake::new(app.clone())));
    let phone = Box::new(device::Phone::new(app.clone()));
    let screen = app.clone();
    let insets = Box::new(move || {
        let r = screen.content_rect();
        (r.bottom > r.top).then_some((r.top, r.bottom))
    });
    let options = eframe::NativeOptions { android_app: Some(app), ..Default::default() };
    if let Err(e) = run(options, data, hub, phone, insets) {
        log::error!("Aplikasi berhenti: {e}");
    }
}
