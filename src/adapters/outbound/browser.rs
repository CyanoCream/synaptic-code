//! Browser milik agent: Chrome/Edge/Brave yang sudah terpasang, dengan profil terpisah, lewat DevTools.
use super::store::home;
use crate::application::ports::{BrowserTab, Browsers};
use serde_json::{Value, json};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket};

pub struct Browser {
    child: Option<Child>,
    port: u16,
    page: String,
    ws: WebSocket<TcpStream>,
    seq: u64,
    visible: bool,
}

pub struct ChromiumBrowsers;

impl Browsers for ChromiumBrowsers {
    fn available(&self) -> bool {
        find_binary().is_some()
    }
    fn launch(&self, agent: &str, visible: bool) -> Result<Box<dyn BrowserTab>, String> {
        Ok(Box::new(Browser::launch(&home().join("browsers").join(agent), visible)?))
    }
}

fn find_binary() -> Option<PathBuf> {
    let mut c: Vec<PathBuf> = vec![];
    if cfg!(target_os = "macos") {
        for r in [Some(PathBuf::from("/Applications")), dirs::home_dir().map(|h| h.join("Applications"))].into_iter().flatten() {
            for n in ["Google Chrome", "Microsoft Edge", "Brave Browser", "Chromium"] {
                c.push(r.join(format!("{n}.app/Contents/MacOS/{n}")));
            }
        }
    } else if cfg!(windows) {
        for v in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(r) = std::env::var_os(v).map(PathBuf::from) {
                c.push(r.join("Google/Chrome/Application/chrome.exe"));
                c.push(r.join("Microsoft/Edge/Application/msedge.exe"));
                c.push(r.join("BraveSoftware/Brave-Browser/Application/brave.exe"));
            }
        }
    } else {
        for d in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
            for n in ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "microsoft-edge", "brave-browser"] {
                c.push(d.join(n));
            }
        }
    }
    c.into_iter().find(|p| p.is_file())
}

fn http(port: u16, method: &str, path: &str) -> Option<Value> {
    let a = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(3))).proxy(None).build().new_agent();
    let url = format!("http://127.0.0.1:{port}{path}");
    let mut r = if method == "PUT" { a.put(&url).send_empty().ok()? } else { a.get(&url).call().ok()? };
    serde_json::from_str(&r.body_mut().read_to_string().ok()?).ok()
}

fn pages(port: u16) -> Vec<(String, String)> {
    let v = http(port, "GET", "/json/list").unwrap_or(Value::Null);
    v.as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["type"] == "page" && !p["url"].as_str().unwrap_or("").starts_with("devtools:"))
        .filter_map(|p| Some((p["id"].as_str()?.into(), p["webSocketDebuggerUrl"].as_str()?.into())))
        .collect()
}

fn connect(port: u16, url: &str) -> Result<WebSocket<TcpStream>, String> {
    let s = TcpStream::connect(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(30))).ok();
    s.set_write_timeout(Some(Duration::from_secs(10))).ok();
    tungstenite::client(url, s).map(|x| x.0).map_err(|e| format!("Browser connection failed: {e}"))
}

fn active_port(profile: &Path) -> Option<u16> {
    std::fs::read_to_string(profile.join("DevToolsActivePort")).ok()?.lines().next()?.trim().parse().ok()
}

const SNAP: &str = r#"(() => {
  const out = []; window.__sc = [];
  const seen = e => { const r = e.getBoundingClientRect(), s = getComputedStyle(e); return r.width > 1 && r.height > 1 && s.visibility !== 'hidden' && s.display !== 'none' && s.opacity !== '0'; };
  const walk = root => {
    for (const e of root.querySelectorAll('*')) {
      if (e.shadowRoot) walk(e.shadowRoot);
      if (window.__sc.length >= 200) return;
      if (!e.matches('a[href],button,input:not([type=hidden]),textarea,select,summary,[role=button],[role=link],[role=tab],[role=menuitem],[role=checkbox],[role=option],[contenteditable=true],[onclick]') || !seen(e)) continue;
      const n = window.__sc.push(e);
      const secret = e.type === 'password';
      const label = (e.getAttribute('aria-label') || (e.labels && e.labels[0] && e.labels[0].innerText) || e.placeholder || e.innerText || e.title || e.name || '').trim().replace(/\s+/g, ' ').slice(0, 100);
      const val = 'value' in e && e.tagName !== 'BUTTON' && e.tagName !== 'LI' ? ` value="${secret ? (e.value ? '***' : '') : String(e.value).slice(0, 80)}"` : '';
      out.push(`[${n}] ${e.tagName.toLowerCase()}${e.type ? ':' + e.type : ''} "${label}"${val}${e.checked ? ' checked' : ''}${e.disabled ? ' disabled' : ''}`);
    }
  };
  walk(document);
  const t = (document.body ? document.body.innerText : '').replace(/\n{3,}/g, '\n\n');
  return `URL: ${location.href}\nTitle: ${document.title}\n\nInteractive elements:\n${out.join('\n')}\n\nPage text:\n${t.slice(0, 15000)}${t.length > 15000 ? '\n[text truncated]' : ''}`;
})()"#;

