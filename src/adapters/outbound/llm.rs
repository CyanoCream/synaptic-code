//! Tiga protokol streaming: OpenAI Chat, OpenAI Responses, Anthropic Messages.
use super::http::{agent, net_error};
use crate::application::ports::Llm;
use crate::domain::chat::{Image, Msg, Part, Role};
use crate::domain::model::{Api, Conn, Delta, Failure, ModelInfo, Reply};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

pub struct HttpLlm;

impl Llm for HttpLlm {
    fn models(&self, c: &Conn) -> Result<Vec<ModelInfo>, String> {
        c.models()
    }
    fn stream(&self, c: &Conn, system: &str, msgs: &[Msg], tools: &[Value], cancel: &AtomicBool, on: &mut dyn FnMut(Delta)) -> Result<Reply, Failure> {
        c.stream(system, msgs, tools, cancel, on)
    }
}

fn fail(msg: impl Into<String>) -> Failure {
    Failure::Api { msg: msg.into(), status: 0, retry: false }
}

impl Conn {
    fn headers(&self) -> Vec<(&'static str, String)> {
        match self.api {
            Api::Anthropic => vec![("x-api-key", self.key.clone()), ("anthropic-version", "2023-06-01".into())],
            _ if self.key.is_empty() => vec![],
            _ => vec![("authorization", format!("Bearer {}", self.key))],
        }
    }

    fn models(&self) -> Result<Vec<ModelInfo>, String> {
        let url = match self.api {
            Api::Anthropic => format!("{}/v1/models?limit=1000", self.base),
            _ => format!("{}/models", self.base),
        };
        let mut r = agent(30).get(&url);
        for (k, v) in self.headers() {
            r = r.header(k, v);
        }
        let mut res = r.call().map_err(|e| net_error(&e.to_string()))?;
        let body = res.body_mut().read_to_string().unwrap_or_default();
        let status = res.status().as_u16();
        if status >= 400 {
            return Err(explain(status, &body));
        }
        // Daftar model OpenRouter terbuka untuk umum, jadi kuncinya diperiksa terpisah.
        if self.provider == "openrouter" {
            let mut r = agent(30).get(format!("{}/key", self.base)).header("authorization", format!("Bearer {}", self.key)).call().map_err(|e| net_error(&e.to_string()))?;
            if r.status().as_u16() >= 400 {
                return Err(explain(r.status().as_u16(), &r.body_mut().read_to_string().unwrap_or_default()));
            }
        }
        let v: Value = serde_json::from_str(&body).map_err(|_| "Server tidak membalas daftar model yang valid. Cek alamat servernya.".to_string())?;
        let list = v["data"].as_array().or(v["models"].as_array()).or(v.as_array()).cloned().unwrap_or_default();
        let mut out: Vec<ModelInfo> = list
            .iter()
            .filter_map(|m| {
                let id = m["id"].as_str().or(m["name"].as_str())?.trim_start_matches("models/").to_string();
                let context = ["context_length", "context_window", "max_input_tokens", "max_context_length"].iter().find_map(|k| m[*k].as_u64());
                Some(ModelInfo { id, context })
            })
            .filter(|m| is_chat_model(&m.id))
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out.dedup_by(|a, b| a.id == b.id);
        Ok(out)
    }

