use std::time::Duration;

pub fn agent(read_secs: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(read_secs)))
        .timeout_per_read(Some(Duration::from_secs(read_secs)))
        .user_agent("synaptic-code/0.1")
        .build()
        .new_agent()
}

pub fn net_error(e: &str) -> String {
    format!("Tidak bisa terhubung ke penyedia AI. Cek internet atau alamat servernya. ({e})")
}
