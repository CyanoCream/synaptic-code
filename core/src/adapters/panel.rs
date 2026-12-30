//! Layar jarak jauh dan layar HP memakai tampilan yang sama: ringkasan agent dan obrolan yang sedang dibuka.
use crate::application::hub::Hub;
use crate::application::runner::{Agent, Handled};
use crate::domain::agent::{Decision, Origin};
use crate::domain::chat::Role;
use std::sync::Arc;
use synaptic_remote::{AgentView, Answer, Ask, Chat, Item, State, ToPc};

/// Obrolan yang ditampilkan: pesan terakhir saja supaya ringan.
const LAST: usize = 40;
const LONG: usize = 20_000;

pub fn handle(h: &Arc<Hub>, m: ToPc, watch: &mut String) -> Option<String> {
    // Hanya agent milik akun yang sedang aktif.
    let find = |id: &str| h.all().into_iter().find(|a| a.id == id);
    let gone = || Some("Agent itu sudah tidak ada.".to_string());
    let note = match m {
        ToPc::Watch { agent } => {
            *watch = agent;
            return None;
        }
        ToPc::Send { agent, text } => {
            let Some(a) = find(&agent) else { return gone() };
            match a.submit(&text, vec![], Origin::Desktop) {
                Ok(Handled::Started) => None,
                Ok(Handled::Queued) => Some("Masuk antrean, dikerjakan setelah tugas sekarang selesai.".into()),
                Ok(Handled::Reply(t)) | Err(t) => Some(t),
            }
        }
        ToPc::Decide { agent, id, answer } => {
            let Some(a) = find(&agent) else { return gone() };
            let d = match answer {
                Answer::Allow => Decision::Allow,
                Answer::AllowAll => Decision::AllowAll,
                Answer::Deny => Decision::Deny,
            };
            (!a.decide(&id, d)).then(|| "Permintaan izin itu sudah tidak berlaku.".into())
        }
        ToPc::Stop { agent } => {
            let Some(a) = find(&agent) else { return gone() };
            a.stop();
            None
        }
        ToPc::NewChat { agent } => {
            let Some(a) = find(&agent) else { return gone() };
            a.new_session().err()
        }
        ToPc::OpenChat { agent, id } => {
            let Some(a) = find(&agent) else { return gone() };
            a.open_session(&id).err()
        }
    };
    h.wake_ui();
    note
}

pub fn state(h: &Hub, watch: &str) -> State {
    let all = h.all();
    let chat = all.iter().find(|a| a.id == watch).map(|a| chat(a));
    State { agents: all.iter().map(|a| view(a)).collect(), chat, machine: Default::default() }
}

fn view(a: &Agent) -> AgentView {
    let s = a.st.lock().unwrap();
    let line = if s.busy { s.step.clone() } else { s.cfg.cwd.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() };
    AgentView {
        id: a.id.clone(),
        name: s.cfg.name.clone(),
        face: s.cfg.face,
        color: s.cfg.color,
        line: if line.is_empty() { "Siap".into() } else { line },
        place: s.cfg.place.server().map(|v| v.label()).unwrap_or_default(),
        busy: s.busy,
        error: s.error.clone(),
        ask: s.pending.as_ref().map(|p| Ask { id: p.id.clone(), title: p.title.clone(), detail: cut(&p.detail) }),
    }
}

fn chat(a: &Agent) -> Chat {
    let s = a.st.lock().unwrap();
    let item = |mine, t: &str| (!t.trim().is_empty()).then(|| Item { mine, text: cut(t) });
    let mut items: Vec<Item> = s.session.messages.iter().rev().filter(|m| m.role != Role::Tool).filter_map(|m| item(m.role == Role::User, &m.text())).take(LAST).collect();
    items.reverse();
    items.extend(item(false, &s.live_text));
    Chat { agent: a.id.clone(), items, id: s.session.id.clone(), past: vec![] }
}

fn cut(t: &str) -> String {
    match t.char_indices().nth(LONG) {
        Some((i, _)) => format!("{}\n\n(terpotong, lanjutannya tidak ditampilkan)", &t[..i]),
        None => t.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_cut_safely() {
        assert!(cut(&"é".repeat(LONG + 1)).ends_with("ditampilkan)"));
        assert_eq!(cut("halo"), "halo");
    }
}