    fn stream(&self, system: &str, msgs: &[Msg], tools: &[Value], cancel: &AtomicBool, on: &mut dyn FnMut(Delta)) -> Result<Reply, Failure> {
        let (url, body) = self.request(system, msgs, tools);
        let (tx, rx) = mpsc::channel::<Result<String, Failure>>();
        let headers = self.headers();
        // Jaringan jalan di thread sendiri supaya tombol Stop langsung terasa.
        std::thread::spawn(move || {
            let mut r = agent(300).post(&url).header("content-type", "application/json").header("accept", "text/event-stream");
            for (k, v) in headers {
                r = r.header(k, v);
            }
            let mut res = match r.send(body.to_string()) {
                Ok(r) => r,
                Err(e) => {
                    let _ = tx.send(Err(Failure::Api { msg: net_error(&e.to_string()), status: 0, retry: true }));
                    return;
                }
            };
            let status = res.status().as_u16();
            if status >= 400 {
                let text = res.body_mut().read_to_string().unwrap_or_default();
                let retry = matches!(status, 408 | 409 | 429 | 500..=599) && !text.contains("insufficient_quota");
                let _ = tx.send(Err(Failure::Api { msg: explain(status, &text), status, retry }));
                return;
            }
            let mut rd = BufReader::new(res.into_body().into_reader());
            loop {
                let mut raw = Vec::new();
                match rd.by_ref().take(32 << 20).read_until(b'\n', &mut raw) {
                    Ok(0) => return,
                    Ok(_) => {
                        let line = String::from_utf8_lossy(&raw).trim_end().to_string();
                        if let Some(d) = line.strip_prefix("data:") {
                            if tx.send(Ok(d.trim().to_string())).is_err() {
                                return;
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Err(Failure::Api { msg: net_error(&e.to_string()), status: 0, retry: true }));
                        return;
                    }
                }
            }
        });
        let mut acc = Acc { api: self.api, model: self.model.clone(), ..Default::default() };
        loop {
            if cancel.load(Ordering::SeqCst) {
                return Err(Failure::Cancelled);
            }
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Ok(d)) => {
                    if d == "[DONE]" {
                        break;
                    }
                    if let Ok(v) = serde_json::from_str::<Value>(&d) {
                        acc.event(&v, on)?;
                    }
                }
                Ok(Err(mut e)) => {
                    // Setelah teks mulai tampil, jangan ulangi permintaan diam-diam.
                    if let Failure::Api { retry, .. } = &mut e {
                        *retry &= !acc.started;
                    }
                    return Err(e);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        acc.finish()
    }

    fn request(&self, system: &str, msgs: &[Msg], tools: &[Value]) -> (String, Value) {
        match self.api {
            Api::Chat => {
                let mut b = json!({"model": self.model, "stream": true, "messages": self.chat_messages(system, msgs)});
                if self.provider != "mistral" {
                    b["stream_options"] = json!({"include_usage": true});
                }
                if !tools.is_empty() {
                    b["tools"] = tools.iter().map(|t| json!({"type": "function", "function": t})).collect();
                }
                if !self.thinking.is_empty() {
                    b["reasoning_effort"] = json!(self.thinking);
                }
                (format!("{}/chat/completions", self.base), b)
            }
            Api::Responses => {
                let mut b = json!({"model": self.model, "stream": true, "store": false, "instructions": system,
                    "input": self.responses_input(msgs), "include": ["reasoning.encrypted_content"]});
                if !tools.is_empty() {
                    b["tools"] = tools.iter().map(|t| json!({"type": "function", "name": t["name"], "description": t["description"], "parameters": t["parameters"], "strict": false})).collect();
                }
                if !self.thinking.is_empty() {
                    b["reasoning"] = json!({"effort": self.thinking, "summary": "auto"});
                }
                (format!("{}/responses", self.base), b)
            }
            Api::Anthropic => {
                let cache = json!({"type": "ephemeral"});
                let mut m = self.anthropic_messages(msgs);
                if let Some(last) = m.last_mut().and_then(|m| m["content"].as_array_mut()).and_then(|c| c.last_mut()) {
                    if last["type"] != "thinking" && last["type"] != "redacted_thinking" {
                        last["cache_control"] = cache.clone();
                    }
                }
                let mut b = json!({"model": self.model, "max_tokens": 32000, "stream": true, "messages": m,
                    "system": [{"type": "text", "text": system, "cache_control": cache}]});
                if !tools.is_empty() {
                    b["tools"] = tools.iter().map(|t| json!({"name": t["name"], "description": t["description"], "input_schema": t["parameters"]})).collect();
                }
                if !self.thinking.is_empty() {
                    b["thinking"] = json!({"type": "adaptive", "display": "summarized"});
                    b["output_config"] = json!({"effort": self.thinking});
                }
                (format!("{}/v1/messages", self.base), b)
            }
        }
    }

    fn replayable(&self, api: &str, model: &str) -> bool {
        api == format!("{:?}", self.api) && model == self.model
    }

    fn chat_messages(&self, system: &str, msgs: &[Msg]) -> Vec<Value> {
        let mut out = vec![json!({"role": "system", "content": system})];
        // Gambar dari alat tidak boleh menyela deretan balasan alat, jadi dikirim setelahnya.
        let mut pending: Vec<Value> = vec![];
        let url = |i: &Image| json!({"type": "image_url", "image_url": {"url": format!("data:{};base64,{}", i.mime, i.data)}});
        for m in msgs {
            if m.role != Role::Tool && !pending.is_empty() {
                out.push(json!({"role": "user", "content": std::mem::take(&mut pending)}));
            }
            match m.role {
                Role::User => {
                    let c: Vec<Value> = m
                        .parts
                        .iter()
                        .filter_map(|p| match p {
                            Part::Text { text } => Some(json!({"type": "text", "text": text})),
                            Part::Image(i) => Some(url(i)),
                            _ => None,
                        })
                        .collect();
                    let content = if c.len() == 1 && c[0]["type"] == "text" { c[0]["text"].clone() } else { json!(c) };
                    out.push(json!({"role": "user", "content": content}));
                }
                Role::Assistant => {
                    let text = m.text();
                    let mut o = json!({"role": "assistant", "content": if text.is_empty() { Value::Null } else { json!(text) }});
                    let mut calls = vec![];
                    for p in &m.parts {
                        match p {
                            Part::ToolCall { id, name, args, extra } => {
                                let mut c = json!({"id": id, "type": "function", "function": {"name": name, "arguments": args.to_string()}});
                                if let Some(e) = extra {
                                    c["extra_content"] = e.clone();
                                }
                                calls.push(c);
                            }
                            Part::Reasoning { api, model, raw, .. } if self.replayable(api, model) => {
                                for (k, v) in raw.as_object().into_iter().flatten() {
                                    o[k] = v.clone();
                                }
                            }
                            _ => {}
                        }
                    }
                    if !calls.is_empty() {
                        o["tool_calls"] = json!(calls);
                    } else if text.is_empty() {
                        o["content"] = json!("(kosong)");
                    }
                    out.push(o);
                }
                Role::Tool => {
                    for p in &m.parts {
                        if let Part::ToolResult { id, text, images, .. } = p {
                            out.push(json!({"role": "tool", "tool_call_id": id, "content": text}));
                            pending.extend(images.iter().map(url));
                        }
                    }
                }
            }
        }
        if !pending.is_empty() {
            out.push(json!({"role": "user", "content": pending}));
        }
        out
    }

    fn responses_input(&self, msgs: &[Msg]) -> Vec<Value> {
        let mut out = vec![];
        let img = |i: &Image| json!({"type": "input_image", "detail": "auto", "image_url": format!("data:{};base64,{}", i.mime, i.data)});
        for m in msgs {
            for p in &m.parts {
                match p {
                    Part::Text { text } if m.role == Role::Assistant => {
                        out.push(json!({"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": text, "annotations": []}]}))
                    }
                    Part::Text { text } => out.push(json!({"role": "user", "content": [{"type": "input_text", "text": text}]})),
                    Part::Image(i) => out.push(json!({"role": "user", "content": [img(i)]})),
                    Part::Reasoning { api, model, raw, .. } if self.replayable(api, model) => out.push(raw.clone()),
                    Part::Reasoning { .. } => {}
                    Part::ToolCall { id, name, args, .. } => out.push(json!({"type": "function_call", "call_id": id, "name": name, "arguments": args.to_string()})),
                    Part::ToolResult { id, text, images, .. } => {
                        let output = if images.is_empty() {
                            json!(text)
                        } else {
                            let mut c = vec![json!({"type": "input_text", "text": text})];
                            c.extend(images.iter().map(img));
                            json!(c)
                        };
                        out.push(json!({"type": "function_call_output", "call_id": id, "output": output}));
                    }
                }
            }
        }
        out
    }

