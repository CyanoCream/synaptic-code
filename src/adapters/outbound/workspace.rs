//! Berkas dan terminal di komputer pengguna: read, bash (PowerShell di Windows), edit, write.
use super::store::{home, random_code, write_private};
use crate::application::ports::Workspace;
use crate::domain::chat::Image;
use crate::domain::tool::{Out, SHELL};
use base64::Engine as _;
use serde_json::Value;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const MAX_LINES: usize = 2000;
const MAX_BYTES: usize = 50 * 1024;

pub struct LocalWorkspace;

impl Workspace for LocalWorkspace {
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
        dirs::home_dir().unwrap_or_else(|| ".".into()).join("Synaptic Projects")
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
        load_image(p, mime(p).ok_or("Hanya gambar PNG, JPG, WEBP, atau GIF.")?)
    }
    fn run(&self, cwd: &Path, name: &str, a: &Value, cancel: &AtomicBool) -> Result<Out, String> {
        match name {
            "read" => read(cwd, a),
            "write" => write(cwd, a),
            "edit" => edit(cwd, a),
            n if n == SHELL => shell(cwd, a, cancel),
            n => Err(format!("Unknown tool: {n}")),
        }
    }
}

/// Windows menambahkan awalan \\?\ pada path kanonik yang membingungkan banyak program.
fn plain(p: PathBuf) -> PathBuf {
    match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(s) if !s.starts_with("UNC") => PathBuf::from(s),
        _ => p,
    }
}

fn mime(p: &Path) -> Option<&'static str> {
    Some(match p.extension()?.to_str()?.to_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    })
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

fn s<'a>(a: &'a Value, k: &str) -> Result<&'a str, String> {
    a[k].as_str().ok_or_else(|| format!("Missing or invalid argument '{k}'. Send valid JSON matching the tool schema."))
}

