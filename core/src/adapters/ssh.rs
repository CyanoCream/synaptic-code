//! Agent yang bekerja di server lewat SSH: berkas, perintah, dan build semuanya terjadi di sana.
//! Server cukup punya sshd dan sh; tidak ada yang dipasang di server.
use super::files::{self, Files, s, tail};
use crate::application::ports::{Remotes, Workspace};
use crate::domain::chat::Image;
use crate::domain::place::{Machine, Server};
use crate::domain::tool::Out;
use russh::client::{self, AuthResult, Handle, KeyboardInteractiveAuthResponse};
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate, decode_secret_key};
use russh::{ChannelMsg, Disconnect};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::runtime::Runtime;

/// Penanda awal keluaran, supaya sapaan dari profil shell tidak ikut terbaca. Diikuti nomor prosesnya.
const MARK: &str = "__SC__";
const KEEP: usize = 20 << 20;
const CONNECT: Duration = Duration::from_secs(20);

fn rt() -> &'static Runtime {
    static R: OnceLock<Runtime> = OnceLock::new();
    R.get_or_init(|| tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().expect("runtime SSH"))
}

/// Membungkus teks menjadi satu kata utuh untuk sh.
fn q(t: &str) -> String {
    format!("'{}'", t.replace('\'', "'\\''"))
}

/// Alamat di server selalu memakai garis miring biasa, juga saat aplikasinya di Windows.
fn posix(p: &Path) -> String {
    let t = p.to_string_lossy();
    if cfg!(windows) { t.replace('\\', "/") } else { t.into_owned() }
}