    fn anthropic_messages(&self, msgs: &[Msg]) -> Vec<Value> {
        let mut out: Vec<Value> = vec![];
        let img = |i: &Image| json!({"type": "image", "source": {"type": "base64", "media_type": i.mime, "data": i.data}});
        for m in msgs {
            let role = if m.role == Role::Assistant { "assistant" } else { "user" };
            let mut c: Vec<Value> = vec![];
            for p in &m.parts {
                match p {
                    Part::Text { text } if !text.trim().is_empty() => c.push(json!({"type": "text", "text": text})),
                    Part::Text { .. } => {}
                    Part::Image(i) => c.push(img(i)),
                    Part::Reasoning { api, model, raw, .. } if self.replayable(api, model) => c.push(raw.clone()),
                    Part::Reasoning { .. } => {}
                    Part::ToolCall { id, name, args, .. } => c.push(json!({"type": "tool_use", "id": clean_id(id), "name": name, "input": args})),
                    Part::ToolResult { id, text, images, is_error, .. } => {
                        let mut rc = vec![json!({"type": "text", "text": if text.trim().is_empty() { "(tanpa keluaran)" } else { text }})];
                        rc.extend(images.iter().map(img));
                        c.push(json!({"type": "tool_result", "tool_use_id": clean_id(id), "content": rc, "is_error": is_error}));
                    }
                }
            }
            if c.is_empty() {
                continue;
            }
            match out.last_mut() {
                Some(l) if l["role"] == role => l["content"].as_array_mut().unwrap().extend(c),
                _ => out.push(json!({"role": role, "content": c})),
            }
        }
        out
    }
}

