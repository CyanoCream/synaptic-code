//! Tampilan HP di komputer: cargo run -p synaptic-android --example layar_hp
fn main() -> eframe::Result {
    let data = std::env::temp_dir().join("synaptic-hp");
    std::fs::create_dir_all(&data).expect("folder sementara");
    synaptic_android::preview(data)
}