impl Browser {
    fn launch(profile: &Path, visible: bool) -> Result<Self, String> {
        std::fs::create_dir_all(profile).map_err(|e| e.to_string())?;
        // Sambung lagi bila browser agent ini masih terbuka dari sebelumnya.
        if let Some(b) = active_port(profile).and_then(|p| Self::attach(p, None, visible).ok()) {
            return Ok(b);
        }
        let _ = std::fs::remove_file(profile.join("DevToolsActivePort"));
        let bin = find_binary().ok_or("No supported browser found. Ask the user to install Google Chrome, Microsoft Edge, or Brave.")?;
        let mut c = Command::new(bin);
        c.arg(format!("--user-data-dir={}", profile.display())).args(["--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check", "--window-size=1280,900"]);
        if !visible {
            c.arg("--headless=new");
        }
        c.arg("about:blank").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let mut child = c.spawn().map_err(|e| format!("Could not start the browser: {e}"))?;
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(20) {
            if let Some(p) = active_port(profile) {
                if !pages(p).is_empty() {
                    return Self::attach(p, Some(child), visible);
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = child.kill();
        let _ = child.wait();
        Err("The browser did not start in time.".into())
    }

    fn attach(port: u16, child: Option<Child>, visible: bool) -> Result<Self, String> {
        let mut l = pages(port);
        if l.is_empty() {
            http(port, "PUT", "/json/new?about:blank").ok_or("no browser")?;
            l = pages(port);
        }
        let (page, url) = l.into_iter().next().ok_or("The browser has no page")?;
        let mut b = Self { child, port, page, ws: connect(port, &url)?, seq: 0, visible };
        b.cmd("Page.enable", json!({}))?;
        Ok(b)
    }

    fn cmd(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.seq += 1;
        let id = self.seq;
        let gone = |e: tungstenite::Error| format!("Browser connection lost: {e}");
        self.ws.send(Message::text(json!({"id": id, "method": method, "params": params}).to_string())).map_err(gone)?;
        loop {
            let Message::Text(t) = self.ws.read().map_err(gone)? else { continue };
            let v: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
            if v["method"] == "Page.javascriptDialogOpening" {
                // Dialog halaman menahan semua perintah; tolak agar tidak menyetujui apa pun diam-diam.
                self.seq += 1;
                let m = json!({"id": self.seq, "method": "Page.handleJavaScriptDialog", "params": {"accept": false}});
                self.ws.send(Message::text(m.to_string())).map_err(gone)?;
            }
            if v["id"] == id {
                return if v["error"].is_null() { Ok(v["result"].clone()) } else { Err(format!("Browser: {}", v["error"]["message"].as_str().unwrap_or("error"))) };
            }
        }
    }

    fn eval(&mut self, js: &str) -> Result<Value, String> {
        let r = self.cmd("Runtime.evaluate", json!({"expression": js, "returnByValue": true, "awaitPromise": true}))?;
        if !r["exceptionDetails"].is_null() {
            return Err(format!("Page script failed: {}", r["exceptionDetails"]["exception"]["description"].as_str().unwrap_or("error")));
        }
        Ok(r["result"]["value"].clone())
    }

    fn settle(&mut self) {
        std::thread::sleep(Duration::from_millis(400));
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(12) {
            if self.eval("document.readyState").is_ok_and(|v| v == "complete") {
                break;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        std::thread::sleep(Duration::from_millis(300));
    }



    fn point(&mut self, r: u64) -> Result<(f64, f64), String> {
        let v = self.eval(&format!("(() => {{ const e = (window.__sc || [])[{r} - 1]; if (!e || !e.isConnected) return null; e.scrollIntoView({{block: 'center', behavior: 'instant'}}); const b = e.getBoundingClientRect(); return [b.x + b.width / 2, b.y + b.height / 2]; }})()"))?;
        match (v[0].as_f64(), v[1].as_f64()) {
            (Some(x), Some(y)) => Ok((x, y)),
            _ => Err(format!("Element [{r}] no longer exists. Use browser_read to get fresh numbers.")),
        }
    }

    fn key(&mut self, k: &str, code: u32, text: &str) -> Result<(), String> {
        self.cmd("Input.dispatchKeyEvent", json!({"type": if text.is_empty() { "rawKeyDown" } else { "keyDown" }, "key": k, "code": k, "windowsVirtualKeyCode": code, "text": text}))?;
        self.cmd("Input.dispatchKeyEvent", json!({"type": "keyUp", "key": k, "code": k, "windowsVirtualKeyCode": code}))?;
        Ok(())
    }

}

impl BrowserTab for Browser {
    fn visible(&self) -> bool {
        self.visible
    }

    fn open(&mut self, url: &str) -> Result<String, String> {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Err("Only http and https URLs are allowed.".into());
        }
        let r = self.cmd("Page.navigate", json!({"url": url}))?;
        if let Some(e) = r["errorText"].as_str().filter(|e| !e.is_empty()) {
            return Err(format!("Could not open the page: {e}"));
        }
        self.settle();
        self.read()
    }

    fn read(&mut self) -> Result<String, String> {
        Ok(self.eval(SNAP)?.as_str().unwrap_or("").to_string())
    }

    fn click(&mut self, r: u64) -> Result<String, String> {
        let before: Vec<String> = pages(self.port).into_iter().map(|p| p.0).collect();
        let (x, y) = self.point(r)?;
        for (t, b) in [("mouseMoved", 0), ("mousePressed", 1), ("mouseReleased", 0)] {
            let button = if t == "mouseMoved" { "none" } else { "left" };
            self.cmd("Input.dispatchMouseEvent", json!({"type": t, "x": x, "y": y, "button": button, "buttons": b, "clickCount": if button == "left" { 1 } else { 0 }}))?;
        }
        std::thread::sleep(Duration::from_millis(300));
        // Tautan yang membuka tab baru: ikuti tab itu.
        if let Some((id, url)) = pages(self.port).into_iter().find(|p| !before.contains(&p.0)) {
            self.ws = connect(self.port, &url)?;
            self.page = id;
            self.cmd("Page.enable", json!({}))?;
        }
        self.settle();
        self.read()
    }

    fn type_text(&mut self, r: u64, text: &str, submit: bool) -> Result<String, String> {
        self.point(r)?;
        let kind = self.eval(&format!("(() => {{ const e = window.__sc[{r} - 1]; e.focus(); if (e.tagName === 'SELECT') {{ const o = [...e.options].find(o => o.text.trim() === {t} || o.value === {t}); if (!o) return 'none'; e.value = o.value; e.dispatchEvent(new Event('input', {{bubbles: true}})); e.dispatchEvent(new Event('change', {{bubbles: true}})); return 'select'; }} if (e.select) e.select(); else getSelection().selectAllChildren(e); return 'text'; }})()", t = json!(text)))?;
        if kind == "none" {
            return Err("That option does not exist in the list.".into());
        }
        if kind == "text" {
            if text.is_empty() {
                self.key("Backspace", 8, "")?;
            } else {
                self.cmd("Input.insertText", json!({"text": text}))?;
            }
        }
        if submit {
            self.key("Enter", 13, "\r")?;
        }
        self.settle();
        self.read()
    }

    fn screenshot(&mut self) -> Result<String, String> {
        let r = self.cmd("Page.captureScreenshot", json!({"format": "jpeg", "quality": 70}))?;
        r["data"].as_str().map(str::to_string).ok_or_else(|| "Screenshot failed".into())
    }

    fn close(&mut self) {
        let _ = self.cmd("Browser.close", json!({}));
        if let Some(c) = &mut self.child {
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(3) {
                if matches!(c.try_wait(), Ok(Some(_))) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}