/// Anthropic hanya menerima huruf, angka, garis bawah, dan strip pada id alat.
fn clean_id(id: &str) -> String {
    id.chars().take(64).map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect()
}

fn is_chat_model(id: &str) -> bool {
    let l = id.to_lowercase();
    !["embed", "whisper", "tts", "dall-e", "moderation", "transcribe", "realtime", "gpt-image", "imagen", "veo", "sora", "rerank", "lyria", "-audio", "guard"].iter().any(|b| l.contains(b))
}

fn explain(status: u16, body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let v = if v.is_array() { v[0].clone() } else { v };
    let detail = v["error"]["message"].as_str().or(v["message"].as_str()).or(v["error"].as_str()).or(v["detail"].as_str()).unwrap_or(body);
    let detail: String = detail.chars().take(400).collect();
    let hint = match status {
        401 | 403 => "Kunci API ditolak. Cek lagi kuncinya di Pengaturan",
        402 => "Saldo di penyedia AI ini habis",
        404 => "Model atau alamat server tidak ditemukan",
        413 => "Percakapan terlalu besar. Coba /compact",
        429 => "Batas pemakaian penyedia tercapai. Tunggu sebentar atau cek saldo",
        500..=599 => "Server penyedia AI sedang bermasalah",
        _ => "Penyedia AI menolak permintaan",
    };
    format!("{hint} (kode {status}). {detail}")
}

#[derive(Default)]
struct Call {
    id: String,
    name: String,
    args: String,
    extra: Option<Value>,
}

/// Mengumpulkan potongan stream menjadi satu balasan.
struct Acc {
    api: Api,
    model: String,
    started: bool,
    done: bool,
    text: String,
    think: String,
    think_field: &'static str,
    details: Vec<Value>,
    calls: Vec<(u64, Call)>,
    blocks: Vec<(u64, Value, String)>,
    items: Vec<Part>,
    input: u64,
    output: u64,
    truncated: bool,
}

impl Default for Acc {
    fn default() -> Self {
        Self { api: Api::Chat, model: String::new(), started: false, done: false, text: String::new(), think: String::new(), think_field: "reasoning_content", details: vec![], calls: vec![], blocks: vec![], items: vec![], input: 0, output: 0, truncated: false }
    }
}

