//! Berkas dan terminal di perangkat pengguna: bash, atau PowerShell di Windows.
use super::files::{self, Files, MAX_IMAGE, mime, s, tail};
use super::store::{home, random_code, write_private};
use crate::application::ports::Workspace;
use crate::domain::chat::Image;
use crate::domain::place::Machine;
use crate::domain::tool::Out;
use serde_json::Value;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const SHELL: &str = if cfg!(windows) { "powershell" } else { "bash" };
/// Android memakai alat bawaan yang sederhana di /system/bin.
const ANDROID: bool = cfg!(target_os = "android");

/// Folder proyek bawaan bisa ditentukan pemakainya, misalnya penyimpanan bersama di Android.
#[derive(Default)]
pub struct LocalWorkspace(pub Option<PathBuf>);

impl Workspace for LocalWorkspace {
    fn machine(&self) -> Machine {
        let note = if ANDROID { "You run directly on the user's Android phone, without root. The shell is Android's sh with toybox tools: no package manager, python, node, git or compilers. For code you can read, write and edit files, but builds need an agent on a computer or a server. Shared storage is /storage/emulated/0 (Download, Documents, DCIM)." } else { "" };
        Machine { os: std::env::consts::OS.into(), shell: SHELL, note: note.into() }
    }
    fn ready(&self) -> Result<(), String> {
        Ok(())
    }
    fn resolve(&self, cwd: &Path, p: &str) -> PathBuf {
        resolve(cwd, p)
    }
    fn inside(&self, p: &Path, dir: &Path) -> bool {
        inside(p, dir)
    }
    fn is_dir(&self, p: &Path) -> bool {
        p.is_dir()
    }
    fn default_project(&self) -> PathBuf {
        self.0.clone().unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| ".".into()).join("Synaptic Projects"))
    }
    fn create_dir(&self, p: &Path) -> Result<(), String> {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())
    }
    fn folder(&self, p: &Path) -> Result<PathBuf, String> {
        let p = p.canonicalize().map(plain).map_err(|_| "Folder tidak ditemukan.".to_string())?;
        if p.is_dir() { Ok(p) } else { Err("Itu bukan folder.".into()) }
    }
    fn instructions(&self, cwd: &Path) -> Vec<(PathBuf, String)> {
        let mut dirs: Vec<&Path> = cwd.ancestors().collect();
        dirs.reverse();
        dirs.into_iter().filter_map(|d| ["AGENTS.md", "CLAUDE.md"].iter().find_map(|n| std::fs::read_to_string(d.join(n)).ok().map(|t| (d.join(n), t)))).collect()
    }
    fn image(&self, p: &Path) -> Result<Image, String> {
        let mime = mime(p).ok_or("Hanya gambar PNG, JPG, WEBP, atau GIF.")?;
        files::image(Disk.get(p, MAX_IMAGE)?, mime)
    }
    fn run(&self, cwd: &Path, name: &str, a: &Value, cancel: &AtomicBool) -> Result<Out, String> {
        match files::run(&Disk, cwd, name, a, SHELL) {
            Some(r) => r,
            None if name == SHELL => shell(cwd, a, cancel),
            None => Err(format!("Unknown tool: {name}")),
        }
    }
}

struct Disk;

/// Rahasia aplikasi tidak pernah dibuka atau ditimpa lewat alat berkas.
fn guard(p: &Path) -> Result<(), String> {
    if real(p) == real(&home().join("auth.json")) { Err("This file holds the user's API keys and cannot be used.".into()) } else { Ok(()) }
}

impl Files for Disk {
    fn at(&self, cwd: &Path, p: &str) -> PathBuf {
        resolve(cwd, p)
    }
    fn get(&self, p: &Path, max: u64) -> Result<Vec<u8>, String> {
        guard(p)?;
        let meta = std::fs::metadata(p).map_err(|e| format!("{}: {e}", p.display()))?;
        if meta.is_dir() {
            return Err(format!("{} is a directory. List it with {SHELL}.", p.display()));
        }
        if meta.len() > max {
            return Err(format!("File is too large ({} MB). Use {SHELL} to extract the part you need.", meta.len() >> 20));
        }
        std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))
    }
    fn put(&self, p: &Path, data: &[u8]) -> Result<(), String> {
        guard(p)?;
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        std::fs::write(p, data).map_err(|e| format!("{}: {e}", p.display()))
    }
    fn exists(&self, p: &Path) -> bool {
        p.exists()
    }
}

