//! Skill dengan format Agent Skills (SKILL.md), sama seperti pi.
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub path: PathBuf,
    pub hidden: bool,
}

fn split(t: &str) -> Option<(&str, &str)> {
    let t = t.trim_start_matches('\u{feff}');
    let rest = t.strip_prefix("---")?;
    let end = rest.find("\n---")?;
    let body = &rest[end + 4..];
    Some((&rest[..end], body.split_once('\n').map(|x| x.1).unwrap_or("")))
}

fn field(head: &str, key: &str) -> Option<String> {
    let mut lines = head.lines().peekable();
    while let Some(l) = lines.next() {
        let Some(v) = l.strip_prefix(key).and_then(|r| r.strip_prefix(':')) else { continue };
        let mut v = v.trim().to_string();
        if v.is_empty() || v.starts_with('>') || v.starts_with('|') {
            v.clear();
        }
        while let Some(n) = lines.peek().filter(|n| n.starts_with([' ', '\t'])) {
            if !v.is_empty() {
                v.push(' ');
            }
            v.push_str(n.trim());
            lines.next();
        }
        if v.len() > 1 && v.starts_with('"') && v.ends_with('"') {
            v = serde_json::from_str(&v).unwrap_or(v);
        } else if v.len() > 1 && v.starts_with('\'') && v.ends_with('\'') {
            v = v[1..v.len() - 1].replace("''", "'");
        }
        return (!v.is_empty()).then_some(v);
    }
    None
}

pub fn parse(t: &str, path: &Path) -> Option<Skill> {
    let (head, _) = split(t)?;
    let dir_name = path.parent()?.file_name()?.to_string_lossy().to_string();
    Some(Skill {
        name: field(head, "name").unwrap_or(dir_name),
        description: field(head, "description")?,
        path: path.to_path_buf(),
        hidden: field(head, "disable-model-invocation").as_deref() == Some("true"),
    })
}

pub fn prompt(skills: &[Skill]) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let list: String = skills
        .iter()
        .filter(|s| !s.hidden)
        .map(|s| format!("  <skill>\n    <name>{}</name>\n    <description>{}</description>\n    <location>{}</location>\n  </skill>\n", esc(&s.name), esc(&s.description), esc(&s.path.display().to_string())))
        .collect();
    if list.is_empty() {
        return String::new();
    }
    format!("\n\n<skills>\nThe following skills provide specialized instructions for specific tasks.\nUse the read tool to load a skill's file when the task matches its description.\nResolve relative paths against the skill's directory (parent of SKILL.md). Use absolute paths in tool calls.\n\n<available_skills>\n{list}</available_skills>\n</skills>")
}

/// Isi pesan untuk `/skill:nama argumen`.
pub fn invoke(s: &Skill, file: &str, args: &str) -> String {
    let body = split(file).map(|x| x.1).unwrap_or(file);
    let dir = s.path.parent().unwrap_or(Path::new(".")).display();
    format!("<skill name=\"{}\" location=\"{}\">\nReferences are relative to {dir}.\n\n{}\n</skill>\n\n{args}", s.name, s.path.display(), body.trim()).trim_end().to_string()
}

pub fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 64 && !n.starts_with('-') && !n.ends_with('-') && !n.contains("--") && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Isi SKILL.md untuk skill baru dari formulir.
pub fn compose(name: &str, description: &str, body: &str) -> Result<String, String> {
    if !valid_name(name) {
        return Err("Nama skill hanya boleh huruf kecil, angka, dan tanda hubung, misalnya buat-laporan.".into());
    }
    if description.trim().is_empty() || body.trim().is_empty() {
        return Err("Isi dulu kapan skill dipakai dan langkah-langkahnya.".into());
    }
    let desc = serde_json::to_string(description.trim()).unwrap();
    Ok(format!("---\nname: {name}\ndescription: {desc}\n---\n\n{}\n", body.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frontmatter() {
        let t = "---\nname: a-b\ndescription: >\n  satu\n  dua\ndisable-model-invocation: true\n---\n\nIsi\n";
        let s = parse(t, Path::new("/x/a-b/SKILL.md")).unwrap();
        assert_eq!((s.name.as_str(), s.description.as_str(), s.hidden), ("a-b", "satu dua", true));
        assert_eq!(split(t).unwrap().1.trim(), "Isi");
        assert!(parse("tanpa header", Path::new("/x/SKILL.md")).is_none());
        assert!(!valid_name("../jahat"));
    }
}