impl Acc {
    fn event(&mut self, v: &Value, on: &mut dyn FnMut(Delta)) -> Result<(), Failure> {
        let err = if v["type"] == "response.failed" { &v["response"]["error"] } else { &v["error"] };
        if !err.is_null() || v["type"] == "error" {
            let msg = err["message"].as_str().or(v["message"].as_str()).unwrap_or("Penyedia AI mengirim kesalahan di tengah jawaban.");
            let retry = !self.started && ["overloaded", "rate_limit", "server_error"].iter().any(|k| err.to_string().contains(k));
            return Err(Failure::Api { msg: msg.into(), status: 0, retry });
        }
        match self.api {
            Api::Chat => self.chat(v, on),
            Api::Anthropic => self.anthropic(v, on),
            Api::Responses => self.responses(v, on),
        }
        Ok(())
    }

    fn chat(&mut self, v: &Value, on: &mut dyn FnMut(Delta)) {
        if let Some(n) = v["usage"]["prompt_tokens"].as_u64() {
            self.input = n;
            self.output = v["usage"]["completion_tokens"].as_u64().unwrap_or(0);
        }
        let c = &v["choices"][0];
        let d = &c["delta"];
        for f in ["reasoning_content", "reasoning"] {
            if let Some(t) = d[f].as_str().filter(|t| !t.is_empty()) {
                self.started = true;
                self.think_field = f;
                self.think.push_str(t);
                on(Delta::Think(t));
                break;
            }
        }
        if let Some(a) = d["reasoning_details"].as_array() {
            self.details.extend(a.iter().cloned());
        }
        if let Some(t) = d["content"].as_str().filter(|t| !t.is_empty()) {
            self.started = true;
            self.text.push_str(t);
            on(Delta::Text(t));
        } else if let Some(a) = d["content"].as_array() {
            for x in a {
                if let Some(t) = x["text"].as_str() {
                    self.started = true;
                    self.text.push_str(t);
                    on(Delta::Text(t));
                }
            }
        }
        for (n, tc) in d["tool_calls"].as_array().into_iter().flatten().enumerate() {
            self.started = true;
            let id = tc["id"].as_str().unwrap_or("");
            // Sebagian server tidak mengirim index, atau memakai index yang sama untuk panggilan berbeda.
            let mut ix = tc["index"].as_u64().unwrap_or(n as u64);
            if let Some((_, c)) = self.calls.iter().rev().find(|(i, _)| *i == ix) {
                if !id.is_empty() && !c.id.is_empty() && c.id != id {
                    ix = self.calls.iter().find(|(_, c)| c.id == id).map(|(i, _)| *i).unwrap_or(1000 + self.calls.len() as u64);
                }
            }
            let c = slot(&mut self.calls, ix);
            if !id.is_empty() {
                c.id = id.into();
            }
            if let Some(s) = tc["function"]["name"].as_str().filter(|s| !s.is_empty()) {
                c.name = s.into();
            }
            match &tc["function"]["arguments"] {
                Value::String(s) => c.args.push_str(s),
                o @ Value::Object(_) => c.args = o.to_string(),
                _ => {}
            }
            if !tc["extra_content"].is_null() {
                c.extra = Some(tc["extra_content"].clone());
            }
        }
        if let Some(r) = c["finish_reason"].as_str() {
            self.done = true;
            self.truncated = r == "length";
        }
    }

    fn anthropic(&mut self, v: &Value, on: &mut dyn FnMut(Delta)) {
        let ix = v["index"].as_u64().unwrap_or(0);
        match v["type"].as_str().unwrap_or("") {
            "message_start" => {
                let u = &v["message"]["usage"];
                self.input = ["input_tokens", "cache_read_input_tokens", "cache_creation_input_tokens"].iter().filter_map(|k| u[*k].as_u64()).sum();
            }
            "content_block_start" => {
                self.started = true;
                self.blocks.push((ix, v["content_block"].clone(), String::new()));
            }
            "content_block_delta" => {
                let d = &v["delta"];
                let Some((_, b, json_buf)) = self.blocks.iter_mut().find(|b| b.0 == ix) else { return };
                let add = |b: &mut Value, k: &str, t: &str| {
                    let s = format!("{}{}", b[k].as_str().unwrap_or(""), t);
                    b[k] = json!(s);
                };
                if let Some(t) = d["text"].as_str() {
                    add(b, "text", t);
                    on(Delta::Text(t));
                } else if let Some(t) = d["thinking"].as_str() {
                    add(b, "thinking", t);
                    on(Delta::Think(t));
                } else if let Some(t) = d["signature"].as_str() {
                    add(b, "signature", t);
                } else if let Some(t) = d["partial_json"].as_str() {
                    json_buf.push_str(t);
                }
            }
            "message_delta" => {
                self.output = v["usage"]["output_tokens"].as_u64().unwrap_or(self.output);
                if v["delta"]["stop_reason"] == "max_tokens" {
                    self.truncated = true;
                }
            }
            "message_stop" => self.done = true,
            _ => {}
        }
    }