/// Windows menambahkan awalan \\?\ pada path kanonik yang membingungkan banyak program.
fn plain(p: PathBuf) -> PathBuf {
    match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(s) if !s.starts_with("UNC") => PathBuf::from(s),
        _ => p,
    }
}

fn resolve(cwd: &Path, p: &str) -> PathBuf {
    let p = p.trim().trim_start_matches('@');
    let q = match p.strip_prefix("~/").or(p.strip_prefix("~\\")) {
        Some(r) => dirs::home_dir().unwrap_or_default().join(r),
        None if p == "~" => dirs::home_dir().unwrap_or_default(),
        None => cwd.join(p),
    };
    let mut out = PathBuf::new();
    for c in q.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// Path asli setelah tautan simbolik dibuka, termasuk untuk berkas yang belum ada.
fn real(p: &Path) -> PathBuf {
    for a in p.ancestors() {
        if let Ok(r) = a.canonicalize() {
            return r.join(p.strip_prefix(a).unwrap_or(Path::new("")));
        }
    }
    p.to_path_buf()
}

fn inside(p: &Path, dir: &Path) -> bool {
    real(p).starts_with(real(dir))
}

/// Aplikasi yang dibuka dari Finder tidak mewarisi PATH terminal, jadi kita tanyakan sekali ke shell pengguna.
pub fn user_path() -> Option<&'static str> {
    static P: OnceLock<Option<String>> = OnceLock::new();
    P.get_or_init(|| {
        if cfg!(windows) || ANDROID {
            return None;
        }
        let sh = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
        let mut c = Command::new(sh);
        c.args(["-lic", "printf '\\n__SC__%s__SC__' \"$PATH\""]);
        let (t, _) = exec(c, 5, &AtomicBool::new(false)).ok()?;
        let p = t.split("__SC__").nth(1)?.to_string();
        p.contains('/').then_some(p)
    })
    .as_deref()
}

