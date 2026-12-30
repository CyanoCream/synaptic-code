#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod adapters;
use synaptic_core::{application, domain};

use adapters::inbound::{cli, remote, telegram, ui};
use adapters::outbound::{browser, llm, power, skills, ssh, store, synaptic, telegram as bots, workspace};
use application::hub::Hub;
use application::ports::Ports;
use std::sync::Arc;

/// Satu-satunya tempat yang memilih pelaksana untuk tiap port.
fn ports() -> Ports {
    Ports {
        llm: Box::new(llm::HttpLlm),
        store: Box::new(store::DiskStore),
        skills: Box::new(skills::SkillFiles),
        workspace: Arc::new(workspace::LocalWorkspace::default()),
        remotes: Box::<ssh::SshRemotes>::default(),
        browsers: Box::new(browser::ChromiumBrowsers),
        power: Box::<power::SystemPower>::default(),
        accounts: Box::<synaptic::SynapticAccounts>::default(),
        bots: Box::new(bots::TelegramBots),
        clock: Box::new(store::SystemClock),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    let val = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).cloned();
    if has("--version") {
        println!("synaptic-code {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if has("--help") {
        println!("Synaptic Code\n\n  (tanpa opsi)       buka aplikasi\n  --headless         jalan tanpa jendela, dikendalikan dari Telegram\n  --prompt \"teks\"    kerjakan satu tugas lalu keluar\n  --agent ID         agent untuk --prompt\n  --yes              izinkan semua tindakan untuk --prompt");
        return;
    }
    // Siapkan PATH terminal pengguna lebih awal supaya perintah pertama tidak menunggu.
    std::thread::spawn(workspace::user_path);
    let hub = Hub::new(ports());
    if let Ok(t) = std::env::var("SYNAPTIC_TELEGRAM_TOKEN") {
        hub.lend_bot_token(t);
    }
    if let Some(p) = val("--prompt") {
        std::process::exit(cli::one_shot(&hub, &p, val("--agent"), has("--yes")));
    }
    hub.guard_sleep();
    telegram::spawn(&hub);
    remote::spawn(&hub);
    if has("--headless") {
        cli::headless(&hub);
        return;
    }
    if let Err(e) = ui::run(hub.clone()) {
        eprintln!("Jendela tidak bisa dibuka: {e}\nDi server tanpa layar, pakai --headless.");
        std::process::exit(1);
    }
    hub.shutdown();
}
