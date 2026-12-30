//! Skill di disk: milik aplikasi ini, pi, dan folder proyek.
use super::store::{home, write_private};
use crate::application::ports::SkillLibrary;
use crate::domain::skill::{Skill, compose, parse};
use std::path::{Path, PathBuf};

pub struct SkillFiles;

impl SkillLibrary for SkillFiles {
    fn list(&self, cwd: &Path) -> Vec<Skill> {
        let mut out = vec![];
        for d in self.dirs(cwd) {
            scan(&d, 0, &mut out);
        }
        out
    }

    fn read(&self, s: &Skill) -> Result<String, String> {
        std::fs::read_to_string(&s.path).map_err(|e| format!("Skill tidak bisa dibaca: {e}"))
    }

    fn create(&self, name: &str, description: &str, body: &str) -> Result<(), String> {
        let text = compose(name, description, body)?;
        let f = home().join("skills").join(name).join("SKILL.md");
        if f.exists() {
            return Err("Skill dengan nama itu sudah ada.".into());
        }
        write_private(&f, text.as_bytes()).map_err(|e| e.to_string())
    }

    fn dirs(&self, cwd: &Path) -> Vec<PathBuf> {
        let mut v = vec![home().join("skills")];
        if let Some(h) = dirs::home_dir() {
            v.push(h.join(".pi/agent/skills"));
            v.push(h.join(".agents/skills"));
        }
        if !cwd.as_os_str().is_empty() {
            for p in project_chain(cwd) {
                v.push(p.join(".pi/skills"));
                v.push(p.join(".agents/skills"));
            }
        }
        v
    }
}

/// Dari folder proyek naik sampai akar repo git (atau hanya folder itu bila bukan repo).
fn project_chain(cwd: &Path) -> Vec<PathBuf> {
    let all: Vec<PathBuf> = cwd.ancestors().map(Path::to_path_buf).collect();
    match all.iter().position(|p| p.join(".git").exists()) {
        Some(i) => all[..=i].to_vec(),
        None => all.into_iter().take(1).collect(),
    }
}

fn scan(dir: &Path, depth: usize, out: &mut Vec<Skill>) {
    let f = dir.join("SKILL.md");
    if f.is_file() {
        if let Some(s) = std::fs::read_to_string(&f).ok().and_then(|t| parse(&t, &f)) {
            if !out.iter().any(|x| x.name == s.name) {
                out.push(s);
            }
        }
        return;
    }
    if depth > 4 {
        return;
    }
    let mut kids: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir() && !p.ends_with("node_modules") && !p.ends_with(".git")).collect();
    kids.sort();
    for k in kids {
        scan(&k, depth + 1, out);
    }
}
