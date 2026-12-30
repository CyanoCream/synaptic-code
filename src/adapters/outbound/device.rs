//! Jati diri komputer ini saat dilihat dari perangkat lain.
use std::process::Command;
use std::sync::OnceLock;

/// Nama yang diberikan pengguna di sistemnya, misalnya "MacBook Budi".
pub fn system_name() -> &'static str {
    static N: OnceLock<String> = OnceLock::new();
    N.get_or_init(|| {
        let run = |c: &str, a: &[&str]| Command::new(c).args(a).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
        let n = match std::env::consts::OS {
            "macos" => run("/usr/sbin/scutil", &["--get", "ComputerName"]),
            "windows" => std::env::var("COMPUTERNAME").ok(),
            _ => std::fs::read_to_string("/etc/hostname").ok().map(|t| t.trim().to_string()),
        };
        n.filter(|n| !n.is_empty()).unwrap_or_else(|| "Komputer ini".into())
    })
}
