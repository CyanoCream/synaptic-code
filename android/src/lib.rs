//! Synaptic Code untuk Android. Berkas ini satu-satunya tempat yang memilih pelaksana untuk tiap port.
mod adapters;
mod application;
mod domain;

use adapters::{disk::File, lan::Wifi, ui};
use application::Remote;
use std::path::PathBuf;

/// Bagian layar yang tertutup bilah sistem atau papan ketik, dalam piksel: atas dan batas bawah.
type Insets = Box<dyn Fn() -> Option<(i32, i32)>>;

fn run(options: eframe::NativeOptions, data: PathBuf, insets: Insets) -> eframe::Result {
    let remote = Remote::start(Box::new(Wifi), Box::new(File(data.join("komputer.json"))));
    eframe::run_native("Synaptic Code", options, Box::new(move |cc| Ok(Box::new(ui::App::new(&cc.egui_ctx, remote, insets)))))
}

/// Membuka tampilan HP di komputer, supaya bisa dicoba tanpa Android.
#[cfg(not(target_os = "android"))]
pub fn preview(data: PathBuf) -> eframe::Result {
    let viewport = eframe::egui::ViewportBuilder::default().with_inner_size([390.0, 800.0]);
    run(eframe::NativeOptions { viewport, ..Default::default() }, data, Box::new(|| None))
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_tag("SynapticCode").with_max_level(log::LevelFilter::Info));
    let Some(data) = app.internal_data_path() else {
        return log::error!("Folder data aplikasi tidak tersedia.");
    };
    let screen = app.clone();
    let insets = Box::new(move || {
        let r = screen.content_rect();
        (r.bottom > r.top).then_some((r.top, r.bottom))
    });
    let options = eframe::NativeOptions { android_app: Some(app), ..Default::default() };
    if let Err(e) = run(options, data, insets) {
        log::error!("Aplikasi berhenti: {e}");
    }
}
