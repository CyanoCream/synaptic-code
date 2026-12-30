//! Menahan sleep otomatis. Saat laptop benar-benar sleep, prosesor berhenti dan tidak ada aplikasi yang bisa jalan.
use crate::application::ports::Power;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetThreadExecutionState(flags: u32) -> u32;
}

#[derive(Default)]
pub struct SystemPower {
    held: Mutex<(bool, Option<Child>)>,
}

impl Power for SystemPower {
    fn keep_awake(&self, want: bool) {
        let mut g = self.held.lock().unwrap();
        let (on, held) = &mut *g;
        let died = held.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None)));
        if want == *on && !(want && died) {
            return;
        }
        if let Some(mut c) = held.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        if want {
            *held = hold();
        }
        #[cfg(windows)]
        unsafe {
            // ES_CONTINUOUS, ditambah ES_SYSTEM_REQUIRED saat aktif. Berlaku per thread, jadi pemanggilnya harus satu thread.
            SetThreadExecutionState(if want { 0x8000_0001 } else { 0x8000_0000 });
        }
        *on = want;
    }
    fn lid_stays_on(&self) -> Option<bool> {
        lid_state()
    }
    fn set_lid(&self, stay_on: bool) -> Result<(), String> {
        set_lid(stay_on)
    }
}

fn hold() -> Option<Child> {
    let mut c;
    if cfg!(target_os = "macos") {
        c = Command::new("/usr/bin/caffeinate");
        c.args(["-i", "-s", "-w", &std::process::id().to_string()]);
    } else if cfg!(target_os = "linux") {
        c = Command::new("systemd-inhibit");
        c.args(["--what=idle:sleep:handle-lid-switch", "--who=Synaptic Code", "--why=Agent aktif", "tail", "-f", "/dev/null", "--pid", &std::process::id().to_string()]);
    } else {
        return None;
    }
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()
}

/// Apakah laptop tetap hidup saat layarnya ditutup. None bila tidak diketahui.
fn lid_state() -> Option<bool> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let o = Command::new("/usr/bin/pmset").arg("-g").output().ok()?;
    let t = String::from_utf8_lossy(&o.stdout).to_string();
    Some(t.lines().any(|l| l.contains("SleepDisabled") && l.trim_end().ends_with('1')))
}

/// Mengubah perilaku saat layar laptop ditutup. Di macOS, sistem akan meminta kata sandi.
fn set_lid(stay_on: bool) -> Result<(), String> {
    let mut c;
    if cfg!(target_os = "macos") {
        c = Command::new("/usr/bin/osascript");
        c.args(["-e", &format!("do shell script \"/usr/bin/pmset -a disablesleep {}\" with administrator privileges", stay_on as u8)]);
    } else if cfg!(windows) {
        let v = if stay_on { 0 } else { 1 };
        c = Command::new("cmd");
        c.args(["/C", &format!("powercfg /setacvalueindex SCHEME_CURRENT SUB_BUTTONS LIDACTION {v} && powercfg /setactive SCHEME_CURRENT")]);
        super::workspace::quiet(&mut c);
    } else {
        return Err("Di Linux ini otomatis aktif bersama pilihan di atas.".into());
    }
    let o = c.output().map_err(|e| e.to_string())?;
    if o.status.success() { Ok(()) } else { Err("Pengaturan tidak diubah.".into()) }
}