    fn responses(&mut self, v: &Value, on: &mut dyn FnMut(Delta)) {
        match v["type"].as_str().unwrap_or("") {
            "response.output_text.delta" | "response.refusal.delta" => {
                self.started = true;
                on(Delta::Text(v["delta"].as_str().unwrap_or("")));
            }
            "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                self.started = true;
                on(Delta::Think(v["delta"].as_str().unwrap_or("")));
            }
            "response.output_item.done" => {
                self.started = true;
                let it = &v["item"];
                match it["type"].as_str().unwrap_or("") {
                    "message" => {
                        let text: String = it["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str().or(c["refusal"].as_str())).collect();
                        if !text.is_empty() {
                            self.items.push(Part::Text { text });
                        }
                    }
                    "reasoning" => {
                        let text = it["summary"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()).collect::<Vec<_>>().join("\n");
                        if !it["encrypted_content"].is_null() || !text.is_empty() {
                            let raw = json!({"type": "reasoning", "summary": it["summary"], "encrypted_content": it["encrypted_content"]});
                            self.items.push(Part::Reasoning { api: "Responses".into(), model: self.model.clone(), raw, text });
                        }
                    }
                    "function_call" => self.items.push(Part::ToolCall {
                        id: it["call_id"].as_str().unwrap_or("").into(),
                        name: it["name"].as_str().unwrap_or("").into(),
                        args: parse_args(it["arguments"].as_str().unwrap_or("")),
                        extra: None,
                    }),
                    _ => {}
                }
            }
            "response.completed" | "response.incomplete" => {
                self.done = true;
                self.truncated = v["type"] == "response.incomplete";
                let u = &v["response"]["usage"];
                self.input = u["input_tokens"].as_u64().unwrap_or(0);
                self.output = u["output_tokens"].as_u64().unwrap_or(0);
            }
            _ => {}
        }
    }

    fn finish(mut self) -> Result<Reply, Failure> {
        if !self.done {
            return Err(Failure::Api { msg: "Sambungan terputus sebelum jawaban selesai. Coba kirim lagi.".into(), status: 0, retry: !self.started });
        }
        let mut parts = std::mem::take(&mut self.items);
        for (_, b, buf) in std::mem::take(&mut self.blocks) {
            match b["type"].as_str().unwrap_or("") {
                "text" => parts.push(Part::Text { text: b["text"].as_str().unwrap_or("").into() }),
                "thinking" | "redacted_thinking" => {
                    let text = b["thinking"].as_str().unwrap_or("").to_string();
                    parts.push(Part::Reasoning { api: "Anthropic".into(), model: self.model.clone(), raw: b, text })
                }
                "tool_use" => parts.push(Part::ToolCall {
                    id: b["id"].as_str().unwrap_or("").into(),
                    name: b["name"].as_str().unwrap_or("").into(),
                    args: if buf.is_empty() { b["input"].clone() } else { parse_args(&buf) },
                    extra: None,
                }),
                _ => {}
            }
        }
        if !self.think.is_empty() || !self.details.is_empty() {
            let raw = if self.details.is_empty() { json!({self.think_field: self.think}) } else { json!({"reasoning_details": merge_details(self.details)}) };
            parts.push(Part::Reasoning { api: "Chat".into(), model: self.model.clone(), raw, text: self.think });
        }
        if !self.text.is_empty() {
            parts.push(Part::Text { text: self.text });
        }
        for (i, (_, c)) in self.calls.into_iter().enumerate() {
            let id = if c.id.is_empty() { format!("call_{}_{i}", super::store::now()) } else { c.id };
            parts.push(Part::ToolCall { id, name: c.name, args: parse_args(&c.args), extra: c.extra });
        }
        // Panggilan alat yang terpotong batas panjang bisa berisi data tidak lengkap.
        if self.truncated {
            parts.retain(|p| !matches!(p, Part::ToolCall { .. }));
        }
        if parts.is_empty() {
            return Err(fail("Model membalas kosong. Coba lagi atau ganti model."));
        }
        Ok(Reply { parts, input_tokens: self.input, output_tokens: self.output, truncated: self.truncated })
    }
}