fn read(cwd: &Path, a: &Value) -> Result<Out, String> {
    let p = resolve(cwd, s(a, "path")?);
    if real(&p) == real(&home().join("auth.json")) {
        return Err("This file holds the user's API keys and cannot be read.".into());
    }
    let meta = std::fs::metadata(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    if meta.is_dir() {
        return Err(format!("{} is a directory. List it with {SHELL}.", p.display()));
    }
    if let Some(mime) = mime(&p) {
        return Ok(Out { text: format!("Image {} ({mime})", p.display()), images: vec![load_image(&p, mime)?] });
    }
    if meta.len() > 200 << 20 {
        return Err(format!("File is too large ({} MB). Use {SHELL} to extract the part you need.", meta.len() >> 20));
    }
    let b = std::fs::read(&p).map_err(|e| e.to_string())?;
    if b.iter().take(8000).any(|c| *c == 0) {
        return Err("This is a binary file, not text.".into());
    }
    let t = String::from_utf8_lossy(&b);
    let lines: Vec<&str> = t.lines().collect();
    let start = a["offset"].as_u64().unwrap_or(1).max(1) as usize - 1;
    if start > 0 && start >= lines.len() {
        return Err(format!("Offset is beyond the end of the file ({} lines).", lines.len()));
    }
    let limit = a["limit"].as_u64().map(|x| x as usize).unwrap_or(MAX_LINES).min(MAX_LINES);
    let mut out = String::new();
    let mut n = 0;
    for l in lines.iter().skip(start).take(limit) {
        if out.len() + l.len() > MAX_BYTES {
            if n == 0 {
                return Err(format!("Line {} is longer than 50KB. Use {SHELL} to read part of it.", start + 1));
            }
            break;
        }
        out.push_str(l);
        out.push('\n');
        n += 1;
    }
    if start + n < lines.len() {
        out.push_str(&format!("\n[Showing lines {}-{} of {}. Use offset={} to continue.]", start + 1, start + n, lines.len(), start + n + 1));
    }
    Ok(out.into())
}

fn load_image(p: &Path, mime: &str) -> Result<Image, String> {
    let b = std::fs::read(p).map_err(|e| e.to_string())?;
    if b.len() > 4_500_000 {
        return Err("Gambar terlalu besar (maksimal 4,5 MB).".into());
    }
    Ok(Image { mime: mime.into(), data: base64::engine::general_purpose::STANDARD.encode(b) })
}

fn write(cwd: &Path, a: &Value) -> Result<Out, String> {
    let p = resolve(cwd, s(a, "path")?);
    let c = s(a, "content")?;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(&p, c).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(format!("Wrote {} bytes to {}", c.len(), p.display()).into())
}

fn edit(cwd: &Path, a: &Value) -> Result<Out, String> {
    let p = resolve(cwd, s(a, "path")?);
    let t = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let edits = a["edits"].as_array().filter(|e| !e.is_empty()).ok_or("Missing or invalid argument 'edits'")?;
    let crlf = t.contains("\r\n");
    let fix = |x: &str| if crlf { x.replace("\r\n", "\n").replace('\n', "\r\n") } else { x.to_string() };
    let mut spans = vec![];
    for (i, e) in edits.iter().enumerate() {
        let (old, new) = (fix(s(e, "oldText")?), fix(s(e, "newText")?));
        if old.is_empty() {
            return Err(format!("edits[{i}].oldText is empty"));
        }
        let mut m = t.match_indices(&old);
        let at = m.next().ok_or_else(|| format!("edits[{i}].oldText was not found in {}. Read the file again and copy the text exactly.", p.display()))?.0;
        if m.next().is_some() {
            return Err(format!("edits[{i}].oldText matches more than once. Add surrounding lines to make it unique."));
        }
        spans.push((at, at + old.len(), new));
    }
    spans.sort_by_key(|x| x.0);
    if spans.windows(2).any(|w| w[0].1 > w[1].0) {
        return Err("Edits overlap. Merge them into one edit.".into());
    }
    let mut out = String::with_capacity(t.len());
    let mut pos = 0;
    for (a, b, new) in &spans {
        out.push_str(&t[pos..*a]);
        out.push_str(new);
        pos = *b;
    }
    out.push_str(&t[pos..]);
    if out == t {
        return Err("The edit does not change anything.".into());
    }
    std::fs::write(&p, out).map_err(|e| e.to_string())?;
    Ok(format!("Applied {} edit(s) to {}", spans.len(), p.display()).into())
}

fn tail(t: &str) -> (String, bool) {
    let lines: Vec<&str> = t.lines().collect();
    let mut start = lines.len();
    let mut size = 0;
    while start > 0 && lines.len() - start < MAX_LINES && size + lines[start - 1].len() < MAX_BYTES {
        start -= 1;
        size += lines[start].len() + 1;
    }
    if start == lines.len() && start > 0 {
        // Satu baris raksasa: simpan ujungnya saja.
        let l = lines[start - 1];
        let mut i = l.len() - MAX_BYTES.min(l.len());
        while !l.is_char_boundary(i) {
            i += 1;
        }
        return (l[i..].to_string(), true);
    }
    (lines[start..].join("\n"), start > 0)
}

/// Aplikasi yang dibuka dari Finder tidak mewarisi PATH terminal, jadi kita tanyakan sekali ke shell pengguna.
pub fn user_path() -> Option<&'static str> {
    static P: OnceLock<Option<String>> = OnceLock::new();
    P.get_or_init(|| {
        if cfg!(windows) {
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
        c = Command::new("/bin/kill");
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
        c = Command::new(if Path::new("/bin/bash").exists() { "/bin/bash" } else { "/bin/sh" });
        c.arg("-c").arg(cmd);
        if let Some(p) = user_path() {
            c.env("PATH", p);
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

    #[test]
    fn write_edit_read() {
        let d = tmp();
        write(&d, &json!({"path":"a/b.txt","content":"satu\r\ndua\r\ntiga\r\n"})).unwrap();
        edit(&d, &json!({"path":"a/b.txt","edits":[{"oldText":"satu\ndua","newText":"1\n2"},{"oldText":"tiga","newText":"3"}]})).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("a/b.txt")).unwrap(), "1\r\n2\r\n3\r\n");
        assert!(edit(&d, &json!({"path":"a/b.txt","edits":[{"oldText":"\n","newText":"x"}]})).is_err());
        assert!(read(&d, &json!({"path":"a/b.txt","offset":2,"limit":1})).unwrap().text.starts_with("2\n"));
        assert!(read(&d, &json!({"path":"a/b.txt","offset":99})).is_err());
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