fn join(home: &str, cwd: &Path, p: &str) -> PathBuf {
    let p = p.trim().trim_start_matches('@');
    let full = match p.strip_prefix('~') {
        Some(r) if r.is_empty() || r.starts_with('/') => format!("{home}{r}"),
        _ if p.starts_with('/') => p.into(),
        _ => format!("{}/{p}", posix(cwd)),
    };
    let mut out: Vec<&str> = vec![];
    for c in full.split('/') {
        match c {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    PathBuf::from(format!("/{}", out.join("/")))
}

/// Server hanya dipercaya bila identitasnya sama dengan yang pertama kali dikenal.
struct Guard {
    known: String,
    seen: Arc<Mutex<String>>,
}

impl client::Handler for Guard {
    type Error = russh::Error;

    async fn check_server_key(&mut self, k: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let PublicKeyOrCertificate::PublicKey { key, .. } = k else { return Ok(false) };
        let f = key.fingerprint(HashAlg::Sha256).to_string();
        *self.seen.lock().unwrap() = f.clone();
        Ok(self.known.is_empty() || self.known == f)
    }
}

type Conn = Arc<Handle<Guard>>;

struct Done {
    /// None bila perintahnya dihentikan sinyal.
    code: Option<u32>,
    out: Vec<u8>,
    err: Vec<u8>,
    stopped: Option<String>,
}

pub struct SshWorkspace {
    server: Server,
    secret: String,
    conn: tokio::sync::Mutex<Option<Conn>>,
    seen: Arc<Mutex<String>>,
    /// Folder utama dan nama sistem operasinya.
    about: OnceLock<(String, String)>,
}

impl SshWorkspace {
    fn new(server: Server, secret: String) -> Self {
        Self { server, secret, conn: Default::default(), seen: Default::default(), about: OnceLock::new() }
    }

    async fn dial(&self) -> Result<Conn, String> {
        let s = &self.server;
        let mut c = client::Config::default();
        (c.keepalive_interval, c.keepalive_max, c.nodelay) = (Some(Duration::from_secs(20)), 3, true);
        self.seen.lock().unwrap().clear();
        let guard = Guard { known: s.fingerprint.clone(), seen: self.seen.clone() };
        let r = tokio::time::timeout(CONNECT, client::connect(Arc::new(c), (s.host.as_str(), s.port), guard)).await;
        let seen = self.seen.lock().unwrap().clone();
        let mut h = match r {
            Err(_) => return Err(format!("Server {} tidak menjawab. Periksa IP, port, dan apakah servernya menyala.", s.host)),
            Ok(Err(_)) if !s.fingerprint.is_empty() && !seen.is_empty() && seen != s.fingerprint => {
                return Err(format!("Identitas server {} berubah, jadi sambungannya ditolak. Kalau servernya memang baru dipasang ulang, buka Atur agent dan terima identitas barunya.", s.host));
            }
            Ok(Err(e)) => return Err(format!("Tidak bisa menyambung ke {}:{} ({e}). Periksa IP dan port-nya.", s.host, s.port)),
            Ok(Ok(h)) => h,
        };
        match tokio::time::timeout(CONNECT, self.sign_in(&mut h)).await {
            Ok(Ok(true)) => Ok(Arc::new(h)),
            Ok(Ok(false)) => Err(format!("Server menolak masuk sebagai {}. Periksa nama pengguna dan kata sandinya.", s.user)),
            Ok(Err(e)) => Err(e),
            Err(_) => Err("Server terlalu lama memeriksa kata sandi. Coba lagi.".into()),
        }
    }

    async fn sign_in(&self, h: &mut Handle<Guard>) -> Result<bool, String> {
        let e = |e: russh::Error| format!("Sambungan putus saat masuk ke server: {e}");
        let user = self.server.user.as_str();
        let secret = self.secret.trim_start();
        if secret.starts_with("-----BEGIN") || secret.starts_with("PuTTY-User-Key-File") {
            let key = decode_secret_key(secret, None).map_err(|_| "Kunci SSH itu tidak bisa dibaca. Kunci yang memakai kata sandi belum didukung.")?;
            let hash = h.best_supported_rsa_hash().await.map_err(e)?.flatten();
            return Ok(h.authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash)).await.map_err(e)?.success());
        }
        if let AuthResult::Success = h.authenticate_password(user, self.secret.as_str()).await.map_err(e)? {
            return Ok(true);
        }
        // Sebagian server menanyakan kata sandi dengan cara tanya jawab.
        let mut r = h.authenticate_keyboard_interactive_start(user, None).await.map_err(e)?;
        for _ in 0..4 {
            match r {
                KeyboardInteractiveAuthResponse::Success => return Ok(true),
                KeyboardInteractiveAuthResponse::Failure { .. } => return Ok(false),
                KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => {
                    // Hanya isian tersembunyi yang dijawab dengan kata sandi, bukan kode tambahan yang terlihat.
                    if prompts.iter().any(|p| p.echo) {
                        return Err("Server meminta kode tambahan saat masuk, dan itu belum didukung. Pakai kunci SSH untuk server ini.".into());
                    }
                    r = h.authenticate_keyboard_interactive_respond(prompts.iter().map(|_| self.secret.clone()).collect()).await.map_err(e)?;
                }
            }
        }
        Ok(false)
    }

    /// Sambungan yang masih hidup, atau yang baru.
    async fn connection(&self) -> Result<Conn, String> {
        let mut g = self.conn.lock().await;
        if let Some(c) = g.as_ref().filter(|c| !c.is_closed()) {
            return Ok(c.clone());
        }
        *g = None;
        let c = self.dial().await?;
        *g = Some(c.clone());
        Ok(c)
    }

    async fn channel(&self) -> Result<russh::Channel<client::Msg>, String> {
        let mut last = String::new();
        // Sambungan yang mati diam-diam baru ketahuan di sini; perintahnya belum berjalan, jadi aman diulang.
        for _ in 0..2 {
            let c = self.connection().await?;
            match tokio::time::timeout(CONNECT, c.channel_open_session()).await {
                Ok(Ok(ch)) => return Ok(ch),
                Ok(Err(e)) => last = e.to_string(),
                Err(_) => last = "tidak menjawab".into(),
            }
            *self.conn.lock().await = None;
        }
        Err(format!("Sambungan ke server terputus: {last}"))
    }

    async fn kill(&self, pid: &str) {
        if !pid.is_empty() && pid.chars().all(|c| c.is_ascii_digit()) {
            if let Ok(mut ch) = self.channel().await {
                let _ = ch.exec(true, format!("exec sh -c 'kill -KILL -- -{pid} || kill -KILL {pid}'")).await;
                let _ = tokio::time::timeout(Duration::from_secs(5), async { while ch.wait().await.is_some() {} }).await;
            }
        }
    }

    async fn exec(&self, script: &str, input: &[u8], merge: bool, secs: u64, cancel: &AtomicBool) -> Result<Done, String> {
        let lost = |e: &str| format!("Sambungan ke server terputus di tengah jalan{e}. Periksa hasilnya sebelum mengulang.");
        let ch = self.channel().await?;
        ch.exec(true, format!("exec sh -c {}", q(&format!("echo {MARK}$$; {script}")))).await.map_err(|e| lost(&format!(" ({e})")))?;
        let t0 = Instant::now();
        // Data dikirim sambil tetap membaca, supaya dua arah tidak saling menunggu.
        let (mut read, write) = ch.split();
        let send = async {
            if !input.is_empty() {
                let _ = write.data(input).await;
            }
            let _ = write.eof().await;
            std::future::pending::<()>().await
        };
        tokio::pin!(send);
        let (mut out, mut err, mut pid) = (vec![], vec![], None::<String>);
        let mut code = None;
        let mut ended: Option<Instant> = None;
        let mut stopped = None;
        loop {
            let m = tokio::select! {
                m = read.wait() => m,
                _ = &mut send => None,
                _ = tokio::time::sleep(Duration::from_millis(100)) => {
                    // Proses latar bisa memegang keluaran selamanya; tunggu sebentar saja.
                    if ended.is_some_and(|t| t.elapsed() > Duration::from_millis(500)) {
                        break;
                    }
                    let why = if cancel.load(SeqCst) { "Command stopped by the user".to_string() } else if t0.elapsed().as_secs() >= secs { format!("Command timed out after {secs} seconds") } else { continue };
                    if ended.is_none() {
                        self.kill(pid.as_deref().unwrap_or("")).await;
                        stopped = Some(why);
                    }
                    break;
                }
            };
            match m {
                Some(ChannelMsg::Data { data }) => {
                    out.extend_from_slice(&data);
                    if pid.is_none() {
                        if let Some(i) = out.windows(MARK.len()).position(|w| w == MARK.as_bytes()) {
                            if let Some(n) = out[i..].iter().position(|b| *b == b'\n') {
                                pid = Some(String::from_utf8_lossy(&out[i + MARK.len()..i + n]).trim().into());
                                out.drain(..i + n + 1);
                            }
                        }
                    }
                }
                Some(ChannelMsg::ExtendedData { data, .. }) if pid.is_some() => (if merge { &mut out } else { &mut err }).extend_from_slice(&data),
                Some(ChannelMsg::ExitStatus { exit_status }) => {
                    code = Some(exit_status);
                    ended = Some(Instant::now());
                }
                Some(ChannelMsg::ExitSignal { .. }) => ended = Some(Instant::now()),
                Some(ChannelMsg::Failure) => return Err("Server tidak mengizinkan menjalankan perintah untuk akun ini.".into()),
                Some(ChannelMsg::Close) | None => {
                    if ended.is_none() {
                        return Err(lost(""));
                    }
                    break;
                }
                _ => {}
            }
            if merge && out.len() > KEEP {
                out.drain(..KEEP / 2);
            }
        }
        let _ = write.close().await;
        Ok(Done { code, out, err, stopped })
    }

    /// Perintah pendek milik aplikasi sendiri.
    fn call(&self, script: &str, input: &[u8], secs: u64) -> Result<Done, String> {
        let d = rt().block_on(self.exec(script, input, false, secs, &AtomicBool::new(false)))?;
        match d.stopped {
            Some(_) => Err("Server terlalu lama menjawab.".into()),
            None => Ok(d),
        }
    }

    fn about(&self) -> Result<&(String, String), String> {
        if let Some(a) = self.about.get() {
            return Ok(a);
        }
        let d = self.call("printf '%s\\n' \"$HOME\"; uname -s; . /etc/os-release 2>/dev/null; printf '%s\\n' \"$PRETTY_NAME\"", &[], 20)?;
        let t = String::from_utf8_lossy(&d.out);
        let mut l = t.lines().map(str::trim);
        let home = l.next().filter(|h| h.starts_with('/')).unwrap_or("/").trim_end_matches('/').to_string();
        let os = format!("{} {}", l.next().unwrap_or("Linux"), l.next().unwrap_or("")).trim().to_string();
        Ok(self.about.get_or_init(|| (home, os)))
    }

    fn home(&self) -> &str {
        self.about().map(|a| a.0.as_str()).unwrap_or("")
    }

    fn shell(&self, cwd: &Path, a: &Value, cancel: &AtomicBool) -> Result<Out, String> {
        let (cmd, dir) = (q(s(a, "command")?), q(&posix(cwd)));
        let secs = a["timeout"].as_u64().unwrap_or(600).max(1);
        let d = rt().block_on(self.exec(&format!("cd {dir} || exit 1; exec </dev/null; if command -v bash >/dev/null 2>&1; then exec bash -lc {cmd}; else exec sh -c {cmd}; fi"), &[], true, secs, cancel))?;
        let full = String::from_utf8_lossy(&d.out).to_string();
        let (mut t, cut) = tail(&full);
        if cut {
            t.push_str("\n\n[Output truncated. Redirect output to a file on the server if you need all of it.]");
        }
        if t.trim().is_empty() {
            t = "(no output)".into();
        }
        match (d.stopped, d.code) {
            (Some(w), _) => Err(format!("{t}\n\n{w}")),
            (None, Some(0)) => Ok(t.into()),
            (None, Some(c)) => Err(format!("{t}\n\nCommand exited with code {c}")),
            (None, None) => Err(format!("{t}\n\nCommand was terminated by a signal")),
        }
    }
}