/// OpenRouter mengirim reasoning_details per potongan; gabungkan yang index dan jenisnya sama.
fn merge_details(d: Vec<Value>) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    for x in d {
        match out.last_mut() {
            Some(l) if l["index"] == x["index"] && l["type"] == x["type"] && !x["index"].is_null() => {
                for (k, v) in x.as_object().into_iter().flatten() {
                    match (l[k].as_str(), v.as_str()) {
                        (Some(a), Some(b)) if ["text", "summary", "data"].contains(&k.as_str()) => l[k] = json!(format!("{a}{b}")),
                        _ if !v.is_null() => l[k] = v.clone(),
                        _ => {}
                    }
                }
            }
            _ => out.push(x),
        }
    }
    out
}

fn slot(c: &mut Vec<(u64, Call)>, ix: u64) -> &mut Call {
    if let Some(i) = c.iter().position(|x| x.0 == ix) {
        return &mut c[i].1;
    }
    c.push((ix, Call::default()));
    &mut c.last_mut().unwrap().1
}

fn parse_args(s: &str) -> Value {
    if s.trim().is_empty() {
        return json!({});
    }
    match serde_json::from_str::<Value>(s) {
        Ok(v @ Value::Object(_)) => v,
        _ => json!({"_invalid": s}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(api: Api, evs: &[Value]) -> Reply {
        let mut a = Acc { api, model: "m".into(), ..Default::default() };
        for e in evs {
            a.event(e, &mut |_| {}).unwrap();
        }
        a.finish().unwrap()
    }

    #[test]
    fn chat_split_tool_call() {
        let r = run(Api::Chat, &[
            json!({"choices":[{"delta":{"content":"hai"}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"read","arguments":"{\"pa"}}]}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"th\":\"x\"}"}}]},"finish_reason":"tool_calls"}]}),
            json!({"choices":[],"usage":{"prompt_tokens":7,"completion_tokens":3}}),
        ]);
        assert_eq!(r.input_tokens, 7);
        assert!(matches!(&r.parts[1], Part::ToolCall{name,args,..} if name=="read" && args["path"]=="x"));
    }

    #[test]
    fn anthropic_tool_and_signature() {
        let r = run(Api::Anthropic, &[
            json!({"type":"message_start","message":{"usage":{"input_tokens":5,"cache_read_input_tokens":10}}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hm"}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"zz"}}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"t","name":"bash","input":{}}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"command\":\"ls\"}"}}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":9}}),
            json!({"type":"message_stop"}),
        ]);
        assert_eq!(r.input_tokens, 15);
        assert!(matches!(&r.parts[0], Part::Reasoning{raw,..} if raw["signature"]=="zz"));
        assert!(matches!(&r.parts[1], Part::ToolCall{args,..} if args["command"]=="ls"));
    }

    #[test]
    fn responses_items() {
        let r = run(Api::Responses, &[
            json!({"type":"response.output_item.done","item":{"type":"reasoning","summary":[],"encrypted_content":"e"}}),
            json!({"type":"response.output_item.done","item":{"type":"function_call","call_id":"c","name":"write","arguments":"{\"path\":\"a\"}"}}),
            json!({"type":"response.completed","response":{"usage":{"input_tokens":4,"output_tokens":2}}}),
        ]);
        assert_eq!(r.parts.len(), 2);
    }

    #[test]
    fn dropped_connection_is_error() {
        let mut a = Acc::default();
        a.event(&json!({"choices":[{"delta":{"content":"set"}}]}), &mut |_| {}).unwrap();
        assert!(a.finish().is_err());
    }
}