fn kill_tree(pid: u32) {
    let mut c;
    if cfg!(windows) {
        c = Command::new("taskkill");
        c.args(["/T", "/F", "/PID", &pid.to_string()]);
    } else {
        c = Command::new(if ANDROID { "/system/bin/kill" } else { "/bin/kill" });
        c.args(["-KILL", "--", &format!("-{pid}")]);
    }
    quiet(&mut c);
    let _ = c.stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// Tanpa ini, Windows membuka jendela konsol hitam untuk tiap perintah.
pub fn quiet(c: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    let _ = c;
}

fn exec(mut c: Command, secs: u64, cancel: &AtomicBool) -> Result<(String, String), String> {
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    quiet(&mut c);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    let mut ch = c.spawn().map_err(|e| format!("Could not start the command: {e}"))?;
    let buf = Arc::new(Mutex::new(Vec::<u8>::new()));
    let mut readers = vec![];
    let pipes: [Box<dyn Read + Send>; 2] = [Box::new(ch.stdout.take().unwrap()), Box::new(ch.stderr.take().unwrap())];
    for mut r in pipes {
        let b = buf.clone();
        readers.push(std::thread::spawn(move || {
            let mut x = [0u8; 8192];
            while let Ok(n) = r.read(&mut x) {
                if n == 0 {
                    break;
                }
                let mut b = b.lock().unwrap();
                b.extend_from_slice(&x[..n]);
                if b.len() > 20 << 20 {
                    b.drain(..10 << 20);
                }
            }
        }));
    }
    let t0 = Instant::now();
    let status = loop {
        if let Some(st) = ch.try_wait().map_err(|e| e.to_string())? {
            break match st.code() {
                Some(0) => String::new(),
                Some(c) => format!("Command exited with code {c}"),
                None => "Command was terminated by a signal".into(),
            };
        }
        if cancel.load(Ordering::SeqCst) || t0.elapsed().as_secs() >= secs {
            kill_tree(ch.id());
            let _ = ch.kill();
            let _ = ch.wait();
            break if cancel.load(Ordering::SeqCst) { "Command stopped by the user".into() } else { format!("Command timed out after {secs} seconds") };
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    // Proses latar bisa memegang pipa selamanya; tunggu sebentar saja.
    let t1 = Instant::now();
    while readers.iter().any(|r| !r.is_finished()) && t1.elapsed() < Duration::from_millis(500) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let text = String::from_utf8_lossy(&buf.lock().unwrap()).to_string();
    Ok((text, status))
}

fn shell(cwd: &Path, a: &Value, cancel: &AtomicBool) -> Result<Out, String> {
    let cmd = s(a, "command")?;
    let secs = a["timeout"].as_u64().unwrap_or(600).max(1);
    let mut c;
    if cfg!(windows) {
        c = Command::new("powershell.exe");
        c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command"]);
        c.arg(format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8; {cmd}"));
    } else {
        c = Command::new(["/bin/bash", "/bin/sh"].into_iter().find(|p| Path::new(p).exists()).unwrap_or("/system/bin/sh"));
        c.arg("-c").arg(cmd);
        if let Some(p) = user_path() {
            c.env("PATH", p);
        }
        if ANDROID {
            c.env("TMPDIR", std::env::temp_dir()).env("HOME", home());
        }
    }
    c.current_dir(cwd);
    let (full, status) = exec(c, secs, cancel)?;
    let (mut t, cut) = tail(&full);
    if cut {
        let f = std::env::temp_dir().join(format!("synaptic-{}.log", random_code()));
        match write_private(&f, full.as_bytes()) {
            Ok(()) => t.push_str(&format!("\n\n[Output truncated. Full output: {}]", f.display())),
            Err(_) => t.push_str("\n\n[Output truncated.]"),
        }
    }
    if t.trim().is_empty() {
        t = "(no output)".into();
    }
    if status.is_empty() { Ok(t.into()) } else { Err(format!("{t}\n\n{status}")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("sc-{}", random_code()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn go(d: &Path, name: &str, a: &Value) -> Result<Out, String> {
        files::run(&Disk, d, name, a, SHELL).unwrap()
    }

    #[test]
    fn write_edit_read() {
        let d = tmp();
        go(&d, "write", &json!({"path":"a/b.txt","content":"satu\r\ndua\r\ntiga\r\n"})).unwrap();
        go(&d, "edit", &json!({"path":"a/b.txt","edits":[{"oldText":"satu\ndua","newText":"1\n2"},{"oldText":"tiga","newText":"3"}]})).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("a/b.txt")).unwrap(), "1\r\n2\r\n3\r\n");
        assert!(go(&d, "edit", &json!({"path":"a/b.txt","edits":[{"oldText":"\n","newText":"x"}]})).is_err());
        assert!(go(&d, "read", &json!({"path":"a/b.txt","offset":2,"limit":1})).unwrap().text.starts_with("2\n"));
        assert!(go(&d, "read", &json!({"path":"a/b.txt","offset":99})).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn traversal_is_outside() {
        let d = tmp();
        assert!(inside(&resolve(&d, "x/../y"), &d));
        assert!(!inside(&resolve(&d, "../y"), &d));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", d.join("ln")).unwrap();
            assert!(!inside(&resolve(&d, "ln/passwd"), &d));
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn shell_limits() {
        let d = tmp();
        let go = AtomicBool::new(false);
        assert!(shell(&d, &json!({"command":"echo hai"}), &go).unwrap().text.contains("hai"));
        assert!(shell(&d, &json!({"command":"exit 3"}), &go).err().unwrap().contains("code 3"));
        let t = Instant::now();
        assert!(shell(&d, &json!({"command":"sleep 30 & sleep 30","timeout":1}), &go).err().unwrap().contains("timed out"));
        assert!(shell(&d, &json!({"command":"sleep 5 & echo ok"}), &go).unwrap().text.contains("ok"));
        assert!(t.elapsed().as_secs() < 4);
        let big = shell(&d, &json!({"command":"seq 1 30000"}), &go).unwrap().text;
        assert!(big.contains("30000") && big.contains("truncated") && big.len() < 60_000);
        std::fs::remove_dir_all(d).unwrap();
    }
}