fn failure(p: &Path, d: &Done) -> String {
    let e = String::from_utf8_lossy(&d.err).trim().to_string();
    format!("{}: {}", p.display(), if e.is_empty() { "failed on the server".into() } else { e })
}

impl Files for SshWorkspace {
    fn at(&self, cwd: &Path, p: &str) -> PathBuf {
        let home = if p.trim().starts_with(['~', '@']) { self.home() } else { "" };
        join(home, cwd, p)
    }
    fn get(&self, p: &Path, max: u64) -> Result<Vec<u8>, String> {
        let f = q(&posix(p));
        let d = self.call(&format!("[ -d {f} ] && exit 21; n=$(wc -c < {f}) || exit 1; [ \"$n\" -gt {max} ] && exit 23; exec cat {f}"), &[], 300)?;
        match d.code {
            Some(0) => Ok(d.out),
            Some(21) => Err(format!("{} is a directory. List it with bash.", p.display())),
            Some(23) => Err("File is too large. Use bash to extract the part you need.".into()),
            _ => Err(failure(p, &d)),
        }
    }
    /// Isi ditampung dulu dan dihitung, supaya sambungan yang putus tidak meninggalkan berkas setengah jadi.
    fn put(&self, p: &Path, data: &[u8]) -> Result<(), String> {
        let (f, dir) = (q(&posix(p)), q(&posix(p.parent().unwrap_or(Path::new("/")))));
        let d = self.call(&format!("t=$(mktemp) || exit 1; cat > \"$t\"; if [ \"$(wc -c < \"$t\")\" -ne {} ]; then rm -f \"$t\"; echo 'incomplete upload' >&2; exit 1; fi; mkdir -p {dir} && cat \"$t\" > {f}; r=$?; rm -f \"$t\"; exit $r", data.len()), data, 300)?;
        if d.code == Some(0) { Ok(()) } else { Err(failure(p, &d)) }
    }
    fn exists(&self, p: &Path) -> bool {
        self.call(&format!("[ -e {} ]", q(&posix(p))), &[], 20).is_ok_and(|d| d.code == Some(0))
    }
}

impl Workspace for SshWorkspace {
    fn machine(&self) -> Machine {
        let s = &self.server;
        let os = self.about().map(|a| a.1.clone()).unwrap_or_else(|_| "Linux".into());
        Machine { os, shell: "bash", note: format!("You work over SSH on the remote server {} as {}. Every file path and every command refers to that server, not to the user's device. Work carefully: other services may be running there.", s.host, s.user) }
    }
    fn ready(&self) -> Result<(), String> {
        self.about().map(|_| ())
    }
    fn default_project(&self) -> PathBuf {
        PathBuf::from(if self.home().is_empty() { "/" } else { self.home() })
    }
    fn resolve(&self, cwd: &Path, p: &str) -> PathBuf {
        self.at(cwd, p)
    }
    fn inside(&self, p: &Path, dir: &Path) -> bool {
        // Tautan simbolik dibuka di server, termasuk untuk berkas yang belum ada.
        let real = |p: &Path| format!("p={}; r=; while [ ! -e \"$p\" ] && [ -n \"$p\" ] && [ \"$p\" != / ]; do r=\"/${{p##*/}}$r\"; p=${{p%/*}}; done; printf '%s\\n' \"$(readlink -f \"${{p:-/}}\")$r\"", q(&posix(p)));
        let Ok(d) = self.call(&format!("{}; {}", real(p), real(dir)), &[], 20) else { return false };
        let t = String::from_utf8_lossy(&d.out).to_string();
        match t.lines().collect::<Vec<_>>()[..] {
            [a, b] if a.starts_with('/') && b.starts_with('/') => Path::new(a).starts_with(b),
            _ => false,
        }
    }
    fn is_dir(&self, p: &Path) -> bool {
        self.call(&format!("[ -d {} ]", q(&posix(p))), &[], 20).is_ok_and(|d| d.code == Some(0))
    }
    fn create_dir(&self, p: &Path) -> Result<(), String> {
        let d = self.call(&format!("mkdir -p {}", q(&posix(p))), &[], 20)?;
        if d.code == Some(0) { Ok(()) } else { Err(failure(p, &d)) }
    }
    fn folder(&self, p: &Path) -> Result<PathBuf, String> {
        let d = self.call(&format!("cd {} && pwd -P", q(&posix(p))), &[], 20)?;
        let t = String::from_utf8_lossy(&d.out).trim_end_matches('\n').to_string();
        if d.code == Some(0) && t.starts_with('/') { Ok(t.into()) } else { Err(format!("Folder {} tidak ditemukan di server.", p.display())) }
    }
    fn instructions(&self, cwd: &Path) -> Vec<(PathBuf, String)> {
        let mut dirs: Vec<String> = cwd.ancestors().map(posix).collect();
        dirs.reverse();
        let list: Vec<String> = dirs.iter().map(|d| q(d.trim_end_matches('/'))).collect();
        let script = format!("for d in {}; do for n in AGENTS.md CLAUDE.md; do if [ -f \"$d/$n\" ]; then printf '\\0%s\\0' \"$d/$n\"; head -c 160000 \"$d/$n\"; break; fi; done; done", list.join(" "));
        let Ok(d) = self.call(&script, &[], 20) else { return vec![] };
        let t = String::from_utf8_lossy(&d.out).to_string();
        let v: Vec<&str> = t.split('\0').skip(1).collect();
        v.chunks_exact(2).map(|c| (PathBuf::from(c[0]), c[1].to_string())).collect()
    }
    fn image(&self, _: &Path) -> Result<Image, String> {
        Err("Gambar dilampirkan dari perangkatmu, bukan dari server.".into())
    }
    fn run(&self, cwd: &Path, name: &str, a: &Value, cancel: &AtomicBool) -> Result<Out, String> {
        match files::run(self, cwd, name, a, "bash") {
            Some(r) => r,
            None if name == "bash" => self.shell(cwd, a, cancel),
            None => Err(format!("Unknown tool: {name}")),
        }
    }
}

/// Satu sambungan dipakai bersama oleh semua agent di server yang sama.
#[derive(Default)]
pub struct SshRemotes(Mutex<HashMap<String, Arc<SshWorkspace>>>);

impl Remotes for SshRemotes {
    fn check(&self, s: &Server, secret: &str) -> Result<(Server, PathBuf), String> {
        let w = SshWorkspace::new(s.clone(), secret.into());
        w.ready()?;
        let home = w.default_project();
        let fingerprint = w.seen.lock().unwrap().clone();
        let server = Server { fingerprint, ..s.clone() };
        let w = SshWorkspace { server: server.clone(), ..w };
        // Sambungan yang baru dicoba langsung dipakai, tanpa masuk dua kali.
        self.0.lock().unwrap().insert(server.label(), Arc::new(w));
        Ok((server, home))
    }
    fn open(&self, s: &Server, secret: &str) -> Arc<dyn Workspace> {
        let mut m = self.0.lock().unwrap();
        if let Some(w) = m.get(&s.label()).filter(|w| w.server == *s && w.secret == secret) {
            return w.clone();
        }
        let w = Arc::new(SshWorkspace::new(s.clone(), secret.into()));
        m.insert(s.label(), w.clone());
        w
    }
    fn close(&self, s: &Server) {
        if let Some(w) = self.0.lock().unwrap().remove(&s.label()) {
            rt().spawn(async move {
                if let Some(c) = w.conn.lock().await.take() {
                    let _ = c.disconnect(Disconnect::ByApplication, "", "").await;
                }
            });
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::adapters::store::random_code;
    use russh::keys::{Algorithm, PrivateKey};
    use russh::server::{self, Auth, Msg, Server as _, Session};
    use russh::{Channel, ChannelId};
    use serde_json::json;
    use std::io::{Read, Write};
    use std::os::unix::process::CommandExt;
    use std::process::{ChildStdin, Command, Stdio};

    /// Server SSH sungguhan yang kecil: menjalankan perintah lewat sh di komputer ini.
    #[derive(Clone, Default)]
    struct Mini(Arc<Mutex<HashMap<ChannelId, ChildStdin>>>);

    impl server::Server for Mini {
        type Handler = Self;
        fn new_client(&mut self, _: Option<std::net::SocketAddr>) -> Self {
            Self::default()
        }
    }

    impl server::Handler for Mini {
        type Error = russh::Error;
        async fn auth_password(&mut self, user: &str, pass: &str) -> Result<Auth, Self::Error> {
            Ok(if (user, pass) == ("budi", "rahasia") { Auth::Accept } else { Auth::reject() })
        }
        async fn channel_open_session(&mut self, _: Channel<Msg>, reply: server::ChannelOpenHandle, _: &mut Session) -> Result<(), Self::Error> {
            reply.accept().await;
            Ok(())
        }
        async fn exec_request(&mut self, id: ChannelId, data: &[u8], s: &mut Session) -> Result<(), Self::Error> {
            s.channel_success(id)?;
            // Sapaan yang mengganggu, seperti di sebagian server.
            s.data(id, "selamat datang\n")?;
            let mut c = Command::new("sh").arg("-c").arg(String::from_utf8_lossy(data).as_ref()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0).spawn().unwrap();
            self.0.lock().unwrap().insert(id, c.stdin.take().unwrap());
            let (mut out, mut err, h) = (c.stdout.take().unwrap(), c.stderr.take().unwrap(), s.handle());
            let rt = tokio::runtime::Handle::current();
            std::thread::spawn(move || {
                let (h2, rt2) = (h.clone(), rt.clone());
                let e = std::thread::spawn(move || {
                    let mut b = vec![];
                    let _ = err.read_to_end(&mut b);
                    let _ = rt2.block_on(h2.extended_data(id, 1, b));
                });
                let mut b = [0; 8192];
                while let Ok(n @ 1..) = out.read(&mut b) {
                    if rt.block_on(h.data(id, b[..n].to_vec())).is_err() {
                        break;
                    }
                }
                let _ = e.join();
                if let Some(c) = c.wait().unwrap().code() {
                    let _ = rt.block_on(h.exit_status_request(id, c as u32));
                }
                let _ = rt.block_on(h.close(id));
            });
            Ok(())
        }
        async fn data(&mut self, id: ChannelId, data: &[u8], _: &mut Session) -> Result<(), Self::Error> {
            if let Some(i) = self.0.lock().unwrap().get_mut(&id) {
                let _ = i.write_all(data);
            }
            Ok(())
        }
        async fn channel_eof(&mut self, id: ChannelId, _: &mut Session) -> Result<(), Self::Error> {
            self.0.lock().unwrap().remove(&id);
            Ok(())
        }
    }

    fn mini() -> Server {
        let key = PrivateKey::random(&mut russh::keys::key::safe_rng(), Algorithm::Ed25519).unwrap();
        let mut c = server::Config::default();
        (c.keys, c.auth_rejection_time) = (vec![key], Duration::ZERO);
        let l = rt().block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = l.local_addr().unwrap().port();
        rt().spawn(async move { Mini::default().run_on_socket(Arc::new(c), &l).await });
        Server { host: "127.0.0.1".into(), port, user: "budi".into(), fingerprint: String::new() }
    }

    fn work(w: &dyn Workspace) {
        let go = AtomicBool::new(false);
        let d = w.folder(&std::env::temp_dir()).unwrap().join(format!("sc ssh'{}", random_code()));
        w.create_dir(&d).unwrap();
        let run = |n: &str, a: Value| w.run(&d, n, &a, &go).map(|o| o.text);
        // Isi besar dan huruf khusus harus utuh dua arah.
        let big = "é'\"$x\\\n".repeat(60_000);
        run("write", json!({"path": "a b/c.txt", "content": big})).unwrap();
        assert_eq!(std::fs::read_to_string(d.join("a b/c.txt")).unwrap(), big);
        run("write", json!({"path": "k.txt", "content": "satu\ndua\n"})).unwrap();
        run("edit", json!({"path": "k.txt", "edits": [{"oldText": "dua", "newText": "2"}]})).unwrap();
        assert_eq!(run("read", json!({"path": "k.txt"})).unwrap(), "satu\n2\n");
        assert!(run("read", json!({"path": "a b"})).unwrap_err().contains("directory"));
        assert!(run("read", json!({"path": "tidak-ada"})).unwrap_err().contains("tidak-ada"));

        let t = run("bash", json!({"command": "pwd; echo 'it'\\''s'; echo salah >&2"})).unwrap();
        assert!(t.contains("sc ssh'") && t.contains("it's") && t.contains("salah") && !t.contains("selamat") && !t.contains(MARK), "{t}");
        assert!(run("bash", json!({"command": "exit 3"})).unwrap_err().contains("code 3"));
        assert!(w.inside(&d.join("baru/x"), &d) && !w.inside(Path::new("/etc/hosts"), &d));
        std::os::unix::fs::symlink("/etc", d.join("ln")).unwrap();
        assert!(!w.inside(&d.join("ln/passwd"), &d));
        std::fs::write(d.join("AGENTS.md"), "aturan").unwrap();
        assert!(w.instructions(&d).iter().any(|(_, t)| t == "aturan"));

        // Batas waktu dan tombol Hentikan benar-benar mematikan prosesnya di server.
        let t0 = Instant::now();
        assert!(run("bash", json!({"command": "echo $$ > pid; sleep 47; touch selesai", "timeout": 1})).unwrap_err().contains("timed out"));
        assert!(t0.elapsed().as_secs() < 8);
        let pid = std::fs::read_to_string(d.join("pid")).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(!Command::new("kill").args(["-0", pid.trim()]).stderr(Stdio::null()).status().unwrap().success());
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(500));
                go.store(true, SeqCst);
            });
            assert!(run("bash", json!({"command": "sleep 47"})).unwrap_err().contains("stopped"));
        });
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn works_over_ssh_and_refuses_a_changed_server() {
        let r = SshRemotes::default();
        let s = mini();
        assert!(r.check(&s, "salah").unwrap_err().contains("menolak"));
        let (known, home) = r.check(&s, "rahasia").unwrap();
        assert!(known.fingerprint.starts_with("SHA256:") && home.is_absolute());
        work(&*r.open(&known, "rahasia"));

        // Server lain di alamat yang sama.
        let swapped = Server { fingerprint: known.fingerprint.clone(), ..mini() };
        assert!(r.check(&swapped, "rahasia").unwrap_err().contains("berubah"));
        assert!(r.open(&swapped, "rahasia").ready().is_err());
        r.close(&known);
        let dead = Server { port: 1, ..known };
        assert!(r.open(&dead, "rahasia").ready().is_err());
    }

    /// SSH_UJI=user@127.0.0.1:2222 SSH_KUNCI=berkas cargo test -p synaptic-core ssh_asli -- --ignored
    #[test]
    #[ignore = "butuh server SSH sungguhan di komputer ini"]
    fn ssh_asli() {
        let s = Server::parse(&std::env::var("SSH_UJI").unwrap(), "", "").unwrap();
        let key = std::fs::read_to_string(std::env::var("SSH_KUNCI").unwrap()).unwrap();
        let r = SshRemotes::default();
        let (s, _) = r.check(&s, &key).unwrap();
        work(&*r.open(&s, &key));
    }

    #[test]
    fn server_paths() {
        let c = Path::new("/srv/web");
        let j = |p| posix(&join("/root", c, p));
        assert_eq!((j("a/../b"), j("/etc//x"), j("~/k"), j("~"), j("../../.."), j("~x")), ("/srv/web/b".into(), "/etc/x".into(), "/root/k".into(), "/root".into(), "/".into(), "/srv/web/~x".into()));
        assert_eq!(q("a'b"), "'a'\\''b'");
    }
}
